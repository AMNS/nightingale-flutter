// What the original asks before it respaces measures or reformats systems.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';

const int _pointsPerInch = 72;

/// How to reformat.
class ReformatChoice {
  /// Change system breaks, not only page breaks.
  final bool systems;

  /// Whether there is a limit to the measures in a system, and which. [exactly] is to
  /// always reach it.
  final bool limitMeasures;
  final bool exactly;
  final int measures;
  final bool justify;

  final bool limitSystems;
  final int systemsPerPage;

  /// Extra margin at the top of the first page, in points.
  final int titleMargin;

  const ReformatChoice({
    this.systems = true,
    this.limitMeasures = false,
    this.exactly = false,
    this.measures = 4,
    this.justify = false,
    this.limitSystems = false,
    this.systemsPerPage = 6,
    this.titleMargin = 0,
  });
}

/// The spacing for the selected measures, in percent of normal.
Future<int?> askSpacing(
  BuildContext context, {
  required int least,
  required int most,
}) {
  return showDialog<int>(
    context: context,
    builder: (_) => _SpacingDialog(least: least, most: most),
  );
}

/// How to reformat. [titleMargin] is null if the first system isn't among those to be
/// reformatted.
Future<ReformatChoice?> askReformat(
  BuildContext context, {
  required String title,
  required int? titleMargin,
  required ReformatChoice last,
}) {
  return showDialog<ReformatChoice>(
    context: context,
    builder: (_) => _ReformatDialog(
      title: title,
      titleMargin: titleMargin,
      last: last,
    ),
  );
}

List<Widget> _buttons(BuildContext context, VoidCallback? onOk) {
  return [
    TextButton(
      onPressed: () => Navigator.of(context).pop(),
      child: const Text('Cancel'),
    ),
    TextButton(onPressed: onOk, child: const Text('OK')),
  ];
}

class _NumberField extends StatelessWidget {
  final String name;
  final TextEditingController controller;
  final bool enabled;
  final bool autofocus;
  final bool decimal;

  /// How far the arrow keys go
  final int least;
  final int most;
  final VoidCallback onChanged;
  final VoidCallback? onTap;
  final VoidCallback onSubmitted;

  const _NumberField({
    required this.name,
    required this.controller,
    required this.onChanged,
    required this.onSubmitted,
    this.enabled = true,
    this.autofocus = false,
    this.decimal = false,
    this.least = 1,
    this.most = 50,
    this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 56,
      child: NumberKeys(
        controller: controller,
        least: least,
        most: most,
        onChanged: (_) => onChanged(),
        child: TextField(
          key: ValueKey(name),
          controller: controller,
          enabled: enabled,
          autofocus: autofocus,
          textAlign: TextAlign.center,
          keyboardType: TextInputType.numberWithOptions(decimal: decimal),
          inputFormatters: [
            FilteringTextInputFormatter.allow(RegExp(decimal ? r'[0-9.]' : r'[0-9]')),
          ],
          decoration: const InputDecoration(isDense: true),
          onTap: onTap,
          onChanged: (_) => onChanged(),
          onSubmitted: (_) => onSubmitted(),
        ),
      ),
    );
  }
}

void _selectAll(TextEditingController text) {
  text.selection = TextSelection(baseOffset: 0, extentOffset: text.text.length);
}

// ── Respace ───────────────────────────────────────────────────

class _SpacingDialog extends StatefulWidget {
  final int least;
  final int most;

  const _SpacingDialog({required this.least, required this.most});

  @override
  State<_SpacingDialog> createState() => _SpacingDialogState();
}

class _SpacingDialogState extends State<_SpacingDialog> {
  // Nearer the narrowest, so there is less chance of having to reformat.
  late final TextEditingController _percent = TextEditingController(
    text: '${(widget.least + 2 * (widget.most - widget.least) ~/ 5).clamp(10, 500)}',
  );

  @override
  void initState() {
    super.initState();
    _selectAll(_percent);
  }

  @override
  void dispose() {
    _percent.dispose();
    super.dispose();
  }

  int? get _value {
    final n = int.tryParse(_percent.text);
    return n != null && n >= 10 && n <= 500 ? n : null;
  }

  void _done() {
    final value = _value;
    if (value != null) Navigator.of(context).pop(value);
  }

  @override
  Widget build(BuildContext context) {
    final (least, most) = (widget.least, widget.most);
    return DialogKeys(
      onOk: _value == null ? null : _done,
      child: AlertDialog(
        title: const Text('Respace Measures'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (least != most) ...[
              Text('Selected measures’ spacing is $least to $most%.'),
              const SizedBox(height: 12),
            ],
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Text('Respace to: '),
                _NumberField(
                  name: 'percent',
                  controller: _percent,
                  autofocus: true,
                  least: 10,
                  most: 500,
                  least: 10,
                  most: 500,
                  onChanged: () => setState(() {}),
                  onSubmitted: _done,
                ),
                const Text(' % of normal'),
              ],
            ),
            if (_value == null)
              const Padding(
                padding: EdgeInsets.only(top: 8),
                child: Text('Spacing must be from 10 to 500%.'),
              ),
          ],
        ),
        actions: _buttons(context, _value == null ? null : _done),
      ),
    );
  }
}

// ── Reformat ──────────────────────────────────────────────────

enum _Measures { asManyAsFit, atMost, exactly }

class _ReformatDialog extends StatefulWidget {
  final String title;
  final int? titleMargin;
  final ReformatChoice last;

  const _ReformatDialog({
    required this.title,
    required this.titleMargin,
    required this.last,
  });

