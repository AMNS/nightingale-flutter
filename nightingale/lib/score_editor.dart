import 'dart:io' show File, Platform;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart' show kPrimaryButton;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'compare_screen.dart' show rgbaToImage;
import 'src/rust/api/editor.dart';
import 'src/rust/api/score.dart';
import 'tool_palette.dart';

/// The open score, with the tool palette beside it.
///
/// The score itself is in Rust. This passes on mouse and key events, and redraws
/// the page that changed.
class ScoreEditor extends StatefulWidget {
  /// The score's pages as first opened.
  final List<PageBitmapDto> pages;
  final String title;
  final String fontDir;

  /// Resolution of the page bitmaps.
  final double dpi;

  /// Screen pixels per point.
  final double zoom;

  /// Told whether there are unsaved changes, after every action.
  final ValueChanged<bool> onUnsavedChanged;

  const ScoreEditor({
    super.key,
    required this.pages,
    required this.title,
    required this.fontDir,
    required this.dpi,
    required this.zoom,
    required this.onUnsavedChanged,
  });

  @override
  State<ScoreEditor> createState() => _ScoreEditorState();
}

/// The mouse button is down on a page with a note tool.
class _Drag {
  final int page;
  final Offset down;

  /// Height when last moved without the Shift key, which decides the pitch.
  double pitchY;
  int accidental = 0;

  _Drag(this.page, this.down) : pitchY = down.dy;
}

class _ScoreEditorState extends State<ScoreEditor> {
  final FocusNode _focus = FocusNode(debugLabel: 'score');
  final List<ToolDto> _tools = paletteTools();
  List<ui.Image?> _images = [];
  EditorStateDto _state = const EditorStateDto(
    changedPage: -1,
    alert: '',
    canUndo: false,
    canRedo: false,
    unsaved: false,
  );
  int _tool = arrowTool;

  /// What Enter switches back to from the arrow.
  int _oldTool = 0x71; // quarter note
  bool _byPosition = false;

  /// The last action asked for. The next one starts when it is done.
  Future<void> _last = Future.value();
  _Drag? _drag;

  @override
  void initState() {
    super.initState();
    _images = List.filled(widget.pages.length, null);
    for (var i = 0; i < widget.pages.length; i++) {
      _showPage(i, widget.pages[i]);
    }
  }

  @override
  void dispose() {
    for (final image in _images) {
      image?.dispose();
    }
    _focus.dispose();
    super.dispose();
  }

  Future<void> _showPage(int index, PageBitmapDto page) async {
    if (page.width == 0) return;
    final image = await rgbaToImage(page.rgba, page.width, page.height);
    if (!mounted) {
      image.dispose();
      return;
    }
    final old = _images[index];
    setState(() => _images[index] = image);
    old?.dispose();
  }

  /// Do something to the score, then show the result. Actions run one at a time,
  /// in order, so quick clicks are not lost.
  Future<void> _act(Future<EditorStateDto> Function() action) {
    return _last = _last.then((_) => _run(action));
  }

  Future<void> _run(Future<EditorStateDto> Function() action) async {
    if (!mounted) return;
    try {
      final state = await action();
      final page = state.changedPage;
      if (page >= 0 && page < _images.length) {
        final bitmap = await editorRenderPage(
          page: page,
          fontDir: widget.fontDir,
          dpi: widget.dpi,
        );
        await _showPage(page, bitmap);
      }
      if (!mounted) return;
      setState(() => _state = state);
      widget.onUnsavedChanged(state.unsaved);
      if (state.alert.isNotEmpty) _alert(state.alert);
    } catch (e) {
      // Later actions must still run.
      debugPrint('[Nightingale] Edit failed: $e');
      if (mounted) _alert('Something went wrong: $e');
    }
  }

