import 'dart:io' show File, Platform, Process;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:material_ui/material_ui.dart';

import 'src/rust/api/files.dart';

/// Whether to ask for the path of a file as text, instead of with the system's own dialog,
/// which tests can't use.
bool typedPaths = false;

/// How many files have been opened in a browser
int _opened = 0;

/// Ask which file to open. Null if the user cancels.
Future<String?> askOpenPath(BuildContext context) async {
  if (!typedPaths) {
    // Any file: those of the original need not have an extension.
    final file = await openFile();
    if (!kIsWeb || file == null) return file?.path;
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

/// Ask where to save. The dialog asks whether to replace a file that is there. Null if the user cancels.
Future<String?> askSavePath(
  BuildContext context, {
  required String name,
  String? directory,
}) async {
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

/// In a browser, download what the engine has written.
Future<void> downloadWritten() async {
  if (!kIsWeb) return;
  final written = writtenFiles();
  // Not while testing
  if (typedPaths) return;
  for (final file in written) {
    final name = file.path.split('/').last;
    await XFile.fromData(file.data, name: name).saveTo(name);
  }
}

/// Open a file or a web page in the application that the system has for it.
Future<void> openInViewer(String path) async {
  final isWebOrMail = RegExp(
    r'^(https?|mailto):',
    caseSensitive: false,
  ).hasMatch(path);
  final hasOtherScheme = RegExp(r'^[a-zA-Z][a-zA-Z0-9+.-]*:').hasMatch(path);
  // Reject non-http/mailto URI schemes (Windows drive letters still fall through).
  final isWindowsDrive =
      !kIsWeb && Platform.isWindows && RegExp(r'^[a-zA-Z]:[\\/]').hasMatch(path);
  if (!isWebOrMail && hasOtherScheme && !isWindowsDrive) {
    throw ArgumentError.value(path, 'path', 'Unsupported URL scheme');
  }
  if (!isWebOrMail && path.startsWith('-')) {
    throw ArgumentError.value(path, 'path', 'Refusing path starting with -');
  }
  if (kIsWeb) return openTab(address: path);
  final (program, arguments) = Platform.isMacOS
      ? ('/usr/bin/open', [path])
      : Platform.isWindows && isWebOrMail
      // Explorer can take what comes after a question mark for options of its own.
      ? ('rundll32', ['url.dll,FileProtocolHandler', path])
      : Platform.isWindows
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
