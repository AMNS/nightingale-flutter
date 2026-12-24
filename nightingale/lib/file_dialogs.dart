import 'dart:io' show File, Platform, Process;

import 'package:material_ui/material_ui.dart';

/// Ask which file to open. Null if the user cancels.
Future<String?> askOpenPath(BuildContext context) async {
  if (Platform.isMacOS) {
    final answer = await _askMac(
      'POSIX path of (choose file with prompt "Open a score:")',
      const [],
    );
    if (answer.worked) return answer.path;
  }
  if (!context.mounted) return null;
  final home = Platform.environment['HOME'] ?? '';
  return showDialog<String>(
    context: context,
    builder: (_) => PathDialog(path: '$home/', saving: false),
  );
}

/// Ask where to save. The Mac's dialog asks whether to replace a file that is there, as
/// does the other. Null if the user cancels.
Future<String?> askSavePath(
  BuildContext context, {
  required String name,
  String? directory,
}) async {
  if (Platform.isMacOS) {
    final answer = await _askMac(
      directory == null
          ? 'POSIX path of (choose file name with prompt "Save as:" '
                'default name (item 1 of argv))'
          : 'POSIX path of (choose file name with prompt "Save as:" '
                'default name (item 1 of argv) '
                'default location (POSIX file (item 2 of argv)))',
      [name, if (directory != null) directory],
    );
    if (answer.worked) return answer.path;
  }
  if (!context.mounted) return null;
  final home = Platform.environment['HOME'] ?? '';
  return showDialog<String>(
    context: context,
    builder: (_) => PathDialog(
      path: '${directory ?? '$home/Documents'}/$name',
      saving: true,
    ),
  );
}

/// Open a file in the application that the system has for it.
Future<void> openInViewer(String path) async {
  final (program, arguments) = Platform.isMacOS
      ? ('/usr/bin/open', [path])
      : Platform.isWindows
      ? ('explorer', [path])
      : ('xdg-open', [path]);
  await Process.start(program, arguments);
}

/// Show one of the Mac's own dialogs with AppleScript. File names are arguments, never
/// part of the script.
Future<({bool worked, String? path})> _askMac(
  String expression,
  List<String> arguments,
) async {
  try {
    final result = await Process.run('/usr/bin/osascript', [
      '-e',
      'on run argv',
      // Or the dialog can open behind the window.
      '-e',
      'tell current application to activate',
      '-e',
      'return $expression',
      '-e',
      'end run',
      ...arguments,
    ]);
    if (result.exitCode == 0) {
      final path = (result.stdout as String).trimRight();
      return (worked: true, path: path.isEmpty ? null : path);
    }
    // -128 is that the user canceled.
    final canceled = (result.stderr as String).contains('-128');
    if (!canceled) debugPrint('[Nightingale] ${result.stderr}');
    return (worked: canceled, path: null);
  } catch (e) {
    debugPrint('[Nightingale] No file dialog: $e');
    return (worked: false, path: null);
  }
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
        final exists = path.isNotEmpty && File(path).existsSync();
        final usable = widget.saving ? path.isNotEmpty : exists;
        final note = widget.saving
            ? (exists ? 'There is already a file here.' : ' ')
            : (exists ? ' ' : 'There is no file here.');
        return AlertDialog(
          title: Text(widget.saving ? 'Save score as' : 'Open a score'),
          content: SizedBox(
            width: 480,
            child: TextField(
              controller: _path,
              autofocus: true,
              decoration: InputDecoration(labelText: 'File', helperText: note),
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
