import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/scan_dialog.dart';

void main() {
  /// Scan something with [pages] pages. Returns what the dialog answers, once it does.
  Future<List<String?>> scan(
    WidgetTester tester, {
    int pages = 2,
    String alert = '',
    Future<String> Function()? page,
    void Function()? stop,
  }) async {
    final answers = <String?>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => answers.add(
              await showDialog<String>(
                context: context,
                builder: (_) => ScanDialog(
                  begin: () async => (pages, alert),
                  page: page ?? () async => '',
                  stop: stop ?? () {},
                ),
              ),
            ),
            child: const Text('Scan'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Scan'));
    await tester.pump();
    return answers;
  }

  Future<void> wait(WidgetTester tester, int times) async {
    for (var i = 0; i < times; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  testWidgets('every page is read', (tester) async {
    var read = 0;
    final answers = await scan(
      tester,
      pages: 3,
      page: () async {
        read++;
        return '';
      },
    );
    await wait(tester, 20);
    expect(read, 3);
    expect(answers, ['']);
  });

  testWidgets('it stops at a problem', (tester) async {
    final damaged = await scan(tester, pages: 0, alert: 'Damaged');
    await wait(tester, 20);
    expect(damaged, ['Damaged']);
    final empty = await scan(tester, page: () async => 'No music');
    await wait(tester, 20);
    expect(empty, ['No music']);
  });

  testWidgets('Cancel stops it', (tester) async {
    var stopped = false;
    final answers = await scan(
      tester,
      page: () => Future.delayed(const Duration(seconds: 5), () => ''),
      stop: () => stopped = true,
    );
    await wait(tester, 10);
    expect(find.text('Page 1 of 2'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 6));
    expect(answers, [null]);
    expect(stopped, isTrue);
  });
}