  Future<void> _alert(String message) {
    return showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text(message),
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

  Future<void> _save() async {
    final home = Platform.environment['HOME'] ?? '';
    final path = await showDialog<String>(
      context: context,
      builder: (_) => _SaveDialog(path: '$home/Documents/${widget.title}.ngl'),
    );
    if (path != null) await _act(() => editorSave(path: path));
  }

  void _pickTool(int code) {
    setState(() {
      if (_tool != arrowTool) _oldTool = _tool;
      _tool = code;
    });
  }

  // ── Keyboard ──────────────────────────────────────────────

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    final key = event.logicalKey;
    if (keyboard.isMetaPressed || keyboard.isControlPressed) {
      if (key == LogicalKeyboardKey.keyZ) {
        _act(keyboard.isShiftPressed ? editorRedo : editorUndo);
      } else if (key == LogicalKeyboardKey.keyS) {
        _save();
      } else {
        return KeyEventResult.ignored;
      }
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.backspace || key == LogicalKeyboardKey.delete) {
      _act(editorDelete);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.numpadEnter) {
      _pickTool(_tool == arrowTool ? _oldTool : arrowTool);
      return KeyEventResult.handled;
    }
    final character = event.character;
    if (character == null || character.isEmpty) return KeyEventResult.ignored;
    final code = toolCodeForKey(character: character);
    final ready = _tools.any((t) => t.code == code && t.ready);
    if (!ready) return KeyEventResult.ignored;
    _pickTool(code);
    return KeyEventResult.handled;
  }

  // ── Mouse ─────────────────────────────────────────────────

  void _onDown(int page, PointerDownEvent event) {
    _focus.requestFocus();
    if (event.buttons != kPrimaryButton) return;
    setState(() => _drag = _Drag(page, event.localPosition / widget.zoom));
  }

  void _onMove(PointerMoveEvent event) {
    final drag = _drag;
    if (drag == null) return;
    final y = event.localPosition.dy / widget.zoom;
    setState(() {
      if (HardwareKeyboard.instance.isShiftPressed) {
        drag.accidental = dragAccidental(dy: (y - drag.pitchY) * widget.zoom);
      } else {
        drag.pitchY = y;
        drag.accidental = 0;
      }
    });
  }

  void _onUp(PointerUpEvent event) {
    final drag = _drag;
    if (drag == null) return;
    setState(() => _drag = null);
    // Let go outside the page: cancel.
    final box = _images[drag.page];
    if (box == null) return;
    final size = _displaySize(box);
    if (!(Offset.zero & size).contains(event.localPosition)) return;
    _act(
      () => editorClick(
        tool: _tool,
        page: drag.page,
        x: drag.down.dx,
        y: drag.down.dy,
        pitchY: drag.pitchY,
        accidental: drag.accidental,
      ),
    );
  }

  // ── Layout ────────────────────────────────────────────────

  Size _displaySize(ui.Image image) {
    final scale = widget.zoom * 72 / widget.dpi;
    return Size(image.width * scale, image.height * scale);
  }

