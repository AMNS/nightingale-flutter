import 'dart:io' show File, Platform;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, kIsWeb;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show BuildContext, MediaQuery;

import 'src/rust/api/files.dart';

/// Whether this is the Mac's application. In a browser `Platform` can't be asked anything.
final bool isMacApp = !kIsWeb && Platform.isMacOS;

/// Whether menu commands have the Command key, and not Control.
final bool usesCommandKey =
    isMacApp || (kIsWeb && defaultTargetPlatform == TargetPlatform.macOS);

/// Whether this is about the size of a phone
bool isSmallScreen(BuildContext context) =>
    MediaQuery.sizeOf(context).shortestSide < 600;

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
  // Each only once: a browser may not keep them.
  final data = {for (final f in fonts) f: rootBundle.load(f)};
  for (final MapEntry(key: asset, value: font) in data.entries) {
    putFile(path: asset, data: Uint8List.sublistView(await font));
  }
  final loader = FontLoader(webFont);
  for (final face in ['Regular', 'Bold', 'Italic', 'BoldItalic']) {
    loader.addFont(data['assets/fonts/LiberationSans-$face.ttf']!);
  }
  await loader.load();
}

/// What the app's own text is in, in a browser
const String webFont = 'Liberation Sans';
