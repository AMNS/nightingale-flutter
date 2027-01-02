// A dialog for whatever a menu command asks. What it says and asks comes from the
// editor, so that new commands need nothing here.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'copedent_field.dart';
import 'dialog_keys.dart';
import 'src/rust/api/editor.dart';

/// The kinds of fields: see [FieldDto.kind].
abstract final class FieldKind {
  static const note = 0;
  static const number = 1;
  static const decimal = 2;
  static const text = 3;
  static const check = 4;
  static const radio = 5;
  static const menu = 6;

  /// Text of several lines
  static const lines = 7;

  /// The chart of a steel guitar
  static const copedent = 8;

  /// Text, or one of the options
  static const combo = 9;
}

/// The form with these answers after one of them has changed, if others depend on it. It asks
/// for the same things, but what they have can be different.
typedef ChangedForm = FormDto? Function(List<String> answers, int changed);

/// Show a form. The answers are one for each field that is not just text to read, or null
/// if it was cancelled. [before] are the answers to begin with, instead of the form's.
Future<List<String>?> askForm(
  BuildContext context,
  FormDto form, {
  List<String>? before,
  VoidCallback? onInfo,
  ChangedForm? changed,
  CopedentRules rules = const CopedentRules(),
}) {
  return showDialog<List<String>>(
    context: context,
    builder: (_) => FormDialog(
      form: form,
      before: before,
      onInfo: onInfo,
      changed: changed,
      rules: rules,
    ),
  );
}

class FormDialog extends StatefulWidget {
  final FormDto form;
  final List<String>? before;

  /// For an “Info…” button, if there is one
  final VoidCallback? onInfo;
  final ChangedForm? changed;
  final CopedentRules rules;

  const FormDialog({
    super.key,
    required this.form,
    this.before,
    this.onInfo,
    this.changed,
    this.rules = const CopedentRules(),
  });

  @override
  State<FormDialog> createState() => _FormDialogState();
}

class _FormDialogState extends State<FormDialog> {
  late FormDto _form = widget.form;
  late List<FieldDto> _asked = _fieldsOf(_form);
  late final List<String> _values = [
    for (final (i, field) in _asked.indexed) widget.before?[i] ?? field.value,
  ];
  late final List<TextEditingController> _texts = [
    for (final value in _values) TextEditingController(text: value),
  ];

  /// Whether it asks nothing
  static bool _isRead(FieldDto field) => field.kind == FieldKind.note;

  static List<FieldDto> _fieldsOf(FormDto form) => [
    for (final field in form.fields)
      if (!_isRead(field)) field,
  ];

  @override
  void dispose() {
    for (final text in _texts) {
      text.dispose();
    }
    super.dispose();
  }

  /// Those of a combo box that always stay in its list
  static Iterable<String> _usual(FieldDto field) => field.options.take(field.max.round());

  /// What is wrong with the text in a combo box
  String? _comboProblem(int i) {
    final (field, value) = (_asked[i], _values[i].trim());
    if (value.isEmpty && field.min > 0) return field.after;
    // One that was chosen is what the form has now.
    final isTaken = value != field.value && _usual(field).contains(value);
    return isTaken ? 'That is another one in the list' : null;
  }

  bool _isValid(int i) {
    final field = _asked[i];
    if (field.kind == FieldKind.copedent) return widget.rules.problems(_values[i]).isEmpty;
    if (field.kind == FieldKind.combo) return _comboProblem(i) == null;
    final value = switch (field.kind) {
      FieldKind.number => int.tryParse(_values[i])?.toDouble(),
      FieldKind.decimal => double.tryParse(_values[i]),
      _ => field.min,
    };
    return value != null && value >= field.min && value <= field.max;
  }

  bool get _allValid =>
      [for (var i = 0; i < _asked.length; i++) i].every(_isValid);

  void _done() {
    if (_allValid) Navigator.of(context).pop(_values);
  }

  void _set(int i, String value) {
    setState(() => _values[i] = value);
    // What is typed into a combo box is only a name, and a chart can be wrong for a while.
    final asks = switch (_asked[i].kind) {
      FieldKind.combo => false,
      FieldKind.copedent => true,
      _ => _isValid(i),
    };
    if (_asked[i].refreshes && asks) _refresh(i);
  }

