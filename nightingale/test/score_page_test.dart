// Clicks must land on what is drawn under them, at any zoom. No Rust bridge calls.

import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/score_page.dart';

const _dpi = 144.0;
const _pageSize = Size(120, 100); // points

/// A white page with a black square on it, centered at [mark].
Future<ui.Image> _pageWithMark(Offset mark) {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder)..scale(_dpi / 72);
  canvas.drawRect(Offset.zero & _pageSize, Paint()..color = Colors.white);
  canvas.drawRect(Rect.fromCenter(center: mark, width: 6, height: 6), Paint());
  final size = _pageSize * (_dpi / 72);
  return recorder.endRecording().toImage(size.width.round(), size.height.round());
}

/// Center of the dark pixels on the screen, from the corner of the page.
Future<Offset> _findMark(WidgetTester tester, Finder boundary) async {
  final render = tester.renderObject<RenderRepaintBoundary>(boundary);
  final image = await render.toImage();
  final bytes = (await image.toByteData())!;
  var sum = Offset.zero;
  var count = 0;
  for (var y = 0; y < image.height; y++) {
    for (var x = 0; x < image.width; x++) {
      if (bytes.getUint8((y * image.width + x) * 4) < 100) {
        sum += Offset(x + 0.5, y + 0.5);
        count++;
      }
    }
  }
  image.dispose();
  expect(count, greaterThan(0), reason: 'the mark is on the screen');
  return sum / count.toDouble();
}

void main() {
  test('a place past the edge is on the page that is there', () {
    (int, Offset) under(int page, Offset at, {int columns = 2}) =>
        pageUnder(page, at, size: _pageSize, gap: 10, columns: columns, count: 5);
    expect(under(0, const Offset(60, 50)), (0, const Offset(60, 50)));
    expect(under(0, const Offset(150, 50)), (1, const Offset(20, 50)));
    expect(under(1, const Offset(-30, 120)), (2, const Offset(100, 10)));
    expect(under(3, const Offset(10, -60)), (1, const Offset(10, 50)));
    // One column of them
    expect(under(0, const Offset(60, 120), columns: 1), (1, const Offset(60, 10)));
    // There is none.
    expect(under(1, const Offset(150, 50)), (1, const Offset(150, 50)));
    expect(under(3, const Offset(10, 120)), (3, const Offset(10, 120)));
    expect(under(0, const Offset(-5, 50)), (0, const Offset(-5, 50)));
  });

  for (final zoom in [0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 4.0]) {
    testWidgets('a click lands on what is under it at $zoom', (tester) async {
      const mark = Offset(30, 25);
      final downs = <Offset>[];
      await tester.runAsync(() async {
        final image = await _pageWithMark(mark);
        await tester.pumpWidget(
          MaterialApp(
            home: Align(
              alignment: Alignment.topLeft,
              child: RepaintBoundary(
                key: const ValueKey('boundary'),
                child: ScorePage(
                  image: image,
                  pageSize: _pageSize,
                  zoom: zoom,
                  onDown: downs.add,
                ),
              ),
            ),
          ),
        );
        final boundary = find.byKey(const ValueKey('boundary'));
        expect(tester.getSize(boundary), _pageSize * zoom);
        final seen = await _findMark(tester, boundary);
        await tester.tapAt(tester.getTopLeft(boundary) + seen);
      });
      expect(downs, hasLength(1));
      expect((downs.single - mark).distance, lessThan(1), reason: '$downs');
    });
  }

  testWidgets('the insertion point is a thin line at its place', (tester) async {
    await tester.runAsync(() async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: ValueKey('boundary'),
              child: ScorePage(
                image: null,
                pageSize: _pageSize,
                zoom: 2,
                caret: Rect.fromLTRB(30, 10, 31, 40),
              ),
            ),
          ),
        ),
      );
      final seen = await _findMark(tester, find.byKey(const ValueKey('boundary')));
      expect((seen - const Offset(60.5, 50)).distance, lessThan(1));
    });
  });

  testWidgets('what is being played is shown inverted', (tester) async {
    await tester.runAsync(() async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: ValueKey('boundary'),
              child: ScorePage(
                image: null,
                pageSize: _pageSize,
                zoom: 2,
                playing: Rect.fromLTRB(20, 10, 30, 40),
              ),
            ),
          ),
        ),
      );
      final seen = await _findMark(tester, find.byKey(const ValueKey('boundary')));
      expect((seen - const Offset(50, 50)).distance, lessThan(1));
    });
  });

  testWidgets('where a note would go, with its accidental', (tester) async {
    Future<int> dark(EntryMark mark) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: const ValueKey('boundary'),
              child: ScorePage(
                image: null,
                pageSize: _pageSize,
                zoom: 2,
                mark: mark,
                lines: const [Offset(100, 80), Offset(110, 80)],
                handles: const [Offset(100, 90)],
              ),
            ),
          ),
        ),
      );
      final page = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(const ValueKey('boundary')),
      );
      final bytes = (await (await page.toImage()).toByteData())!;
      var count = 0;
      for (var i = 0; i < bytes.lengthInBytes; i += 4) {
        if (bytes.getUint8(i) < 100) count++;
      }
      return count;
    }

    EntryMark mark(int accidental) => EntryMark(
      bar: const Rect.fromLTRB(30, 20, 40, 22),
      ledgerLines: const [16, 12],
      ledgerLength: 14,
      staffMiddle: 40,
      accidental: accidental,
    );
    await tester.runAsync(() async {
      final plain = await dark(mark(0));
      expect(plain, greaterThan(80));
      // The box around it alone is 14 by 19.
      expect(await dark(mark(4)), greaterThan(plain + 50));
    });
  });
}
