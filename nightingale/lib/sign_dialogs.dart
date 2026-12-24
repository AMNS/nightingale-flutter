// What the original asks before it enters a key signature, a time signature, or a
// double bar or repeat bar.

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';

/// Codes of the tools that ask first.
const int keySigTool = 0x23;
const int timeSigTool = 0x38;

/// Double bar, left repeat, right repeat, and two-way repeat.
const Set<int> maybeBarlineTools = {0xD5, 0x5B, 0x5D, 0x7B};

/// A key signature: more than 0 for sharps, less for flats.
typedef KeySigChoice = ({int sharps, bool allStaves});

/// A time signature. [kind] is 1 for numbers, 2 for C, 3 for cut time, and 4 for the
/// top number only.
typedef TimeSigChoice = ({
  int kind,
  int numerator,
  int denominator,
  bool allStaves,
});

/// Whether a bar is to be a barline, and not to ask again.
typedef BarChoice = ({bool barline, bool always});

Future<KeySigChoice?> askKeySig(
  BuildContext context, {
  required bool allStaves,
}) {
  return showDialog<KeySigChoice>(
    context: context,
    builder: (_) => _KeySigDialog(allStaves: allStaves),
  );
}

Future<TimeSigChoice?> askTimeSig(BuildContext context, TimeSigChoice last) {
  return showDialog<TimeSigChoice>(
    context: context,
    builder: (_) => _TimeSigDialog(last: last),
  );
}

Future<BarChoice?> askBarline(BuildContext context, {required bool barline}) {
  return showDialog<BarChoice>(
    context: context,
    builder: (_) => _BarDialog(barline: barline),
  );
}

/// How many tremolo slashes.
Future<int?> askSlashes(BuildContext context, int slashes) {
  return showDialog<int>(
    context: context,
    builder: (_) => _SlashesDialog(slashes: slashes),
  );
}

/// OK and Cancel.
List<Widget> _buttons(BuildContext context, VoidCallback onOk) {
  return [
    TextButton(
      onPressed: () => Navigator.of(context).pop(),
      child: const Text('Cancel'),
    ),
    TextButton(autofocus: true, onPressed: onOk, child: const Text('OK')),
  ];
}

class _StavesChoice extends StatelessWidget {
  final bool allStaves;
  final ValueChanged<bool> onChanged;

  const _StavesChoice({required this.allStaves, required this.onChanged});

  @override
  Widget build(BuildContext context) {
    return SegmentedButton<bool>(
      segments: const [
        ButtonSegment(value: false, label: Text('On this staff')),
        ButtonSegment(value: true, label: Text('On all staves')),
      ],
      selected: {allStaves},
      onSelectionChanged: (s) => onChanged(s.first),
    );
  }
}

class _UpDown extends StatelessWidget {
  final String name;
  final VoidCallback? onUp;
  final VoidCallback? onDown;

  const _UpDown({required this.name, required this.onUp, required this.onDown});

  @override
  Widget build(BuildContext context) {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          key: ValueKey('$name-up'),
          icon: const Icon(Icons.arrow_drop_up),
          onPressed: onUp,
        ),
        IconButton(
          key: ValueKey('$name-down'),
          icon: const Icon(Icons.arrow_drop_down),
          onPressed: onDown,
        ),
      ],
    );
  }
}

// ── Key signature ─────────────────────────────────────────────

class _KeySigDialog extends StatefulWidget {
  final bool allStaves;

  const _KeySigDialog({required this.allStaves});

  @override
  State<_KeySigDialog> createState() => _KeySigDialogState();
}

class _KeySigDialogState extends State<_KeySigDialog> {
  int _sharps = 0;
  late bool _allStaves = widget.allStaves;

  /// The up arrow goes towards sharps, and the down arrow towards flats.
  void _change(int by) {
    setState(() => _sharps = (_sharps + by).clamp(-7, 7));
  }

  void _done() => Navigator.of(
    context,
  ).pop<KeySigChoice>((sharps: _sharps, allStaves: _allStaves));

