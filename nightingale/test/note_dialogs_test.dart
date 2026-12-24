// The questions asked before adding octave signs and modifiers. No Rust bridge calls.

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
}
