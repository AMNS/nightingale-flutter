// Playing along with a recording: its player, and the barlines in it. The original has nothing like it.

import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';
import 'src/rust/api/editor.dart';
import 'together.dart';

/// Minutes, seconds and hundredths
String timeText(double ms) {
  if (ms < 0) return '–';
  final hundredths = (ms / 10).round();
  final seconds = (hundredths ~/ 100) % 60;
  String two(int n) => n.toString().padLeft(2, '0');
  return '${hundredths ~/ 6000}:${two(seconds)}.${two(hundredths % 100)}';
}

/// Which of the barlines was the last at a time, or -1 if none
int barlineAt(List<BarlineDto> all, double ms) =>
    all.lastIndexWhere((b) => b.at >= 0 && b.at <= ms);

/// What a barline is called
String barlineName(List<BarlineDto> all, int index) {
  if (index < 0 || index >= all.length) return 'Before the first barline';
  final b = all[index];
  if (index == all.length - 1) return 'The end';
  final again = b.time > 1 ? ', time ${b.time}' : '';
  return 'Measure ${b.measure} of ${all.last.measure - 1}$again';
}

class RecordingBar extends StatelessWidget {
  final RecordingDto recording;
  final Widget player;

  /// Which barline is chosen, or -1
  final int chosen;
  final bool playing;

  final Hears hears;

  /// In percent
  final int speed;

  /// Whether what was selected is played again and again
  final bool loops;
  final bool clicks;

  /// While the barlines are being found
  final bool busy;
  final VoidCallback onPlay;
  final ValueChanged<Hears> onHears;
  final VoidCallback onSpeed;
  final ValueChanged<bool> onLoops;

  /// The next barline is now.
  final VoidCallback onTap;
  final ValueChanged<int> onChosen;

  /// Move the one that is chosen by some milliseconds.
  final ValueChanged<double> onNudge;
  final ValueChanged<bool> onClicks;
  final ValueChanged<bool> onWithoutRepeats;
  final VoidCallback onFind;
  final VoidCallback onChange;
  final VoidCallback onRemove;
  final VoidCallback onClose;

  const RecordingBar({
    super.key,
    required this.recording,
    required this.player,
    required this.chosen,
    required this.playing,
    required this.hears,
    required this.speed,
    required this.loops,
    required this.clicks,
    required this.busy,
    required this.onPlay,
    required this.onHears,
    required this.onSpeed,
    required this.onLoops,
    required this.onTap,
    required this.onChosen,
    required this.onNudge,
    required this.onClicks,
    required this.onWithoutRepeats,
    required this.onFind,
    required this.onChange,
    required this.onRemove,
    required this.onClose,
  });

