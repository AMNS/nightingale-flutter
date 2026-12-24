// What the original asks before it sets durations, and before it adds octave signs and
// modifiers to notes.

import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';
import 'src/rust/api/editor.dart';
import 'tool_palette.dart';

/// The code of the tool that a character picks, or -1
typedef ToolForKey = int Function(String character);

/// The kinds of octave signs, from 1.
const List<String> octaveSigns = [
  '8va',
  '15ma',
  '22ma',
  '8va bassa',
  '15ma bassa',
  '22ma bassa',
];

/// Which octave sign to add. It starts as an 8va, or if not [above], an 8va bassa.
Future<int?> askOctaveSign(BuildContext context, {required bool above}) {
  return showDialog<int>(
    context: context,
    builder: (_) => _OctaveSignDialog(above: above),
  );
}

/// Which modifier to add, by the code of its tool.
Future<int?> askModifier(
  BuildContext context, {
  required List<ToolDto> tools,
  required int last,
  ToolForKey? toolForKey,
}) {
  return showDialog<int>(
    context: context,
    builder: (_) => _ModifierDialog(
      tools: tools,
      last: last,
      toolForKey: toolForKey,
    ),
  );
}

/// How to set durations.
class DurationChoice {
  /// 1 to halve and 2 to double the written durations, and 3 to set them.
  final int written;

  /// From 1 for a breve to 9 for a 128th.
  final int duration;
  final int dots;

  /// Remove the gaps this leaves in voices.
  final bool compact;

  /// Set play durations, and to how many percent of the written ones.
  final bool setPlayed;
  final int played;

  const DurationChoice({
    this.written = 3,
    this.duration = 4,
    this.dots = 0,
    this.compact = true,
    this.setPlayed = true,
    this.played = 95,
  });
}

/// How to set the durations of the selected notes.
Future<DurationChoice?> askDuration(
  BuildContext context, {
  required List<ToolDto> tools,
  required DurationChoice last,
  ToolForKey? toolForKey,
}) {
  return showDialog<DurationChoice>(
    context: context,
    builder: (_) => _DurationDialog(
      tools: tools,
      last: last,
      toolForKey: toolForKey,
    ),
  );
}

List<Widget> _buttons(BuildContext context, VoidCallback? onOk) {
  return [
    TextButton(
      onPressed: () => Navigator.of(context).pop(),
      child: const Text('Cancel'),
    ),
    TextButton(autofocus: true, onPressed: onOk, child: const Text('OK')),
  ];
}

class _OctaveSignDialog extends StatefulWidget {
  final bool above;

  const _OctaveSignDialog({required this.above});

  @override
  State<_OctaveSignDialog> createState() => _OctaveSignDialogState();
}

class _OctaveSignDialogState extends State<_OctaveSignDialog> {
  late int _kind = widget.above ? 1 : 4;

  @override
  Widget build(BuildContext context) {
    Widget row(int from) {
      return Wrap(
        spacing: 8,
        children: [
          for (var kind = from; kind < from + 3; kind++)
            ChoiceChip(
              label: Text(octaveSigns[kind - 1]),
              selected: kind == _kind,
              showCheckmark: false,
              onSelected: (_) => setState(() => _kind = kind),
            ),
        ],
      );
    }

    return DialogKeys(
      onOk: () => Navigator.of(context).pop(_kind),
      onArrow: (right, down) => setState(() {
        final kind = _kind + right + 3 * down;
        if (kind >= 1 && kind <= octaveSigns.length) _kind = kind;
      }),
      child: AlertDialog(
        title: const Text('Octave Sign'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [row(1), const SizedBox(height: 8), row(4)],
        ),
        actions: _buttons(context, () => Navigator.of(context).pop(_kind)),
      ),
    );
  }
}

class _ModifierDialog extends StatefulWidget {
  final List<ToolDto> tools;
  final int last;
  final ToolForKey? toolForKey;

  const _ModifierDialog({
    required this.tools,
    required this.last,
    required this.toolForKey,
  });

  @override
  State<_ModifierDialog> createState() => _ModifierDialogState();
}

class _ModifierDialogState extends State<_ModifierDialog> {
  late int _tool = widget.last;

  /// Six in a row, as in the original
  static const _across = 6;

  @override
  Widget build(BuildContext context) {
    final byCode = {for (final tool in widget.tools) tool.code: tool};
    return DialogKeys(
      onOk: () => Navigator.of(context).pop(_tool),
      onTyped: (character) {
        final tool = widget.toolForKey?.call(character);
        if (!modifierTools.contains(tool)) return false;
        setState(() => _tool = tool!);
        return true;
      },
      onArrow: (right, down) {
        final to = modifierTools.indexOf(_tool) + right + _across * down;
        if (to < 0 || to >= modifierTools.length) return;
        setState(() => _tool = modifierTools[to]);
      },
      child: AlertDialog(
        title: const Text('Add Modifiers'),
        content: SizedBox(
          width: _across * 40,
          child: Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              for (final code in modifierTools)
                if (byCode[code] case final tool?)
                  ToolPicture(
                    key: ValueKey('modifier-$code'),
                    tool: tool,
                    selected: code == _tool,
                    onTap: () => setState(() => _tool = code),
                  ),
            ],
          ),
        ),
        actions: _buttons(context, () => Navigator.of(context).pop(_tool)),
      ),
    );
  }
}

