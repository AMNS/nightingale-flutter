// Opening from cloud storage of the user's own, and saving to it

import 'dart:async';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import 'browser_dialogs.dart' show whenText;
import 'cloud.dart';
import 'dialog_keys.dart';

/// What an error says to the user
String _words(Object e) => '$e'.replaceFirst(RegExp(r'^(Error|Exception): '), '');

/// Choose a file and get it. Null if cancelled.
Future<({String path, Uint8List data})?> openFromCloud(BuildContext context, Cloud cloud) =>
    showDialog<({String path, Uint8List data})>(
      context: context,
      builder: (_) => _CloudDialog<({String path, Uint8List data})>(
        cloud: cloud,
        onChosen: cloud.open,
      ),
    );

/// Where to save: a path for `writeToCloud`. Null if cancelled.
Future<String?> askCloudPlace(
  BuildContext context,
  Cloud cloud, {
  required String name,
}) => showDialog<String>(
  context: context,
  builder: (_) => _CloudDialog<String>(cloud: cloud, name: name),
);

class _CloudDialog<T> extends StatefulWidget {
  final Cloud cloud;

  /// To open one
  final Future<T> Function(CloudFile file)? onChosen;

  /// To save one with this name
  final String? name;

  const _CloudDialog({required this.cloud, this.onChosen, this.name});

  @override
  State<_CloudDialog<T>> createState() => _CloudDialogState<T>();
}

class _CloudDialogState<T> extends State<_CloudDialog<T>> {
  late final _name = TextEditingController(text: widget.name);
  List<CloudFile>? _files;

  /// What it is doing, or empty
  String _doing = '';
  String _problem = '';

  Cloud get _cloud => widget.cloud;

  bool get _saves => widget.name != null;

  @override
  void initState() {
    super.initState();
    _cloud.prepare();
    if (_cloud.isSignedIn) unawaited(_look());
  }

  @override
  void dispose() {
    _cloud.cancel();
    _name.dispose();
    super.dispose();
  }

  /// Do something that takes a while and can go wrong.
  Future<void> _do(String doing, Future<void> Function() action) async {
    setState(() {
      _doing = doing;
      _problem = '';
    });
    var problem = '';
    try {
      await action();
    } catch (e) {
      debugPrint('[Nightingale] ${_cloud.title}: $e');
      problem = _words(e);
    }
    if (!mounted) return;
    setState(() {
      _doing = '';
      _problem = problem;
    });
  }

  Future<void> _look() => _do('Looking…', () async {
    final files = await _cloud.list();
    if (mounted) setState(() => _files = files);
  });

  Future<void> _signIn() async {
    var isIn = false;
    await _do('Waiting for you to sign in, in the other window…', () async {
      isIn = await _cloud.signIn();
    });
    if (isIn && mounted) await _look();
  }

  Future<void> _signOut() => _do('Signing out…', () async {
    await _cloud.signOut();
    if (mounted) setState(() => _files = null);
  });

  Future<void> _open(CloudFile file) => _do('Opening “${file.name}”…', () async {
    final opened = await widget.onChosen!(file);
    if (mounted) Navigator.of(context).pop(opened);
  });

  Future<void> _pick() async {
    CloudFile? file;
    await _do('Choose a file in the other window…', () async {
      file = await _cloud.pick();
    });
    final chosen = file;
    if (chosen != null && mounted) await _open(chosen);
  }

  /// With the extension that it had. It can be in a folder.
  String get _full {
    final name = _name.text.trim().replaceAll(RegExp(r'[\\:]'), '_');
    final extension = widget.name!.substring(widget.name!.lastIndexOf('.'));
    return name.toLowerCase().endsWith(extension) ? name : '$name$extension';
  }

  CloudFile? get _sameName => _files
      ?.where((f) => f.name.toLowerCase() == _full.toLowerCase())
      .firstOrNull;

  void _save() => Navigator.of(
    context,
  ).pop(_cloud.place(_full, instead: _sameName));

  Widget _body() {
    if (_doing.isNotEmpty) {
      return Center(child: Text(_doing, textAlign: TextAlign.center));
    }
    final files = _files;
    if (files == null) {
      return Center(
        child: FilledButton(
          autofocus: true,
          onPressed: _cloud.isSignedIn ? _look : _signIn,
          child: Text(_cloud.isSignedIn ? 'Try Again' : 'Sign in to ${_cloud.title}…'),
        ),
      );
    }
    if (files.isEmpty) {
      return const Center(child: Text('There are no scores here yet.'));
    }
    final now = DateTime.now();
    return ListView(
      children: [
        for (final file in files)
          ListTile(
            dense: true,
            title: Text(file.name),
            subtitle: Text(whenText(file.when, now)),
            onTap: _saves
                ? () => setState(() => _name.text = file.name)
                : () => _open(file),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final isReady = _doing.isEmpty && _files != null;
    final usable = _saves && isReady && _name.text.trim().isNotEmpty;
    return DialogKeys(
      onOk: usable ? _save : null,
      child: AlertDialog(
        title: Text(_saves ? 'Save in ${_cloud.title}' : 'Open from ${_cloud.title}'),
        content: SizedBox(
          width: 480,
          height: 360,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (_saves && _files != null)
                TextField(
                  controller: _name,
                  decoration: InputDecoration(
                    labelText: 'Name',
                    helperText: _sameName == null
                        ? ' '
                        : 'There is one with this name. It will be replaced.',
                  ),
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) {
                    if (usable) _save();
                  },
                ),
              Expanded(child: _body()),
              if (_problem.isNotEmpty)
                Text(
                  _problem,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
            ],
          ),
        ),
        actions: [
          if (_doing.isEmpty && _cloud.isSignedIn)
            TextButton(onPressed: _signOut, child: const Text('Sign Out')),
          if (!_saves && isReady && _cloud.canPick)
            TextButton(onPressed: _pick, child: const Text('Other Files…')),
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          if (_saves)
            FilledButton.tonal(
              onPressed: usable ? _save : null,
              child: const Text('Save'),
            ),
        ],
      ),
    );
  }
}
