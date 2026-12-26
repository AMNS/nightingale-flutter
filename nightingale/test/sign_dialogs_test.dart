// The questions asked before entering signatures and bars. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/sign_dialogs.dart';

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

  testWidgets('arrows add sharps and flats', (tester) async {
    final flats = await answer(
      tester,
      (c) => askKeySig(c, allStaves: true),
      () async {
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.tap(find.byKey(const ValueKey('key-down')));
        await tester.pump();
        expect(find.text('2 flats'), findsOneWidget);
        await tester.tap(find.text('On this staff'));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(flats, (sharps: -2, allStaves: false));

    final none = await answer(
      tester,
      (c) => askKeySig(c, allStaves: true),
      () => tester.tap(find.text('Cancel')),
    );
    expect(none, isNull);
  });

  testWidgets('C is only for 4 beats', (tester) async {
    const last = (kind: 2, numerator: 4, denominator: 4, allStaves: true);
    final choice = await answer(
      tester,
      (c) => askTimeSig(c, last),
      () async {
        await tester.tap(find.byKey(const ValueKey('numerator-down')));
        await tester.tap(find.byKey(const ValueKey('denominator-up')));
        await tester.pump();
        expect(find.text('3/8'), findsOneWidget);
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice, (kind: 1, numerator: 3, denominator: 8, allStaves: true));
  });

  testWidgets('a double bar need not be a barline', (tester) async {
    final choice = await answer(
      tester,
      (c) => askBarline(c, barline: true),
      () async {
        await tester.tap(find.text('Not barline'));
        await tester.tap(find.byType(CheckboxListTile));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice, (barline: false, always: true));
  });

  testWidgets('tremolo slashes are 1 to 6', (tester) async {
    final slashes = await answer(
      tester,
      (c) => askSlashes(c, 2),
      () async {
        await tester.tap(find.text('3'));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(slashes, 3);
  });

  testWidgets('a meter with only its top number, to the limits', (tester) async {
    const last = (kind: 1, numerator: 98, denominator: 32, allStaves: true);
    final choice = await answer(tester, (c) => askTimeSig(c, last), () async {
      for (final name in ['numerator-up', 'numerator-up', 'denominator-up', 'denominator-up']) {
        await tester.tap(find.byKey(ValueKey(name)));
        await tester.pump();
      }
      expect(find.text('99/64'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('denominator-down')));
      await tester.pump();
      await tester.tap(find.text('Top number only'));
      await tester.pump();
      await tester.tap(find.text('On this staff'));
      await tester.pump();
      await tester.tap(find.text('OK'));
    });
    expect(choice, (kind: 4, numerator: 99, denominator: 32, allStaves: false));
  });

  testWidgets('Enter answers with what is there', (tester) async {
    Future<T?> enter<T>(Future<T?> Function(BuildContext) ask) => answer(
      tester,
      ask,
      () => tester.sendKeyEvent(LogicalKeyboardKey.enter),
    );
    expect(
      await enter((c) => askBarline(c, barline: false)),
      (barline: false, always: false),
    );
    expect(await enter((c) => askSlashes(c, 5)), 5);
  });

  testWidgets('slashes are typed, or found with the arrows', (tester) async {
    final typed = await answer(tester, (c) => askSlashes(c, 2), () async {
      await tester.sendKeyEvent(LogicalKeyboardKey.digit4, character: '4');
      // There aren't as many as this.
      await tester.sendKeyEvent(LogicalKeyboardKey.digit9, character: '9');
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.pump();
      await tester.tap(find.text('OK'));
    });
    expect(typed, 5);
  });
}
