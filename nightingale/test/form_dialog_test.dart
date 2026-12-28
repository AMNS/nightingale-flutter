import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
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

  testWidgets('a table is typed in, and follows what is chosen', (tester) async {
    List<FieldDto> fields(String chosen, String table) => [
      _field(FieldKind.menu, value: chosen, options: ['bass', 'steel'], refreshes: true),
      _field(FieldKind.grid, label: 'Pedals', value: table),
    ];
    const bass = '\n1  G2\n2  D2';
    final asked = <(List<String>, int)>[];
    await show(
      tester,
      fields('0', bass),
      changed: (answers, changed) {
        asked.add((List.of(answers), changed));
        // The new column gets a name.
        final table = changed == 0
            ? '\tA\n1  F#4\t\n2  D#4\t++'
            : answers[1].replaceFirst('\tA\t', '\tA\tB');
        return FormDto(title: 'Title', fields: fields('1', table), ok: 'Do It');
      },
    );
    expect(find.text('1  G2'), findsOneWidget);
    expect(find.byType(TextField), findsNothing);
    await tester.tap(find.text('bass'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('steel').last);
    await tester.pumpAndSettle();
    expect(asked.single.$1, ['1', bass]);
    expect(asked.single.$2, 0);
    expect(find.text('1  F#4'), findsOneWidget);
    expect(find.text('++'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('grid-add')));
    await tester.pumpAndSettle();
    expect(find.text('B'), findsOneWidget);
    // What the texts can't say can't be typed.
    await tester.enterText(find.byKey(const ValueKey('cell-1-1')), '- -');
    await tester.enterText(find.byKey(const ValueKey('cell-0-0')), 'P1');
    await tester.pump();
    expect(asked, hasLength(2), reason: 'typing in it changes nothing else');
    await tester.tap(find.text('Do It'));
    await tester.pumpAndSettle();
    expect(answers, ['1', '\tP1\tB\n1  F#4\t\t--\n2  D#4\t++\t']);
  });
}
