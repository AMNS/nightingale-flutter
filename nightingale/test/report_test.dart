// The forms for reports on GitHub. No Rust bridge calls.

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/about.dart';
import 'package:nightingale/report.dart';

void main() {
  test('the forms are there, and have the fields that are filled in', () {
    for (final (problem, label) in [(true, 'bug'), (false, 'enhancement')]) {
      final at = Uri.parse(reportAddress(problem: problem, system: 'A & B 1.0'));
      expect(at.host, 'github.com');
      expect(at.path, '/AMNS/nightingale-flutter/issues/new');
      final given = {...at.queryParameters};
      final form = File('../.github/ISSUE_TEMPLATE/${given.remove('template')}');
      final text = form.readAsStringSync();
      expect(text, contains('labels: [$label]'));
      expect(given['version'], appVersion);
      expect(given['system'], problem ? 'A & B 1.0' : null);
      for (final field in given.keys) {
        expect(text, contains('    id: $field\n'));
      }
    }
    expect(systemName(), startsWith(Platform.operatingSystem));
  });

  test('emails are as the Worker that gets them expects', () {
    final worker = File('../services/report-mail/worker.js').readAsStringSync();
    expect(worker, contains("const NOTICE = '$reportNotice';"));
    expect(worker, contains('/^Nightingale (problem|request):/i'));
    for (final (problem, word) in [(true, 'problem'), (false, 'request')]) {
      final mail = reportMail(problem: problem, system: 'A & B 1.0');
      expect(mail, isNot(contains('+')));
      final at = Uri.parse(mail);
      expect((at.scheme, at.path), ('mailto', reportEmail));
      expect(at.queryParameters['subject'], 'Nightingale $word: ');
      final body = at.queryParameters['body']!;
      expect(body, startsWith('$reportNotice\r\n'));
      expect(body, contains('\nVersion: $appVersion'));
      expect(body.contains('\nSystem: A & B 1.0'), problem);
    }
  });

  testWidgets('an email is begun, or its address copied', (tester) async {
    final opened = <String>[];
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) =>
                  ReportMailBox(open: (address) async => opened.add(address)),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    for (final kind in ['Report a Problem', 'Request a Feature']) {
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Copy'));
      await tester.tap(find.text(kind));
      await tester.pumpAndSettle();
      expect(find.byType(ReportMailBox), findsNothing);
    }
    expect(copied, reportEmail);
    expect(opened, [reportMail(problem: true), reportMail(problem: false)]);
  });
}
