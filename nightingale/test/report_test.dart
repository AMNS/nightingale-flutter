// The forms for reports on GitHub. No Rust bridge calls.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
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
}