  /// Have the other fields follow what field [i] has now.
  void _refresh(int i) {
    final form = widget.changed?.call(_values, i);
    if (form == null) return;
    setState(() {
      _form = form;
      _asked = _fieldsOf(form);
      for (final (j, field) in _asked.indexed) {
        _values[j] = field.value;
        if (_texts[j].text != field.value) _texts[j].text = field.value;
      }
    });
  }

  /// How a limit is written.
  String _limit(FieldDto field, double limit) =>
      field.kind == FieldKind.number ? '${limit.round()}' : '$limit';

  Widget _typed(int i) {
    final field = _asked[i];
    final isLong = field.kind == FieldKind.lines;
    final isText = isLong || field.kind == FieldKind.text;
    final entry = TextField(
      controller: _texts[i],
      minLines: isLong ? 5 : null,
      maxLines: isLong ? 8 : 1,
      autofocus: _asked.indexWhere((f) => _isTyped(f)) == i,
      inputFormatters: [
        if (field.kind == FieldKind.number)
          FilteringTextInputFormatter.allow(RegExp('[-0-9]')),
        if (field.kind == FieldKind.decimal)
          FilteringTextInputFormatter.allow(RegExp('[-.0-9]')),
      ],
      onChanged: (value) => _set(i, value),
      onSubmitted: (_) => _done(),
    );
    final box = SizedBox(
      width: isLong ? 420 : isText ? 280 : 72,
      child: field.kind == FieldKind.number
          ? NumberKeys(
              controller: _texts[i],
              least: field.min.round(),
              most: field.max.round(),
              onChanged: (value) => _set(i, value),
              child: entry,
            )
          : entry,
    );
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: 8,
      children: [
        if (field.label.isNotEmpty) Text(field.label),
        box,
        if (field.after.isNotEmpty) Text(field.after),
        if (!_isValid(i))
          Text(
            'From ${_limit(field, field.min)} to ${_limit(field, field.max)}',
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
      ],
    );
  }

  /// One of a combo box's options was chosen.
  void _choose(int i, String value) {
    _texts[i].text = value;
    setState(() => _values[i] = value);
    if (_asked[i].refreshes) _refresh(i);
  }

