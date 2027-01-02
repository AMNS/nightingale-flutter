// The questions asked before entering text. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/src/rust/api/editor.dart';
import 'package:nightingale/text_dialogs.dart';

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

  Future<void> ok(WidgetTester tester) async {
    await tester.pump();
    await tester.tap(find.text('OK'));
  }

  const style = TextStyleDto(
    name: 'Regular 1',
    style: 4,
    font: 'Verdana',
    relative: true,
    size: 5,
    bold: false,
    italic: false,
    lyric: true,
    enclosure: 0,
  );

  testWidgets('changing a text style makes it the text\'s own', (tester) async {
    Future<TextChoice?> ask(BuildContext c) => askText(
      c,
      styles: const [style],
      fonts: const ['Times', 'Verdana'],
      last: style,
    );
    final plain = await answer(tester, ask, () async {
      await tester.enterText(find.byType(TextField), 'la');
      await ok(tester);
    });
    expect(plain, (text: 'la', style: style, expanded: false));

    final own = await answer(tester, ask, () async {
      await tester.enterText(find.byType(TextField), 'dolce');
      await tester.tap(find.byKey(const ValueKey('Italic')));
      await ok(tester);
    });
    expect(own?.style.style, 0);
    expect(own?.style.italic, isTrue);
    expect(own?.style.font, 'Verdana');

    // There must be text.
    final none = await answer(tester, ask, () async {
      await ok(tester);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Cancel'));
    });
    expect(none, isNull);
  });

  testWidgets('a chord symbol has seven parts', (tester) async {
    final chord = await answer(
      tester,
      (c) => askChordSymbol(c, parentheses: true),
      () async {
        await tester.enterText(find.byKey(const ValueKey('Quality')), 'min');
        await tester.enterText(find.byKey(const ValueKey('Extension')), '7');
        await tester.enterText(find.byKey(const ValueKey('Bass')), 'Eb');
        await ok(tester);
      },
    );
    expect(chord, (
      text: 'C\x7fmin\x7f7\x7f\x7f\x7f\x7fEb',
      parentheses: true,
    ));
  });

  testWidgets('a tempo mark needs a number or text', (tester) async {
    const last = TempoDto(
      text: '',
      metronome: '100',
      beat: 4,
      dotted: false,
      useMm: true,
      showMm: true,
      expanded: false,
    );
    final tempo = await answer(
      tester,
      (c) => askTempo(c, last),
      () async {
        await tester.tap(find.byKey(const ValueKey('Set the playback tempo')));
        await tester.pump();
        final button = find.widgetWithText(TextButton, 'OK');
        expect(tester.widget<TextButton>(button).onPressed, isNull);
        await tester.enterText(
          find.byKey(const ValueKey('tempo-text')),
          'Adagio',
        );
        await ok(tester);
      },
    );
    expect(tempo?.text, 'Adagio');
    expect(tempo?.useMm, isFalse);
  });

  testWidgets('an ending can be open at the right', (tester) async {
    final ending = await answer(
      tester,
      (c) => askEnding(
        c,
        labels: const ['', '1.', '2.'],
        last: (label: 1, closedLeft: true, closedRight: true),
      ),
      () async {
        await tester.tap(find.text('Open at the right'));
        await ok(tester);
      },
    );
    expect(ending, (label: 1, closedLeft: true, closedRight: false));
  });

  testWidgets('a rehearsal mark starts with the last one', (tester) async {
    final mark = await answer(
      tester,
      (c) => askRehearsalMark(c, 'B'),
      () => ok(tester),
    );
    expect(mark, 'B');
  });

  testWidgets('a text has a font, a size and rare characters', (tester) async {
    Future<void> choose(String menu, String item) async {
      await tester.tap(find.byKey(ValueKey(menu)));
      await tester.pumpAndSettle();
      await tester.tap(find.text(item).last);
      await tester.pumpAndSettle();
    }

    Future<TextChoice?> ask(BuildContext c) => askText(
      c,
      styles: const [style],
      fonts: const ['Times', 'Verdana'],
      last: style,
    );
    final text = await answer(tester, ask, () async {
      await tester.enterText(find.byType(TextField), 'a');
      await choose('font', 'Times');
      await choose('size', '6 points');
      await choose('enclosure', 'Circle');
      for (final name in ['Bold', 'Lyric', 'Expanded']) {
        await tester.tap(find.byKey(ValueKey(name)));
        await tester.pump();
      }
      // The first there is, and none
      for (final wanted in [find.text('!'), find.text('Cancel')]) {
        await tester.tap(find.text('Choose Char…'));
        await tester.pumpAndSettle();
        final list = find.byType(AlertDialog).last;
        await tester.tap(find.descendant(of: list, matching: wanted));
        await tester.pumpAndSettle();
      }
      await ok(tester);
    });
    expect(text!.text, 'a!');
    expect(text.expanded, isTrue);
    final s = text.style;
    expect((s.style, s.font, s.relative, s.size), (0, 'Times', false, 6));
    expect((s.bold, s.italic, s.lyric, s.enclosure), (true, false, false, 2));

    // Back to a style of the score, by way of none
    final again = await answer(tester, ask, () async {
      await tester.enterText(find.byType(TextField), 'b');
      await choose('style', 'This item only');
      await choose('style', 'Regular 1');
      await ok(tester);
    });
    expect(again?.style, style);
  });

  testWidgets('Enter is OK, once there is something', (tester) async {
    Future<T?> enter<T>(
      Future<T?> Function(BuildContext) ask,
      Finder field,
    ) => answer(tester, ask, () async {
      await tester.enterText(field, '');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsOneWidget);
      await tester.enterText(field, 'A');
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
    });
    final mark = await enter(
      (c) => askRehearsalMark(c, 'B'),
      find.byType(TextField),
    );
    expect(mark, 'A');
    final chord = await enter(
      (c) => askChordSymbol(c, parentheses: false),
      find.byType(TextField).first,
    );
    expect(chord?.text, startsWith('A'));
  });

  testWidgets('a tempo mark for dotted eighths', (tester) async {
    const last = TempoDto(
      text: '',
      metronome: '100',
      beat: 4,
      dotted: false,
      useMm: true,
      showMm: true,
      expanded: false,
    );
    final tempo = await answer(tester, (c) => askTempo(c, last), () async {
      await tester.tap(find.byKey(const ValueKey('beat')));
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      for (final name in ['Dotted', 'Show the metronome mark', 'Expanded']) {
        await tester.tap(find.byKey(ValueKey(name)));
        await tester.pump();
      }
      await tester.enterText(find.byKey(const ValueKey('metronome')), '66');
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
    });
    expect(tempo!.beat, isNot(4));
    expect((tempo.metronome, tempo.dotted, tempo.showMm, tempo.expanded), ('66', true, false, true));
  });

  testWidgets('an ending has a label', (tester) async {
    final ending = await answer(
      tester,
      (c) => askEnding(
        c,
        labels: const ['', '1.', '2.'],
        last: (label: 1, closedLeft: true, closedRight: true),
      ),
      () async {
        await tester.tap(find.byKey(const ValueKey('label')));
        await tester.pumpAndSettle();
        await tester.tap(find.text('2.').last);
        await tester.pumpAndSettle();
        await ok(tester);
      },
    );
    expect(ending?.label, 2);
  });
}
