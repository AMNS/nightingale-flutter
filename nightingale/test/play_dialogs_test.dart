// What is asked about playing. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/play_dialogs.dart';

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

  testWidgets('a part is muted, or none', (tester) async {
    Future<bool?> ask(BuildContext c) => askMutePart(c, part: 2, name: 'Viola');
    final ok = find.text('OK');
    expect(await answer(tester, ask, () => tester.tap(ok)), isTrue);
    expect(
      await answer(tester, ask, () async {
        expect(find.text('Mute part 2, Viola'), findsOneWidget);
        await tester.tap(find.text('Turn off muting'));
        await tester.pump();
        await tester.tap(ok);
      }),
      isFalse,
    );
    expect(
      await answer(tester, ask, () async {
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.pump();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      }),
      isFalse,
    );
    final cancel = find.text('Cancel');
    expect(await answer(tester, ask, () => tester.tap(cancel)), isNull);
  });

  testWidgets('a speed between 10 and 500 percent', (tester) async {
    Future<int?> ask(BuildContext c) => askPlaybackSpeed(c, now: 100);
    expect(
      await answer(tester, ask, () async {
        await tester.tap(find.widgetWithText(OutlinedButton, '150'));
        await tester.pump();
        await tester.tap(find.text('OK'));
      }),
      150,
    );
    expect(
      await answer(tester, ask, () async {
        await tester.enterText(find.byType(TextField), '9');
        await tester.pump();
        expect(find.text('It must be between 10 and 500.'), findsOneWidget);
        await tester.tap(find.text('OK'));
        await tester.pump();
        await tester.enterText(find.byType(TextField), '42');
        await tester.testTextInput.receiveAction(TextInputAction.done);
      }),
      42,
    );
    expect(
      await answer(tester, ask, () => tester.tap(find.text('Cancel'))),
      isNull,
    );
  });

  testWidgets('a MIDI Map is installed and cleared', (tester) async {
    var map = 'none';
    await answer<void>(
      tester,
      (c) => showMidiMap(
        c,
        text: () => map,
        install: () async => map = 'drums',
        clear: () async => map = 'none',
      ),
      () async {
        expect(find.text('none'), findsOneWidget);
        await tester.tap(find.text('Install…'));
        await tester.pump();
        expect(find.text('drums'), findsOneWidget);
        await tester.tap(find.text('Clear'));
        await tester.pump();
        expect(find.text('none'), findsOneWidget);
        await tester.tap(find.text('OK'));
      },
    );
    expect(find.byType(AlertDialog), findsNothing);
  });
}
