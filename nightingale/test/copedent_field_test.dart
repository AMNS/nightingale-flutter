// The chart of a steel guitar. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/copedent_field.dart';
import 'package:nightingale/src/rust/api/editor.dart';

class _Rules extends CopedentRules {
  const _Rules();

  /// Says what it was asked
  @override
  String? step(String string, String? cell, int by) => cell == 'no' ? null : '$string${cell ?? '|'}$by';

  /// Only "no" is wrong.
  @override
  List<CopedentProblemDto> problems(String chart) => [
    for (final (row, line) in chart.split('\n').indexed)
      for (final (column, cell) in line.split('\t').indexed)
        if (cell == 'no') CopedentProblemDto(row: row, column: column, text: 'wrong at $row, $column'),
  ];
}

void main() {
  const start = '\tA\tB\nE4\t\t+F\nB3\t++C#\t';
  late String now;

  Finder cell(int row, int column) => find.byKey(ValueKey('copedent-$row-$column'));

  Future<StateSetter> show(WidgetTester tester) async {
    tester.view.physicalSize = const Size(1000, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    now = start;
    late StateSetter set;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) {
              set = setState;
              return CopedentField(
                label: 'Strings',
                value: now,
                onChanged: (value) => setState(() => now = value),
                rules: const _Rules(),
              );
            },
          ),
        ),
      ),
    );
    return set;
  }

  Future<void> press(WidgetTester tester, Finder what) async {
    await tester.tap(what);
    await tester.pumpAndSettle();
  }

  VoidCallback? of(WidgetTester tester, String tip) => tester
      .widget<IconButton>(find.ancestor(of: find.byTooltip(tip), matching: find.byType(IconButton)).first)
      .onPressed;

  testWidgets('what is done is undone and done again', (tester) async {
    final set = await show(tester);
    expect((of(tester, 'Undo'), of(tester, 'Redo')), (null, null));
    // Typing in one cell is one change.
    await tester.enterText(cell(1, 1), '+');
    await tester.enterText(cell(1, 1), '++');
    await tester.enterText(cell(2, 2), '-');
    await tester.pumpAndSettle();
    final typed = now;
    expect(typed, '\tA\tB\nE4\t++\t+F\nB3\t++C#\t-');
    await press(tester, find.byTooltip('Undo'));
    expect(now, '\tA\tB\nE4\t++\t+F\nB3\t++C#\t');
    await press(tester, find.byTooltip('Undo'));
    expect(now, start);
    await press(tester, find.byTooltip('Redo'));
    await press(tester, find.byTooltip('Redo'));
    expect(now, typed);

    // So is another instrument.
    set(() => now = '\nG2\nD2');
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(cell(1, 0)).controller!.text, 'G2');
    await press(tester, find.byTooltip('Undo'));
    expect(now, typed);

    // And by the keys, also while typing. Something new can't be followed by what was undone.
    await press(tester, cell(1, 1));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(now, '\tA\tB\nE4\t++\t+F\nB3\t++C#\t');
    await press(tester, find.byTooltip('Add a String'));
    expect(of(tester, 'Redo'), null);
  });

  testWidgets('what is wrong is said where it is', (tester) async {
    await show(tester);
    final said = find.byKey(const ValueKey('copedent-problem'));
    Color edge(int row, int column) {
      final field = tester.widget<TextField>(cell(row, column));
      return field.decoration!.enabledBorder!.borderSide.color;
    }

    final right = edge(1, 1);
    expect(said, findsNothing);
    await tester.enterText(cell(1, 1), 'no');
    await tester.enterText(cell(2, 1), 'no');
    await tester.pumpAndSettle();
    final wrong = edge(1, 1);
    expect(wrong, isNot(right));
    expect((edge(2, 1), edge(2, 2)), (wrong, right));
    // That of the cell one is in, or else the first
    expect(tester.widget<Text>(said).data, 'wrong at 2, 1');
    await tester.enterText(cell(2, 1), '+');
    await tester.pumpAndSettle();
    expect(tester.widget<Text>(said).data, 'wrong at 1, 1');
    await tester.enterText(cell(1, 1), '');
    await tester.pumpAndSettle();
    expect(said, findsNothing);
  });

  testWidgets('the buttons are about the cell that was chosen', (tester) async {
    await show(tester);
    expect(of(tester, 'Up a semitone'), null);
    // Each string and pedal has its own, beside it, in red.
    final deletes = find.byIcon(Icons.close);
    expect(deletes, findsNWidgets(4));
    final color = tester.widget<Icon>(deletes.first).color!;
    expect(color.r, greaterThan(2 * color.g));
    final (string, pedal) = (find.byTooltip('Delete String 2'), find.byTooltip('Delete A'));
    expect(tester.getCenter(string).dy, moreOrLessEquals(tester.getCenter(cell(2, 0)).dy, epsilon: 2));
    expect(tester.getCenter(pedal).dx, moreOrLessEquals(tester.getCenter(cell(0, 1)).dx, epsilon: 2));
    expect(tester.getCenter(string).dx, greaterThan(tester.getCenter(cell(2, 0)).dx));
    expect(tester.getCenter(pedal).dy, greaterThan(tester.getCenter(cell(0, 1)).dy));
    expect(
      tester.getCenter(find.byTooltip('Add a String')).dy,
      greaterThan(tester.getCenter(cell(2, 0)).dy),
    );
    expect(
      tester.getCenter(find.byTooltip('Add a Pedal or Lever')).dx,
      greaterThan(tester.getCenter(cell(0, 2)).dx),
    );
    await press(tester, cell(2, 1));
    await press(tester, find.byTooltip('Up a semitone'));
    expect(now, '\tA\tB\nE4\t\t+F\nB3\tB3++C#1\t');
    await press(tester, find.byTooltip('Undo'));
    await press(tester, cell(2, 1));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    expect(now, '\tA\tB\nE4\t\t+F\nB3\tB3++C#-1\t');
    await press(tester, find.byTooltip('Undo'));
    // The string itself
    await press(tester, cell(1, 0));
    await press(tester, find.byTooltip('Down a semitone'));
    expect(now, '\tA\tB\nE4|-1\t\t+F\nB3\t++C#\t');
    await press(tester, find.byTooltip('Undo'));
    await tester.enterText(cell(1, 1), 'no');
    await tester.pumpAndSettle();
    expect(of(tester, 'Up a semitone'), null);
    await press(tester, find.byTooltip('Undo'));

    await press(tester, pedal);
    expect(now, '\tB\nE4\t+F\nB3\t');
    await press(tester, find.byTooltip('Delete String 1'));
    expect(now, '\tB\nB3\t');
    // The last has to stay.
    expect(find.byTooltip('Delete String 1'), findsNothing);
    await press(tester, find.byTooltip('Undo'));
    await press(tester, find.byTooltip('Undo'));
    expect(now, start);

    // Another pedal gets the next letter.
    await press(tester, find.byTooltip('Add a Pedal or Lever'));
    expect(now, '\tA\tB\tC\nE4\t\t+F\t\nB3\t++C#\t\t');
  });
}
