// The questions asked before respacing and reformatting. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/layout_dialogs.dart';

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

  testWidgets('spacing starts between what there is', (tester) async {
    final percent = await answer(
      tester,
      (c) => askSpacing(c, least: 60, most: 110),
      () async {
        expect(find.textContaining('60 to 110%'), findsOneWidget);
        await tester.tap(find.text('OK'));
      },
    );
    expect(percent, 80);
  });

  testWidgets('spacing has limits', (tester) async {
    final percent = await answer(
      tester,
      (c) => askSpacing(c, least: 100, most: 100),
      () async {
        await tester.enterText(find.byKey(const ValueKey('percent')), '501');
        await tester.pump();
        await tester.tap(find.text('OK'));
        await tester.pump();
        expect(find.text('Spacing must be from 10 to 500%.'), findsOneWidget);
        await tester.enterText(find.byKey(const ValueKey('percent')), '500');
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(percent, 500);
  });

  testWidgets('reformatting has the original’s choices', (tester) async {
    final choice = await answer(
      tester,
      (c) => askReformat(
        c,
        title: 'Reformat all systems:',
        titleMargin: 37,
        last: const ReformatChoice(),
      ),
      () async {
        await tester.tap(find.text('Exactly'));
        await tester.pump();
        await tester.enterText(find.byKey(const ValueKey('measures')), '0');
        await tester.pump();
        expect(find.textContaining('must be 1 to 50'), findsOneWidget);
        await tester.enterText(find.byKey(const ValueKey('measures')), '3');
        await tester.tap(find.byKey(const ValueKey('justify')));
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice!.systems, isTrue);
    expect((choice.limitMeasures, choice.exactly, choice.measures), (true, true, 3));
    expect(choice.justify, isTrue);
    expect(choice.limitSystems, isFalse);
    // A margin that isn't touched stays just as it is.
    expect(choice.titleMargin, 37);
  });

  testWidgets('the margin is in inches', (tester) async {
    final choice = await answer(
      tester,
      (c) => askReformat(
        c,
        title: 'Reformat system 1:',
        titleMargin: 0,
        last: const ReformatChoice(),
      ),
      () async {
        final margin = find.byKey(const ValueKey('margin'));
        await tester.ensureVisible(margin);
        await tester.enterText(margin, '0.5');
        await tester.pump();
        await tester.tap(find.text('OK'));
      },
    );
    expect(choice!.titleMargin, 36);
  });

  testWidgets('clicking in a number means that limit', (tester) async {
    Future<ReformatChoice?> ask(ReformatChoice last, Future<void> Function() act) =>
        answer(
          tester,
          (c) => askReformat(c, title: 'Reformat:', titleMargin: 0, last: last),
          act,
        );
    final limited = await ask(const ReformatChoice(), () async {
      await tester.tap(find.byKey(const ValueKey('measures')));
      await tester.pump();
      final systems = find.byKey(const ValueKey('systems per page'));
      await tester.ensureVisible(systems);
      await tester.tap(systems);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
    });
    expect((limited!.limitMeasures, limited.exactly), (true, false));
    expect(limited.limitSystems, isTrue);

    // Again, as many systems as fit, and without changing where they break
    final free = await ask(limited, () async {
      final fit = find.text('As many as fit').last;
      await tester.ensureVisible(fit);
      await tester.tap(fit);
      final systems = find.byKey(const ValueKey('systems'));
      await tester.ensureVisible(systems);
      await tester.tap(systems);
      await tester.pump();
      await tester.tap(find.text('OK'));
    });
    expect((free!.systems, free.limitSystems), (false, false));
  });
}
