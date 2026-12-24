// What the original asks before it transposes, and about redundant accidentals.

import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';

/// By how much to transpose. All numbers count up, unless [up] is false.
class TransposeChoice {
  final bool up;
  final int octaves;

  /// Place in [chromaticIntervals] or [diatonicIntervals].
  final int interval;

  /// Also notes that look like chord slashes.
  final bool slashes;

  const TransposeChoice({
    this.up = true,
    this.octaves = 0,
    this.interval = 0,
    this.slashes = false,
  });
}

typedef Interval = ({String name, int steps, int semitones});

/// The original's pop-up menu of intervals.
const List<Interval> chromaticIntervals = [
  (name: 'Perf Unison', steps: 0, semitones: 0),
  (name: 'Aug Unison', steps: 0, semitones: 1),
  (name: 'dim 2nd', steps: 1, semitones: 0),
  (name: 'min 2nd', steps: 1, semitones: 1),
  (name: 'Maj 2nd', steps: 1, semitones: 2),
  (name: 'Aug 2nd', steps: 1, semitones: 3),
  (name: 'min 3rd', steps: 2, semitones: 3),
  (name: 'Maj 3rd', steps: 2, semitones: 4),
  (name: 'dim 4th', steps: 3, semitones: 4),
  (name: 'Perf 4th', steps: 3, semitones: 5),
  (name: 'Aug 4th', steps: 3, semitones: 6),
  (name: 'dim 5th', steps: 4, semitones: 6),
  (name: 'Perf 5th', steps: 4, semitones: 7),
  (name: 'Aug 5th', steps: 4, semitones: 8),
  (name: 'min 6th', steps: 5, semitones: 8),
  (name: 'Maj 6th', steps: 5, semitones: 9),
  (name: 'min 7th', steps: 6, semitones: 10),
  (name: 'Maj 7th', steps: 6, semitones: 11),
];

/// The names of the intervals by their steps, for transposing within the key.
const List<String> diatonicIntervals = [
  'Unison',
  '2nd',
  '3rd',
  '4th',
  '5th',
  '6th',
  '7th',
];

/// The original's pop-up menu of octaves.
const List<({String name, bool up, int octaves})> _octaves = [
  (name: 'Up 4 Octaves', up: true, octaves: 4),
  (name: 'Up 3 Octaves', up: true, octaves: 3),
  (name: 'Up 2 Octaves', up: true, octaves: 2),
  (name: 'Up 1 Octave', up: true, octaves: 1),
  (name: 'Up', up: true, octaves: 0),
  (name: 'Down', up: false, octaves: 0),
  (name: 'Down 1 Octave', up: false, octaves: 1),
  (name: 'Down 2 Octaves', up: false, octaves: 2),
  (name: 'Down 3 Octaves', up: false, octaves: 3),
  (name: 'Down 4 Octaves', up: false, octaves: 4),
];

/// By how much to transpose, chromatically or within the key.
Future<TransposeChoice?> askTranspose(
  BuildContext context, {
  required bool diatonic,
  required TransposeChoice last,
}) {
  return showDialog<TransposeChoice>(
    context: context,
    builder: (_) => _TransposeDialog(diatonic: diatonic, last: last),
  );
}

/// Whether to delete only the accidentals that the program put there, or all that are
/// redundant.
Future<bool?> askDeleteRedundant(BuildContext context) {
  return _askWhich(
    context,
    title: 'Delete Redundant Accidentals',
    question:
        'Delete all redundant accidentals or only soft (program-generated) accidentals?',
    yes: 'Delete only soft',
    no: 'Delete all',
  );
}

/// Whether to add naturals too.
Future<bool?> askAddRedundant(BuildContext context) {
  return _askWhich(
    context,
    title: 'Add Redundant Accidentals',
    question:
        'Add all redundant accidentals including naturals, or just redundant sharps, flats '
        'and double accidentals?',
    yes: 'Add all',
    no: 'Add all but naturals',
  );
}

