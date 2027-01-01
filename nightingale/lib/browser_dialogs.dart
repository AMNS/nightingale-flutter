// Opening and saving in a browser: in a place of the browser's own, which every browser has, or as files.

import 'package:material_ui/material_ui.dart';

import 'browser_files.dart';
import 'dialog_keys.dart';

/// Where the app has the files that the browser keeps
const String browserFolder = '/browser/';

/// When something was kept, as short as it can be
String whenText(DateTime when, DateTime now) {
  String two(int n) => n.toString().padLeft(2, '0');
  final time = '${when.hour}:${two(when.minute)}';
  final date = '${when.year}-${two(when.month)}-${two(when.day)}';
  final isToday =
      when.year == now.year && when.month == now.month && when.day == now.day;
  return isToday ? 'Today, $time' : '$date, $time';
}

/// Choose one of the files that the browser keeps. Its `kept` is null if it is to be one from the disk. Null
/// if cancelled.
Future<({KeptFile? kept})?> askKept(
  BuildContext context, {
  required List<KeptFile> files,
  required Future<void> Function(String name) forget,
}) {
  return showDialog<({KeptFile? kept})>(
    context: context,
    builder: (_) => _KeptDialog(files: files, forget: forget),
  );
}

class _KeptDialog extends StatefulWidget {
  final List<KeptFile> files;
  final Future<void> Function(String name) forget;

  const _KeptDialog({required this.files, required this.forget});

  @override
  State<_KeptDialog> createState() => _KeptDialogState();
}

class _KeptDialogState extends State<_KeptDialog> {
  late final List<KeptFile> _files = List.of(widget.files);

  Future<void> _forget(KeptFile file) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text(
          'Delete “${file.name}” from this browser? This can’t be undone.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Delete'),
          ),
        ],
      ),
    );
    if (!(yes ?? false)) return;
    await widget.forget(file.name);
    if (mounted) setState(() => _files.remove(file));
  }

  void _choose(KeptFile? file) => Navigator.of(context).pop((kept: file));

  @override
  Widget build(BuildContext context) {
    final now = DateTime.now();
    return AlertDialog(
      title: const Text('Open'),
      content: SizedBox(
        width: 480,
        height: 320,
        child: _files.isEmpty
            ? const Center(child: Text('Nothing is kept in this browser.'))
            : ListView(
                children: [
                  for (final file in _files)
                    ListTile(
                      dense: true,
                      title: Text(file.name),
                      subtitle: Text(whenText(file.when, now)),
                      onTap: () => _choose(file),
                      trailing: IconButton(
                        icon: const Icon(Icons.delete_outline, size: 18),
                        tooltip: 'Delete',
                        onPressed: () => _forget(file),
                      ),
                    ),
                ],
              ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton.tonal(
          autofocus: true,
          onPressed: () => _choose(null),
          child: const Text('From a File…'),
        ),
      ],
    );
  }
}

/// Where to save: a path in `browserFolder`, or just a name for a file. Null if cancelled.
Future<String?> askBrowserPlace(
  BuildContext context, {
  required String name,
  required List<String> kept,
  required bool canWrite,
}) {
  return showDialog<String>(
    context: context,
    builder: (_) => _PlaceDialog(name: name, kept: kept, canWrite: canWrite),
  );
}

class _PlaceDialog extends StatefulWidget {
  final String name;
  final List<String> kept;
  final bool canWrite;

  const _PlaceDialog({
    required this.name,
    required this.kept,
    required this.canWrite,
  });

  @override
  State<_PlaceDialog> createState() => _PlaceDialogState();
}

class _PlaceDialogState extends State<_PlaceDialog> {
  late final _name = TextEditingController(text: widget.name);

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  /// With the extension that it had
  String get _full {
    final name = _name.text.trim().replaceAll(RegExp(r'[/\\:]'), '_');
    final extension = widget.name.substring(widget.name.lastIndexOf('.'));
    return name.toLowerCase().endsWith(extension) ? name : '$name$extension';
  }

  void _keep() => Navigator.of(context).pop('$browserFolder$_full');

  @override
  Widget build(BuildContext context) {
    final usable = _name.text.trim().isNotEmpty;
    final isThere = widget.kept.contains(_full);
    return DialogKeys(
      onOk: usable ? _keep : null,
      child: AlertDialog(
        title: const Text('Save as'),
        content: SizedBox(
          width: 480,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              TextField(
                controller: _name,
                autofocus: true,
                decoration: InputDecoration(
                  labelText: 'Name',
                  helperText: isThere
                      ? 'One with this name is in this browser. It will be replaced.'
                      : ' ',
                ),
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) {
                  if (usable) _keep();
                },
              ),
              const SizedBox(height: 12),
              Text(
                'In this browser, File > Open… has it. But it is only here, and is gone if you clear '
                'the browser’s data. Safari also deletes it if you use Safari for a week without '
                'coming back. '
                '${widget.canWrite ? 'Save a file' : 'Download one'} for a copy that is yours.',
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: usable ? () => Navigator.of(context).pop(_full) : null,
            child: Text(widget.canWrite ? 'File…' : 'Download'),
          ),
          FilledButton.tonal(
            onPressed: usable ? _keep : null,
            child: const Text('In This Browser'),
          ),
        ],
      ),
    );
  }
}

/// Whether to bring back scores with changes that weren't saved, or null to ask again next time
Future<bool?> askDrafts(BuildContext context, List<KeptFile> drafts) {
  final now = DateTime.now();
  final names = [
    for (final d in drafts) '“${d.title}” (${whenText(d.when, now)})',
  ];
  return showDialog<bool>(
    context: context,
    barrierDismissible: false,
    builder: (context) => AlertDialog(
      title: const Text('Changes that weren’t saved'),
      content: Text(
        'When Nightingale was last here, there were changes that weren’t saved:\n\n'
        '${names.join('\n')}',
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Not Now'),
        ),
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text('Discard'),
        ),
        FilledButton.tonal(
          autofocus: true,
          onPressed: () => Navigator.of(context).pop(true),
          child: const Text('Bring Back'),
        ),
      ],
    ),
  );
}
