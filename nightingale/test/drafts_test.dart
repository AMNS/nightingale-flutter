// Changes that weren't saved, kept for the desktop app. No Rust bridge calls.

import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:nightingale/drafts.dart';

void main() {
  late Directory folder;
  setUp(() async => folder = await Directory.systemTemp.createTemp('drafts'));
  tearDown(() => folder.delete(recursive: true));

  Uint8List bytes(List<int> all) => Uint8List.fromList(all);

  test('they are found after a crash, and not before', () async {
    final root = Directory('${folder.path}/Drafts');
    final before = Drafts(root);
    expect(await before.lost(), isEmpty);
    await Future.wait([
      before.keep(1, 'Für Elise', bytes([1, 2])),
      before.keep(2, 'Other', bytes([3])),
    ]);
    await before.keep(1, 'Für Elise', bytes([4, 5, 6]));
    await before.drop(2);
    await before.drop(7);
    // One's own aren't lost.
    expect(await before.lost(), isEmpty);
    expect(await root.list().length, 1);

    final after = Drafts(root);
    await after.keep(1, 'New', bytes([9]));
    final lost = await after.lost();
    expect([for (final d in lost) (d.title, d.data.toList())], [
      (
        'Für Elise',
        [4, 5, 6],
      ),
    ]);
    await after.dropLost();
    expect(await after.lost(), isEmpty);
    expect(await root.list().length, 1);
    await after.close();
    expect(await root.list().length, 0);
  });
}
