// ignore_for_file: avoid_print

import 'package:integration_test/integration_test_driver.dart';

/// For a browser, whose tests can't print where anyone sees it. See `main` in app_test.dart.
Future<void> main() => integrationDriver(
  writeResponseOnFailure: true,
  responseDataCallback: (data) async => data?.values.forEach(print),
);