Future<bool?> _askWhich(
  BuildContext context, {
  required String title,
  required String question,
  required String yes,
  required String no,
}) {
  return showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(title),
      content: Text(question),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: Text(yes),
        ),
        TextButton(
          autofocus: true,
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(no),
        ),
      ],
    ),
  );
}

class _TransposeDialog extends StatefulWidget {
  final bool diatonic;
  final TransposeChoice last;

  const _TransposeDialog({required this.diatonic, required this.last});

  @override
  State<_TransposeDialog> createState() => _TransposeDialogState();
}

class _TransposeDialogState extends State<_TransposeDialog> {
  late int _octave = _octaves.indexWhere(
    (o) => o.up == widget.last.up && o.octaves == widget.last.octaves,
  );
  late int _interval = widget.last.interval;
  late bool _slashes = widget.last.slashes;

  /// Which of the menus the arrow keys change: `hilitedItem`. Null until one is used.
  bool? _arrowsChangeOctave;

  void _done() => Navigator.of(context).pop(
    TransposeChoice(
      up: _octaves[_octave].up,
      octaves: _octaves[_octave].octaves,
      interval: _interval,
      slashes: _slashes,
    ),
  );

  /// `DoTranspArrowKey`
  void _onArrow(int right, int down) => setState(() {
    if (right != 0) {
      _arrowsChangeOctave = right < 0;
    } else if (_arrowsChangeOctave == null) {
      _arrowsChangeOctave = false;
    } else if (_arrowsChangeOctave!) {
      _octave = (_octave + down).clamp(0, _octaves.length - 1);
    } else {
      final count = widget.diatonic
          ? diatonicIntervals.length
          : chromaticIntervals.length;
      _interval = (_interval + down).clamp(0, count - 1);
    }
  });

  /// How far it is in all, with the sign.
  String get _semitones {
    final octave = _octaves[_octave];
    final n = chromaticIntervals[_interval].semitones + 12 * octave.octaves;
    return '${octave.up || n == 0 ? '' : '-'}$n';
  }

  Widget _menu(
    String name,
    int value,
    List<String> texts,
    ValueChanged<int> onChanged, {
    required bool marked,
  }) {
    return DropdownButton<int>(
      style: marked
          ? Theme.of(context).textTheme.titleMedium?.copyWith(
              decoration: TextDecoration.underline,
            )
          : null,
      key: ValueKey(name),
      value: value,
      onChanged: (v) => setState(() => onChanged(v ?? value)),
      items: [
        for (final (i, text) in texts.indexed)
          DropdownMenuItem(value: i, child: Text(text)),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final names = widget.diatonic
        ? diatonicIntervals
        : [for (final i in chromaticIntervals) i.name];
    return DialogKeys(
      onOk: _done,
      onArrow: _onArrow,
      child: AlertDialog(
        title: Text(
          widget.diatonic ? 'Transpose Diatonic' : 'Transpose Chromatic',
        ),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                _menu(
                  'octaves',
                  _octave,
                  [for (final o in _octaves) o.name],
                  (v) => _octave = v,
                  marked: _arrowsChangeOctave ?? false,
                ),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  // The original shows the plus only if there are octaves.
                  child: Text(_octaves[_octave].octaves == 0 ? ' ' : '+'),
                ),
                _menu(
                  'interval',
                  _interval,
                  names,
                  (v) => _interval = v,
                  marked: !(_arrowsChangeOctave ?? true),
                ),
              ],
            ),
            if (!widget.diatonic)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 8),
                child: Text('= $_semitones semitones'),
              ),
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Checkbox(
                  value: _slashes,
                  onChanged: (v) => setState(() => _slashes = v ?? false),
                ),
                const Text('Transpose chord-slash notes'),
              ],
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          TextButton(
            autofocus: true,
            onPressed: _done,
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }
}
