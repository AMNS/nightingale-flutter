import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:flutter/services.dart' show Uint8List;
import 'package:material_ui/material_ui.dart';

/// Whether there are samples, comparisons with the original and shortcuts beside the palette.
/// Builds for others don't have them, and look as much like the original as they can.
/// `--dart-define=DEVELOPER=true` or `false` chooses.
const bool developerMode = bool.fromEnvironment(
  'DEVELOPER',
  defaultValue: !kReleaseMode,
);

/// Black on white and gray, like the original's windows and dialogs
ThemeData plainTheme() {
  const line = BorderSide();
  const corners = RoundedRectangleBorder(
    borderRadius: BorderRadius.all(Radius.circular(4)),
  );
  return ThemeData(
    useMaterial3: true,
    colorScheme: const ColorScheme.light(
      primary: Color(0xFF202020),
      onPrimary: Colors.white,
      primaryContainer: Color(0xFFD0D0D0),
      onPrimaryContainer: Colors.black,
      secondaryContainer: Color(0xFFD0D0D0),
      onSecondaryContainer: Colors.black,
      surface: Colors.white,
      onSurface: Colors.black,
      surfaceContainerLow: Color(0xFFEEEEEE),
      surfaceContainer: Color(0xFFEEEEEE),
      surfaceContainerHigh: Color(0xFFEEEEEE),
      surfaceTint: Colors.transparent,
      outline: Color(0xFF808080),
      outlineVariant: Color(0xFFA0A0A0),
    ),
    visualDensity: VisualDensity.compact,
    splashFactory: NoSplash.splashFactory,
    dialogTheme: const DialogThemeData(
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.all(Radius.circular(6)),
        side: line,
      ),
      titleTextStyle: TextStyle(
        fontSize: 15,
        fontWeight: FontWeight.bold,
        color: Colors.black,
      ),
    ),
    // Not those of the menus
    menuButtonTheme: const MenuButtonThemeData(
      style: ButtonStyle(
        shape: WidgetStatePropertyAll(RoundedRectangleBorder()),
        side: WidgetStatePropertyAll(BorderSide.none),
      ),
    ),
    textButtonTheme: const TextButtonThemeData(
      style: ButtonStyle(
        shape: WidgetStatePropertyAll(corners),
        side: WidgetStatePropertyAll(line),
      ),
    ),
  );
}

/// What is behind the paper: `paperBack`, the first of the original's patterns, in the blue of
/// QuickDraw.
class PaperBack extends StatefulWidget {
  final Widget child;

  const PaperBack({super.key, required this.child});

  @override
  State<PaperBack> createState() => _PaperBackState();
}

class _PaperBackState extends State<PaperBack> {
  /// 'PAT#' 128
  static const _rows = [0xAA, 0, 0x80, 0, 0x80, 0, 0x80, 0];
  static const _blue = [0, 0, 0xD4];
  ui.Image? _cell;

  @override
  void initState() {
    super.initState();
    final pixels = Uint8List.fromList([
      for (final row in _rows)
        for (var bit = 7; bit >= 0; bit--) ...[
          if (row >> bit & 1 == 1) ..._blue else ...[255, 255, 255],
          255,
        ],
    ]);
    ui.decodeImageFromPixels(pixels, 8, 8, ui.PixelFormat.rgba8888, (cell) {
      if (mounted) {
        setState(() => _cell = cell);
      } else {
        cell.dispose();
      }
    });
  }

  @override
  void dispose() {
    _cell?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      CustomPaint(painter: _PatternPainter(_cell), child: widget.child);
}

class _PatternPainter extends CustomPainter {
  final ui.Image? cell;

  const _PatternPainter(this.cell);

  @override
  void paint(Canvas canvas, Size size) {
    final cell = this.cell;
    final paint = Paint()..color = Colors.white;
    if (cell != null) {
      paint.shader = ImageShader(
        cell,
        TileMode.repeated,
        TileMode.repeated,
        Matrix4.identity().storage,
        filterQuality: FilterQuality.none,
      );
    }
    canvas.drawRect(Offset.zero & size, paint);
  }

  @override
  bool shouldRepaint(_PatternPainter old) => cell != old.cell;
}
