// A copedent to change: the strings of a steel guitar or anything else with strings, and what pedals and
// levers do to them. It looks like tablature: string 1 on top, and a line for each, with a box for each pedal.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'src/rust/api/editor.dart';

/// The color of what makes no sense yet
Color warningColor(BuildContext context) => switch (Theme.of(context).brightness) {
  Brightness.light => Colors.orange.shade900,
  Brightness.dark => Colors.orange.shade300,
};

/// What the editor knows about copedents. Tests have their own.
class CopedentRules {
  const CopedentRules();

  /// A cell some semitones higher, or if that is null the string. Null if that can't be.
  String? step(String string, String? cell, int by) => copedentStep(string: string, cell: cell, by: by);

  /// All that is wrong in a chart
  List<CopedentProblemDto> problems(String chart) => copedentProblems(chart: chart);
}

/// See `copedent::chart` in Rust for what [value] has: lines, with tabs between their cells. The first has the
/// names of the pedals, and each of the others begins with an open string.
class CopedentField extends StatefulWidget {
  final String label;
  final String value;
  final ValueChanged<String> onChanged;
  final CopedentRules rules;

  const CopedentField({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.rules = const CopedentRules(),
  });

  @override
  State<CopedentField> createState() => _CopedentFieldState();
}

class _Cell {
  final TextEditingController text;
  final FocusNode focus = FocusNode();

  _Cell(String text) : text = TextEditingController(text: text);

  void dispose() {
    text.dispose();
    focus.dispose();
  }
}

class _CopedentFieldState extends State<CopedentField> {
  static const double _smallWidth = 28;
  static const double _numberWidth = 24;
  static const double _cellWidth = 60;
  static const double _rowHeight = 32;

  /// Row 0 has the names. In each, cell 0 is the string, and nothing in row 0.
  List<List<_Cell>> _cells = [];

  /// The cell that was clicked on last, which the buttons are about
  (int, int)? _at;

  /// What it was before each change, and what was undone. Typing in one cell is one change.
  final List<String> _before = [];
  final List<String> _undone = [];
  (int, int)? _typedIn;
  late String _now = widget.value;

  /// What is wrong, by row and column
  Map<(int, int), String> _problems = {};

  @override
  void initState() {
    super.initState();
    _read(widget.value);
  }

  @override
  void didUpdateWidget(CopedentField old) {
    super.didUpdateWidget(old);
    // What is typed here comes back as it is, and must leave the cursor where it is.
    if (widget.value == _now) return;
    // Another instrument was chosen.
    _keep(widget.value);
    _show(widget.value);
  }

  @override
  void dispose() {
    for (final cell in _cells.expand((row) => row)) {
      cell.dispose();
    }
    super.dispose();
  }

  void _read(String value) {
    final rows = [for (final line in value.split('\n')) line.split('\t')];
    final count = rows.fold(1, (most, row) => row.length > most ? row.length : most);
    _cells = [
      for (final row in rows)
        [for (var i = 0; i < count; i++) _Cell(i < row.length ? row[i] : '')],
    ];
  }

  void _show(String value) {
    _forget([for (final row in _cells) ...row]);
    _read(value);
    final at = _at;
    if (at != null && (at.$1 >= _cells.length || at.$2 >= _cells[0].length)) _at = null;
  }

  /// They are still in use until the next frame.
  void _forget(List<_Cell> cells) => WidgetsBinding.instance.addPostFrameCallback((_) {
    for (final cell in cells) {
      cell.dispose();
    }
  });

  String get _text => [
    for (final row in _cells) [for (final cell in row) cell.text.text].join('\t'),
  ].join('\n');

  /// Remember what it was, now that it is another one.
  void _keep(String now, {(int, int)? typedIn}) {
    if (typedIn == null || typedIn != _typedIn) _before.add(_now);
    _typedIn = typedIn;
    _undone.clear();
    _now = now;
  }

  void _change(VoidCallback change, {(int, int)? typedIn}) {
    setState(() {
      change();
      _keep(_text, typedIn: typedIn);
    });
    widget.onChanged(_now);
  }

