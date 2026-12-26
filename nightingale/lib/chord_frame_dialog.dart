// Asks for a chord frame: click strings and frets, or type them. The original shows the
// characters of a font to choose from, `ChooseCharDlog`.

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';

const int chordFrameTool = 0xB1;

/// The text of a chord frame, which `chord_frame.rs` explains: `x32010`
Future<String?> askChordFrame(BuildContext context, String last) {
  return showDialog<String>(
    context: context,
    builder: (_) => _FrameDialog(last: last),
  );
}

/// What such a text says. The engine reads it again, and says what is wrong with it.
class ChordShape {
  static const frets = 4;
  static const highest = 24;

  /// The fret of each string, from the lowest on: 0 is open, and null isn't played.
  final List<int?> strings;

  /// The frets with a barre
  final List<int> barres;

  const ChordShape(this.strings, this.barres);

  /// Null if it isn't one
  static ChordShape? parse(String text) {
    final words = text.trim().toLowerCase().split(RegExp(r'\s+'));
    final count = words.takeWhile((w) => !w.startsWith('b')).length;
    var names = words.sublist(0, count);
    if (names.length == 1) names = names.single.split('');
    final number = RegExp(r'^\d{1,2}$');
    if (names.any((n) => n != 'x' && !number.hasMatch(n))) return null;
    final strings = [for (final n in names) n == 'x' ? null : int.parse(n)];
    final barres = [for (final b in words.sublist(count)) b.substring(1)];
    if (barres.any((b) => !number.hasMatch(b))) return null;
    final shape = ChordShape(strings, [for (final b in barres) int.parse(b)]);
    final fits =
        strings.length >= 3 &&
        strings.length <= 6 &&
        strings.any((s) => s != null) &&
        strings.every((s) => (s ?? 0) <= highest && (s ?? 0) < shape.first + frets);
    return fits && shape.barres.every(shape.canBar) ? shape : null;
  }

  Iterable<int> get fingers => strings.nonNulls.where((s) => s > 0);

  /// The highest fret that is shown
  int get first =>
      fingers.any((f) => f > frets) ? fingers.reduce(math.min) : 1;

  /// Whether a finger can lie across the strings at this fret
  bool canBar(int fret) {
    final from = strings.indexOf(fret), to = strings.lastIndexOf(fret);
    return fret > 0 &&
        from < to &&
        strings.sublist(from, to).every((s) => s == null || s >= fret);
  }

  /// Without barres that are no longer possible
  ChordShape _with(List<int?> strings) {
    final shape = ChordShape(strings, const []);
    return ChordShape(strings, barres.where(shape.canBar).toList());
  }

  /// Put a finger on a string, or take it away if it is there.
  ChordShape press(int string, int fret) => _with([
    for (final (i, s) in strings.indexed)
      i != string ? s : (s == fret ? 0 : fret),
  ]);

  /// Have a string open, or not played if it is open.
  ChordShape open(int string) => _with([
    for (final (i, s) in strings.indexed) i != string ? s : (s == 0 ? null : 0),
  ]);

  /// The same shape higher or lower on the neck. Null if it can't go there.
  ChordShape? move(int by) {
    if (fingers.isEmpty) return null;
    int? moved(int? s) => s == null || s == 0 ? s : s + by;
    if (fingers.map(moved).any((s) => s! < 1 || s > highest)) return null;
    return ChordShape(
      strings.map(moved).toList(),
      [for (final b in barres) b + by],
    );
  }

  /// For this many strings, with the highest where they were
  ChordShape resize(int count) => _with([
    for (var i = strings.length - count; i < strings.length; i++)
      i < 0 ? null : strings[i],
  ]);

  ChordShape withBarres(List<int> barres) => ChordShape(strings, barres);

  @override
  String toString() {
    final between = strings.any((s) => (s ?? 0) > 9) ? ' ' : '';
    return [
      strings.map((s) => s ?? 'x').join(between),
      for (final b in barres) 'b$b',
    ].join(' ');
  }
}

/// Those that guitarists learn first
const Map<String, String> _common = {
  'C': 'x32010',
  'C7': 'x32310',
  'D': 'xx0232',
  'Dm': 'xx0231',
  'D7': 'xx0212',
  'E': '022100',
  'Em': '022000',
  'E7': '020100',
  'F': '133211 b1',
  'Fm': '133111 b1',
  'G': '320003',
  'G7': '320001',
  'A': 'x02220',
  'Am': 'x02210',
  'A7': 'x02020',
  'B': 'x24442 b2',
  'Bm': 'x24432 b2',
  'B7': 'x21202',
};

class _FrameDialog extends StatefulWidget {
  final String last;

  const _FrameDialog({required this.last});

  @override
  State<_FrameDialog> createState() => _FrameDialogState();
}

class _FrameDialogState extends State<_FrameDialog> {
  late final TextEditingController _text = TextEditingController(
    text: widget.last,
  )..selection = TextSelection(baseOffset: 0, extentOffset: widget.last.length);

  /// The last one that could be read
  late ChordShape _shape =
      ChordShape.parse(widget.last) ?? ChordShape(List.filled(6, 0), const []);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  bool get _isValid => ChordShape.parse(_text.text) != null;

  void _ok() => Navigator.of(context).pop(_text.text.trim());

  void _set(ChordShape shape) {
    setState(() {
      _shape = shape;
      _text.text = '$shape';
    });
  }

