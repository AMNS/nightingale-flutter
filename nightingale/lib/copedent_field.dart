// A copedent to change: the strings of a steel guitar or anything else with strings, and what pedals and
// levers do to them. It looks like tablature: string 1 on top, and a line for each, interrupted by what is on it.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// See `copedent::chart` in Rust for what [value] has: lines, with tabs between their cells. The first has the
/// names of the pedals, and each of the others begins with an open string.
class CopedentField extends StatefulWidget {
  final String label;
  final String value;
  final ValueChanged<String> onChanged;

  const CopedentField({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
  });

  @override
  State<CopedentField> createState() => _CopedentFieldState();
}

class _CopedentFieldState extends State<CopedentField> {
  static const double _numberWidth = 24;
  static const double _stringWidth = 52;
  static const double _cellWidth = 60;
  static const double _rowHeight = 30;

  /// Row 0 has the names. In each, cell 0 is the string, and nothing in row 0.
  List<List<TextEditingController>> _cells = [];

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(CopedentField old) {
    super.didUpdateWidget(old);
    // What is typed here comes back as it is, and must leave the cursor where it is.
    if (widget.value == _text) return;
    _forget([for (final row in _cells) ...row]);
    _read();
  }

  @override
  void dispose() {
    for (final cell in _cells.expand((row) => row)) {
      cell.dispose();
    }
    super.dispose();
  }

  void _read() {
    final rows = [for (final line in widget.value.split('\n')) line.split('\t')];
    final count = rows.fold(1, (most, row) => row.length > most ? row.length : most);
    _cells = [
      for (final row in rows)
        [
          for (var i = 0; i < count; i++)
            TextEditingController(text: i < row.length ? row[i] : ''),
        ],
    ];
  }

  /// They are still in use until the next frame.
  void _forget(List<TextEditingController> cells) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        for (final cell in cells) {
          cell.dispose();
        }
      });

  String get _text => [
    for (final row in _cells) [for (final cell in row) cell.text].join('\t'),
  ].join('\n');

  void _change(VoidCallback change) {
    setState(change);
    widget.onChanged(_text);
  }

  /// The next letter that no pedal is called
  String get _newName {
    final names = {for (final cell in _cells[0].skip(1)) cell.text};
    for (var i = 0; i < 26; i++) {
      final letter = String.fromCharCode(0x41 + i);
      if (!names.contains(letter)) return letter;
    }
    return '';
  }

  void _addPedal() => _change(() {
    final name = _newName;
    for (final (i, row) in _cells.indexed) {
      row.add(TextEditingController(text: i == 0 ? name : ''));
    }
  });

  void _addString() => _change(
    () => _cells.add([for (final _ in _cells[0]) TextEditingController()]),
  );

  void _removePedal(int column) => _change(
    () => _forget([for (final row in _cells) row.removeAt(column)]),
  );

  void _removeString(int row) => _change(() => _forget(_cells.removeAt(row)));

  Widget _cell(int row, int column) {
    final colors = Theme.of(context).colorScheme;
    final text = _cells[row][column];
    final isName = row == 0;
    return Container(
      width: (column == 0 ? _stringWidth : _cellWidth) - 8,
      margin: const EdgeInsets.symmetric(horizontal: 4),
      // A line goes through the empty ones.
      color: isName || column > 0 && text.text.isEmpty ? null : colors.surfaceContainerHigh,
      child: TextField(
        key: ValueKey('copedent-$row-$column'),
        controller: text,
        textAlign: TextAlign.center,
        style: TextStyle(fontSize: 14, fontWeight: isName || column == 0 ? FontWeight.bold : null),
        decoration: isName
            ? const InputDecoration(isDense: true, contentPadding: EdgeInsets.symmetric(vertical: 4))
            : const InputDecoration.collapsed(hintText: null),
        // Two hyphens would become a dash.
        smartDashesType: SmartDashesType.disabled,
        autocorrect: false,
        enableSuggestions: false,
        inputFormatters: [FilteringTextInputFormatter.deny(RegExp(r'[\s,=]'))],
        onChanged: (_) => _change(() {}),
      ),
    );
  }

  Widget _remove(String what, VoidCallback onPressed) => IconButton(
    icon: const Icon(Icons.close, size: 14),
    tooltip: 'Remove $what',
    padding: EdgeInsets.zero,
    constraints: const BoxConstraints.tightFor(width: 24, height: 24),
    onPressed: onPressed,
  );

  Widget _names() => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      const SizedBox(width: _numberWidth + _stringWidth),
      for (var i = 1; i < _cells[0].length; i++) _cell(0, i),
      TextButton.icon(
        onPressed: _addPedal,
        icon: const Icon(Icons.add, size: 16),
        label: const Text('Pedal or Lever'),
      ),
    ],
  );

  Widget _string(int row) => SizedBox(
    height: _rowHeight,
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        SizedBox(width: _numberWidth, child: Text('$row')),
        _cell(row, 0),
        CustomPaint(
          painter: _LinePainter(Theme.of(context).colorScheme.outline),
          child: Row(
            children: [
              for (var i = 1; i < _cells[row].length; i++) _cell(row, i),
              // Long enough to look like a string, and as high as the row
              const SizedBox(width: 24, height: _rowHeight),
            ],
          ),
        ),
        // The last has to stay.
        if (_cells.length > 2) _remove('string $row', () => _removeString(row)),
      ],
    ),
  );

  Widget _below() => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      const SizedBox(width: _numberWidth + _stringWidth),
      for (var i = 1; i < _cells[0].length; i++)
        SizedBox(
          width: _cellWidth,
          child: Center(
            child: _remove(_cells[0][i].text, () => _removePedal(i)),
          ),
        ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (widget.label.isNotEmpty) Text(widget.label),
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              _names(),
              for (var row = 1; row < _cells.length; row++) _string(row),
              if (_cells[0].length > 1) _below(),
            ],
          ),
        ),
        TextButton.icon(
          onPressed: _addString,
          icon: const Icon(Icons.add, size: 16),
          label: const Text('String'),
        ),
        Text(
          '++ or +2 is up two semitones, - is down one, and C# is to the nearest C#. '
          'A lever that also stops halfway has a column for that, such as RKR/2.',
          style: Theme.of(context).textTheme.bodySmall,
        ),
      ],
    );
  }
}

/// A string
class _LinePainter extends CustomPainter {
  final Color color;

  const _LinePainter(this.color);

  @override
  void paint(Canvas canvas, Size size) {
    final y = (size.height / 2).floorToDouble() + 0.5;
    canvas.drawLine(Offset(0, y), Offset(size.width, y), Paint()..color = color);
  }

  @override
  bool shouldRepaint(_LinePainter old) => color != old.color;
}