  void _goBack(List<String> from, List<String> to) {
    if (from.isEmpty) return;
    setState(() {
      to.add(_now);
      _now = from.removeLast();
      _typedIn = null;
      _show(_now);
    });
    widget.onChanged(_now);
  }

  void _undo() => _goBack(_before, _undone);

  void _redo() => _goBack(_undone, _before);

  /// The next letter that no pedal is called
  String get _newName {
    final names = {for (final cell in _cells[0].skip(1)) cell.text.text};
    for (var i = 0; i < 26; i++) {
      final letter = String.fromCharCode(0x41 + i);
      if (!names.contains(letter)) return letter;
    }
    return '';
  }

  void _addPedal() => _change(() {
    final name = _newName;
    for (final (i, row) in _cells.indexed) {
      row.add(_Cell(i == 0 ? name : ''));
    }
    _at = (0, _cells[0].length - 1);
  });

  void _addString() => _change(() {
    _cells.add([for (final _ in _cells[0]) _Cell('')]);
    _at = (_cells.length - 1, 0);
  });

  void _removePedal(int column) => _change(() {
    _forget([for (final row in _cells) row.removeAt(column)]);
    _at = null;
  });

  void _removeString(int row) => _change(() {
    _forget(_cells.removeAt(row));
    _at = null;
  });

  /// What is in the cell that the buttons are about, some semitones higher. Null if that can't be.
  String? _higher(int by) {
    final at = _at;
    if (at == null || at.$1 == 0) return null;
    final (row, column) = at;
    final string = _cells[row][0].text.text;
    return widget.rules.step(string, column == 0 ? null : _cells[row][column].text.text, by);
  }

  void _step(int by) {
    final (at, new_) = (_at, _higher(by));
    if (at == null || new_ == null) return;
    _change(() {
      _cells[at.$1][at.$2].text.value = TextEditingValue(
        text: new_,
        selection: TextSelection.collapsed(offset: new_.length),
      );
    });
  }

