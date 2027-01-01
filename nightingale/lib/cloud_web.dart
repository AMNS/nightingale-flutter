import 'dart:js_interop';
import 'dart:typed_data';

import 'cloud.dart';

// What web/cloud.js has

extension type _File._(JSObject _) implements JSObject {
  external String get name;
  external double get when;
}

extension type _Opened._(JSObject _) implements JSObject {
  external String get path;
  external JSUint8Array get data;
}

@JS('nightingaleCloud')
external _Clouds get _clouds;

extension type _Clouds._(JSObject _) implements JSObject {
  external JSArray<JSString> names();
  external String title(String name);
  external void prepare(String name);
  external bool isSignedIn(String name);
  external JSPromise<JSBoolean> signIn(String name);
  external void cancel(String name);
  external JSPromise<JSAny?> signOut(String name);
  external JSPromise<JSArray<_File>> list(String name);
  external bool canPick(String name);
  external JSPromise<_File?> pick(String name);
  external JSPromise<_Opened> open(String name, _File file);
  external String place(String name, JSAny file);
  external bool has(String path);
  external JSPromise<JSString?> write(String path, JSUint8Array data);
}

class _WebFile extends CloudFile {
  final _File _file;

  _WebFile(this._file);

  @override
  String get name => _file.name;

  @override
  DateTime get when => DateTime.fromMillisecondsSinceEpoch(_file.when.toInt());
}

class _WebCloud extends Cloud {
  final String _name;

  _WebCloud(this._name);

  @override
  String get title => _clouds.title(_name);

  @override
  bool get isSignedIn => _clouds.isSignedIn(_name);

  @override
  void prepare() => _clouds.prepare(_name);

  @override
  Future<bool> signIn() async => (await _clouds.signIn(_name).toDart).toDart;

  @override
  void cancel() => _clouds.cancel(_name);

  @override
  Future<void> signOut() => _clouds.signOut(_name).toDart;

  @override
  Future<List<CloudFile>> list() async {
    final all = await _clouds.list(_name).toDart;
    return [for (final file in all.toDart) _WebFile(file)];
  }

  @override
  bool get canPick => _clouds.canPick(_name);

  @override
  Future<CloudFile?> pick() async {
    final file = await _clouds.pick(_name).toDart;
    return file == null ? null : _WebFile(file);
  }

  @override
  Future<({String path, Uint8List data})> open(CloudFile file) async {
    final opened = await _clouds.open(_name, (file as _WebFile)._file).toDart;
    return (path: opened.path, data: opened.data.toDart);
  }

  @override
  String place(String name, {CloudFile? instead}) {
    final JSAny file = instead == null ? name.toJS : (instead as _WebFile)._file;
    return _clouds.place(_name, file);
  }
}

final List<Cloud> _all = [
  for (final name in _clouds.names().toDart) _WebCloud(name.toDart),
];

/// Those that there are keys for
List<Cloud> clouds() => _all;

bool isInCloud(String path) => _clouds.has(path);

/// Returns the name that it got, if it couldn't keep its own because it was changed elsewhere.
Future<String?> writeToCloud(String path, Uint8List data) async =>
    (await _clouds.write(path, data.toJS).toDart)?.toDart;
