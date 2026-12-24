import 'dart:io' show Platform;

import 'package:flutter/services.dart';

/// What the Mac's window and Finder have to do with scores. Other systems have none of it. See
/// macos/Runner/MainFlutterWindow.swift.
abstract final class MacWindow {
  static const _channel = MethodChannel('nightingale/window');
  static (String, String?, bool)? _shown;

  static Future<T?> _ask<T>(String what, [Object? arguments]) async {
    if (!Platform.isMacOS) return null;
    try {
      return await _channel.invokeMethod<T>(what, arguments);
    } on MissingPluginException {
      return null;
    }
  }

  /// The files that the application was opened with
  static Future<List<String>> files() async =>
      (await _ask<List<Object?>>('files'))?.cast<String>() ?? const [];

  /// Have this called when more are double-clicked.
  static void onOpened(Future<void> Function(List<String> files) open) {
    if (!Platform.isMacOS) return;
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'opened') {
        await open((call.arguments as List<Object?>).cast<String>());
      }
    });
  }

  /// Have the title bar say which score is in front, and whether it has changes.
  static void show(String title, String? path, {required bool changed}) {
    final now = (title, path, changed);
    if (now == _shown) return;
    _shown = now;
    _ask<void>('show', {'title': title, 'path': path ?? '', 'changed': changed});
  }
}
