import 'dart:math' as math;

import 'package:flutter/services.dart' show HardwareKeyboard;
import 'package:material_ui/material_ui.dart';

import 'src/rust/api/editor.dart';

/// Code of the arrow tool, which selects.
const int arrowTool = 3;

/// Codes of the tools that draw slurs: the one for ties too, and those with a letter, for
/// hammer-ons and pull-offs.
const Set<int> slurTools = {0x60, 0x28, 0x29};

/// Code of the one that moves notes.
const int dragTool = 0x6a;

/// Codes of the one that selects what it is dragged over, and of those for MIDI patches and
/// pan settings.
const int threaderTool = 0x64;
const int patchTool = 0x7A;
const int panTool = 0x7C;

/// Code of the one that makes space where it is dragged.
const int spaceTool = 0x4F;

/// Codes of the hairpin tools, and of the one that asks how many slashes.
const int crescendoTool = 0x3C;
const Set<int> hairpinTools = {crescendoTool, 0x3E};
const int tremoloTool = 0x2F;

/// Codes of the tools for notes, from a breve to a 128th.
const List<int> noteTools = [
  0xDD, 0x77, 0x68, 0x71, 0x65, //
  0x78, 0x72, 0x74, 0x79,
];

/// Those for rests, in the same order
const List<int> restTools = [
  0x40, 0x57, 0x48, 0x51, 0x45, //
  0x58, 0x52, 0x54, 0x59,
];

/// Codes of the tools for the modifiers in the original's dialog, in its order, and
/// of those that it doesn't have.
const List<int> modifierTools = [
  0x3B, 0xB7, 0x27, 0x2D, 0x5E, 0xDF, // staccato to heavy accent and staccato
  0x55, 0x75, 0x6D, 0xB5, 0xA3, 0xA0, // fermata to turn
  0x30, 0x31, 0x32, 0x33, 0x34, 0x35, // fingerings
  0x56, 0x44, 0x6F, 0x2B, // up bow to plus
  0x2C, 0x3A, 0x5C, 0x4A, 0x6E, // scoop, plop, fall, doit and bend
  0x2A, // muted
  0x39, 0x25, 0x24, 0x4E, // breath, caesura, snap pizzicato and inverted turn
  0x6B, 0x4C, 0x69, 0x4B, 0x5A, // palm mute, let ring, l.v. tie, tap and slap
  0x43, 0x49, 0x76, // ghost note, artificial harmonic and vibrato bar
];

/// The tool palette, drawn with the original's bitmap. As in the original, its corner can be
/// dragged to show less of it, and dragging with the Option key has two tools change places.
class ToolPalette extends StatefulWidget {
  /// The cells, row by row
  final List<ToolDto> tools;
  final int selected;
  final ValueChanged<ToolDto> onSelected;

  /// How many columns and rows are shown
  final (int, int) size;
  final void Function(int across, int down)? onResized;

  /// Told which cells, counted row by row
  final void Function(int one, int other)? onSwapped;

  const ToolPalette({
    super.key,
    required this.tools,
    required this.selected,
    required this.onSelected,
    this.size = (maxAcross, maxDown),
    this.onResized,
    this.onSwapped,
  });

  static const int maxAcross = 8;

  /// The original has 12.
  static const int maxDown = 14;

  // Cells in the original's palette, including the line on their right and below. In
  // tool_palette.png, made from tool_palette.svg, they are 8 times as large.
  static const double _cellWidth = 17;
  static const double _cellHeight = 25;
  static const double _imageWidth = 135;
  static const double _imageHeight = 349;
  static const double _scale = 1.5;

  @override
  State<ToolPalette> createState() => _ToolPaletteState();
}

class _ToolPaletteState extends State<ToolPalette> {
  /// The cells where the button went down, and where the mouse is now
  ToolDto? _first;
  ToolDto? _over;
  bool _swapping = false;

  /// The size while the corner is dragged
  Size? _pulled;

  static const _width = ToolPalette._cellWidth * ToolPalette._scale;
  static const _height = ToolPalette._cellHeight * ToolPalette._scale;

  (int, int) get _shown {
    final pulled = _pulled;
    if (pulled == null) return widget.size;
    return (
      (pulled.width / _width).round().clamp(1, ToolPalette.maxAcross),
      (pulled.height / _height).round().clamp(1, ToolPalette.maxDown),
    );
  }

  ToolDto? _at(Offset at) {
    final (across, down) = _shown;
    final (column, row) = ((at.dx / _width).floor(), (at.dy / _height).floor());
    if (column < 0 || row < 0 || column >= across || row >= down) return null;
    return widget.tools
        .where((t) => t.row == row && t.column == column)
        .firstOrNull;
  }

