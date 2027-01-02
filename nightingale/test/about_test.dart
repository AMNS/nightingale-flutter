// The About box and the licenses it leads to. No Rust bridge calls.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/about.dart';

void main() {
  test('the commit is beside the version', () {
    expect(fullVersion(''), appVersion);
    expect(fullVersion('1a2b3c4'), '$appVersion (1a2b3c4)');
    expect(sourceOf(''), appSource);
    expect(sourceOf('1a2b3c4'), '$appSource/tree/1a2b3c4');
    expect(sourceOf('1a2b3c4-dirty'), '$appSource/tree/1a2b3c4');
  });

  test('the version is that of the app', () {
    final pubspec = File('pubspec.yaml').readAsStringSync();
    expect(pubspec, contains('\nversion: $appVersion+'));
  });

  test('the credits are ours, then the original\'s', () {
    final credits = parseCredits(File('assets/credits.txt').readAsStringSync());
    expect(credits.first, (text: '', bold: false, pauses: true));
    final names = [for (final c in credits) if (c.bold) c.text];
    expect(names.take(6), [
      'Nightingale for Flutter and Rust',
      'Geoff Chirgwin',
      'Fox Mahoney',
      'Donald Byrd',
      'Geoff Chirgwin',
      'Avian Music Notation Foundation',
    ]);
    expect(names.skip(6).take(3), [
      'Donald Byrd', 
      'Charles Rose', 
      'Doug McKenna',
    ]);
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
        'Briard (music font)',
        'Bravura (music font)',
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
    final opened = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => AboutBox(
                credits: credits,
                open: (url) async => opened.add(url),
              ),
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
    expect(find.text('Nightingale for Flutter and Rust'), findsOneWidget);
    // Not while it pauses at the top. Then it goes on until those lines are gone.
    expect(find.text('Dave Winzler'), findsNothing);
    for (var i = 0; i < 300; i++) {
      await tester.pump(const Duration(milliseconds: 70));
    }
    expect(find.text('Nightingale for Flutter and Rust'), findsNothing);
    await tester.tap(find.text('This version on GitHub'));
    await tester.tap(find.text('The original on GitHub'));
    expect(opened, [
      'https://github.com/AMNS/nightingale-flutter',
      'https://github.com/AMNS/Nightingale',
    ]);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.byType(AboutBox), findsNothing);
  });
}
