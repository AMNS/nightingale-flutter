import 'dart:typed_data';

// As in browser_files_web.dart

typedef KeptFile = ({String name, String title, DateTime when, Uint8List data});

bool canWriteToDisk() => false;

Future<({String path, Uint8List data})?> openFromDisk() async => null;

Future<String?> placeOnDisk(String name) async => null;

bool isOnDisk(String path) => false;

Future<void> writeToDisk(String path, Uint8List data) async {}

Future<void> keepInBrowser(String name, Uint8List data) async {}

Future<void> forgetKept(String name) async {}

Future<List<KeptFile>> keptFiles() async => const [];

Future<void> keepDraft(int id, String title, Uint8List data) async {}

Future<void> dropDraft(int id) async {}

Future<List<KeptFile>> lostDrafts() async => const [];

Future<void> dropLostDrafts() async {}
