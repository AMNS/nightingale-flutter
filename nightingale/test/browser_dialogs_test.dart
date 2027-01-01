// Opening and saving in a browser. No Rust bridge calls.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/browser_dialogs.dart';
import 'package:nightingale/browser_files.dart';

void main() {
  Future<BuildContext> page(WidgetTester tester) async {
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
    return context;
  }

  KeptFile file(String name) => (
    name: name,
    title: name,
    when: DateTime(2027, 1, 1, 9, 5),
    data: Uint8List(0),
  );

  test('when something was kept', () {
    final when = DateTime(2027, 1, 1, 9, 5);
    expect(whenText(when, DateTime(2027, 1, 1, 23)), 'Today, 9:05');
    expect(whenText(when, DateTime(2027, 1, 2)), '2027-01-01, 9:05');
  });

  testWidgets('a score is opened from the browser, or a file is', (tester) async {
    final context = await page(tester);
    final forgotten = <String>[];
    Future<({KeptFile? kept})?> ask() => askKept(
      context,
      files: [file('March.ngl'), file('Waltz.ngl')],
      forget: (name) async => forgotten.add(name),
    );
    var result = ask();
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Delete').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(forgotten, ['March.ngl']);
    expect(find.text('March.ngl'), findsNothing);
    await tester.tap(find.text('Waltz.ngl'));
    await tester.pumpAndSettle();
    expect((await result)?.kept?.name, 'Waltz.ngl');
    result = ask();
    await tester.pumpAndSettle();
    await tester.tap(find.text('From a File…'));
    await tester.pumpAndSettle();
    final other = await result;
    expect(other != null && other.kept == null, isTrue);
  });

  testWidgets('a score is kept in the browser, or becomes a file', (tester) async {
    final context = await page(tester);
    Future<String?> ask({required bool canWrite}) => askBrowserPlace(
      context,
      name: 'Untitled-1.ngl',
      kept: const ['March.ngl'],
      canWrite: canWrite,
    );
    var result = ask(canWrite: false);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), ' March ');
    await tester.pump();
    expect(find.textContaining('It will be replaced'), findsOneWidget);
    await tester.tap(find.text('In This Browser'));
    await tester.pumpAndSettle();
    expect(await result, '/browser/March.ngl');
    result = ask(canWrite: false);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'a/b.ngl');
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(await result, 'a_b.ngl');
    result = ask(canWrite: true);
    await tester.pumpAndSettle();
    await tester.tap(find.text('File…'));
    await tester.pumpAndSettle();
    expect(await result, 'Untitled-1.ngl');
  });

  testWidgets('drafts are brought back, discarded, or kept for later', (tester) async {
    final context = await page(tester);
    for (final (button, expected) in [
      ('Bring Back', true),
      ('Discard', false),
      ('Not Now', null),
    ]) {
      final result = askDrafts(context, [file('March')]);
      await tester.pumpAndSettle();
      expect(find.textContaining('“March”'), findsOneWidget);
      await tester.tap(find.text(button));
      await tester.pumpAndSettle();
      expect(await result, expected);
    }
  });
}
