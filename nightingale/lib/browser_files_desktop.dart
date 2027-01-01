import 'dart:io';
import 'dart:typed_data';

import 'drafts.dart';
import 'src/rust/api/files.dart';

export 'drafts.dart' show KeptFile;

// As in browser_files_web.dart

bool canWriteToDisk() => false;

Future<({String path, Uint8List data})?> openFromDisk() async => null;

Future<String?> placeOnDisk(String name) async => null;

bool isOnDisk(String path) => false;

Future<void> writeToDisk(String path, Uint8List data) async {}

Future<void> keepInBrowser(String name, Uint8List data) async {}

Future<void> forgetKept(String name) async {}

Future<List<KeptFile>> keptFiles() async => const [];

final Drafts _drafts = Drafts(Directory('${ownFolder()}/Drafts'));

Future<void> keepDraft(int id, String title, Uint8List data) =>
    _drafts.keep(id, title, data);

Future<void> dropDraft(int id) => _drafts.drop(id);

Future<List<KeptFile>> lostDrafts() => _drafts.lost();

Future<void> dropLostDrafts() => _drafts.dropLost();

Future<void> closeDrafts() => _drafts.close();
