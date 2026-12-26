// The questions asked before transposing, and about redundant accidentals. No Rust bridge
// calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/pitch_dialogs.dart';

void main() {
  /// Show a dialog, do something in it, and give what it returns.
  Future<T?> answer<T>(
    WidgetTester tester,
    Future<T?> Function(BuildContext) ask,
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
    final result = ask(context);
    await tester.pumpAndSettle();
    await act();
    await tester.pumpAndSettle();
    return result;
  }

  testWidgets('an interval down, with octaves', (tester) async {
    final choice = await answer(
      tester,
      (c) => askTranspose(
        c,
        diatonic: false,
        last: const TransposeChoice(up: false, octaves: 1),
      ),
      () async {
        expect(find.text('= -12 semitones'), findsOneWidget);
        await tester.tap(find.byKey(const ValueKey('interval')));
        await tester.pumpAndSettle();
        await tester.tap(find.text('min 3rd').last);
        await tester.pumpAndSettle();
        expect(find.text('= -15 semitones'), findsOneWidget);
        await tester.tap(find.byType(Checkbox));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice!.up, isFalse);
    expect(choice.octaves, 1);
    expect(chromaticIntervals[choice.interval].steps, 2);
    expect(choice.slashes, isTrue);
  });

  testWidgets('steps within the key', (tester) async {
    final choice = await answer(
      tester,
      (c) => askTranspose(
        c,
        diatonic: true,
        last: const TransposeChoice(interval: 4),
      ),
      () async {
        expect(find.text('5th'), findsOneWidget);
        expect(find.textContaining('semitones'), findsNothing);
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice!.up, isTrue);
    expect(choice.interval, 4);
  });

  testWidgets('which accidentals', (tester) async {
    expect(
      await answer(
        tester,
        askDeleteRedundant,
        () => tester.tap(find.text('Delete only soft')),
      ),
      isTrue,
    );
    expect(
      await answer(
        tester,
        askAddRedundant,
        () => tester.tap(find.text('Add all but naturals')),
      ),
      isFalse,
    );
    expect(
      await answer(tester, askAddRedundant, () => tester.tap(find.text('Cancel'))),
      isNull,
    );
  });

  testWidgets('the arrow keys change one menu, then the other', (tester) async {
    Future<TransposeChoice?> with_(
      List<LogicalKeyboardKey> keys, {
      required bool diatonic,
    }) => answer(
      tester,
      (c) => askTranspose(
        c,
        diatonic: diatonic,
        last: const TransposeChoice(interval: 2),
      ),
      () async {
        for (final key in keys) {
          await tester.sendKeyEvent(key);
          await tester.pump();
        }
        await tester.tap(find.text('OK'));
      },
    );
    const down = LogicalKeyboardKey.arrowDown;
    const up = LogicalKeyboardKey.arrowUp;
    // The first only says which.
    final first = await with_([down, down, up, up], diatonic: true);
    expect(first!.interval, 1);
    final last = await with_([LogicalKeyboardKey.arrowLeft, ...List.filled(20, down)], diatonic: false);
    expect((last!.interval, last.octaves > 0), (2, true));
    final least = await with_([LogicalKeyboardKey.arrowRight, up, up, up], diatonic: false);
    expect(least!.interval, 0);
  });

  testWidgets('a menu of octaves', (tester) async {
    final choice = await answer(
      tester,
      (c) => askTranspose(c, diatonic: false, last: const TransposeChoice(interval: 1)),
      () async {
        await tester.tap(find.byKey(const ValueKey('octaves')));
        await tester.pumpAndSettle();
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice!.interval, 1);
  });
}
