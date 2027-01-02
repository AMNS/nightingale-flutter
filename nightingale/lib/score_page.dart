import 'dart:async' show Timer;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show ValueListenable, listEquals;
import 'package:flutter/gestures.dart' show PointerEvent, PointerHoverEvent, kPrimaryButton;
import 'package:material_ui/material_ui.dart';

/// A mouse cursor that is drawn, since Flutter has no way to give the system one.
class DrawnCursor {
  /// Row of 16-pixel cells.
  final ui.Image cells;
  final int cell;

  /// The pixel in the cell that is at the mouse position.
  final Offset hotSpot;

  const DrawnCursor({
    required this.cells,
    required this.cell,
    required this.hotSpot,
  });

  static const double size = 16;

  /// Draw it the same size at any zoom, like a system cursor.
  void paint(Canvas canvas, Offset at) {
    canvas.drawImageRect(
      cells,
      Rect.fromLTWH(cell * size, 0, size, size),
      (at - hotSpot) & const Size.square(size),
      Paint()..filterQuality = FilterQuality.none,
    );
  }
}

/// Where a note being entered would go, as the original shows it. In points on the
/// page, like all positions here.
class EntryMark {
  /// Shown inverted, across the line or space.
  final Rect bar;

  /// Heights of the ledger lines.
  final List<double> ledgerLines;
  final double ledgerLength;

  /// Middle of the staff, where the accidental is shown.
  final double staffMiddle;

  /// Accidental code, 0 for none.
  final int accidental;

  const EntryMark({
    required this.bar,
    required this.ledgerLines,
    required this.ledgerLength,
    required this.staffMiddle,
    required this.accidental,
  });
}

/// What a symbol is attached to: a dotted line through the system, thicker at the staff that the
/// symbol belongs to. In points on the page.
typedef AttachMark = ({
  double x,
  double top,
  double bottom,
  double staffTop,
  double staffBottom,
});

/// A tie or slur being drawn. In points on the page.
class SlurMark {
  final Offset from;
  final Offset to;
  final bool curvesUp;

  const SlurMark({
    required this.from,
    required this.to,
    required this.curvesUp,
  });
}

/// A hairpin being drawn. In points on the page.
class HairpinMark {
  final Offset from;
  final double toX;

  /// Whether the wide end is where the mouse is now.
  final bool opensAtEnd;

  const HairpinMark({
    required this.from,
    required this.toX,
    required this.opensAtEnd,
  });
}

/// What is under a place that can be past the edges of its page: the page there, and where on that. All of
/// it is in points. If there is no other page, it is on its own.
(int, Offset) pageUnder(
  int page,
  Offset at, {
  required Size size,
  required double gap,
  required int columns,
  required int count,
}) {
  final across = (at.dx / (size.width + gap)).floor();
  final down = (at.dy / (size.height + gap)).floor();
  final column = page % columns + across;
  final other = page + down * columns + across;
  if (column < 0 || column >= columns || other < 0 || other >= count) return (page, at);
  return (other, at - Offset(across * (size.width + gap), down * (size.height + gap)));
}

/// One page of a score. Tells where on the page the mouse is, in points from the
/// top left corner, whatever the zoom.
class ScorePage extends StatefulWidget {
  /// The page as drawn, at any resolution; null while there is none yet.
  final ui.Image? image;

  /// In points.
  final Size pageSize;

  /// Screen pixels per point.
  final double zoom;

  /// Where what is selected is, and what the mouse is passing over to select it.
  final List<Rect> selection;
  final Rect? wipe;

  /// The notes that are being played.
  final Rect? playing;

  /// Where the insertion point is, when nothing is selected.
  final Rect? caret;
  final EntryMark? mark;
  final SlurMark? slur;
  final HairpinMark? hairpin;

  /// A line being drawn, from point to point.
  final List<Offset> lines;

  /// The handles of what is being shaped.
  final List<Offset> handles;

  final List<AttachMark> attached;

  /// The cursor over the page, or null for the system's arrow.
  final DrawnCursor? cursor;

  final ValueChanged<Offset>? onDown;
  final ValueChanged<Offset>? onMove;
  final ValueChanged<Offset>? onUp;
  final VoidCallback? onCancel;

  const ScorePage({
    super.key,
    required this.image,
    required this.pageSize,
    required this.zoom,
    this.selection = const [],
    this.wipe,
    this.playing,
    this.caret,
    this.mark,
    this.slur,
    this.hairpin,
    this.lines = const [],
    this.handles = const [],
    this.attached = const [],
    this.cursor,
    this.onDown,
    this.onMove,
    this.onUp,
    this.onCancel,
  });

  @override
  State<ScorePage> createState() => _ScorePageState();
}

