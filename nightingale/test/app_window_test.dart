// Where browsers are that can show a page as a window. No Rust bridge calls.

import 'package:flutter_test/flutter_test.dart';
import 'package:nightingale/app_window.dart';

void main() {
  test('browsers are looked for where each system has them', () {
    final mac = appBrowsers(os: 'macos', environment: {'HOME': '/Users/don'});
    expect(mac.first, '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome');
    expect(mac, contains('/Users/don/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge'));

    final windows = appBrowsers(
      os: 'windows',
      environment: {'ProgramFiles(x86)': r'C:\Program Files (x86)'},
    );
    expect(windows, [
      r'C:\Program Files (x86)\Google\Chrome\Application\chrome.exe',
      r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe',
    ]);

    final linux = appBrowsers(os: 'linux', environment: {'PATH': '/usr/local/bin:/usr/bin'});
    expect(linux.take(2), ['/usr/local/bin/google-chrome', '/usr/bin/google-chrome']);
    expect(appBrowsers(os: 'linux', environment: {}), isEmpty);
  });
}
