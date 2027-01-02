// What the original asks before it enters text, a rehearsal mark, a chord symbol, a
// tempo mark or an ending.

import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';

import 'src/rust/api/editor.dart';

/// Codes of the tools that ask first.
const int textTool = 0x41;
const int rehearsalTool = 0x63;
const int chordSymbolTool = 0x37;
const int tempoTool = 0x4D;
const int endingTool = 0x21;
const Set<int> textTools = {
  textTool,
  rehearsalTool,
  chordSymbolTool,
  tempoTool,
  endingTool,
};

/// Draws a line between two notes, without asking.
const int lineTool = 0x5F;

typedef TextChoice = ({String text, TextStyleDto style, bool expanded});

/// Text in one of the [styles], or in a look of its own.
Future<TextChoice?> askText(
  BuildContext context, {
  required List<TextStyleDto> styles,
  required List<String> fonts,
  required TextStyleDto last,
}) {
  return showDialog<TextChoice>(
    context: context,
    builder: (_) => _TextDialog(styles: styles, fonts: fonts, last: last),
  );
}

Future<String?> askRehearsalMark(BuildContext context, String last) {
  return showDialog<String>(
    context: context,
    builder: (_) => _RehearsalDialog(last: last),
  );
}

/// The seven parts of a chord symbol, separated by DEL as in the file, and whether to
/// put parentheses around stacked extensions.
typedef ChordChoice = ({String text, bool parentheses});

Future<ChordChoice?> askChordSymbol(
  BuildContext context, {
  required bool parentheses,
}) {
  return showDialog<ChordChoice>(
    context: context,
    builder: (_) => _ChordDialog(parentheses: parentheses),
  );
}

Future<TempoDto?> askTempo(BuildContext context, TempoDto last) {
  return showDialog<TempoDto>(
    context: context,
    builder: (_) => _TempoDialog(last: last),
  );
}

/// An ending's label, by its place among them, and whether its bracket turns down at
/// each end.
typedef EndingChoice = ({int label, bool closedLeft, bool closedRight});

Future<EndingChoice?> askEnding(
  BuildContext context, {
  required List<String> labels,
  required EndingChoice last,
}) {
  return showDialog<EndingChoice>(
    context: context,
    builder: (_) => _EndingDialog(labels: labels, last: last),
  );
}

/// The characters that a score's file can have, but for the space
const _characters =
    r'''!"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghijklmnopqrstuvwxyz{|}~'''
    'ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ';

/// OK and Cancel. OK is off without [onOk].
List<Widget> _buttons(BuildContext context, VoidCallback? onOk) {
  return [
    TextButton(
      onPressed: () => Navigator.of(context).pop(),
      child: const Text('Cancel'),
    ),
    TextButton(onPressed: onOk, child: const Text('OK')),
  ];
}

class _Check extends StatelessWidget {
  final String label;
  final bool value;

  /// Null if it can't be changed.
  final ValueChanged<bool>? onChanged;

  const _Check(this.label, this.value, this.onChanged);

  @override
  Widget build(BuildContext context) {
    final change = onChanged;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Checkbox(
          key: ValueKey(label),
          value: value,
          onChanged: change == null ? null : (v) => change(v ?? false),
        ),
        Text(label),
      ],
    );
  }
}

// ── Text ──────────────────────────────────────────────────────

/// Sizes relative to the staff, by their codes.
const Map<int, String> _relativeSizes = {
  1: 'Tiny',
  2: 'Very small',
  3: 'Small',
  4: 'Medium',
  5: 'Large',
  6: 'Very large',
  7: 'Jumbo',
  9: 'Staff height',
};

const List<int> _pointSizes = [
  6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 60, 72, //
];

class _TextDialog extends StatefulWidget {
  final List<TextStyleDto> styles;
  final List<String> fonts;
  final TextStyleDto last;

  const _TextDialog({
    required this.styles,
    required this.fonts,
    required this.last,
  });

  @override
  State<_TextDialog> createState() => _TextDialogState();
}

class _TextDialogState extends State<_TextDialog> {
  final TextEditingController _text = TextEditingController();
  late TextStyleDto _style = widget.last;
  bool _expanded = false;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  /// As in the original, changing anything about a style makes it this text's own.
  void _change({
    String? font,
    bool? relative,
    int? size,
    bool? bold,
    bool? italic,
    bool? lyric,
    int? enclosure,
  }) {
    setState(() {
      _style = TextStyleDto(
        name: '',
        style: 0,
        font: font ?? _style.font,
        relative: relative ?? _style.relative,
        size: size ?? _style.size,
        bold: bold ?? _style.bold,
        italic: italic ?? _style.italic,
        lyric: lyric ?? _style.lyric,
        enclosure: enclosure ?? _style.enclosure,
      );
    });
  }

