// The question asked before entering a chord frame. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/chord_frame_dialog.dart';

void main() {
  test('shapes and their texts', () {
    for (final text in ['x32010', '133211 b1', '0003', 'x 10 12 12 11 10 b10']) {
      expect('${ChordShape.parse(text)}', text);
    }
    expect('${ChordShape.parse(' X 3 2 0 1 0')}', 'x32010');
    // As in chord_frame.rs
    for (final text in [
      '', 'A', '32', '0232100', 'xxxxxx', 'x3201é', 'x32010 b', '150000', //
      '25 25 25', 'x32010 b0', 'x32010 b2', '101xxx b1',
    ]) {
      expect(ChordShape.parse(text), isNull, reason: text);
    }
  });

  test('shapes move on the neck', () {
    final e = ChordShape.parse('022100')!;
    expect('${e.move(2)}', '044300');
    expect(e.move(-1), isNull);
    final f = ChordShape.parse('133211 b1')!;
    expect('${f.move(4)}', '577655 b5');
    expect(f.move(4)!.first, 5);
    expect('${f.move(9)}', '10 12 12 11 10 10 b10');
    expect(f.move(22), isNull);
    // A barre goes when nothing holds it.
    expect('${f.press(0, 1)}', '033211 b1');
    expect('${f.open(5).open(4).open(0)}', '033200');
    expect('${f.resize(4)}', '3211 b1');
    expect('${f.resize(4).resize(6)}', 'xx3211 b1');
  });

  /// Show the dialog, do something in it, and give what it returns.
  Future<String?> answer(
    WidgetTester tester,
    String last,
    Future<void> Function() act,
  ) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (c) {
            context = c;
            return const SizedBox();
          },
        ),
      ),
    );
    final result = askChordFrame(context, last);
    await tester.pumpAndSettle();
    await act();
    await tester.pumpAndSettle();
    return result;
  }

  Future<void> ok(WidgetTester tester) async {
    await tester.pump();
    await tester.tap(find.text('OK'));
  }

  testWidgets('strings and frets can be clicked', (tester) async {
    /// From the lowest string on, counting from 0. Row 0 is above the frets.
    Future<void> press(int string, int row) async {
      final board = tester.getTopLeft(find.byKey(const ValueKey('fretboard')));
      final y = row == 0 ? 15.0 : 30 + 34 * (row - 0.5);
      await tester.tapAt(board + Offset(20 + 28.0 * string, y));
      await tester.pump();
    }

    final text = await answer(tester, 'x32010', () async {
      // To A minor: a finger away, two others, and one that wasn't played, open.
      await press(1, 3);
      await press(3, 2);
      await press(0, 0);
      await ok(tester);
    });
    expect(text, '002210');
  });

  testWidgets('it all fits on a phone', (tester) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final text = await answer(tester, 'x32010', () => ok(tester));
    expect(text, 'x32010');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a barre can go up the neck', (tester) async {
    final text = await answer(tester, '133211', () async {
      await tester.tap(find.byKey(const ValueKey('Barre')));
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('up')));
      await ok(tester);
    });
    expect(text, '244322 b2');
  });

  testWidgets('it can be typed, if it makes sense', (tester) async {
    final field = find.byKey(const ValueKey('frets'));
    final text = await answer(tester, 'x32010', () async {
      await tester.enterText(field, 'x3');
      await tester.pump();
      final button = find.widgetWithText(TextButton, 'OK');
      expect(tester.widget<TextButton>(button).onPressed, isNull);
      await tester.enterText(field, '0003');
      await tester.pump();
      expect(find.text('4 strings'), findsOneWidget);
      await ok(tester);
    });
    expect(text, '0003');

    final none = await answer(
      tester,
      'x32010',
      () => tester.tap(find.text('Cancel')),
    );
    expect(none, isNull);
  });

  testWidgets('there are common chords to choose from', (tester) async {
    final text = await answer(tester, 'x32010', () async {
      await tester.tap(find.byKey(const ValueKey('common')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('E7').last);
      await tester.pumpAndSettle();
      await ok(tester);
    });
    expect(text, '020100');
  });

  testWidgets('fewer strings, and Enter', (tester) async {
    final field = find.byKey(const ValueKey('frets'));
    final text = await answer(tester, 'x32010', () async {
      await tester.tap(find.byKey(const ValueKey('strings')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('4 strings').last);
      await tester.pumpAndSettle();
      await tester.enterText(field, 'x');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(field, findsOneWidget, reason: 'that is no frame');
      await tester.enterText(field, '2010');
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
    });
    expect(text, '2010');
  });
}
