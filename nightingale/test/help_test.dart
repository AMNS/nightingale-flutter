// The help window. No Rust bridge calls.

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/help.dart';
import 'package:nightingale/src/rust/api/editor.dart';

void main() {
  final topics = parseHelp(File('assets/help.txt').readAsStringSync());

  test('all topics have a name and text', () {
    expect(topics.length, greaterThan(15));
    for (final t in topics) {
      expect(t.name.trim(), isNotEmpty);
      expect(t.text, isNotEmpty, reason: t.name);
    }
    expect(topics.map((t) => t.name), contains('Selecting'));
  });

  test('searching', () {
    String name(int i) => topics[i].name;
    expect(findTopics(topics, '  ').length, topics.length);
    expect(findTopics(topics, 'DRUMS').map(name).first, 'Drums');
    expect(findTopics(topics, 'repeat-measure').map(name), ['What Is New in This Version']);
    expect(findTopics(topics, 'qqq'), isEmpty);
    expect(bestParagraph(['a b', 'c d'], ['c']), 1);
    expect(bestParagraph(['a b', 'c d'], ['x']), -1);
    final span = marked('One (two) three', ['(two)'], const Color(0xFF000000));
    expect(span.toPlainText(), 'One (two) three');
    expect(span.children!.length, 3);
  });

  testWidgets('topics are chosen from the list, with buttons, and with keys', (
    tester,
  ) async {
    const quarter = ToolDto(
      code: 0x71, name: 'Quarter note', row: 3, column: 0, pictureRow: 3, pictureColumn: 0, ready: true,
      cursorCell: 3, hotX: 6, hotY: 14);
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => HelpBox(
                topics: topics,
                tools: const [(tool: quarter, key: 'q')],
              ),
            ),
            child: const Text('Show'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Show'));
    await tester.pumpAndSettle();
    expect(find.textContaining('This is the help of the original'), findsOneWidget);

    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('Quarter note'), findsOneWidget);
    expect(find.text('q'), findsOneWidget);

    await tester.scrollUntilVisible(
      find.text('Selecting'),
      40,
      scrollable: find.descendant(
        of: find.byType(ListView),
        matching: find.byType(Scrollable),
      ),
    );
    await tester.tap(find.text('Selecting'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Select a single musical symbol'), findsOneWidget);
    // The only text field is for searching. One whose text changes with the topic ended the app on Macs,
    // for accessibility.
    expect(find.byType(EditableText), findsOneWidget);

    // Searching leaves only topics with all the words, and marks them.
    await tester.enterText(find.byType(TextField), 'stemlets menu');
    await tester.pumpAndSettle();
    expect(find.text('Selecting'), findsNothing);
    expect(find.text('What Is New in This Version'), findsOneWidget);
    expect(find.textContaining('Stemlets on Rests'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'no such thing');
    await tester.pumpAndSettle();
    expect(find.text('Nothing found'), findsOneWidget);
    await tester.enterText(find.byType(TextField), '');
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(
      find.text('Selecting'),
      40,
      scrollable: find.descendant(
        of: find.byType(ListView),
        matching: find.byType(Scrollable),
      ),
    );
    await tester.tap(find.text('Selecting'));
    await tester.pumpAndSettle();

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pumpAndSettle();
    expect(find.textContaining('two modes for deciding'), findsOneWidget);

    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(find.byType(HelpBox), findsNothing);
  });
}