  void _typed(String text) {
    setState(() => _shape = ChordShape.parse(text) ?? _shape);
  }

  void _tap(Offset at) {
    final string = ((at.dx - _Board.margin) / _Board.string).round();
    if (string < 0 || string >= _shape.strings.length) return;
    final fret = ((at.dy - _Board.top) / _Board.fret).floor();
    if (fret >= ChordShape.frets) return;
    _set(
      fret < 0 ? _shape.open(string) : _shape.press(string, _shape.first + fret),
    );
  }

  Widget _board() {
    final board = _Board(_shape, Theme.of(context).colorScheme.onSurface);
    return GestureDetector(
      key: const ValueKey('fretboard'),
      behavior: HitTestBehavior.opaque,
      onTapDown: (tap) => _tap(tap.localPosition),
      child: CustomPaint(size: _Board.size, painter: board),
    );
  }

  Widget _controls() {
    final fingers = _shape.fingers;
    final lowest = fingers.isEmpty ? 0 : fingers.reduce(math.min);
    final down = _shape.move(-1), up = _shape.move(1);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        DropdownButton<String>(
          key: const ValueKey('common'),
          hint: const Text('Common chords'),
          onChanged: (text) => _set(ChordShape.parse(text!)!),
          items: [
            for (final MapEntry(:key, :value) in _common.entries)
              DropdownMenuItem(value: value, child: Text(key)),
          ],
        ),
        DropdownButton<int>(
          key: const ValueKey('strings'),
          value: _shape.strings.length,
          onChanged: (count) => _set(_shape.resize(count!)),
          items: [
            for (var n = 3; n <= 6; n++)
              DropdownMenuItem(value: n, child: Text('$n strings')),
          ],
        ),
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextButton(
              key: const ValueKey('down'),
              onPressed: down == null ? null : () => _set(down),
              child: const Text('−'),
            ),
            Text('Fret ${_shape.first}'),
            TextButton(
              key: const ValueKey('up'),
              onPressed: up == null ? null : () => _set(up),
              child: const Text('+'),
            ),
          ],
        ),
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Checkbox(
              key: const ValueKey('Barre'),
              value: _shape.barres.isNotEmpty,
              onChanged: _shape.barres.isEmpty && !_shape.canBar(lowest)
                  ? null
                  : (on) => _set(
                      _shape.withBarres([if (on ?? false) lowest]),
                    ),
            ),
            const Text('Barre'),
          ],
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _isValid ? _ok : null,
      child: AlertDialog(
        title: const Text('Chord frame'),
        content: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Smaller on a phone
              FittedBox(
                fit: BoxFit.scaleDown,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 16,
                  children: [_board(), _controls()],
                ),
              ),
              SizedBox(
                width: 320,
                child: TextField(
                  key: const ValueKey('frets'),
                  controller: _text,
                  autofocus: true,
                  decoration: const InputDecoration(
                    labelText: 'Frets, from the lowest string on',
                    helperText: '0 is open, x isn’t played. Barre: 133211 b1',
                  ),
                  onChanged: _typed,
                  onSubmitted: (_) {
                    if (_isValid) _ok();
                  },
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
          TextButton(onPressed: _isValid ? _ok : null, child: const Text('OK')),
        ],
      ),
    );
  }
}

class _Board extends CustomPainter {
  static const double string = 28;
  static const double fret = 34;
  static const double margin = 20;

  /// Above it are the symbols for strings that are open or not played.
  static const double top = 30;
  static const Size size = Size(
    2 * margin + 5 * string,
    top + ChordShape.frets * fret + 8,
  );

  final ChordShape shape;
  final Color color;

  const _Board(this.shape, this.color);

  @override
  void paint(Canvas canvas, Size size) {
    final line = Paint()
      ..color = color
      ..strokeWidth = 1.5
      ..style = PaintingStyle.stroke;
    final full = Paint()..color = color;
    final thick = Paint()
      ..color = color
      ..strokeWidth = 8;
    double x(int i) => margin + i * string;
    double y(int f) => top + (f - shape.first + 0.5) * fret;
    final right = x(shape.strings.length - 1);
    const bottom = top + ChordShape.frets * fret;
    for (var f = 0; f <= ChordShape.frets; f++) {
      final at = top + f * fret;
      canvas.drawLine(Offset(margin, at), Offset(right, at), line);
    }
    if (shape.first == 1) {
      canvas.drawRect(Rect.fromLTRB(margin, top - 5, right, top), full);
    }
    for (final (i, s) in shape.strings.indexed) {
      canvas.drawLine(Offset(x(i), top), Offset(x(i), bottom), line);
      final above = Offset(x(i), top / 2);
      if (s == null) {
        const d = Offset(5, 5), e = Offset(5, -5);
        canvas.drawLine(above - d, above + d, line);
        canvas.drawLine(above - e, above + e, line);
      } else if (s == 0) {
        canvas.drawCircle(above, 6, line);
      } else {
        canvas.drawCircle(Offset(x(i), y(s)), 10, full);
      }
    }
    for (final b in shape.barres) {
      final from = x(shape.strings.indexOf(b));
      final to = x(shape.strings.lastIndexOf(b));
      canvas.drawLine(Offset(from, y(b)), Offset(to, y(b)), thick);
    }
  }

  @override
  bool shouldRepaint(_Board old) => old.shape != shape || old.color != color;
}
