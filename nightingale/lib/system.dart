import 'dart:io' show File, Platform;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, kIsWeb;
import 'package:flutter/services.dart';

import 'src/rust/api/files.dart';

/// Whether this is the Mac's application. In a browser `Platform` can't be asked anything.
final bool isMacApp = !kIsWeb && Platform.isMacOS;

/// Whether menu commands have the Command key, and not Control.
final bool usesCommandKey =
    isMacApp || (kIsWeb && defaultTargetPlatform == TargetPlatform.macOS);

/// The contents of a file. In a browser it is one that was chosen, or made here.
Future<Uint8List> readFile(String path) async {
  if (!kIsWeb) return File(path).readAsBytes();
  final data = readKept(path: path);
  return data ?? (throw 'There is no file “$path”.');
}

/// The folder that a file is in, or null in a browser, which has none.
String? folderOf(String path) => kIsWeb ? null : File(path).parent.path;

/// For browsers: give the engine the fonts, and have the app's own text in one of them, or it
/// would be fetched from Google.
Future<void> bringFonts() async {
  final all = await AssetManifest.loadFromAssetBundle(rootBundle);
  final fonts = all.listAssets().where(
    (f) => f.startsWith('assets/fonts/') && !f.endsWith('.txt'),
  );
  await Future.wait(fonts.map(_bring));
  final loader = FontLoader(webFont);
  for (final face in ['Regular', 'Bold', 'Italic', 'BoldItalic']) {
    loader.addFont(rootBundle.load('assets/fonts/LiberationSans-$face.ttf'));
  }
  await loader.load();
}

/// What the app's own text is in, in a browser
const String webFont = 'Liberation Sans';

/// For browsers: give the engine its instruments, which are 23 MB. False if that failed.
Future<bool> bringSounds() async {
  try {
    await _bring('assets/sounds/FluidR3Mono_GM.sf3');
    return true;
  } catch (e) {
    return false;
  }
}

Future<void> _bring(String asset) async {
  final data = await rootBundle.load(asset);
  putFile(path: asset, data: Uint8List.sublistView(data));
}
