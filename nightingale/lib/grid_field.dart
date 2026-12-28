// A table to type in, for the pedals and levers of a tuning. It looks like tablature: a line for
// each string, and what is typed interrupts it.

import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// See `Kind::Grid` in Rust for what [value] has: lines, with tabs between their cells. The first
/// has names for the columns, and each begins with something that is only to read.
class GridField extends StatefulWidget {
  final String label;
  final String value;
  final ValueChanged<String> onChanged;

  /// Told what it has with another column that has no name yet
  final ValueChanged<String> onAdded;

  const GridField({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    required this.onAdded,
  });

  @override
  State<GridField> createState() => _GridFieldState();
}

class _GridFieldState extends State<GridField> {
  static const double _labelWidth = 64;
  static const double _cellWidth = 48;
  static const double _rowHeight = 24;

  /// What begins each line, and the cells after it
  List<String> _labels = [];
  List<List<TextEditingController>> _cells = [];

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(GridField old) {
    super.didUpdateWidget(old);
    // Typing here comes back as it is, and must leave the cursor where it is.
    if (widget.value != _text) {
      _forget();
      _read();
    }
  }

  @override
  void dispose() {
    _forget();
    super.dispose();
  }

  void _read() {
    final lines = [
      for (final line in widget.value.split('\n')) line.split('\t'),
    ];
    _labels = [for (final line in lines) line.first];
    _cells = [
      for (final line in lines)
        [for (final cell in line.skip(1)) TextEditingController(text: cell)],
    ];
  }

  void _forget() {
    final old = [for (final row in _cells) ...row];
    // They are still in use until the next frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      for (final cell in old) {
        cell.dispose();
      }
    });
  }

  String get _text => _with('');

  String _with(String atEnd) => [
    for (final (i, label) in _labels.indexed)
      '${[label, for (final c in _cells[i]) c.text].join('\t')}$atEnd',
  ].join('\n');

  Widget _cell(int row, int column) {
    final text = _cells[row][column];
    final isName = row == 0;
    final field = TextField(
      key: ValueKey('cell-$row-$column'),
      controller: text,
      textAlign: TextAlign.center,
      style: TextStyle(
        fontSize: 14,
        fontWeight: isName ? FontWeight.bold : null,
      ),
      decoration: isName
          ? const InputDecoration(isDense: true, contentPadding: EdgeInsets.zero)
          : const InputDecoration.collapsed(hintText: null),
      // Two hyphens would become a dash.
      smartDashesType: SmartDashesType.disabled,
      autocorrect: false,
      inputFormatters: [FilteringTextInputFormatter.deny(RegExp(r'[\s,=]'))],
      onChanged: (_) {
        setState(() {});
        widget.onChanged(_text);
      },
    );
    return SizedBox(
      width: _cellWidth,
      child: Center(
        child: Container(
          width: 36,
          color: isName || text.text.isEmpty
              ? null
              : Theme.of(context).colorScheme.surfaceContainerHigh,
          child: field,
        ),
      ),
    );
  }

  Widget _row(int row) {
    final cells = Row(
      children: [
        for (var i = 0; i < _cells[row].length; i++) _cell(row, i),
        // Lines go on after the last, and are long enough to look like strings.
        SizedBox(width: _cellWidth * math.max(1, 5 - _cells[row].length)),
      ],
    );
    return SizedBox(
      height: row == 0 ? 28 : _rowHeight,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(width: _labelWidth, child: Text(_labels[row])),
          if (row == 0)
            cells
          else
            CustomPaint(
              painter: _LinePainter(Theme.of(context).colorScheme.outline),
              child: cells,
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Text(widget.label),
            IconButton(
              key: const ValueKey('grid-add'),
              tooltip: 'Add a column',
              iconSize: 18,
              visualDensity: VisualDensity.compact,
              icon: const Icon(Icons.add),
              onPressed: () => widget.onAdded(_with('\t')),
            ),
          ],
        ),
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Without columns there are no names.
              for (var row = 0; row < _labels.length; row++)
                if (row > 0 || _cells[0].isNotEmpty) _row(row),
            ],
          ),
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
