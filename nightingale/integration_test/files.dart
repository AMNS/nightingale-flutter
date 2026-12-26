// Files for the tests: the system's, or in a browser those that the engine has in memory.

import 'dart:io';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/services.dart';
import 'package:nightingale/src/rust/api/files.dart';

final String testFolder = kIsWeb
    ? '/test'
    : Directory.systemTemp.createTempSync('nightingale-test').path;

void removeTestFolder() {
  if (!kIsWeb) Directory(testFolder).deleteSync(recursive: true);
}

/// How long a file is, or -1 if there is none.
int lengthOf(String path) {
  if (kIsWeb) return readKept(path: path)?.length ?? -1;
  final file = File(path);
  return file.existsSync() ? file.lengthSync() : -1;
}

void writeText(String path, String text) {
  if (kIsWeb) {
    putFile(path: path, data: Uint8List.fromList(text.codeUnits));
  } else {
    File(path).writeAsStringSync(text);
  }
}

/// The path of one of the scores in tests/fixtures
Future<String> fixture(String name) async {
  if (!kIsWeb) return File('../tests/fixtures/$name').absolute.path;
  final data = await rootBundle.load('assets/scores/$name');
  final path = '$testFolder/$name';
  putFile(path: path, data: Uint8List.sublistView(data));
  return path;
}

/// Whether there should be sound and a MIDI keyboard, as in GitHub's Actions
final bool devicesExpected =
    !kIsWeb && Platform.environment['EXPECT_DEVICES'] == '1';

/// What ALSA calls the first MIDI keyboard, or null if there is none.
String? midiKeyboard() {
  try {
    final all = Process.runSync('amidi', ['-l']).stdout as String;
    return RegExp(r'hw:\S+').firstMatch(all)?.group(0);
  } on ProcessException {
    return null;
  }
}

/// Press keys of it, or let them go.
void playKeys(String keyboard, List<int> keys, {required bool on}) {
  final bytes = [for (final key in keys) ...[if (on) 0x90 else 0x80, key, 80]];
  final hex = [for (final b in bytes) b.toRadixString(16).padLeft(2, '0')];
  final sent = Process.runSync('amidi', ['-p', keyboard, '-S', hex.join(' ')]);
  if (sent.exitCode != 0) throw StateError('${sent.stderr}');
}
