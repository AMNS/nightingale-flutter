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

/// The words that are looked for
List<String> searchWords(String search) => [
  for (final word in search.toLowerCase().split(RegExp(r'\s+')))
    if (word.isNotEmpty) word,
];

/// Which topics have all the words, those with them in their names first. `also` is what a topic has besides its
/// text.
List<int> findTopics(
  List<HelpTopic> topics,
  String search, {
  String Function(HelpTopic topic)? also,
}) {
  final words = searchWords(search);
  bool has(String text) => words.every(text.toLowerCase().contains);
  final found = [
    for (final (i, t) in topics.indexed)
      if (has('${t.name}\n${t.text}\n${also?.call(t) ?? ''}')) i,
  ];
  if (words.isEmpty) return found;
  return [
    for (final i in found)
      if (has(topics[i].name)) i,
    for (final i in found)
      if (!has(topics[i].name)) i,
  ];
}

/// The paragraph that has most of the words, or -1
int bestParagraph(List<String> paragraphs, List<String> words) {
  var (best, most) = (-1, 0);
  for (final (i, p) in paragraphs.indexed) {
    final n = words.where(p.toLowerCase().contains).length;
    if (n > most) (best, most) = (i, n);
  }
  return best;
}

/// A text with these words marked
TextSpan marked(String text, List<String> words, Color color) {
  if (words.isEmpty) return TextSpan(text: text);
  final any = RegExp(words.map(RegExp.escape).join('|'), caseSensitive: false);
  final spans = <TextSpan>[];
  var from = 0;
  for (final m in any.allMatches(text)) {
    spans
      ..add(TextSpan(text: text.substring(from, m.start)))
      ..add(
        TextSpan(
          text: m[0],
          style: TextStyle(backgroundColor: color),
        ),
      );
    from = m.end;
  }
  return TextSpan(children: [...spans, TextSpan(text: text.substring(from))]);
}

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
  final _search = TextEditingController();
  final _searchFocus = FocusNode();
  final _doneFocus = FocusNode();

  /// Where what is looked for is
  final _best = GlobalKey();
  late List<int> _found = findTopics(widget.topics, '');

  @override
  void dispose() {
    _scroll.dispose();
    _search.dispose();
    _searchFocus.dispose();
    _doneFocus.dispose();
    super.dispose();
  }

  void _show(int topic) {
    setState(() => _topic = topic);
    if (_scroll.hasClients) _scroll.jumpTo(0);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final best = _best.currentContext;
      if (best != null && best.mounted) Scrollable.ensureVisible(best);
    });
  }

  /// The topic so many after this one, of those that were found
  int? _next(int by) {
    final to = _found.indexOf(_topic) + by;
    return to < 0 || to >= _found.length ? null : _found[to];
  }

  void _step(int by) {
    final next = _next(by);
    if (next != null) _show(next);
  }

  void _look(String search) {
    final found = findTopics(
      widget.topics,
      search,
      also: (t) => t.text == '@palette'
          ? widget.tools.map((t) => t.tool.name).join('\n')
          : '',
    );
    setState(() => _found = found);
    if (found.isNotEmpty) {
      _show(found.contains(_topic) && search.isEmpty ? _topic : found.first);
    }
  }

  Widget _text(String text) {
    final words = searchWords(_search.text);
    final paragraphs = text.split('\n\n');
    final best = bestParagraph(paragraphs, words);
    final color = Theme.of(context).colorScheme.primaryContainer;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final (i, p) in paragraphs.indexed)
          Padding(
            key: i == best ? _best : null,
            padding: const EdgeInsets.only(bottom: 16),
            child: Text.rich(marked(p, words, color)),
          ),
      ],
    );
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
      onArrow: (right, down) => _step(right + down),
      commands: {'F': _searchFocus.requestFocus},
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
                              child: _text(topic.text),
                            ),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 12),
              // The topics are at the right, as in the original.
              SizedBox(
                width: 210,
                child: Column(
                  children: [
                    TextField(
                      controller: _search,
                      focusNode: _searchFocus,
                      onChanged: _look,
                      decoration: const InputDecoration(
                        isDense: true,
                        prefixIcon: Icon(Icons.search, size: 18),
                        hintText: 'Search',
                      ),
                    ),
                    const SizedBox(height: 8),
                    Expanded(
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          border: Border.all(color: colors.outlineVariant),
                        ),
                        child: _found.isEmpty
                            ? const Center(child: Text('Nothing found'))
                            : ListView(
                                children: [
                                  for (final i in _found)
                                    InkWell(
                                      onTap: () {
                                        _show(i);
                                        // So that the arrow keys go through the topics
                                        _doneFocus.requestFocus();
                                      },
                                      child: Container(
                                        width: double.infinity,
                                        color: i == _topic
                                            ? colors.primaryContainer
                                            : null,
                                        padding: const EdgeInsets.symmetric(
                                          horizontal: 6,
                                          vertical: 4,
                                        ),
                                        child: Text(widget.topics[i].name),
                                      ),
                                    ),
                                ],
                              ),
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: _next(-1) == null ? null : () => _step(-1),
            child: const Text('Previous'),
          ),
          TextButton(
            onPressed: _next(1) == null ? null : () => _step(1),
            child: const Text('Next'),
          ),
          FilledButton(
            focusNode: _doneFocus,
            autofocus: true,
            onPressed: close,
            child: const Text('Done'),
          ),
        ],
      ),
    );
  }
}
