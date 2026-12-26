// The dialog for a path, as in tests and in a browser. No Rust bridge calls.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/file_dialogs.dart';

void main() {
  late Directory folder;
  setUp(() => folder = Directory.systemTemp.createTempSync('ngale-dialog'));
  tearDown(() => folder.deleteSync(recursive: true));

  Future<String?> answer(
    WidgetTester tester,
    PathDialog dialog,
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
    final result = showDialog<String>(context: context, builder: (_) => dialog);
    await tester.pumpAndSettle();
    await act();
    await tester.pumpAndSettle();
    return result;
  }

  testWidgets('only a file that is there can be opened', (tester) async {
    final path = '${folder.path}/here';
    File(path).writeAsStringSync('');
    final dialog = PathDialog(path: '$path/not', saving: false);
    final opened = await answer(tester, dialog, () async {
      expect(find.text('There is no file here.'), findsOneWidget);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.byType(PathDialog), findsOneWidget);
      await tester.enterText(find.byType(TextField), path);
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
    });
    expect(opened, path);
    final none = await answer(tester, dialog, () => tester.tap(find.text('Cancel')));
    expect(none, isNull);
  });

  testWidgets('it says when a file would be replaced', (tester) async {
    final path = '${folder.path}/here';
    File(path).writeAsStringSync('');
    final saved = await answer(
      tester,
      PathDialog(path: path, saving: true),
      () async {
        expect(find.text('There is already a file here.'), findsOneWidget);
        await tester.tap(find.text('Replace'));
      },
    );
    expect(saved, path);
  });
}
