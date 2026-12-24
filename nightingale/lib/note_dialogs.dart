// What the original asks before it adds octave signs and modifiers to notes.

import 'package:material_ui/material_ui.dart';

import 'src/rust/api/editor.dart';
import 'tool_palette.dart';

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
}) {
  return showDialog<int>(
    context: context,
    builder: (_) => _ModifierDialog(tools: tools, last: last),
  );
}

List<Widget> _buttons(BuildContext context, VoidCallback onOk) {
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
      return Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (var kind = from; kind < from + 3; kind++)
            Padding(
              padding: const EdgeInsets.all(4),
              child: ChoiceChip(
                label: Text(octaveSigns[kind - 1]),
                selected: kind == _kind,
                onSelected: (_) => setState(() => _kind = kind),
              ),
            ),
        ],
      );
    }

    return AlertDialog(
      title: const Text('Octave Sign'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [row(1), row(4)],
      ),
      actions: _buttons(context, () => Navigator.of(context).pop(_kind)),
    );
  }
}

class _ModifierDialog extends StatefulWidget {
  final List<ToolDto> tools;
  final int last;

  const _ModifierDialog({required this.tools, required this.last});

  @override
  State<_ModifierDialog> createState() => _ModifierDialogState();
}

class _ModifierDialogState extends State<_ModifierDialog> {
  late int _tool = widget.last;

  @override
  Widget build(BuildContext context) {
    final byCode = {for (final tool in widget.tools) tool.code: tool};
    return AlertDialog(
      title: const Text('Add Modifiers'),
      content: SizedBox(
        // Six in a row, as in the original
        width: 6 * 40,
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
    );
  }
}
