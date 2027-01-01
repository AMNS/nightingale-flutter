import 'package:flutter_test/flutter_test.dart';
import 'package:nightingale/browser_notes.dart';

void main() {
  test('the notes are about the browser that this is', () {
    String all({required bool midi, required bool tab}) =>
        browserNotes(midi: midi, tab: tab, command: true).join();
    expect(all(midi: true, tab: true), contains('Command-W'));
    expect(all(midi: true, tab: false), isNot(contains('Command-W')));
    expect(all(midi: true, tab: false), isNot(contains('can’t use them')));
    expect(all(midi: false, tab: false), contains('can’t use them'));
    expect(all(midi: true, tab: true), isNot(contains('Dropbox')));
    final withClouds = browserNotes(midi: true, tab: true, command: true, clouds: true);
    expect(withClouds.join(), contains('Dropbox'));
  });
}