class _DurationDialog extends StatefulWidget {
  final List<ToolDto> tools;
  final DurationChoice last;
  final ToolForKey? toolForKey;

  const _DurationDialog({
    required this.tools,
    required this.last,
    required this.toolForKey,
  });

  @override
  State<_DurationDialog> createState() => _DurationDialogState();
}

class _DurationDialogState extends State<_DurationDialog> {
  late int _written = widget.last.written;
  late int _duration = widget.last.duration;
  late int _dots = widget.last.dots;
  late bool _compact = widget.last.compact;
  late bool _setPlayed = widget.last.setPlayed;
  late final TextEditingController _played = TextEditingController(
    text: '${widget.last.played}',
  );

  @override
  void dispose() {
    _played.dispose();
    super.dispose();
  }

  int? get _percent {
    final n = int.tryParse(_played.text);
    return n != null && n >= 1 && n <= 500 ? n : null;
  }

  void _done() {
    Navigator.of(context).pop(
      DurationChoice(
        written: _written,
        duration: _duration,
        dots: _dots,
        compact: _compact,
        setPlayed: _setPlayed,
        played: _percent ?? widget.last.played,
      ),
    );
  }

  Widget _check(String text, bool value, ValueChanged<bool> onChanged) {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Checkbox(
          value: value,
          onChanged: (v) => setState(() => onChanged(v ?? false)),
        ),
        Text(text),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final byCode = {for (final tool in widget.tools) tool.code: tool};
    // Choosing a duration is choosing to set it, as in the original.
    void set({int? duration, int? dots}) {
      setState(() {
        _written = 3;
        _duration = duration ?? _duration;
        _dots = dots ?? _dots;
      });
    }

    return DialogKeys(
      onOk: _setPlayed && _percent == null ? null : _done,
      commands: {
        'H': () => setState(() => _written = 1),
        'D': () => setState(() => _written = 2),
        'S': () => setState(() => _written = 3),
      },
      onTyped: (character) {
        final code = widget.toolForKey?.call(character) ?? -1;
        final note = noteTools.indexOf(code);
        final at = note >= 0 ? note : restTools.indexOf(code);
        if (at < 0) return false;
        // Those with dots are in other rows of the original's palette.
        set(duration: at + 1, dots: 0);
        return true;
      },
      onArrow: (right, down) {
        final (duration, dots) = (_duration + right, _dots + down);
        if (duration < 1 || duration > noteTools.length) return;
        if (dots < 0 || dots > 2) return;
        set(duration: duration, dots: dots);
      },
      child: AlertDialog(
        title: const Text('Set durations of selected notes'),
        content: SizedBox(
          width: 380,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: 8,
                children: [
                  for (final (i, text) in const [
                    'Halve durations',
                    'Double durations',
                    'Set durations to:',
                  ].indexed)
                    ChoiceChip(
                      label: Text(text),
                      selected: _written == i + 1,
                      showCheckmark: false,
                      onSelected: (_) => setState(() => _written = i + 1),
                    ),
                ],
              ),
              const SizedBox(height: 8),
              Opacity(
                opacity: _written == 3 ? 1 : 0.4,
                child: Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    for (final (i, code) in noteTools.indexed)
                      if (byCode[code] case final tool?)
                        ToolPicture(
                          key: ValueKey('duration-${i + 1}'),
                          tool: tool,
                          selected: _duration == i + 1,
                          onTap: () => set(duration: i + 1),
                        ),
                  ],
                ),
              ),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                children: [
                  for (final (dots, text) in const [
                    'No dots',
                    '1 dot',
                    '2 dots',
                  ].indexed)
                    ChoiceChip(
                      label: Text(text),
                      selected: _dots == dots,
                      showCheckmark: false,
                      onSelected: (_) => set(dots: dots),
                    ),
                ],
              ),
              _check(
                'Remove gaps in voices afterwards',
                _compact,
                (v) => _compact = v,
              ),
              Wrap(
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  _check(
                    'Set play durations to ',
                    _setPlayed,
                    (v) => _setPlayed = v,
                  ),
                  SizedBox(
                    width: 48,
                    child: TextField(
                      key: const ValueKey('played'),
                      controller: _played,
                      textAlign: TextAlign.center,
                      keyboardType: TextInputType.number,
                      decoration: const InputDecoration(isDense: true),
                      onChanged: (_) => setState(() => _setPlayed = true),
                    ),
                  ),
                  const Text(' %'),
                ],
              ),
              if (_percent == null)
                const Text('Play duration percent must be between 1 and 500.'),
            ],
          ),
        ),
        actions: _buttons(
          context,
          _setPlayed && _percent == null ? null : _done,
        ),
      ),
    );
  }
}
