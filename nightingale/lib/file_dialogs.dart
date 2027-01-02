import 'dart:io' show File, Platform, Process;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show Uint8List, debugPrint, kIsWeb;
import 'package:material_ui/material_ui.dart';

import 'browser_dialogs.dart';
import 'browser_files.dart';
import 'cloud.dart';
import 'cloud_dialogs.dart';
import 'src/rust/api/files.dart';

/// Whether to ask for the path of a file as text, instead of with the system's own dialog,
/// which tests can't use.
bool typedPaths = false;

/// What tests have instead of another program that shows something
void Function(String address)? pretendViewer;

/// How many files have been opened in a browser
int _opened = 0;

/// Ask which file to open. In a browser it can also be one that is kept there, with the extension [kept].
/// Null if the user cancels.
Future<String?> askOpenPath(BuildContext context, {String? kept}) async {
  if (!typedPaths) {
    // Any file: those of the original need not have an extension.
    if (!kIsWeb) return (await openFile())?.path;
    if (kept != null) {
      final files = await _keptFiles(kept);
      if (!context.mounted) return null;
      if (files.isNotEmpty || clouds().isNotEmpty) {
        final chosen = await askKept(
          context,
          files: files,
          clouds: clouds(),
          forget: forgetKept,
        );
        if (chosen == null || !context.mounted) return null;
        final cloud = chosen.cloud;
        if (cloud != null) {
          final file = await openFromCloud(context, cloud);
          if (file != null) putFile(path: file.path, data: file.data);
          return file?.path;
        }
        final file = chosen.kept;
        if (file != null) {
          final path = '$browserFolder${file.name}';
          putFile(path: path, data: file.data);
          return path;
        }
      }
      if (canWriteToDisk()) {
        final file = await openFromDisk();
        if (file != null) putFile(path: file.path, data: file.data);
        return file?.path;
      }
    }
    final file = await openFile();
    if (file == null) return null;
    // A folder of its own for each, since two can have the same name
    final path = '/${++_opened}/${file.name}';
    putFile(path: path, data: await file.readAsBytes());
    return path;
  }
  final home = kIsWeb ? '' : Platform.environment['HOME'] ?? '';
  return showDialog<String>(
    context: context,
    builder: (_) => PathDialog(path: '$home/', saving: false),
  );
}

/// What the browser keeps with an extension. Nothing if it may not keep anything.
Future<List<KeptFile>> _keptFiles(String extension) async {
  try {
    final all = await keptFiles();
    return [
      for (final f in all)
        if (f.name.toLowerCase().endsWith('.$extension')) f,
    ];
  } catch (e) {
    debugPrint('[Nightingale] Nothing is kept in this browser: $e');
    return const [];
  }
}

/// Ask where to save. The dialog asks whether to replace a file that is there. Null if the user cancels.
Future<String?> askSavePath(
  BuildContext context, {
  required String name,
  String? directory,
}) async {
  final extension = name.substring(name.lastIndexOf('.') + 1);
  if (kIsWeb && !typedPaths && extension == 'ngl') {
    final kept = await _keptFiles(extension);
    if (!context.mounted) return null;
    final chosen = await askBrowserPlace(
      context,
      name: name,
      kept: [for (final f in kept) f.name],
      canWrite: canWriteToDisk(),
      clouds: clouds(),
    );
    if (chosen == null || !context.mounted) return null;
    final (:place, :cloud) = chosen;
    if (cloud != null) return askCloudPlace(context, cloud, name: place);
    if (place.startsWith(browserFolder)) return place;
    return canWriteToDisk() ? await placeOnDisk(place) : '/$place';
  }
  if (kIsWeb) {
    final chosen = await showDialog<String>(
      context: context,
      builder: (_) => PathDialog(path: name, saving: true),
    );
    if (chosen == null || chosen.startsWith('/')) return chosen;
    return '/$chosen';
  }
  if (!typedPaths) {
    final place = await getSaveLocation(
      suggestedName: name,
      initialDirectory: directory,
    );
    return place?.path;
  }
  final home = kIsWeb ? '' : Platform.environment['HOME'] ?? '';
  return showDialog<String>(
    context: context,
    builder: (_) => PathDialog(
      path: '${directory ?? '$home/Documents'}/$name',
      saving: true,
    ),
  );
}

/// In a browser, put what the engine has written where it belongs. Returns the text of an alert, or empty.
Future<String> deliverWritten() async {
  if (!kIsWeb) return '';
  final written = writtenFiles();
  // Not while testing
  if (typedPaths) return '';
  final problems = <String>[];
  for (final file in written) {
    final problem = await deliver(file.path, file.data);
    if (problem.isNotEmpty) problems.add(problem);
  }
  return problems.join('\n\n');
}