  @override
  Widget build(BuildContext context) {
    return Focus(
      focusNode: _focus,
      autofocus: true,
      onKeyEvent: _onKey,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(child: _pages()),
          _sidePanel(),
        ],
      ),
    );
  }

  Widget _sidePanel() {
    return SingleChildScrollView(
      padding: const EdgeInsets.all(8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              IconButton(
                tooltip: 'Undo',
                icon: const Icon(Icons.undo),
                onPressed: _state.canUndo ? () => _act(editorUndo) : null,
              ),
              IconButton(
                tooltip: 'Redo',
                icon: const Icon(Icons.redo),
                onPressed: _state.canRedo ? () => _act(editorRedo) : null,
              ),
              IconButton(
                tooltip: 'Save As',
                icon: const Icon(Icons.save_outlined),
                onPressed: _save,
              ),
            ],
          ),
          ToolPalette(
            tools: _tools,
            selected: _tool,
            onSelected: (tool) {
              _pickTool(tool.code);
              _focus.requestFocus();
            },
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              Checkbox(
                value: _byPosition,
                onChanged: (value) {
                  final byPosition = value ?? false;
                  setState(() => _byPosition = byPosition);
                  _act(() => editorSetInsertByPosition(byPosition: byPosition));
                  _focus.requestFocus();
                },
              ),
              const Text('Insert By Position', style: TextStyle(fontSize: 12)),
            ],
          ),
        ],
      ),
    );
  }

  Widget _pages() {
    return Container(
      color: Colors.grey.shade200,
      child: SingleChildScrollView(
        child: SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.all(24),
          child: Column(
            children: [
              for (var i = 0; i < _images.length; i++)
                Padding(
                  padding: const EdgeInsets.only(bottom: 16),
                  child: _page(i),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _page(int index) {
    final image = _images[index];
    if (image == null) return const SizedBox(width: 100, height: 100);
    final size = _displaySize(image);
    final drag = _drag?.page == index ? _drag : null;
    return MouseRegion(
      cursor: _tool == arrowTool
          ? SystemMouseCursors.basic
          : SystemMouseCursors.precise,
      child: Listener(
        onPointerDown: (event) => _onDown(index, event),
        onPointerMove: _onMove,
        onPointerUp: _onUp,
        onPointerCancel: (_) => setState(() => _drag = null),
        child: Container(
          width: size.width,
          height: size.height,
          color: Colors.white,
          child: CustomPaint(
            foregroundPainter: _FeedbackPainter(
              zoom: widget.zoom,
              selection: _state.selection?.page == index
                  ? _state.selection
                  : null,
              crossbar: drag == null || _tool == arrowTool
                  ? null
                  : _crossbar(drag),
              accidental: drag?.accidental ?? 0,
            ),
            child: RawImage(
              image: image,
              width: size.width,
              height: size.height,
              filterQuality: FilterQuality.medium,
            ),
          ),
        ),
      ),
    );
  }

  /// Where the note being entered would go, in points.
  Offset? _crossbar(_Drag drag) {
    final y = editorPitchFeedback(
      page: drag.page,
      x: drag.down.dx,
      y: drag.down.dy,
      mouseY: drag.pitchY,
    );
    return y == null ? null : Offset(drag.down.dx, y);
  }
}

/// Shows the selected note, and the line or space a new note would go on.
class _FeedbackPainter extends CustomPainter {
  final double zoom;
  final PageRectDto? selection;
  final Offset? crossbar;
  final int accidental;

  const _FeedbackPainter({
    required this.zoom,
    this.selection,
    this.crossbar,
    this.accidental = 0,
  });

  // Bravura glyphs for accidental codes 1 to 5.
  static const _accidentals = ['\uE264', '\uE260', '\uE261', '\uE262', '\uE263'];

  @override
  void paint(Canvas canvas, Size size) {
    final s = selection;
    if (s != null) {
      final rect = Rect.fromLTRB(s.left, s.top, s.right, s.bottom);
      canvas.drawRect(
        Rect.fromPoints(rect.topLeft * zoom, rect.bottomRight * zoom).inflate(1),
        Paint()
          ..color = Colors.white
          ..blendMode = BlendMode.difference,
      );
    }
    final at = crossbar;
    if (at == null) return;
    final center = at * zoom;
    canvas.drawLine(
      center.translate(-8 * zoom, 0),
      center.translate(8 * zoom, 0),
      Paint()..strokeWidth = 1,
    );
    if (accidental < 1 || accidental > _accidentals.length) return;
    final text = TextPainter(
      text: TextSpan(
        text: _accidentals[accidental - 1],
        style: TextStyle(
          fontFamily: 'Bravura',
          fontSize: 20 * zoom,
          color: Colors.black,
        ),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final baseline = text.computeDistanceToActualBaseline(
      TextBaseline.alphabetic,
    );
    text.paint(
      canvas,
      center.translate(-10 * zoom - text.width, -baseline),
    );
    text.dispose();
  }

  @override
  bool shouldRepaint(_FeedbackPainter old) =>
      zoom != old.zoom ||
      selection != old.selection ||
      crossbar != old.crossbar ||
      accidental != old.accidental;
}

/// Asks where to save, and whether to replace a file that is there.
class _SaveDialog extends StatefulWidget {
  final String path;

  const _SaveDialog({required this.path});

  @override
  State<_SaveDialog> createState() => _SaveDialogState();
}

class _SaveDialogState extends State<_SaveDialog> {
  late final TextEditingController _path = TextEditingController(
    text: widget.path,
  );

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: _path,
      builder: (context, value, _) {
        final path = value.text.trim();
        final exists = path.isNotEmpty && File(path).existsSync();
        return AlertDialog(
          title: const Text('Save score as'),
          content: SizedBox(
            width: 480,
            child: TextField(
              controller: _path,
              autofocus: true,
              decoration: InputDecoration(
                labelText: 'File',
                helperText: exists ? 'There is already a file here.' : ' ',
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Cancel'),
            ),
            TextButton(
              onPressed: path.isEmpty
                  ? null
                  : () => Navigator.of(context).pop(path),
              child: Text(exists ? 'Replace' : 'Save'),
            ),
          ],
        );
      },
    );
  }
}
