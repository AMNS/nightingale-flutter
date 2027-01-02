// A web page in a window of its own, without tabs or an address bar, as Chrome and browsers made from it can
// show one. Edge, which every Windows has, is one of these.

import 'dart:io';

import 'package:flutter/foundation.dart' show debugPrint;

import 'file_dialogs.dart';

/// Where such browsers usually are
List<String> appBrowsers({
  required String os,
  required Map<String, String> environment,
}) => switch (os) {
  'macos' => [
    for (final folder in ['/Applications', '${environment['HOME']}/Applications'])
      for (final name in ['Google Chrome', 'Microsoft Edge', 'Brave Browser', 'Chromium'])
        '$folder/$name.app/Contents/MacOS/$name',
  ],
  'windows' => [
    for (final path in [
      r'Google\Chrome\Application\chrome.exe',
      r'Microsoft\Edge\Application\msedge.exe',
    ])
      for (final folder in ['ProgramFiles', 'ProgramFiles(x86)', 'LOCALAPPDATA'])
        if (environment[folder] case final folder?) '$folder\\$path',
  ],
  _ => [
    for (final name in ['google-chrome', 'chromium', 'chromium-browser', 'microsoft-edge', 'brave-browser'])
      for (final folder in (environment['PATH'] ?? '').split(':'))
        if (folder.isNotEmpty) '$folder/$name',
  ],
};

/// Show a page of this app's own like that, or if there is no such browser, in the one that the user has.
Future<void> openInWindow(String url, {(int, int) size = (560, 460)}) async {
  // Tests have no browser.
  if (pretendViewer != null) return openInViewer(url);
  final all = appBrowsers(os: Platform.operatingSystem, environment: Platform.environment);
  for (final browser in all.where((b) => File(b).existsSync())) {
    try {
      await Process.start(
        browser,
        ['--app=$url', '--window-size=${size.$1},${size.$2}'],
        mode: ProcessStartMode.detached,
      );
      return;
    } on ProcessException catch (e) {
      debugPrint('[Nightingale] $browser: $e');
    }
  }
  return openInViewer(url);
}
