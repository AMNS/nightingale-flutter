// The About box and the licenses it leads to. No Rust bridge calls.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/about.dart';

void main() {
  test('the version is that of the app', () {
    final pubspec = File('pubspec.yaml').readAsStringSync();
    expect(pubspec, contains('\nversion: $appVersion+'));
  });

  test('the credits are the original\'s', () {
    final credits = parseCredits(File('assets/credits.txt').readAsStringSync());
    expect(credits.first, (text: '', bold: false, pauses: true));
    expect(credits[7], (text: 'Donald Byrd', bold: true, pauses: false));
    expect(credits.any((c) => c.text.contains(RegExp('[π∫]'))), isFalse);
  });

  test('every library is listed with its license', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    registerLicenses();
    final entries = await LicenseRegistry.licenses.toList();
    final names = {for (final e in entries) ...e.packages};
    expect(
      names,
      containsAll([
        'Bravura (music fonts)',
        'Liberation (text fonts)',
        'FluidR3Mono GM (sounds)',
        'nightingale-core',
        'rustysynth-ext',
        'symphonia-core',
        'cpal',
      ]),
    );
    for (final e in entries) {
      expect(e.packages.where((p) => p.trim().isEmpty), isEmpty);
      expect(e.paragraphs, isNotEmpty);
    }
  });

  testWidgets('the credits go by, and Return closes it', (tester) async {
    final credits = parseCredits(File('assets/credits.txt').readAsStringSync());
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => AboutBox(credits: credits),
            ),
            child: const Text('Show'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Show'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('v. $appVersion'), findsOneWidget);
    expect(find.text('Program by'), findsOneWidget);
    // Not while it pauses at the top. Then it goes on until the names after his are there.
    expect(find.text('Dave Winzler'), findsNothing);
    for (var i = 0; i < 300; i++) {
      await tester.pump(const Duration(milliseconds: 70));
    }
    expect(find.text('Program by'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.byType(AboutBox), findsNothing);
  });
}
