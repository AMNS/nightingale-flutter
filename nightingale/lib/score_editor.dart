import 'dart:io' show File, Platform;
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'compare_screen.dart' show rgbaToImage;
import 'score_page.dart';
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

/// The mouse button is down on a page. Positions are in points on the page.
class _Drag {
  final int page;
  final Offset down;

  /// The tool to use when the button comes up. Dragging with the Command key
  /// changes it.
  int tool;

  /// Where the mouse is now.
  Offset at;

  /// Height when last moved without a modifier key, which decides the pitch.
  double pitchY;
  int accidental = 0;

  /// Highest and lowest place so far. As in the original, ledger lines stay once
  /// they have been shown.
  int highest = 0;
  int lowest = 0;

  _Drag(this.page, this.down, this.tool) : at = down, pitchY = down.dy;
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
  EntryMark? _mark;
  ui.Image? _cursors;

  @override
  void initState() {
    super.initState();
    _loadCursors();
    _images = List.filled(widget.pages.length, null);
    for (var i = 0; i < widget.pages.length; i++) {
      _showPage(i, widget.pages[i]);
    }
  }

  Future<void> _loadCursors() async {
    final data = await rootBundle.load('assets/tool_cursors.png');
    final codec = await ui.instantiateImageCodec(data.buffer.asUint8List());
    final image = (await codec.getNextFrame()).image;
    codec.dispose();
    if (mounted) {
      setState(() => _cursors = image);
    } else {
      image.dispose();
    }
  }

  @override
  void dispose() {
    _cursors?.dispose();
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

  void _onDown(int page, Offset at) {
    _focus.requestFocus();
    final drag = _Drag(page, at, _tool);
    setState(() {
      _drag = drag;
      _mark = _feedback(drag)?.mark;
    });
  }

  void _onMove(Offset at) {
    final drag = _drag;
    if (drag == null) return;
    drag.at = at;
    final keyboard = HardwareKeyboard.instance;
    // Drags with a modifier key are measured in screen pixels.
    if (keyboard.isShiftPressed) {
      drag.accidental = dragAccidental(dy: (at.dy - drag.pitchY) * widget.zoom);
    } else if (keyboard.isMetaPressed || keyboard.isControlPressed) {
      drag.tool = dragDuration(
        tool: _tool,
        dx: (at.dx - drag.down.dx) * widget.zoom,
      );
    } else {
      drag.pitchY = at.dy;
      drag.accidental = 0;
      drag.tool = _tool;
    }
    final mark = _feedback(drag)?.mark;
    setState(() => _mark = mark);
  }

  void _onUp(Offset at) {
    final drag = _drag;
    if (drag == null) return;
    drag.at = at;
    final feedback = _feedback(drag);
    _cancelDrag();
    // Letting go of a note away from the system cancels it.
    if (feedback != null && !feedback.inside) return;
    if (drag.tool != _tool) _pickTool(drag.tool);
    _act(
      () => editorClick(
        tool: drag.tool,
        page: drag.page,
        x: drag.down.dx,
        y: drag.down.dy,
        pitchY: drag.pitchY,
        accidental: drag.accidental,
      ),
    );
  }

  void _cancelDrag() {
    setState(() {
      _drag = null;
      _mark = null;
    });
  }

  /// What to show for a note or rest being entered. The mark is null when the
  /// mouse is away from the system.
  ({EntryMark? mark, bool inside})? _feedback(_Drag drag) {
    final f = editorEntryFeedback(
      tool: drag.tool,
      page: drag.page,
      downX: drag.down.dx,
      downY: drag.down.dy,
      x: drag.at.dx,
      y: drag.at.dy,
      pitchY: drag.pitchY,
    );
    if (f == null) return null;
    if (!f.inside) return (mark: null, inside: false);
    drag.highest = math.min(drag.highest, f.halfLine);
    drag.lowest = math.max(drag.lowest, f.halfLine);
    double height(int halfLine) => f.staffTop + halfLine * f.lineSpace / 2;
    final mark = EntryMark(
      bar: Rect.fromLTRB(f.bar.left, f.bar.top, f.bar.right, f.bar.bottom),
      ledgerLines: [
        for (var l = -2; l >= drag.highest; l -= 2) height(l),
        for (var l = 2 * f.staffLines; l <= drag.lowest; l += 2) height(l),
      ],
      ledgerLength: f.lineSpace,
      staffMiddle: height(f.staffLines - 1),
      accidental: drag.accidental,
    );
    return (mark: mark, inside: true);
  }

  // ── Layout ────────────────────────────────────────────────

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
            selected: _drag?.tool ?? _tool,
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
    final selection = _state.selection;
    return ScorePage(
      image: image,
      dpi: widget.dpi,
      zoom: widget.zoom,
      selection: selection == null || selection.page != index
          ? null
          : Rect.fromLTRB(
              selection.left,
              selection.top,
              selection.right,
              selection.bottom,
            ),
      mark: _drag?.page == index ? _mark : null,
      cursor: _cursor(_drag?.tool ?? _tool),
      onDown: (at) => _onDown(index, at),
      onMove: _onMove,
      onUp: _onUp,
      onCancel: _cancelDrag,
    );
  }

  DrawnCursor? _cursor(int code) {
    final cells = _cursors;
    final tool = _tools.where((t) => t.code == code).firstOrNull;
    if (cells == null || tool == null || tool.cursorCell < 0) return null;
    return DrawnCursor(
      cells: cells,
      cell: tool.cursorCell,
      hotSpot: Offset(tool.hotX.toDouble(), tool.hotY.toDouble()),
    );
  }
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