  /// Take one of the user's own off the list. What it has stays in the form, so that it can be kept after all.
  void _forget(int i, String name) {
    final chart = _asked.indexWhere((f) => f.kind == FieldKind.copedent);
    final problem = forgetTuning(name: name);
    if (problem.isNotEmpty) {
      ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text(problem)));
    }
    // The name isn't in the list now, so this only has the new list.
    _refresh(chart < 0 ? i : chart);
  }

  Widget _combo(int i) {
    final field = _asked[i];
    final problem = _comboProblem(i);
    final value = _values[i].trim();
    final isOwn = field.options.skip(field.max.round()).contains(value);
    return Row(
      children: [
        if (field.label.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(right: 8),
            child: Text(field.label),
          ),
        Flexible(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 340),
            child: TextField(
              key: ValueKey('combo-${field.label}'),
              controller: _texts[i],
              decoration: InputDecoration(
                hintText: field.after,
                helperText: problem,
                helperStyle: TextStyle(color: warningColor(context)),
                suffixIcon: PopupMenuButton<String>(
                  icon: const Icon(Icons.arrow_drop_down),
                  tooltip: 'Choose',
                  onSelected: (chosen) => _choose(i, chosen),
                  itemBuilder: (_) => [
                    for (final option in field.options)
                      PopupMenuItem(
                        value: option,
                        height: 40,
                        child: Text(
                          option,
                          style: option == value
                              ? const TextStyle(fontWeight: FontWeight.bold)
                              : null,
                        ),
                      ),
                  ],
                ),
              ),
              onChanged: (value) => _set(i, value),
              onSubmitted: (_) => _done(),
            ),
          ),
        ),
        if (isOwn)
          IconButton(
            icon: Icon(Icons.delete_outline, color: Colors.red.shade700),
            tooltip: 'Take “$value” off the list',
            onPressed: () => _forget(i, value),
          ),
      ],
    );
  }

  bool _isTyped(FieldDto field) =>
      field.kind == FieldKind.number ||
      field.kind == FieldKind.decimal ||
      field.kind == FieldKind.text ||
      field.kind == FieldKind.lines;

  /// Something to click, with a picture that shows whether it is on.
  Widget _choice(String text, IconData icon, VoidCallback onTap) {
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Row(
          children: [
            Icon(icon, size: 20),
            const SizedBox(width: 8),
            Expanded(child: Text(text)),
          ],
        ),
      ),
    );
  }

  Widget _field(int i) {
    final field = _asked[i];
    switch (field.kind) {
      case FieldKind.check:
        final on = _values[i] == '1';
        return _choice(
          field.label,
          on ? Icons.check_box : Icons.check_box_outline_blank,
          () => _set(i, on ? '0' : '1'),
        );
      case FieldKind.radio:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (field.label.isNotEmpty) Text(field.label),
            for (final (n, option) in field.options.indexed)
              _choice(
                option.replaceFirst('\t', '   ⌘'),
                _values[i] == '$n'
                    ? Icons.radio_button_checked
                    : Icons.radio_button_off,
                () => _set(i, '$n'),
              ),
          ],
        );
      case FieldKind.menu:
        return Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 8,
          children: [
            if (field.label.isNotEmpty) Text(field.label),
            DropdownButton<String>(
              value: _values[i],
              items: [
                for (final (n, option) in field.options.indexed)
                  DropdownMenuItem(value: '$n', child: Text(option)),
              ],
              onChanged: (value) => _set(i, value ?? _values[i]),
            ),
            if (field.after.isNotEmpty) Text(field.after),
          ],
        );
      case FieldKind.copedent:
        return CopedentField(
          label: field.label,
          value: _values[i],
          onChanged: (value) => _set(i, value),
          rules: widget.rules,
        );
      case FieldKind.combo:
        return _combo(i);
      default:
        return _typed(i);
    }
  }

  @override
  Widget build(BuildContext context) {
    var next = 0;
    return DialogKeys(
      onOk: _allValid ? _done : null,
      commands: {
        for (final (i, field) in _asked.indexed)
          if (field.kind == FieldKind.radio)
            for (final (n, option) in field.options.indexed)
              if (option.contains('\t'))
                option.split('\t').last: () => _set(i, '$n'),
      },
      child: AlertDialog(
        title: _form.title.isEmpty ? null : Text(_form.title),
        content: SizedBox(
          // A chart can be as wide as there is room for.
          width: _asked.any((f) => f.kind == FieldKind.copedent) ? 760 : 420,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final field in _form.fields)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 4),
                    child: switch (field.kind) {
                      FieldKind.note => Text(field.label),
                      _ => _field(next++),
                    },
                  ),
              ],
            ),
          ),
        ),
        actions: [
          if (widget.onInfo != null)
            TextButton(onPressed: widget.onInfo, child: const Text('Info…')),
          if (_asked.isNotEmpty)
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Cancel'),
            ),
          TextButton(
            autofocus: !_asked.any(_isTyped),
            onPressed: _allValid ? _done : null,
            child: Text(_form.ok),
          ),
        ],
      ),
    );
  }
}

/// `MFInfoDialog`: a line, then a table with tabs between its columns.
Future<void> showMidiInfo(BuildContext context, List<String> info) {
  return showDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('MIDI File Info'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(info.first),
            const SizedBox(height: 8),
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Table(
                defaultColumnWidth: const IntrinsicColumnWidth(),
                children: [
                  for (final (i, line) in info.skip(1).indexed)
                    TableRow(
                      children: [
                        for (final text in line.split('\t'))
                          Padding(
                            padding: const EdgeInsets.fromLTRB(0, 2, 16, 2),
                            child: Text(
                              text,
                              style: i == 0
                                  ? const TextStyle(fontWeight: FontWeight.bold)
                                  : null,
                            ),
                          ),
                      ],
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          autofocus: true,
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('OK'),
        ),
      ],
    ),
  );
}