  Widget _cell(int row, int column) {
    final problem = _problems[(row, column)];
    final warning = warningColor(context);
    final colors = Theme.of(context).colorScheme;
    final cell = _cells[row][column];
    final isName = row == 0;
    OutlineInputBorder border(Color color, [double width = 1]) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(4),
      borderSide: BorderSide(color: color, width: width),
    );
    final isChosen = _at == (row, column);
    return SizedBox(
      width: _cellWidth,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.arrowUp): () => _step(1),
            const SingleActivator(LogicalKeyboardKey.arrowDown): () => _step(-1),
          },
          child: TextField(
            key: ValueKey('copedent-$row-$column'),
            controller: cell.text,
            focusNode: cell.focus,
            textAlign: TextAlign.center,
            textAlignVertical: TextAlignVertical.center,
            style: TextStyle(fontSize: 14, fontWeight: isName || column == 0 ? FontWeight.bold : null),
            decoration: InputDecoration(
              isDense: true,
              filled: true,
              // It is over the line of the string.
              fillColor: problem != null
                  ? Color.alphaBlend(warning.withValues(alpha: 0.15), colors.surface)
                  : isName || column == 0
                  ? colors.surfaceContainerHigh
                  : colors.surface,
              hoverColor: colors.primaryContainer,
              contentPadding: const EdgeInsets.symmetric(vertical: 5),
              enabledBorder: problem != null
                  ? border(warning, 2)
                  : border(isChosen ? colors.primary : colors.outlineVariant),
              focusedBorder: border(problem != null ? warning : colors.primary, 2),
            ),
            // Two hyphens would become a dash.
            smartDashesType: SmartDashesType.disabled,
            autocorrect: false,
            enableSuggestions: false,
            inputFormatters: [FilteringTextInputFormatter.deny(RegExp(r'[\s,=]'))],
            onTap: () => setState(() => _at = (row, column)),
            onChanged: (_) => _change(() => _at = (row, column), typedIn: (row, column)),
          ),
        ),
      ),
    );
  }

  Widget _button(IconData icon, String tip, VoidCallback? onPressed) => IconButton(
    icon: Icon(icon, size: 20),
    tooltip: tip,
    visualDensity: VisualDensity.compact,
    onPressed: onPressed,
  );

  /// A small button beside what it adds or deletes
  Widget _small(IconData icon, Color color, String tip, VoidCallback onPressed) => IconButton(
    icon: Icon(icon, size: 18, color: color),
    tooltip: tip,
    padding: EdgeInsets.zero,
    constraints: const BoxConstraints.tightFor(width: _smallWidth, height: _smallWidth),
    style: IconButton.styleFrom(tapTargetSize: MaterialTapTargetSize.shrinkWrap),
    onPressed: onPressed,
  );

  Widget _delete(String what, VoidCallback onPressed) =>
      _small(Icons.close, Colors.red.shade700, 'Delete $what', onPressed);

  Widget _add(String what, VoidCallback onPressed) =>
      _small(Icons.add_circle_outline, Colors.green.shade700, 'Add a $what', onPressed);

  Widget _buttons() => Wrap(
    children: [
      _button(Icons.undo, 'Undo', _before.isEmpty ? null : _undo),
      _button(Icons.redo, 'Redo', _undone.isEmpty ? null : _redo),
      const SizedBox(width: 12),
      _button(Icons.arrow_upward, 'Up a semitone', _higher(1) == null ? null : () => _step(1)),
      _button(Icons.arrow_downward, 'Down a semitone', _higher(-1) == null ? null : () => _step(-1)),
    ],
  );

  /// Under the name of each pedal, what deletes it
  Widget _deletePedals() => Row(
    children: [
      const SizedBox(width: _numberWidth + _cellWidth + _smallWidth),
      for (var i = 1; i < _cells[0].length; i++)
        SizedBox(
          width: _cellWidth,
          child: Center(
            child: _delete(
              _cells[0][i].text.text.isEmpty ? 'This Column' : _cells[0][i].text.text,
              () => _removePedal(i),
            ),
          ),
        ),
    ],
  );

  Widget _row(int row) {
    final cells = Row(
      children: [
        for (var i = 1; i < _cells[row].length; i++) _cell(row, i),
        if (row == 0)
          _add('Pedal or Lever', _addPedal)
        else
          // A string goes on a little.
          const SizedBox(width: _smallWidth, height: _rowHeight),
      ],
    );
    return SizedBox(
      height: _rowHeight,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(width: _numberWidth, child: Text(row == 0 ? '' : '$row')),
          row == 0 ? const SizedBox(width: _cellWidth) : _cell(row, 0),
          SizedBox(
            width: _smallWidth,
            // The last string has to stay.
            child: row > 0 && _cells.length > 2
                ? _delete('String $row', () => _removeString(row))
                : null,
          ),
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
    _problems = {
      for (final problem in widget.rules.problems(_now))
        (problem.row, problem.column): problem.text,
    };
    final problem = _problems[_at] ?? _problems.values.firstOrNull;
    final small = Theme.of(context).textTheme.bodySmall;
    // Those of the text in a cell would know nothing of strings that were removed.
    return Actions(
      actions: {
        UndoTextIntent: CallbackAction<UndoTextIntent>(onInvoke: (_) => _undo()),
        RedoTextIntent: CallbackAction<RedoTextIntent>(onInvoke: (_) => _redo()),
      },
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (widget.label.isNotEmpty) Text(widget.label),
          _buttons(),
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                _row(0),
                if (_cells[0].length > 1) _deletePedals(),
                for (var row = 1; row < _cells.length; row++) _row(row),
                Padding(
                  padding: const EdgeInsets.only(left: _numberWidth),
                  child: SizedBox(
                    width: _cellWidth,
                    child: Center(child: _add('String', _addString)),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 4),
          if (problem == null)
            Text(
              'Type how far a pedal goes, such as ++ or +2, or to what note, such as C#.',
              style: small,
            )
          else
            Text(
              problem,
              key: const ValueKey('copedent-problem'),
              style: small?.copyWith(color: warningColor(context)),
            ),
        ],
      ),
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