  String get _name => switch (_sharps) {
    0 => 'No sharps or flats',
    1 => '1 sharp',
    -1 => '1 flat',
    > 0 => '$_sharps sharps',
    _ => '${-_sharps} flats',
  };

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _done,
      onArrow: (_, down) => _change(-down),
      child: AlertDialog(
        title: const Text('Which key signature?'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                CustomPaint(
                  size: const Size(150, 80),
                  painter: _StaffPainter(_keySigGlyphs(_sharps)),
                ),
                _UpDown(
                  name: 'key',
                  onUp: _sharps < 7 ? () => _change(1) : null,
                  onDown: _sharps > -7 ? () => _change(-1) : null,
                ),
              ],
            ),
            Text(_name),
            const SizedBox(height: 16),
            _StavesChoice(
              allStaves: _allStaves,
              onChanged: (all) => setState(() => _allStaves = all),
            ),
          ],
        ),
        actions: _buttons(context, _done),
      ),
    );
  }
}

// ── Time signature ────────────────────────────────────────────

class _TimeSigDialog extends StatefulWidget {
  final TimeSigChoice last;

  const _TimeSigDialog({required this.last});

  @override
  State<_TimeSigDialog> createState() => _TimeSigDialogState();
}

class _TimeSigDialogState extends State<_TimeSigDialog> {
  late int _kind = widget.last.kind;
  late int _numerator = widget.last.numerator;
  late int _denominator = widget.last.denominator;
  late bool _allStaves = widget.last.allStaves;

  void _done() => Navigator.of(context).pop<TimeSigChoice>((
    kind: _kind,
    numerator: _numerator,
    denominator: _denominator,
    allStaves: _allStaves,
  ));

  bool get _canBeC => _numerator == 4;
  bool get _canBeCut => _numerator == 2 || _numerator == 4;

  void _set({int? numerator, int? denominator}) {
    setState(() {
      _numerator = numerator ?? _numerator;
      _denominator = denominator ?? _denominator;
      if (_kind == 2 && !_canBeC || _kind == 3 && !_canBeCut) _kind = 1;
    });
  }

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _done,
      child: AlertDialog(
        title: const Text('Which time signature?'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                CustomPaint(
                  size: const Size(110, 80),
                  painter: _StaffPainter(
                    _timeSigGlyphs(_kind, _numerator, _denominator),
                  ),
                ),
                Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _UpDown(
                      name: 'numerator',
                      onUp: _numerator < 99
                          ? () => _set(numerator: _numerator + 1)
                          : null,
                      onDown: _numerator > 1
                          ? () => _set(numerator: _numerator - 1)
                          : null,
                    ),
                    _UpDown(
                      name: 'denominator',
                      onUp: _denominator < 64
                          ? () => _set(denominator: _denominator * 2)
                          : null,
                      onDown: _denominator > 1
                          ? () => _set(denominator: _denominator ~/ 2)
                          : null,
                    ),
                  ],
                ),
              ],
            ),
            Text('$_numerator/$_denominator'),
            const SizedBox(height: 16),
            SegmentedButton<int>(
              segments: [
                const ButtonSegment(value: 1, label: Text('Normal')),
                ButtonSegment(value: 2, label: const Text('C'), enabled: _canBeC),
                ButtonSegment(
                  value: 3,
                  label: const Text('Cut'),
                  enabled: _canBeCut,
                ),
                const ButtonSegment(value: 4, label: Text('Top number only')),
              ],
              selected: {_kind},
              onSelectionChanged: (s) => setState(() => _kind = s.first),
            ),
            const SizedBox(height: 8),
            _StavesChoice(
              allStaves: _allStaves,
              onChanged: (all) => setState(() => _allStaves = all),
            ),
          ],
        ),
        actions: _buttons(
          context,
          _done,
        ),
      ),
    );
  }
}

// ── Double bars and repeat bars ───────────────────────────────

class _BarDialog extends StatefulWidget {
  final bool barline;

  const _BarDialog({required this.barline});

  @override
  State<_BarDialog> createState() => _BarDialogState();
}

class _BarDialogState extends State<_BarDialog> {
  late bool _barline = widget.barline;
  bool _always = false;

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: () => Navigator.of(
        context,
      ).pop<BarChoice>((barline: _barline, always: _always)),
      child: AlertDialog(
        content: SizedBox(
          width: 400,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Text(
                'Should this double bar or repeat bar be a barline? Among other '
                "differences, if it's not, it won't affect measure numbers.",
              ),
              const SizedBox(height: 16),
              SegmentedButton<bool>(
                segments: const [
                  ButtonSegment(value: true, label: Text('Barline')),
                  ButtonSegment(value: false, label: Text('Not barline')),
                ],
                selected: {_barline},
                onSelectionChanged: (s) => setState(() => _barline = s.first),
              ),
              CheckboxListTile(
                value: _always,
                onChanged: (v) => setState(() => _always = v ?? false),
                title: const Text("Don't ask again until I restart Nightingale"),
              ),
            ],
          ),
        ),
        actions: _buttons(
          context,
          () => Navigator.of(
            context,
          ).pop<BarChoice>((barline: _barline, always: _always)),
        ),
      ),
    );
  }
}