  void _onDown(PointerDownEvent event) => setState(() {
    _first = _over = _at(event.localPosition);
    _swapping =
        HardwareKeyboard.instance.isAltPressed && widget.onSwapped != null;
  });

  void _onMove(PointerMoveEvent event) {
    final over = _at(event.localPosition);
    if (_first != null && over != _over) setState(() => _over = over);
  }

  void _onUp(PointerUpEvent event) {
    final (first, over, swapping) = (_first, _over, _swapping);
    _forget();
    if (first == null || over == null) return;
    int place(ToolDto t) => t.row * ToolPalette.maxAcross + t.column;
    if (swapping) {
      if (first != over) widget.onSwapped?.call(place(first), place(over));
      return;
    }
    if (over.ready) {
      widget.onSelected(over);
    } else if (over.code < 0) {
      // An empty cell: back to the arrow.
      final arrow = widget.tools.where((t) => t.code == arrowTool).firstOrNull;
      if (arrow != null) widget.onSelected(arrow);
    }
  }

  void _forget() => setState(() {
    _first = _over = null;
    _swapping = false;
  });

  @override
  Widget build(BuildContext context) {
    final (across, down) = _shown;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.end,
      mainAxisSize: MainAxisSize.min,
      children: [
        Listener(
          behavior: HitTestBehavior.opaque,
          onPointerDown: _onDown,
          onPointerMove: _onMove,
          onPointerUp: _onUp,
          onPointerCancel: (_) => _forget(),
          child: ClipRect(
            child: SizedBox(
              width: across * _width - ToolPalette._scale,
              height: down * _height - ToolPalette._scale,
              child: OverflowBox(
                alignment: Alignment.topLeft,
                minWidth: ToolPalette._imageWidth * ToolPalette._scale,
                maxWidth: ToolPalette._imageWidth * ToolPalette._scale,
                minHeight: ToolPalette._imageHeight * ToolPalette._scale,
                maxHeight: ToolPalette._imageHeight * ToolPalette._scale,
                child: Stack(
                  children: [
                    Image.asset(
                      'assets/tool_palette.png',
                      width: ToolPalette._imageWidth * ToolPalette._scale,
                      height: ToolPalette._imageHeight * ToolPalette._scale,
                      fit: BoxFit.fill,
                      filterQuality: FilterQuality.medium,
                    ),
                    for (final tool in widget.tools)
                      if (tool.row < down && tool.column < across) _cell(tool),
                  ],
                ),
              ),
            ),
          ),
        ),
        if (widget.onResized != null) _corner(across, down),
      ],
    );
  }

  /// "A poor person's grow box"
  Widget _corner(int across, int down) {
    return GestureDetector(
      key: const ValueKey('palette-corner'),
      onPanStart: (_) => setState(
        () => _pulled = Size(across * _width, down * _height),
      ),
      onPanUpdate: (details) => setState(() {
        final pulled = _pulled;
        if (pulled != null) _pulled = pulled + details.delta;
      }),
      onPanEnd: (_) {
        final (across, down) = _shown;
        setState(() => _pulled = null);
        widget.onResized?.call(across, down);
      },
      onPanCancel: () => setState(() => _pulled = null),
      child: const MouseRegion(
        cursor: SystemMouseCursors.resizeUpLeftDownRight,
        child: Icon(Icons.south_east, size: 14),
      ),
    );
  }

  Widget _cell(ToolDto tool) {
    final marked = _over;
    final isMarked = marked == null
        ? tool.code == widget.selected
        : tool == marked || _swapping && tool == _first;
    BoxDecoration? decoration;
    if (isMarked) {
      // Invert it, as the original does.
      decoration = const BoxDecoration(
        color: Colors.white,
        backgroundBlendMode: BlendMode.difference,
      );
    } else if (tool.code >= 0 && !tool.ready) {
      decoration = BoxDecoration(color: Colors.white.withValues(alpha: 0.7));
    }
    final hasMoved =
        tool.row != tool.pictureRow || tool.column != tool.pictureColumn;
    final cell = Stack(
      fit: StackFit.expand,
      children: [
        if (hasMoved) _Picture(tool, scale: ToolPalette._scale),
        DecoratedBox(decoration: decoration ?? const BoxDecoration()),
      ],
    );
    return Positioned(
      left: tool.column * _width,
      top: tool.row * _height,
      width: _width - ToolPalette._scale,
      height: _height - ToolPalette._scale,
      child: tool.code < 0
          ? cell
          : Tooltip(
              key: ValueKey('tool-${tool.code}'),
              message: tool.ready ? tool.name : '${tool.name} (not ready yet)',
              waitDuration: const Duration(milliseconds: 500),
              child: cell,
            ),
    );
  }
}

