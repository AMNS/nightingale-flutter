// The strings of a tuning, and what pedals and levers do to them. It looks like tablature: a line
// for each string, interrupted by what is on it.

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

/// A table to read. See `Kind::Grid` in Rust for what [value] has: lines, with tabs between their
/// cells. The first has the names of the columns, and each begins with the name of its row.
class StringsTable extends StatelessWidget {
  final String label;
  final String value;

  const StringsTable({super.key, required this.label, required this.value});

  static const double _labelWidth = 64;
  static const double _cellWidth = 48;

  Widget _row(BuildContext context, int row, List<String> cells) {
    final colors = Theme.of(context).colorScheme;
    final line = Row(
      children: [
        for (final text in cells.skip(1))
          SizedBox(
            width: _cellWidth,
            child: Center(
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 6),
                color: row == 0 || text.isEmpty
                    ? null
                    : colors.surfaceContainerHigh,
                child: Text(
                  text,
                  style: row == 0
                      ? const TextStyle(fontWeight: FontWeight.bold)
                      : null,
                ),
              ),
            ),
          ),
        // Long enough to look like a string
        SizedBox(width: _cellWidth * math.max(1, 6 - cells.length)),
      ],
    );
    return SizedBox(
      height: 24,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(width: _labelWidth, child: Text(cells.first)),
          if (row == 0)
            line
          else
            CustomPaint(painter: _LinePainter(colors.outline), child: line),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final rows = [for (final line in value.split('\n')) line.split('\t')];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (label.isNotEmpty) Text(label),
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Without columns there are no names.
              for (final (i, cells) in rows.indexed)
                if (i > 0 || cells.length > 1) _row(context, i, cells),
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
