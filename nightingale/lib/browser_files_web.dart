import 'dart:js_interop';
import 'dart:typed_data';

// What web/files.js has

extension type _Opened._(JSObject _) implements JSObject {
  external String get path;
  external JSUint8Array get data;
}

extension type _Kept._(JSObject _) implements JSObject {
  external String get key;
  external String? get title;
  external double get when;
  external JSUint8Array get data;
}

@JS('nightingaleFiles')
external _Files get _files;

extension type _Files._(JSObject _) implements JSObject {
  external bool canWrite();
  external JSPromise<_Opened?> open();
  external JSPromise<JSString?> place(String name);
  external bool isOnDisk(String path);
  external JSPromise<JSAny?> write(String path, JSUint8Array data);
  external JSPromise<JSAny?> keep(String name, JSUint8Array data);
  external JSPromise<JSAny?> forget(String name);
  external JSPromise<JSArray<_Kept>> kept();
  external JSPromise<JSAny?> keepDraft(int id, String title, JSUint8Array data);
  external JSPromise<JSAny?> dropDraft(int id);
  external JSPromise<JSArray<_Kept>> lostDrafts();
  external JSPromise<JSAny?> dropLostDrafts();
}

/// Something that the browser has kept, and when it was
typedef KeptFile = ({String name, String title, DateTime when, Uint8List data});

/// Whether files on the disk can be written to: in Chrome and Edge
bool canWriteToDisk() => _files.canWrite();

/// Ask for a file, which can then be saved to. Null if the user cancels.
Future<({String path, Uint8List data})?> openFromDisk() async {
  final opened = await _files.open().toDart;
  return opened == null ? null : (path: opened.path, data: opened.data.toDart);
}

/// Ask where to save. Null if the user cancels.
Future<String?> placeOnDisk(String name) async =>
    (await _files.place(name).toDart)?.toDart;

bool isOnDisk(String path) => _files.isOnDisk(path);

Future<void> writeToDisk(String path, Uint8List data) =>
    _files.write(path, data.toJS).toDart;

Future<void> keepInBrowser(String name, Uint8List data) =>
    _files.keep(name, data.toJS).toDart;

Future<void> forgetKept(String name) => _files.forget(name).toDart;

List<KeptFile> _list(JSArray<_Kept> all) => [
  for (final k in all.toDart)
    (
      name: k.key,
      title: k.title ?? k.key,
      when: DateTime.fromMillisecondsSinceEpoch(k.when.toInt()),
      data: k.data.toDart,
    ),
];

/// The last first
Future<List<KeptFile>> keptFiles() async => _list(await _files.kept().toDart);

/// Keep a score as it is now, until it is saved or closed.
Future<void> keepDraft(int id, String title, Uint8List data) =>
    _files.keepDraft(id, title, data.toJS).toDart;

Future<void> dropDraft(int id) => _files.dropDraft(id).toDart;

/// Scores with changes that weren't saved when their page went away
Future<List<KeptFile>> lostDrafts() async =>
    _list(await _files.lostDrafts().toDart);

Future<void> dropLostDrafts() => _files.dropLostDrafts().toDart;

/// Nothing to do: the lock goes with the page.
Future<void> closeDrafts() async {}