class _ScorePageState extends State<ScorePage> {
  /// Where the mouse is, in screen pixels, if it is over the page.
  final ValueNotifier<Offset?> _mouse = ValueNotifier(null);

  /// The insertion point blinks: `MEIdleCaret`.
  final ValueNotifier<bool> _caretOn = ValueNotifier(true);
  Timer? _blinking;

  /// The Mac's usual `GetCaretTime`: 32 ticks
  static const _caretTime = Duration(milliseconds: 533);

  @override
  void initState() {
    super.initState();
    _blink();
  }

  @override
  void didUpdateWidget(ScorePage old) {
    super.didUpdateWidget(old);
    if (widget.caret != old.caret) _blink();
  }

  /// Show the insertion point at once wherever it is now, and blink from then on.
  void _blink() {
    _blinking?.cancel();
    _caretOn.value = true;
    _blinking = widget.caret == null
        ? null
        : Timer.periodic(_caretTime, (_) => _caretOn.value = !_caretOn.value);
  }

  @override
  void dispose() {
    _blinking?.cancel();
    _caretOn.dispose();
    _mouse.dispose();
    super.dispose();
  }

  void _hover(PointerHoverEvent event) => _mouse.value = _local(event);

  /// Where on the page an event is. While the button is down, `event.localPosition` doesn't
  /// know that the page has been scrolled.
  Offset _local(PointerEvent event) {
    final box = mounted ? context.findRenderObject() : null;
    return box is RenderBox && box.attached
        ? box.globalToLocal(event.position)
        : event.localPosition;
  }

  @override
  Widget build(BuildContext context) {
    final width = widget.pageSize.width * widget.zoom;
    final height = widget.pageSize.height * widget.zoom;
    Offset toPage(Offset local) => local / widget.zoom;
    return MouseRegion(
      cursor: widget.cursor == null
          ? SystemMouseCursors.basic
          : SystemMouseCursors.none,
      onHover: _hover,
      onExit: (_) => _mouse.value = null,
      child: Listener(
        onPointerDown: (event) {
          _mouse.value = _local(event);
          if (event.buttons == kPrimaryButton) {
            widget.onDown?.call(toPage(_local(event)));
          }
        },
        onPointerMove: (event) {
          _mouse.value = _local(event);
          widget.onMove?.call(toPage(_local(event)));
        },
        onPointerUp: (event) => widget.onUp?.call(toPage(_local(event))),
        onPointerCancel: (_) => widget.onCancel?.call(),
        child: Container(
          width: width,
          height: height,
          color: Colors.white,
          child: CustomPaint(
            foregroundPainter: _OverlayPainter(
              zoom: widget.zoom,
              selection: widget.selection,
              wipe: widget.wipe,
              playing: widget.playing,
              caret: widget.caret,
              mark: widget.mark,
              slur: widget.slur,
              hairpin: widget.hairpin,
              lines: widget.lines,
              handles: widget.handles,
              attached: widget.attached,
              cursor: widget.cursor,
              mouse: _mouse,
              caretOn: _caretOn,
            ),
            child: RawImage(
              image: widget.image,
              width: width,
              height: height,
              // Without this, an image is never drawn larger than it is.
              fit: BoxFit.fill,
              filterQuality: FilterQuality.medium,
            ),
          ),
        ),
      ),
    );
  }
}

/// The selection, the feedback for a note being entered, and the cursor.
class _OverlayPainter extends CustomPainter {
  final double zoom;
  final List<Rect> selection;
  final Rect? wipe;
  final Rect? playing;
  final Rect? caret;
  final EntryMark? mark;
  final SlurMark? slur;
  final HairpinMark? hairpin;
  final List<Offset> lines;
  final List<Offset> handles;
  final List<AttachMark> attached;
  final DrawnCursor? cursor;
  final ValueListenable<Offset?> mouse;
  final ValueListenable<bool> caretOn;

  _OverlayPainter({
    required this.zoom,
    required this.selection,
    required this.wipe,
    required this.playing,
    required this.caret,
    required this.mark,
    required this.slur,
    required this.hairpin,
    required this.lines,
    required this.handles,
    required this.attached,
    required this.cursor,
    required this.mouse,
    required this.caretOn,
  }) : super(repaint: Listenable.merge([mouse, caretOn]));

  static final Paint _invert = Paint()
    ..color = Colors.white
    ..blendMode = BlendMode.difference;

  // Briard's characters for accidental codes 1 to 5
  static const _accidentals = ['\u222B', 'b', 'n', '#', '\u2039'];

  Rect _onScreen(Rect r) =>
      Rect.fromPoints(r.topLeft * zoom, r.bottomRight * zoom);

