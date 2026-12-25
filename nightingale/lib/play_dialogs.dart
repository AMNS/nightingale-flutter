// What the original asks about playing.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';

/// Whether to mute this part, or false to turn off muting. Null if cancelled.
Future<bool?> askMutePart(
  BuildContext context, {
  required int part,
  required String name,
}) {
  return showDialog<bool>(
    context: context,
    builder: (_) => _MutePartDialog(part: part, name: name),
  );
}

/// How fast to play, in percent of the tempos marked. Null if cancelled.
Future<int?> askPlaybackSpeed(BuildContext context, {required int now}) {
  return showDialog<int>(
    context: context,
    builder: (_) => _PlaybackSpeedDialog(now: now),
  );
}

/// `MidiMapInfo`: the file that says what to play for which notes. [install] asks for another.
Future<void> showMidiMap(
  BuildContext context, {
  required String Function() text,
  required Future<void> Function() install,
  required Future<void> Function() clear,
}) {
  return showDialog<void>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, setState) {
        void close() => Navigator.of(context).pop();
        Future<void> then(Future<void> Function() action) async {
          await action();
          if (context.mounted) setState(() {});
        }

        return DialogKeys(
          onOk: close,
          child: AlertDialog(
            title: const Text('MIDI Map Information'),
            content: SingleChildScrollView(
              child: Text(
                text(),
                style: const TextStyle(
                  fontFamily: 'Menlo',
                  fontFamilyFallback: ['Consolas', 'monospace'],
                  fontSize: 11,
                ),
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => then(install),
                child: const Text('Install…'),
              ),
              TextButton(
                onPressed: () => then(clear),
                child: const Text('Clear'),
              ),
              TextButton(
                autofocus: true,
                onPressed: close,
                child: const Text('OK'),
              ),
            ],
          ),
        );
      },
    ),
  );
}

class _MutePartDialog extends StatefulWidget {
  final int part;
  final String name;

  const _MutePartDialog({required this.part, required this.name});

  @override
  State<_MutePartDialog> createState() => _MutePartDialogState();
}

class _MutePartDialogState extends State<_MutePartDialog> {
  bool _mute = true;

  Widget _choice(bool mute, String text) {
    return ListTile(
      dense: true,
      leading: Icon(
        mute == _mute ? Icons.radio_button_checked : Icons.radio_button_off,
      ),
      title: Text(text),
      onTap: () => setState(() => _mute = mute),
    );
  }

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: () => Navigator.of(context).pop(_mute),
      onArrow: (_, down) => setState(() => _mute = down < 0),
      child: AlertDialog(
        title: const Text('Mute Part'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            _choice(true, 'Mute part ${widget.part}, ${widget.name}'),
            _choice(false, 'Turn off muting'),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(_mute),
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }
}

class _PlaybackSpeedDialog extends StatefulWidget {
  final int now;

  const _PlaybackSpeedDialog({required this.now});

  @override
  State<_PlaybackSpeedDialog> createState() => _PlaybackSpeedDialogState();
}

class _PlaybackSpeedDialogState extends State<_PlaybackSpeedDialog> {
  static const _least = 10;
  static const _most = 500;
  static const _usual = [70, 100, 150, 200];

  late final TextEditingController _text = TextEditingController(
    text: '${widget.now}',
  )..selection = TextSelection(
    baseOffset: 0,
    extentOffset: '${widget.now}'.length,
  );

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  int? get _percent {
    final percent = int.tryParse(_text.text);
    return percent != null && percent >= _least && percent <= _most
        ? percent
        : null;
  }

  void _done() {
    final percent = _percent;
    if (percent != null) Navigator.of(context).pop(percent);
  }

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _percent == null ? null : _done,
      commands: {
        for (final (i, percent) in _usual.indexed)
          '${i + 1}': () => setState(() => _text.text = '$percent'),
      },
      child: AlertDialog(
        content: Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 8,
          children: [
            const Text('Change playback speed to'),
            SizedBox(
              width: 56,
              child: NumberKeys(controller: _text, least: _least, most: _most, onChanged: (_) => setState(() {}), child: TextField(
                controller: _text,
                autofocus: true,
                keyboardType: TextInputType.number,
                inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) => _done(),
              ),),
            ),
            const Text('% of tempos marked'),
            if (_percent == null)
              const Text('It must be between $_least and $_most.'),
            for (final percent in _usual)
              OutlinedButton(
                onPressed: () => setState(() => _text.text = '$percent'),
                child: Text('$percent'),
              ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: _percent == null ? null : _done,
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }
}
