// The questions asked before setting durations and adding octave signs and modifiers. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/note_dialogs.dart';
import 'package:nightingale/src/rust/api/editor.dart';
import 'package:nightingale/tool_palette.dart';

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

  testWidgets('octave signs start on the side of the notes', (tester) async {
    final below = await answer(
      tester,
      (c) => askOctaveSign(c, above: false),
      () => tester.tap(find.text('OK')),
    );
    expect(below, 4);
    final other = await answer(
      tester,
      (c) => askOctaveSign(c, above: true),
      () async {
        await tester.tap(find.text('15ma'));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(other, 2);
  });

  testWidgets('modifiers are picked from their pictures', (tester) async {
    final tools = [
      for (final (i, code) in modifierTools.indexed)
        ToolDto(
          code: code,
          name: 'tool $code',
          row: i ~/ 8,
          column: i % 8,
          pictureRow: i ~/ 8,
          pictureColumn: i % 8,
          ready: true,
          cursorCell: -1,
          hotX: 0,
          hotY: 0,
        ),
    ];
    final tool = await answer(
      tester,
      (c) => askModifier(c, tools: tools, last: modifierTools.first),
      () async {
        expect(find.byType(ToolPicture), findsNWidgets(22));
        await tester.tap(find.byKey(const ValueKey('modifier-39')));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(tool, 0x27);
  });

  testWidgets('choosing a duration is choosing to set it', (tester) async {
    final tools = [
      for (final (i, code) in noteTools.indexed)
        ToolDto(
          code: code,
          name: 'note $i',
          row: 0,
          column: i % 8,
          pictureRow: 0,
          pictureColumn: i % 8,
          ready: true,
          cursorCell: -1,
          hotX: 0,
          hotY: 0,
        ),
    ];
    final choice = await answer(
      tester,
      (c) => askDuration(
        c,
        tools: tools,
        last: const DurationChoice(written: 1),
      ),
      () async {
        await tester.tap(find.byKey(const ValueKey('duration-5')));
        await tester.pump();
        await tester.tap(find.text('1 dot'));
        await tester.enterText(find.byKey(const ValueKey('played')), '501');
        await tester.pump();
        expect(find.textContaining('between 1 and 500'), findsOneWidget);
        await tester.enterText(find.byKey(const ValueKey('played')), '80');
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice!.written, 3);
    expect(choice.duration, 5);
    expect(choice.dots, 1);
    expect(choice.played, 80);
    expect(choice.compact, isTrue);
  });

  testWidgets('keys choose modifiers, and Return is OK', (tester) async {
    final tools = [
      for (final (i, code) in modifierTools.indexed)
        ToolDto(
          code: code,
          name: 'tool $code',
          row: i ~/ 8,
          column: i % 8,
          pictureRow: i ~/ 8,
          pictureColumn: i % 8,
          ready: true,
          cursorCell: -1,
          hotX: 0,
          hotY: 0,
        ),
    ];
    final tool = await answer(
      tester,
      (c) => askModifier(
        c,
        tools: tools,
        last: modifierTools.first,
        toolForKey: (character) => character == 'u' ? 0x75 : -1,
      ),
      () async {
        // The trill, then one to the right
        await tester.sendKeyEvent(LogicalKeyboardKey.keyU, character: 'u');
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      },
    );
    expect(tool, modifierTools[modifierTools.indexOf(0x75) + 1]);
  });

  testWidgets('Command keys halve and double durations', (tester) async {
    final choice = await answer(
      tester,
      (c) => askDuration(c, tools: const [], last: const DurationChoice()),
      () async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.keyH);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      },
    );
    expect(choice!.written, 1);
  });

  testWidgets('octave signs with the arrow keys', (tester) async {
    final kind = await answer(
      tester,
      (c) => askOctaveSign(c, above: true),
      () async {
        for (final key in [
          LogicalKeyboardKey.arrowRight,
          LogicalKeyboardKey.arrowDown,
          // There is nothing below.
          LogicalKeyboardKey.arrowDown,
          LogicalKeyboardKey.enter,
        ]) {
          await tester.sendKeyEvent(key);
          await tester.pump();
        }
      },
    );
    expect(kind, 5);
  });

  testWidgets('durations are typed, or found with the arrows', (tester) async {
    Future<DurationChoice?> with_(Future<void> Function() act) => answer(
      tester,
      (c) => askDuration(
        c,
        tools: const [],
        last: const DurationChoice(written: 1),
        toolForKey: (character) => switch (character) {
          'q' => noteTools[3],
          'r' => restTools[4],
          _ => -1,
        },
      ),
      act,
    );
    Future<void> press(LogicalKeyboardKey key, [String? character]) async {
      await tester.sendKeyEvent(key, character: character);
      await tester.pump();
    }

    final typed = await with_(() async {
      // The field for the percentage would take them.
      primaryFocus?.unfocus();
      await tester.tap(find.text('Halve durations'));
      await tester.pump();
      await press(LogicalKeyboardKey.keyR, 'r');
      await press(LogicalKeyboardKey.keyX, 'x');
      await press(LogicalKeyboardKey.arrowDown);
      await tester.tap(find.text('OK'));
    });
    expect((typed!.written, typed.duration, typed.dots), (3, 5, 1));

    final other = await with_(() async {
      for (final key in [LogicalKeyboardKey.keyD, LogicalKeyboardKey.keyS]) {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(key);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      }
      await tester.tap(find.byType(Checkbox).first);
      await tester.tap(find.byType(Checkbox).last);
      await tester.pump();
      await tester.tap(find.text('OK'));
    });
    expect((other!.written, other.compact, other.setPlayed), (3, false, false));
  });
}
