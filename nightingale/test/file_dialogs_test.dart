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

  test('validateViewerTarget checks schemes, trimming, and flags', () {
    expect(
      validateViewerTarget(
        '  https://ngale.app/  ',
        isWeb: false,
        isWindows: false,
      ),
      'https://ngale.app/',
    );
    expect(
      validateViewerTarget(
        'MAILTO:report@ngale.app',
        isWeb: false,
        isWindows: true,
      ),
      'MAILTO:report@ngale.app',
    );
    expect(
      validateViewerTarget(
        r'C:\Users\me\score.pdf',
        isWeb: false,
        isWindows: true,
      ),
      r'C:\Users\me\score.pdf',
    );
    expect(
      validateViewerTarget(
        'foo:bar.pdf',
        isWeb: false,
        isWindows: false,
        fileExists: (p) => p == 'foo:bar.pdf',
      ),
      'foo:bar.pdf',
    );
    for (final bad in [
      '',
      '   ',
      'javascript:alert(1)',
      ' javascript:alert(1)',
      ' file:///etc/passwd',
      ' -a',
      '--help',
    ]) {
      expect(
        () => validateViewerTarget(
          bad,
          isWeb: false,
          isWindows: false,
          fileExists: (_) => false,
        ),
        throwsArgumentError,
        reason: bad,
      );
    }
    expect(
      () => validateViewerTarget(
        '/select,C:\\Windows\\notepad.exe',
        isWeb: false,
        isWindows: true,
        fileExists: (_) => false,
      ),
      throwsArgumentError,
    );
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
