import 'dart:io' show File, Platform, Process;

import 'package:file_selector/file_selector.dart';
import 'package:material_ui/material_ui.dart';

/// Whether to ask for the path of a file as text, instead of with the system's own dialog,
/// which tests can't use.
bool typedPaths = false;

/// Ask which file to open. Null if the user cancels.
Future<String?> askOpenPath(BuildContext context) async {
  if (!typedPaths) {
    // Any file: those of the original need not have an extension.
    final file = await openFile();
    return file?.path;
  }
  final home = Platform.environment['HOME'] ?? '';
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
  if (!typedPaths) {
    final place = await getSaveLocation(
      suggestedName: name,
      initialDirectory: directory,
    );
    return place?.path;
  }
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