  Widget _styleMenu() {
    return DropdownButton<int>(
      key: const ValueKey('style'),
      value: _style.style,
      onChanged: (style) {
        if (style == 0) {
          _change();
        } else {
          final chosen = widget.styles.where((s) => s.style == style);
          setState(() => _style = chosen.first);
        }
      },
      items: [
        for (final s in widget.styles)
          DropdownMenuItem(value: s.style, child: Text(s.name)),
        const DropdownMenuItem(value: 0, child: Text('This item only')),
      ],
    );
  }

  Widget _fontMenu() {
    final fonts = {...widget.fonts, 'Times', 'Helvetica', 'Sonata', _style.font};
    return DropdownButton<String>(
      key: const ValueKey('font'),
      value: _style.font,
      onChanged: (font) => _change(font: font),
      items: [
        for (final f in fonts) DropdownMenuItem(value: f, child: Text(f)),
      ],
    );
  }

  Widget _sizeMenu() {
    // The two kinds of size are told apart by their sign.
    final points = {..._pointSizes, if (!_style.relative) _style.size}.toList()
      ..sort();
    return DropdownButton<int>(
      key: const ValueKey('size'),
      value: _style.relative ? -_style.size : _style.size,
      onChanged: (size) {
        if (size != null) _change(relative: size < 0, size: size.abs());
      },
      items: [
        for (final MapEntry(:key, :value) in _relativeSizes.entries)
          DropdownMenuItem(value: -key, child: Text(value)),
        if (_style.relative && !_relativeSizes.containsKey(_style.size))
          DropdownMenuItem(
            value: -_style.size,
            child: Text('Size ${_style.size}'),
          ),
        for (final p in points)
          DropdownMenuItem(value: p, child: Text('$p points')),
      ],
    );
  }

  Widget _enclosureMenu() {
    return DropdownButton<int>(
      key: const ValueKey('enclosure'),
      value: _style.enclosure,
      onChanged: (enclosure) => _change(enclosure: enclosure),
      items: const [
        DropdownMenuItem(value: 0, child: Text('No box')),
        DropdownMenuItem(value: 1, child: Text('Box')),
        DropdownMenuItem(value: 2, child: Text('Circle')),
      ],
    );
  }

  /// `ChooseCharDlog`: put a character in that the keyboard may not have.
  Future<void> _chooseCharacter() async {
    final chosen = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        content: SizedBox(
          width: 16 * 30,
          child: Wrap(
            children: [
              for (final c in _characters.split(''))
                InkWell(
                  onTap: () => Navigator.of(context).pop(c),
                  child: SizedBox.square(
                    dimension: 30,
                    child: Center(
                      child: Text(c, style: const TextStyle(fontSize: 18)),
                    ),
                  ),
                ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
        ],
      ),
    );
    if (chosen == null || !mounted) return;
    final now = _text.value;
    final at = now.selection.isValid
        ? now.selection
        : TextSelection.collapsed(offset: now.text.length);
    setState(
      () => _text.value = TextEditingValue(
        text: now.text.replaceRange(at.start, at.end, chosen),
        selection: TextSelection.collapsed(offset: at.start + chosen.length),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Text'),
      content: SizedBox(
        width: 420,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            TextField(
              controller: _text,
              autofocus: true,
              minLines: 1,
              maxLines: 5,
              onChanged: (_) => setState(() {}),
              style: TextStyle(
                fontWeight: _style.bold ? FontWeight.bold : null,
                fontStyle: _style.italic ? FontStyle.italic : null,
              ),
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 16,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [_styleMenu(), _fontMenu(), _sizeMenu(), _enclosureMenu()],
            ),
            Wrap(
              spacing: 8,
              children: [
                _Check('Bold', _style.bold, (v) => _change(bold: v)),
                _Check('Italic', _style.italic, (v) => _change(italic: v)),
                _Check('Lyric', _style.lyric, (v) => _change(lyric: v)),
                _Check(
                  'Expanded',
                  _expanded,
                  (v) => setState(() => _expanded = v),
                ),
                TextButton(
                  onPressed: _chooseCharacter,
                  child: const Text('Choose Char…'),
                ),
              ],
            ),
          ],
        ),
      ),
      actions: _buttons(
        context,
        _text.text.isEmpty
            ? null
            : () => Navigator.of(context).pop<TextChoice>((
                text: _text.text,
                style: _style,
                expanded: _expanded,
              )),
      ),
    );
  }
}