/// Keep a file in the browser, or write it to the disk, or else download it, whichever its path says.
Future<String> deliver(String path, Uint8List data) async {
  final name = path.split('/').last;
  // Backups are for the system's files.
  if (name.endsWith('.bkp')) return '';
  var problem = '';
  try {
    if (path.startsWith(browserFolder)) {
      await keepInBrowser(name, data);
      return '';
    }
    if (isOnDisk(path)) {
      await writeToDisk(path, data);
      return '';
    }
    if (isInCloud(path)) {
      final other = await writeToCloud(path, data);
      return other == null
          ? ''
          : '“$name” was changed elsewhere since you opened it, so yours has been saved beside it as “$other”.';
    }
  } catch (e) {
    problem = '“$name” couldn’t be saved there: $e\n\nIt has been downloaded instead.';
  }
  await XFile.fromData(data, name: name).saveTo(name);
  return problem;
}

final _webOrMailRe = RegExp(r'^(https?|mailto):', caseSensitive: false);

/// Validate and normalize a URL or local path before passing it to a system launcher.
String validateViewerTarget(
  String rawPath, {
  required bool isWeb,
  required bool isWindows,
  bool Function(String path)? fileExists,
}) {
  final path = rawPath.trim();
  if (path.isEmpty) {
    throw ArgumentError.value(rawPath, 'path', 'Empty viewer target');
  }
  final isWebOrMail = _webOrMailRe.hasMatch(path);
  final hasOtherScheme = RegExp(r'^[a-zA-Z][a-zA-Z0-9+.-]*:').hasMatch(path);
  final isWindowsDrive =
      !isWeb && isWindows && RegExp(r'^[a-zA-Z]:[\\/]').hasMatch(path);
  if (!isWebOrMail && hasOtherScheme && !isWindowsDrive) {
    final isExistingFile =
        !isWeb && !isWindows && (fileExists ?? (p) => File(p).existsSync())(path);
    if (!isExistingFile) {
      throw ArgumentError.value(rawPath, 'path', 'Unsupported URL scheme');
    }
  }
  if (!isWebOrMail && path.startsWith('-')) {
    throw ArgumentError.value(rawPath, 'path', 'Refusing path starting with -');
  }
  // Windows Explorer treats leading "/" arguments as switches (e.g. /select,).
  if (!isWeb && isWindows && !isWebOrMail && path.startsWith('/')) {
    throw ArgumentError.value(rawPath, 'path', 'Refusing Windows / switch');
  }
  return path;
}

/// Open a file or a web page in the application that the system has for it.
Future<void> openInViewer(String rawPath) async {
  final isWindows = !kIsWeb && Platform.isWindows;
  final path = validateViewerTarget(
    rawPath,
    isWeb: kIsWeb,
    isWindows: isWindows,
  );
  if (pretendViewer case final instead?) return instead(path);
  if (kIsWeb) return openTab(address: path);
  final isWebOrMail = _webOrMailRe.hasMatch(path);
  final (program, arguments) = Platform.isMacOS
      ? ('/usr/bin/open', [path])
      : isWindows && isWebOrMail
      // Explorer can take what comes after a question mark for options of its own.
      ? ('rundll32', ['url.dll,FileProtocolHandler', path])
      : isWindows
      ? ('explorer', [path])
      : ('xdg-open', [path]);
  await Process.start(program, arguments);
}

/// Asks for a path, and when saving, whether to replace a file that is there.
class PathDialog extends StatefulWidget {
  final String path;
  final bool saving;

  const PathDialog({super.key, required this.path, required this.saving});

  @override
  State<PathDialog> createState() => _PathDialogState();
}

class _PathDialogState extends State<PathDialog> {
  late final TextEditingController _path = TextEditingController(
    text: widget.path,
  );

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: _path,
      builder: (context, value, _) {
        final path = value.text.trim();
        final exists = kIsWeb
            ? readKept(path: path) != null
            : path.isNotEmpty && File(path).existsSync();
        final usable = widget.saving ? path.isNotEmpty : exists;
        final note = widget.saving
            ? (exists ? 'There is already a file here.' : ' ')
            : (exists ? ' ' : 'There is no file here.');
        return AlertDialog(
          title: Text(
            !widget.saving
                ? 'Open a score'
                : kIsWeb
                ? 'Download as'
                : 'Save score as',
          ),
          content: SizedBox(
            width: 480,
            child: TextField(
              controller: _path,
              autofocus: true,
              decoration: InputDecoration(labelText: 'File', helperText: note),
              onSubmitted: (_) {
                if (usable) Navigator.of(context).pop(path);
              },
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Cancel'),
            ),
            TextButton(
              onPressed: usable ? () => Navigator.of(context).pop(path) : null,
              child: Text(
                !widget.saving
                    ? 'Open'
                    : exists
                    ? 'Replace'
                    : 'Save',
              ),
            ),
          ],
        );
      },
    );
  }
}