  @override
  State<_ReformatDialog> createState() => _ReformatDialogState();
}

class _ReformatDialogState extends State<_ReformatDialog> {
  late bool _systems = widget.last.systems;
  late _Measures _measures = !widget.last.limitMeasures
      ? _Measures.asManyAsFit
      : widget.last.exactly
      ? _Measures.exactly
      : _Measures.atMost;
  late bool _justify = widget.last.justify;
  late bool _limitSystems = widget.last.limitSystems;
  late final TextEditingController _perSystem = TextEditingController(
    text: '${widget.last.measures}',
  );
  late final TextEditingController _perPage = TextEditingController(
    text: '${widget.last.systemsPerPage}',
  );
  late final TextEditingController _margin = TextEditingController(
    text: _inches(widget.titleMargin ?? 0),
  );

  static String _inches(int points) => (points / _pointsPerInch).toStringAsFixed(2);

  @override
  void dispose() {
    _perSystem.dispose();
    _perPage.dispose();
    _margin.dispose();
    super.dispose();
  }

  /// What is wrong with the numbers, or null.
  String? get _problem {
    final perSystem = int.tryParse(_perSystem.text) ?? 0;
    if (_systems &&
        _measures != _Measures.asManyAsFit &&
        (perSystem < 1 || perSystem > 50)) {
      return 'Number of measures per system must be 1 to 50.';
    }
    if (_limitSystems && (int.tryParse(_perPage.text) ?? 0) < 1) {
      return 'There must be at least 1 system per page.';
    }
    final margin = _marginPoints;
    if (margin == null || margin > 127) {
      return 'Extra margin must be from 0 to 1.76 in.';
    }
    return null;
  }

  int? get _marginPoints {
    // As it was, if it has not been changed: hundredths of an inch are not exact.
    final now = widget.titleMargin ?? 0;
    if (_margin.text == _inches(now)) return now;
    final inches = double.tryParse(_margin.text);
    return inches == null ? null : (inches * _pointsPerInch).round();
  }

  void _done() {
    if (_problem != null) return;
    Navigator.of(context).pop(
      ReformatChoice(
        systems: _systems,
        limitMeasures: _measures != _Measures.asManyAsFit,
        exactly: _measures == _Measures.exactly,
        measures: int.tryParse(_perSystem.text) ?? widget.last.measures,
        justify: _justify,
        limitSystems: _limitSystems,
        systemsPerPage: int.tryParse(_perPage.text) ?? widget.last.systemsPerPage,
        titleMargin: _marginPoints ?? 0,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final problem = _problem;
    final hasFirst = widget.titleMargin != null;
    void change() => setState(() {});
    return DialogKeys(
      onOk: problem == null ? _done : null,
      child: AlertDialog(
        title: Text(widget.title),
        content: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Checkbox(
                    key: const ValueKey('systems'),
                    value: _systems,
                    onChanged: (v) => setState(() => _systems = v ?? false),
                  ),
                  const Text('Change system breaks'),
                ],
              ),
              Padding(
                padding: const EdgeInsets.only(left: 32),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SegmentedButton<_Measures>(
                      segments: const [
                        ButtonSegment(
                          value: _Measures.asManyAsFit,
                          label: Text('As many as fit'),
                        ),
                        ButtonSegment(value: _Measures.atMost, label: Text('At most')),
                        ButtonSegment(value: _Measures.exactly, label: Text('Exactly')),
                      ],
                      selected: {_measures},
                      onSelectionChanged: _systems
                          ? (s) => setState(() => _measures = s.first)
                          : null,
                    ),
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        _NumberField(
                          name: 'measures',
                          controller: _perSystem,
                          enabled: _systems,
                          onChanged: change,
                          onSubmitted: _done,
                          // As in the original, clicking there means it.
                          onTap: () {
                            if (_measures != _Measures.asManyAsFit) return;
                            setState(
                              () => _measures = widget.last.exactly
                                  ? _Measures.exactly
                                  : _Measures.atMost,
                            );
                          },
                        ),
                        const Text(' measures per system'),
                      ],
                    ),
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Checkbox(
                          key: const ValueKey('justify'),
                          value: _justify,
                          onChanged: _systems
                              ? (v) => setState(() => _justify = v ?? false)
                              : null,
                        ),
                        const Text('Justify afterwards'),
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 8),
              const Text('Change page breaks'),
              Padding(
                padding: const EdgeInsets.only(left: 32, top: 4),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SegmentedButton<bool>(
                      segments: const [
                        ButtonSegment(value: false, label: Text('As many as fit')),
                        ButtonSegment(value: true, label: Text('At most')),
                      ],
                      selected: {_limitSystems},
                      onSelectionChanged: (s) =>
                          setState(() => _limitSystems = s.first),
                    ),
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        _NumberField(
                          name: 'systems per page',
                          controller: _perPage,
                          onChanged: change,
                          onSubmitted: _done,
                          onTap: () => setState(() => _limitSystems = true),
                        ),
                        const Text(' systems per page'),
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 8),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    'Extra top margin on first page ',
                    style: hasFirst ? null : const TextStyle(color: Colors.grey),
                  ),
                  _NumberField(
                    name: 'margin',
                    controller: _margin,
                    enabled: hasFirst,
                    decimal: true,
                    onChanged: change,
                    onSubmitted: _done,
                  ),
                  const Text(' in.'),
                ],
              ),
              if (problem != null)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Text(problem),
                ),
            ],
          ),
        ),
        actions: _buttons(context, problem == null ? _done : null),
      ),
    );
  }
}