// ── Rehearsal mark ────────────────────────────────────────────

class _RehearsalDialog extends StatefulWidget {
  final String last;

  const _RehearsalDialog({required this.last});

  @override
  State<_RehearsalDialog> createState() => _RehearsalDialogState();
}

class _RehearsalDialogState extends State<_RehearsalDialog> {
  late final TextEditingController _text = TextEditingController(
    text: widget.last,
  )..selection = TextSelection(baseOffset: 0, extentOffset: widget.last.length);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _ok() => Navigator.of(context).pop(_text.text);

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _text.text.isEmpty ? null : _ok,
      child: AlertDialog(
        title: const Text('Rehearsal mark'),
        content: TextField(
          controller: _text,
          autofocus: true,
          maxLength: 15,
          onChanged: (_) => setState(() {}),
          onSubmitted: (text) {
            if (text.isNotEmpty) _ok();
          },
        ),
        actions: _buttons(context, _text.text.isEmpty ? null : _ok),
      ),
    );
  }
}

// ── Chord symbol ──────────────────────────────────────────────

class _ChordDialog extends StatefulWidget {
  final bool parentheses;

  const _ChordDialog({required this.parentheses});

  @override
  State<_ChordDialog> createState() => _ChordDialogState();
}

class _ChordDialogState extends State<_ChordDialog> {
  /// In the order of the file.
  static const _names = [
    'Root',
    'Quality',
    'Extension',
    'Stack, bottom',
    'Stack, middle',
    'Stack, top',
    'Bass',
  ];
  late final List<TextEditingController> _parts = [
    for (final name in _names)
      TextEditingController(text: name == 'Root' ? 'C' : ''),
  ];
  late bool _parentheses = widget.parentheses;

  @override
  void initState() {
    super.initState();
    _parts[0].selection = const TextSelection(baseOffset: 0, extentOffset: 1);
  }

  @override
  void dispose() {
    for (final p in _parts) {
      p.dispose();
    }
    super.dispose();
  }

  bool get _empty => _parts.every((p) => p.text.isEmpty);

  void _ok() => Navigator.of(context).pop<ChordChoice>((
    text: _parts.map((p) => p.text).join('\x7f'),
    parentheses: _parentheses,
  ));

  Widget _field(int i) {
    return SizedBox(
      width: 110,
      child: TextField(
        key: ValueKey(_names[i]),
        controller: _parts[i],
        autofocus: i == 0,
        maxLength: 31,
        decoration: InputDecoration(labelText: _names[i], counterText: ''),
        onChanged: (_) => setState(() {}),
        onSubmitted: (_) {
          if (!_empty) _ok();
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return DialogKeys(
      onOk: _empty ? null : _ok,
      child: AlertDialog(
        title: const Text('Chord symbol'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.end,
              spacing: 12,
              children: [
                for (var i = 0; i < 3; i++) _field(i),
                Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [_field(5), _field(4), _field(3)],
                ),
                _field(6),
              ],
            ),
            const SizedBox(height: 8),
            _Check(
              'Parentheses around stacked extensions',
              _parentheses,
              (v) => setState(() => _parentheses = v),
            ),
          ],
        ),
        actions: _buttons(context, _empty ? null : _ok),
      ),
    );
  }
}

// ── Tempo ─────────────────────────────────────────────────────

class _TempoDialog extends StatefulWidget {
  final TempoDto last;

  const _TempoDialog({required this.last});

  @override
  State<_TempoDialog> createState() => _TempoDialogState();
}

class _TempoDialogState extends State<_TempoDialog> {
  /// By their duration codes.
  static const _beats = {
    1: 'Breve',
    2: 'Whole',
    3: 'Half',
    4: 'Quarter',
    5: 'Eighth',
    6: '16th',
    7: '32nd',
    8: '64th',
    9: '128th',
  };
  late final TextEditingController _text = TextEditingController(
    text: widget.last.text,
  );
  late final TextEditingController _metronome = TextEditingController(
    text: widget.last.metronome,
  );
  late int _beat = widget.last.beat;
  late bool _dotted = widget.last.dotted;
  late bool _useMm = widget.last.useMm;
  late bool _showMm = widget.last.showMm;
  late bool _expanded = widget.last.expanded;

