import 'package:flutter/foundation.dart' show kIsWeb, kReleaseMode;
import 'package:material_ui/material_ui.dart';

import 'system.dart';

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
    fontFamily: kIsWeb ? webFont : null,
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

/// What is behind the paper. The original's `paperBack` has dots 8 apart in the blue of
/// QuickDraw; these are fine lines in their places.
class PaperBack extends StatelessWidget {
  final Widget child;

  const PaperBack({super.key, required this.child});

  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: _GridPainter(1 / MediaQuery.devicePixelRatioOf(context)),
    child: child,
  );
}

class _GridPainter extends CustomPainter {
  static const _apart = 8.0;

  /// The width of a line: one of the screen's pixels
  final double width;

  const _GridPainter(this.width);

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Offset.zero & size, Paint()..color = Colors.white);
    final line = Paint()
      ..color = const Color(0xFFB2B2F2)
      ..isAntiAlias = false;
    for (var x = 0.0; x < size.width; x += _apart) {
      canvas.drawRect(Rect.fromLTWH(x, 0, width, size.height), line);
    }
    for (var y = 0.0; y < size.height; y += _apart) {
      canvas.drawRect(Rect.fromLTWH(0, y, size.width, width), line);
    }
  }

  @override
  bool shouldRepaint(_GridPainter old) => width != old.width;
}