/// A small window for the palette, inside that of the score: it is moved by its title bar, and
/// has a box to close it.
class FloatingPalette extends StatefulWidget {
  final Offset place;
  final ValueChanged<Offset> onMoved;
  final VoidCallback onClosed;
  final Widget child;

  const FloatingPalette({
    super.key,
    required this.place,
    required this.onMoved,
    required this.onClosed,
    required this.child,
  });

  @override
  State<FloatingPalette> createState() => _FloatingPaletteState();
}

class _FloatingPaletteState extends State<FloatingPalette> {
  static const double _barHeight = 14;
  late Offset _place = widget.place;

  Widget _bar() {
    return GestureDetector(
      key: const ValueKey('palette-bar'),
      behavior: HitTestBehavior.opaque,
      onPanUpdate: (details) => setState(() => _place += details.delta),
      onPanEnd: (_) => widget.onMoved(_place),
      child: SizedBox(
        height: _barHeight,
        child: Row(
          children: [
            Tooltip(
              message: 'Hide Palette',
              child: GestureDetector(
                key: const ValueKey('palette-close'),
                behavior: HitTestBehavior.opaque,
                onTap: widget.onClosed,
                child: Container(
                  width: 9,
                  height: 9,
                  margin: const EdgeInsets.symmetric(horizontal: 4),
                  decoration: BoxDecoration(border: Border.all()),
                ),
              ),
            ),
            const Expanded(child: CustomPaint(painter: _BarPainter())),
            const SizedBox(width: 4),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, room) {
        // Its title bar has to stay where it can be reached.
        _place = Offset(
          _place.dx.clamp(0, math.max(0, room.maxWidth - 40)),
          _place.dy.clamp(0, math.max(0, room.maxHeight - 2 * _barHeight)),
        );
        return Stack(
          children: [
            Positioned(
              left: _place.dx,
              top: _place.dy,
              child: Container(
                decoration: BoxDecoration(
                  color: Colors.white,
                  border: Border.all(),
                  boxShadow: const [
                    BoxShadow(offset: Offset(1, 1), color: Colors.black54),
                  ],
                ),
                child: IntrinsicWidth(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      _bar(),
                      Container(
                        decoration: const BoxDecoration(
                          border: Border(top: BorderSide()),
                        ),
                        padding: const EdgeInsets.fromLTRB(5, 5, 5, 0),
                        child: widget.child,
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

/// The lines in the title bar of a small window
class _BarPainter extends CustomPainter {
  const _BarPainter();

  @override
  void paint(Canvas canvas, Size size) {
    for (var y = 3.5; y < size.height - 2; y += 2) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), Paint());
    }
  }

  @override
  bool shouldRepaint(_BarPainter old) => false;
}

/// One cell of the picture of the palette
class _Picture extends StatelessWidget {
  final ToolDto tool;
  final double scale;

  const _Picture(this.tool, {required this.scale});

  @override
  Widget build(BuildContext context) {
    return Stack(
      clipBehavior: Clip.hardEdge,
      children: [
        Positioned(
          left: -tool.pictureColumn * ToolPalette._cellWidth * scale,
          top: -tool.pictureRow * ToolPalette._cellHeight * scale,
          width: ToolPalette._imageWidth * scale,
          height: ToolPalette._imageHeight * scale,
          child: Image.asset(
            'assets/tool_palette.png',
            fit: BoxFit.fill,
            filterQuality: FilterQuality.medium,
          ),
        ),
      ],
    );
  }
}

/// The picture of one tool, from the palette.
class ToolPicture extends StatelessWidget {
  final ToolDto tool;
  final bool selected;
  final VoidCallback onTap;

  const ToolPicture({
    super.key,
    required this.tool,
    required this.selected,
    required this.onTap,
  });

  static const double _scale = 2;
  static const double _width = (ToolPalette._cellWidth - 1) * _scale;
  static const double _height = (ToolPalette._cellHeight - 1) * _scale;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tool.name,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Container(
          width: _width,
          height: _height,
          clipBehavior: Clip.hardEdge,
          decoration: const BoxDecoration(),
          foregroundDecoration: selected
              ? const BoxDecoration(
                  color: Colors.white,
                  backgroundBlendMode: BlendMode.difference,
                )
              : null,
          child: _Picture(tool, scale: _scale),
        ),
      ),
    );
  }
}
