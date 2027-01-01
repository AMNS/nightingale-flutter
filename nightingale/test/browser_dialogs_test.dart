// Opening and saving in a browser. No Rust bridge calls.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/browser_dialogs.dart';
import 'package:nightingale/browser_files.dart';
import 'package:nightingale/cloud.dart';

class _NoCloud extends Cloud {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);

  @override
  String get title => 'Somewhere';
}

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
    final cloud = _NoCloud();
    Future<Chosen?> ask() => askKept(
      context,
      clouds: [cloud],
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
    expect(other, (kept: null, cloud: null));
    result = ask();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Somewhere…'));
    await tester.pumpAndSettle();
    expect(await result, (kept: null, cloud: cloud));
  });

  testWidgets('a score is kept in the browser, or becomes a file', (tester) async {
    final context = await page(tester);
    final cloud = _NoCloud();
    Future<({String place, Cloud? cloud})?> ask({required bool canWrite}) => askBrowserPlace(
      context,
      clouds: [cloud],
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
    expect(await result, (place: '/browser/March.ngl', cloud: null));
    result = ask(canWrite: false);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'a/b.ngl');
    await tester.pump();
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(await result, (place: 'a_b.ngl', cloud: null));
    result = ask(canWrite: true);
    await tester.pumpAndSettle();
    await tester.tap(find.text('File…'));
    await tester.pumpAndSettle();
    expect(await result, (place: 'Untitled-1.ngl', cloud: null));
    result = ask(canWrite: true);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Somewhere…'));
    await tester.pumpAndSettle();
    expect(await result, (place: 'Untitled-1.ngl', cloud: cloud));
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