  Widget _check(String text, bool value, ValueChanged<bool> onChanged) => InkWell(
    onTap: () => onChanged(!value),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Checkbox(value: value, onChanged: (on) => onChanged(on ?? false)),
        Text(text),
        const SizedBox(width: 8),
      ],
    ),
  );

  Widget _icon(IconData icon, String tip, VoidCallback? onPressed) => IconButton(
    icon: Icon(icon, size: 20),
    tooltip: tip,
    visualDensity: VisualDensity.compact,
    onPressed: onPressed,
  );

  Widget _controls(BuildContext context) {
    final all = recording.barlines;
    final now = chosen >= 0 && chosen < all.length ? all[chosen] : null;
    final marked = all.where((b) => b.at >= 0).length;
    final unsure = [
      for (final (i, b) in all.indexed)
        if (b.unsure) i,
    ];
    final hasOneSpeed =
        hears != Hears.instruments &&
        RegExp(r'^https://([^/]*\.)?soundcloud\.com/').hasMatch(recording.address);
    final canMove = now != null && now.at >= 0;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            _icon(
              playing ? Icons.pause : Icons.play_arrow,
              playing ? 'Pause (space bar)' : 'Play (space bar)',
              onPlay,
            ),
            SegmentedButton<Hears>(
              showSelectedIcon: false,
              style: const ButtonStyle(visualDensity: VisualDensity.compact),
              segments: [
                const ButtonSegment(value: Hears.recording, label: Text('Recording')),
                // They go by the barlines.
                ButtonSegment(
                  value: Hears.both,
                  label: const Text('Both'),
                  enabled: marked > 1,
                ),
                const ButtonSegment(value: Hears.instruments, label: Text('Instruments')),
              ],
              selected: {hears},
              onSelectionChanged: (now) => onHears(now.first),
            ),
            _icon(
              Icons.chevron_left,
              'The barline before',
              chosen > 0 ? () => onChosen(chosen - 1) : null,
            ),
            SizedBox(
              width: 190,
              child: Text(
                '${barlineName(all, chosen)}\n${timeText(now?.at ?? -1)}',
                textAlign: TextAlign.center,
              ),
            ),
            _icon(
              Icons.chevron_right,
              'The next barline',
              chosen + 1 < all.length ? () => onChosen(chosen + 1) : null,
            ),
            for (final (by, text) in const [
              (-100.0, '−0.1 s'),
              (-20.0, '−0.02'),
              (20.0, '+0.02'),
              (100.0, '+0.1 s'),
            ])
              TextButton(
                onPressed: canMove ? () => onNudge(by) : null,
                child: Text(text),
              ),
          ],
        ),
        Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 8,
          children: [
            Tooltip(
              message: 'While it plays: mark the next barline. The T key does, too.',
              child: FilledButton.tonal(
                onPressed: playing && hears != Hears.instruments ? onTap : null,
                child: const Text('Barline (T)'),
              ),
            ),
            OutlinedButton(
              onPressed: busy ? null : onFind,
              child: Text(busy ? 'Finding…' : 'Find Barlines…'),
            ),
            Tooltip(
              message: hasOneSpeed ? 'SoundCloud’s player has only one speed.' : 'Playback speed',
              child: TextButton(
                onPressed: hasOneSpeed ? null : onSpeed,
                child: Text('Speed ${hasOneSpeed ? 100 : speed}%'),
              ),
            ),
            _check('Loop the selection', loops, onLoops),
            _check('Click at barlines', clicks, onClicks),
            if (recording.hasRepeats)
              _check(
                'Without repeats',
                recording.withoutRepeats,
                onWithoutRepeats,
              ),
            TextButton(onPressed: onChange, child: const Text('Change…')),
            TextButton(onPressed: onRemove, child: const Text('Remove…')),
            TextButton(onPressed: onClose, child: const Text('Close')),
          ],
        ),
        Text(
          marked < all.length
              ? '$marked of ${all.length} barlines are marked.'
              : 'All ${all.length} barlines are marked. They are saved with the score.',
          style: Theme.of(context).textTheme.bodySmall,
        ),
        if (unsure.isNotEmpty)
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(
                'Least sure of measure',
                style: Theme.of(context).textTheme.bodySmall,
              ),
              for (final i in unsure.take(12))
                TextButton(
                  style: TextButton.styleFrom(
                    visualDensity: VisualDensity.compact,
                    minimumSize: const Size(32, 24),
                  ),
                  onPressed: () => onChosen(i),
                  child: Text('${all[i].measure}'),
                ),
            ],
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    // YouTube wants at least 200 pixels both ways.
    final isVideo = RegExp(
      r'^https://([^/]*\.)?(youtube\.com|youtu\.be|vimeo\.com)/',
    ).hasMatch(recording.address);
    final place = SizedBox(
      width: 356,
      height: isVideo ? 200 : 125,
      child: player,
    );
    return Material(
      color: Theme.of(context).colorScheme.surfaceContainerLow,
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: LayoutBuilder(
          builder: (context, room) => room.maxWidth < 760
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [place, _controls(context)],
                )
              : Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    place,
                    const SizedBox(width: 12),
                    Expanded(child: _controls(context)),
                  ],
                ),
        ),
      ),
    );
  }
}

/// The address of a recording, or null if cancelled
Future<String?> askRecording(BuildContext context) =>
    showDialog<String>(context: context, builder: (_) => const _RecordingDialog());

class _RecordingDialog extends StatefulWidget {
  const _RecordingDialog();

  @override
  State<_RecordingDialog> createState() => _RecordingDialogState();
}

class _RecordingDialogState extends State<_RecordingDialog> {
  final _address = TextEditingController();

  @override
  void dispose() {
    _address.dispose();
    super.dispose();
  }

  bool get _isAddress => _address.text.trim().startsWith('https://');

  void _ok() => Navigator.of(context).pop(_address.text.trim());

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _isAddress ? _ok : null,
      child: AlertDialog(
        title: const Text('Play with Recording'),
        content: SizedBox(
          width: 440,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              TextField(
                controller: _address,
                autofocus: true,
                decoration: const InputDecoration(
                  labelText: 'Address',
                  hintText: 'https://soundcloud.com/…',
                ),
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) {
                  if (_isAddress) _ok();
                },
              ),
              const SizedBox(height: 12),
              const Text(
                'Of a recording on SoundCloud, YouTube or Vimeo, or of a sound file. It is played '
                'from there, by that site’s own player. Then Find Barlines can take a file, such as an MP3, '
                'to match it with the score. The address and the barlines are saved with the score.',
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
            onPressed: _isAddress ? _ok : null,
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }
}