// ── Tremolo ───────────────────────────────────────────────────

class _SlashesDialog extends StatefulWidget {
  final int slashes;

  const _SlashesDialog({required this.slashes});

  @override
  State<_SlashesDialog> createState() => _SlashesDialogState();
}

class _SlashesDialogState extends State<_SlashesDialog> {
  late int _slashes = widget.slashes;

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: () => Navigator.of(context).pop(_slashes),
      onTyped: (character) {
        final slashes = int.tryParse(character);
        if (slashes == null || slashes < 1 || slashes > 6) return false;
        setState(() => _slashes = slashes);
        return true;
      },
      onArrow: (right, down) => setState(
        () => _slashes = (_slashes + right - down).clamp(1, 6),
      ),
      child: AlertDialog(
        title: const Text('Number of slashes'),
        content: SegmentedButton<int>(
          showSelectedIcon: false,
          segments: [
            for (var n = 1; n <= 6; n++)
              ButtonSegment(value: n, label: Text('$n')),
          ],
          selected: {_slashes},
          onSelectionChanged: (s) => setState(() => _slashes = s.first),
        ),
        actions: _buttons(context, () => Navigator.of(context).pop(_slashes)),
      ),
    );
  }
}

// ── Pictures ──────────────────────────────────────────────────

/// A SMuFL character in Bravura. [x] is in staff spaces from the left edge, and
/// [halfLine] is 0 for the top line and increases downwards.
typedef _Glyph = ({int code, double x, int halfLine, bool centered});

List<_Glyph> _keySigGlyphs(int sharps) {
  const sharpAt = [0, 3, -1, 2, 5, 1, 4];
  const flatAt = [4, 1, 5, 2, 6, 3, 7];
  final places = sharps > 0 ? sharpAt : flatAt;
  return [
    for (var i = 0; i < sharps.abs(); i++)
      (
        code: sharps > 0 ? 0xE262 : 0xE260,
        x: 3.6 + i * 1.1,
        halfLine: places[i],
        centered: false,
      ),
  ];
}

List<_Glyph> _timeSigGlyphs(int kind, int numerator, int denominator) {
  _Glyph sign(int code) => (code: code, x: 5.5, halfLine: 4, centered: true);
  List<_Glyph> number(int n, int halfLine) {
    final digits = '$n'.split('').map(int.parse).toList();
    return [
      for (final (i, d) in digits.indexed)
        (
          code: 0xE080 + d,
          x: 5.5 + (i - (digits.length - 1) / 2) * 1.8,
          halfLine: halfLine,
          centered: true,
        ),
    ];
  }

  return switch (kind) {
    2 => [sign(0xE08A)],
    3 => [sign(0xE08B)],
    4 => number(numerator, 4),
    _ => [...number(numerator, 2), ...number(denominator, 6)],
  };
}

/// A staff with a treble clef and what is to be entered.
class _StaffPainter extends CustomPainter {
  final List<_Glyph> glyphs;

  const _StaffPainter(this.glyphs);

  static const double _space = 10;

  @override
  void paint(Canvas canvas, Size size) {
    final top = (size.height - 4 * _space) / 2;
    final line = Paint()..color = const Color(0xFF808080);
    for (var i = 0; i < 5; i++) {
      final y = top + i * _space;
      canvas.drawLine(Offset(0, y), Offset(size.width - _space, y), line);
    }
    const clef = (code: 0xE050, x: 0.4, halfLine: 6, centered: false);
    for (final g in [clef, ...glyphs]) {
      final text = TextPainter(
        text: TextSpan(
          text: String.fromCharCode(g.code),
          style: const TextStyle(
            fontFamily: 'Bravura',
            fontSize: 4 * _space,
            color: Color(0xFF000000),
          ),
        ),
        textDirection: TextDirection.ltr,
      )..layout();
      final baseline = text.computeDistanceToActualBaseline(
        TextBaseline.alphabetic,
      );
      final x = g.x * _space - (g.centered ? text.width / 2 : 0);
      final y = top + g.halfLine * _space / 2 - baseline;
      text.paint(canvas, Offset(math.max(0, x), y));
      text.dispose();
    }
  }

  @override
  bool shouldRepaint(_StaffPainter old) => glyphs != old.glyphs;
}