  @override
  void paint(Canvas canvas, Size size) {
    for (final s in selection) {
      canvas.drawRect(_onScreen(s).inflate(1), _invert);
    }
    for (final over in [wipe, playing]) {
      if (over != null) canvas.drawRect(_onScreen(over), _invert);
    }
    final point = caret;
    if (point != null && caretOn.value) {
      // One screen pixel wide at any zoom.
      final line = _onScreen(point);
      canvas.drawRect(
        Rect.fromLTWH(line.left.roundToDouble(), line.top, 1, line.height),
        Paint(),
      );
    }
    final m = mark;
    if (m != null) _paintMark(canvas, m);
    final curve = slur;
    if (curve != null) _paintSlur(canvas, curve);
    final wedge = hairpin;
    if (wedge != null) _paintHairpin(canvas, wedge);
    for (var i = 1; i < lines.length; i++) {
      canvas.drawLine(
        lines[i - 1] * zoom,
        lines[i] * zoom,
        Paint()..strokeWidth = 1,
      );
    }
    for (final a in attached) {
      _paintAttached(canvas, a);
    }
    for (final h in handles) {
      // The original's are four pixels wide.
      canvas.drawRect(
        Rect.fromCenter(center: h * zoom, width: 5, height: 5),
        Paint(),
      );
    }
    final at = mouse.value;
    if (at != null) cursor?.paint(canvas, at);
  }

  /// `InvertSymbolHilite`, with every other screen pixel, at any zoom
  void _paintAttached(Canvas canvas, AttachMark a) {
    final x = (a.x * zoom).roundToDouble();
    void dots(double top, double bottom, double left, double width) {
      for (var y = (top * zoom).roundToDouble(); y < bottom * zoom; y += 2) {
        canvas.drawRect(Rect.fromLTWH(left, y, width, 1), _invert);
      }
    }

    if (a.staffBottom <= a.staffTop) return dots(a.top, a.bottom, x + 1, 1);
    dots(a.top, a.staffTop, x + 1, 1);
    dots(a.staffTop, a.staffBottom, x, 3);
    dots(a.staffBottom, a.bottom, x + 1, 1);
  }

  void _paintSlur(Canvas canvas, SlurMark s) {
    final (from, to) = (s.from * zoom, s.to * zoom);
    final along = to - from;
    final height = (along.distance / 6).clamp(6.0, 40.0);
    final out = Offset(0, s.curvesUp ? -height : height);
    final (c0, c1) = (from + along / 4 + out, to - along / 4 + out);
    canvas.drawPath(
      Path()
        ..moveTo(from.dx, from.dy)
        ..cubicTo(c0.dx, c0.dy, c1.dx, c1.dy, to.dx, to.dy),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5,
    );
  }

  void _paintHairpin(Canvas canvas, HairpinMark h) {
    final (from, to) = (h.from * zoom, Offset(h.toX, h.from.dy) * zoom);
    final (point, mouth) = h.opensAtEnd ? (from, to) : (to, from);
    // About the usual width on a staff of the usual size.
    final half = Offset(0, 3.5 * zoom);
    final line = Paint()..strokeWidth = 1;
    canvas.drawLine(point, mouth - half, line);
    canvas.drawLine(point, mouth + half, line);
  }

  void _paintMark(Canvas canvas, EntryMark m) {
    final bar = _onScreen(m.bar);
    final line = Paint()..strokeWidth = 1;
    final half = m.ledgerLength * zoom / 2;
    for (final y in m.ledgerLines) {
      canvas.drawLine(
        Offset(bar.center.dx - half, y * zoom),
        Offset(bar.center.dx + half, y * zoom),
        line,
      );
    }
    canvas.drawRect(bar, _invert);

    // The accidental, in a box beside the bar. Sizes are the original's, in screen
    // pixels at any zoom.
    if (m.accidental < 1 || m.accidental > _accidentals.length) return;
    final base = m.staffMiddle * zoom;
    final box = Rect.fromLTRB(
      bar.left - 16,
      base - 11,
      bar.left - 2,
      base + 8,
    );
    canvas.drawRect(box, Paint()..color = Colors.white);
    canvas.drawRect(box, Paint()..style = PaintingStyle.stroke);
    final text = TextPainter(
      text: TextSpan(
        text: _accidentals[m.accidental - 1],
        style: const TextStyle(
          fontFamily: 'Briard',
          fontSize: 18,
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
      Offset(box.center.dx - text.width / 2, base - baseline),
    );
    text.dispose();
  }

  @override
  bool shouldRepaint(_OverlayPainter old) =>
      zoom != old.zoom ||
      !listEquals(selection, old.selection) ||
      wipe != old.wipe ||
      playing != old.playing ||
      caret != old.caret ||
      mark != old.mark ||
      slur != old.slur ||
      hairpin != old.hairpin ||
      !listEquals(lines, old.lines) ||
      !listEquals(handles, old.handles) ||
      !listEquals(attached, old.attached) ||
      cursor != old.cursor;
}
