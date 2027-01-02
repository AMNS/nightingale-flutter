import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/copedent_field.dart';
import 'package:nightingale/form_dialog.dart';
import 'package:nightingale/src/rust/api/editor.dart';

FieldDto _field(
  int kind, {
  String label = '',
  String value = '',
  List<String> options = const [],
  double min = 0,
  double max = 0,
  bool refreshes = false,
}) => FieldDto(
  kind: kind,
  label: label,
  after: '',
  value: value,
  options: options,
  min: min,
  max: max,
  refreshes: refreshes,
);

/// Only "no" is wrong.
class _Rules extends CopedentRules {
  const _Rules();

  @override
  String? step(String string, String? cell, int by) => null;

  @override
  List<CopedentProblemDto> problems(String chart) => [
    if (chart.contains('no')) const CopedentProblemDto(row: 1, column: 1, text: 'wrong'),
  ];
}

void main() {
  List<String>? answers;

  Future<void> show(
    WidgetTester tester,
    List<FieldDto> fields, {
    ChangedForm? changed,
  }) async {
    answers = null;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => answers = await askForm(
              context,
              FormDto(title: 'Title', fields: fields, ok: 'Do It'),
              changed: changed,
              rules: const _Rules(),
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
  }

  testWidgets('answers are for what is asked', (tester) async {
    await show(tester, [
      _field(FieldKind.note, label: 'Read this'),
      _field(FieldKind.number, label: 'from', value: '3', min: 1, max: 9),
      _field(FieldKind.check, label: 'really', value: '0'),
      _field(FieldKind.radio, value: '0', options: ['this', 'that']),
    ]);
    expect(find.text('Read this'), findsOneWidget);
    await tester.enterText(find.byType(TextField), '7');
    await tester.tap(find.text('really'));
    await tester.tap(find.text('that'));
    await tester.pump();
    await tester.tap(find.text('Do It'));
    await tester.pumpAndSettle();
    expect(answers, ['7', '1', '1']);
  });

  testWidgets('numbers have limits', (tester) async {
    await show(tester, [
      _field(FieldKind.number, value: '3', min: 1, max: 9),
    ]);
    await tester.enterText(find.byType(TextField), '10');
    await tester.pump();
    expect(find.text('From 1 to 9'), findsOneWidget);
    await tester.tap(find.text('Do It'));
    await tester.pumpAndSettle();
    expect(answers, isNull);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.text('Title'), findsNothing);
  });

  testWidgets('the arrow keys change a number', (tester) async {
    await show(tester, [
      _field(FieldKind.number, value: '3', min: 1, max: 4),
      _field(FieldKind.check, label: 'really', value: '0'),
    ]);
    for (var i = 0; i < 3; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    }
    await tester.pump();
    expect(find.text('4'), findsOneWidget);
    await tester.tap(find.text('really'));
    await tester.tap(find.text('Do It'));
    await tester.pumpAndSettle();
    expect(answers, ['4', '1']);
  });

  testWidgets('what is in a MIDI file is a table', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showMidiInfo(context, const [
              '480 ticks per quarter.',
              'Track\tNotes',
              '1\t12',
            ]),
            child: const Text('show'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('show'));
    await tester.pumpAndSettle();
    expect(find.text('480 ticks per quarter.'), findsOneWidget);
    expect(find.text('Notes'), findsOneWidget);
    expect(find.text('12'), findsOneWidget);
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(find.text('12'), findsNothing);
  });

  testWidgets('menus, decimals and keys for the choices', (tester) async {
    await show(tester, [
      _field(FieldKind.menu, label: 'one of', value: '0', options: ['red', 'blue']),
      _field(FieldKind.decimal, value: '0.5', min: 0.5, max: 2),
      _field(FieldKind.radio, value: '0', options: ['this\tT', 'other\tO']),
      _field(FieldKind.lines, value: 'a'),
    ]);
    await tester.tap(find.text('red'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('blue').last);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, '3');
    await tester.pump();
    expect(find.text('From 0.5 to 2.0'), findsOneWidget);
    await tester.enterText(find.byType(TextField).first, '1.5');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyO);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    // Enter is OK in a field of one line.
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(answers, ['1', '1.5', '1', 'a']);
  });

  testWidgets('a copedent is changed, and follows what is chosen', (tester) async {
    tester.view.physicalSize = const Size(1000, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const bass = '\nG2\nD2';
    List<FieldDto> fields(String chosen, String chart) => [
      _field(
        FieldKind.combo,
        label: 'Instrument',
        value: chosen,
        options: ['bass', 'steel', 'mine'],
        min: 1,
        max: 2,
        refreshes: true,
      ),
      _field(FieldKind.copedent, label: 'Strings', value: chart, refreshes: true),
    ];
    final asked = <int>[];
    await show(
      tester,
      fields('bass', bass),
      changed: (answers, changed) {
        asked.add(changed);
        final now = changed == 0
            ? fields(answers[0], '\tA\nF#4\t\nD#4\t++F')
            : fields(answers[0] == 'steel' ? '' : answers[0], answers[1]);
        return FormDto(title: 'Title', fields: now, ok: 'Do It');
      },
    );
    Finder cell(int row, int column) => find.byKey(ValueKey('copedent-$row-$column'));
    final name = find.byKey(const ValueKey('combo-Instrument'));
    String text(Finder cell) => tester.widget<TextField>(cell).controller!.text;
    bool isReady() => tester.widget<TextButton>(find.widgetWithText(TextButton, 'Do It')).onPressed != null;
    Future<void> choose(String what) async {
      await tester.tap(find.byTooltip('Choose'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(what).last);
      await tester.pumpAndSettle();
    }

    expect((text(cell(1, 0)), text(cell(2, 0))), ('G2', 'D2'));
    expect(cell(1, 1), findsNothing);
    // Only one's own can go.
    await choose('mine');
    expect(find.byTooltip('Take “mine” off the list'), findsOneWidget);
    await choose('steel');
    expect(find.byIcon(Icons.delete_outline), findsNothing);
    expect((text(name), text(cell(0, 1)), text(cell(2, 1))), ('steel', 'A', '++F'));
    expect(asked, [0, 0]);
    expect(isReady(), true);

    // Another pedal gets the next letter, and typing leaves the rest as it is. It is no such steel any more.
    await tester.tap(find.byTooltip('Add a Pedal or Lever'));
    await tester.pumpAndSettle();
    expect((text(cell(0, 2)), text(name), isReady()), ('B', '', false));
    // A name that is typed changes nothing else, and can't be that of a usual one.
    final count = asked.length;
    await tester.enterText(name, 'bass');
    await tester.pumpAndSettle();
    expect(isReady(), false);
    expect(find.text('That is another one in the list'), findsOneWidget);
    await tester.enterText(name, 'bass too');
    await tester.pumpAndSettle();
    expect((asked.length, isReady(), text(cell(2, 1))), (count, true, '++F'));

    await tester.enterText(cell(1, 2), 'no');
    await tester.pumpAndSettle();
    expect(isReady(), false);
    await tester.enterText(cell(1, 2), '- -G');
    await tester.enterText(cell(0, 2), 'RKR/2');
    await tester.tap(find.byTooltip('Add a String'));
    await tester.pumpAndSettle();
    await tester.enterText(cell(3, 0), 'B3');
    await tester.pumpAndSettle();

    await tester.tap(find.text('Do It'));
    await tester.pumpAndSettle();
    expect(answers, ['bass too', '\tA\tRKR/2\nF#4\t\t--G\nD#4\t++F\t\nB3\t\t']);
  });
}