  @override
  void dispose() {
    _text.dispose();
    _metronome.dispose();
    super.dispose();
  }

  void _ok() => Navigator.of(context).pop(
    TempoDto(
      text: _text.text,
      metronome: _metronome.text,
      beat: _beat,
      dotted: _dotted,
      useMm: _useMm,
      showMm: _showMm,
      expanded: _expanded,
    ),
  );

  @override
  Widget build(BuildContext context) {
    // There must be something to enter: a number, or a note to equate with the beat.
    final marked =
        _useMm &&
        _metronome.text.contains(RegExp(r'[0-9]|^\s*[whqexr]\.?\s*$'));
    final ok = _useMm ? marked : _text.text.isNotEmpty;
    return DialogKeys(
      onOk: ok ? _ok : null,
      child: AlertDialog(
        title: const Text('Tempo mark'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: 360,
              child: TextField(
                key: const ValueKey('tempo-text'),
                controller: _text,
                autofocus: true,
                maxLength: 63,
                decoration: const InputDecoration(
                  labelText: 'Tempo, such as Allegro',
                  counterText: '',
                ),
                onChanged: (_) => setState(() {}),
              ),
            ),
            const SizedBox(height: 12),
            Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 8,
              children: [
                DropdownButton<int>(
                  key: const ValueKey('beat'),
                  value: _beat,
                  onChanged: _useMm
                      ? (b) => setState(() => _beat = b ?? _beat)
                      : null,
                  items: [
                    for (final MapEntry(:key, :value) in _beats.entries)
                      DropdownMenuItem(value: key, child: Text(value)),
                  ],
                ),
                _Check(
                  'Dotted',
                  _dotted,
                  _useMm ? (v) => setState(() => _dotted = v) : null,
                ),
                const Text('='),
                SizedBox(
                  width: 90,
                  child: TextField(
                    key: const ValueKey('metronome'),
                    controller: _metronome,
                    enabled: _useMm,
                    decoration: const InputDecoration(hintText: '96, or q'),
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (_) {
                      if (ok) _ok();
                    },
                  ),
                ),
              ],
            ),
            _Check(
              'Set the playback tempo',
              _useMm,
              (v) => setState(() => _useMm = v),
            ),
            _Check(
              'Show the metronome mark',
              _showMm,
              _useMm ? (v) => setState(() => _showMm = v) : null,
            ),
            _Check(
              'Expanded',
              _expanded,
              (v) => setState(() => _expanded = v),
            ),
          ],
        ),
        actions: _buttons(context, ok ? _ok : null),
      ),
    );
  }
}

// ── Ending ────────────────────────────────────────────────────

class _EndingDialog extends StatefulWidget {
  final List<String> labels;
  final EndingChoice last;

  const _EndingDialog({required this.labels, required this.last});

  @override
  State<_EndingDialog> createState() => _EndingDialogState();
}

class _EndingDialogState extends State<_EndingDialog> {
  late int _label = widget.last.label;
  late (bool, bool) _closed = (widget.last.closedLeft, widget.last.closedRight);

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Ending'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          DropdownButton<int>(
            key: const ValueKey('label'),
            value: _label,
            onChanged: (l) => setState(() => _label = l ?? _label),
            items: [
              for (final (i, label) in widget.labels.indexed)
                DropdownMenuItem(
                  value: i,
                  child: Text(label.isEmpty ? 'No label' : label),
                ),
            ],
          ),
          const SizedBox(height: 12),
          SegmentedButton<(bool, bool)>(
            showSelectedIcon: false,
            segments: const [
              ButtonSegment(
                value: (true, false),
                label: Text('Open at the right'),
              ),
              ButtonSegment(value: (true, true), label: Text('Closed')),
              ButtonSegment(
                value: (false, true),
                label: Text('Open at the left'),
              ),
            ],
            selected: {_closed},
            onSelectionChanged: (s) => setState(() => _closed = s.first),
          ),
        ],
      ),
      actions: _buttons(
        context,
        () => Navigator.of(context).pop<EndingChoice>((
          label: _label,
          closedLeft: _closed.$1,
          closedRight: _closed.$2,
        )),
      ),
    );
  }
}
