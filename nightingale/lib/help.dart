// The original's help: `Do_Help` in help.cp. Its texts are from the "Nightingale Help" file.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';
import 'src/rust/api/editor.dart';
import 'tool_palette.dart';

typedef HelpTopic = ({String name, String text});

/// Each topic begins with a line like "# Selecting".
List<HelpTopic> parseHelp(String all) => [
  for (final part in all.split(RegExp('^# ', multiLine: true)).skip(1))
    (
      name: part.split('\n').first,
      text: part.substring(part.indexOf('\n') + 1).trim(),
    ),
];

Future<void> showHelp(BuildContext context) async {
  final topics = parseHelp(await rootBundle.loadString('assets/help.txt'));
  if (!context.mounted) return;
  await showDialog<void>(
    context: context,
    builder: (context) => HelpBox(
      topics: topics,
      tools: [
        for (final tool in paletteTools())
          if (tool.code >= 0) (tool: tool, key: toolKey(code: tool.code)),
      ],
    ),
  );
}

class HelpBox extends StatefulWidget {
  final List<HelpTopic> topics;

  /// The tools of the palette, and the keys that choose them
  final List<({ToolDto tool, String key})> tools;

  const HelpBox({super.key, required this.topics, this.tools = const []});

  @override
  State<HelpBox> createState() => _HelpBoxState();
}

class _HelpBoxState extends State<HelpBox> {
  int _topic = 0;
  final _scroll = ScrollController();

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _show(int topic) {
    if (topic < 0 || topic >= widget.topics.length) return;
    setState(() => _topic = topic);
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  /// The key for the arrow has no character to show.
  static bool _isEnter(String key) => key.isNotEmpty && key.codeUnitAt(0) < 32;

  Widget _palette() {
    final small = Theme.of(context).textTheme.bodySmall;
    return Wrap(
      spacing: 8,
      runSpacing: 4,
      children: [
        for (final (:tool, :key) in widget.tools)
          SizedBox(
            width: 170,
            child: Row(
              children: [
                ToolPicture(tool: tool, selected: false, onTap: () {}),
                const SizedBox(width: 6),
                SizedBox(
                  width: 18,
                  child: Text(
                    _isEnter(key) ? '' : key,
                    style: const TextStyle(fontWeight: FontWeight.bold),
                  ),
                ),
                Expanded(
                  child: Text(
                    _isEnter(key) ? '${tool.name} (Enter)' : tool.name,
                    style: small,
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    void close() => Navigator.pop(context);
    final topic = widget.topics[_topic];
    final colors = Theme.of(context).colorScheme;
    final room = MediaQuery.sizeOf(context);
    return DialogKeys(
      onOk: close,
      onArrow: (right, down) => _show(_topic + right + down),
      child: AlertDialog(
        title: const Text('Nightingale Help'),
        content: SizedBox(
          width: 760,
          height: (room.height - 220).clamp(200, 560),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(
                child: Scrollbar(
                  controller: _scroll,
                  thumbVisibility: true,
                  child: SingleChildScrollView(
                    controller: _scroll,
                    padding: const EdgeInsets.only(right: 16),
                    child: SizedBox(
                      width: double.infinity,
                      child: topic.text == '@palette'
                          ? _palette()
                          // Not a SelectableText: when that gets another text, Flutter ends the
                          // app on a Mac where something uses accessibility (flutter#196761).
                          : SelectionArea(
                              key: ValueKey(_topic),
                              child: Text(topic.text),
                            ),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 12),
              // The topics are at the right, as in the original.
              SizedBox(
                width: 210,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    border: Border.all(color: colors.outlineVariant),
                  ),
                  child: ListView(
                    children: [
                      for (final (i, t) in widget.topics.indexed)
                        InkWell(
                          onTap: () => _show(i),
                          child: Container(
                            color: i == _topic ? colors.primaryContainer : null,
                            padding: const EdgeInsets.symmetric(
                              horizontal: 6,
                              vertical: 4,
                            ),
                            child: Text(t.name),
                          ),
                        ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: _topic > 0 ? () => _show(_topic - 1) : null,
            child: const Text('Previous'),
          ),
          TextButton(
            onPressed: _topic + 1 < widget.topics.length
                ? () => _show(_topic + 1)
                : null,
            child: const Text('Next'),
          ),
          FilledButton(
            autofocus: true,
            onPressed: close,
            child: const Text('Done'),
          ),
        ],
      ),
    );
  }
}
