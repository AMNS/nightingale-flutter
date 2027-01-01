// Cloud storage of the user's own, such as Dropbox. Only browsers need it: on the desktop such services have a
// folder that is like any other.

import 'dart:typed_data';

export 'cloud_desktop.dart' if (dart.library.js_interop) 'cloud_web.dart';

/// A file there
abstract class CloudFile {
  /// With the folders that it is in, if there are any
  String get name;
  DateTime get when;
}

abstract class Cloud {
  String get title;
  bool get isSignedIn;

  /// What can be done before the user signs in, so that it opens right after the click
  void prepare() {}

  /// Returns whether the user did. Call it right after a click: a browser lets nothing else open a window.
  Future<bool> signIn();

  /// Don't wait for the user to sign in any more.
  void cancel();
  Future<void> signOut();

  /// Those that can be opened, the last first
  Future<List<CloudFile>> list();

  /// Whether some files aren't in the list until they are chosen in a window of the service's own
  bool get canPick => false;
  Future<CloudFile?> pick() async => null;

  /// Its contents, and the path that it is known by from then on
  Future<({String path, Uint8List data})> open(CloudFile file);

  /// A path for a new file, or for one that is there and is to be replaced
  String place(String name, {CloudFile? instead});
}
