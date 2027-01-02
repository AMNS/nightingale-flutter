// The instruments stay with a recording. No Rust bridge calls.

import 'package:flutter_test/flutter_test.dart';
import 'package:nightingale/together.dart';

void main() {
  /// Plays both for some seconds, looking 40 times a second. The instruments are heard `late` milliseconds after
  /// they are asked. Returns where they began, and how far they are apart at the end.
  (List<double>, double) play({
    double late = 0,
    int percent = 100,
    double Function(double ms)? recordingAt,
    int seconds = 10,
  }) {
    final begun = <double>[];
    var now = 0.0;
    var since = 0.0;
    final together = Together((ms, _) {
      begun.add(ms);
      since = now;
    });
    final at = recordingAt ?? (ms) => 5000 + ms * percent / 100;
    double heard() => begun.isEmpty ? 0 : (now - since - late).clamp(0.0, double.infinity);
    for (; now < seconds * 1000; now += 25) {
      together.follow(recording: at(now), percent: percent, instruments: heard());
    }
    return (begun, at(now) - (begun.last + heard() * percent / 100));
  }

  test('they begin where it is, and go on', () {
    expect(play().$1, [5000]);
    expect(play(percent: 50).$1, [5000]);
  });

  test('what is late begins further on, once', () {
    final (begun, apart) = play(late: 200);
    expect(begun, hasLength(2));
    expect(apart.abs(), lessThan(60));
    expect(play(late: 200, percent: 50).$1, hasLength(2));
  });

  test('they go along when it is moved', () {
    final (begun, apart) = play(recordingAt: (ms) => ms < 3000 ? ms : ms + 20000);
    expect(begun, [0, 23000]);
    expect(apart.abs(), lessThan(60));
  });

  test('a player that is inexact for a moment changes nothing', () {
    expect(play(recordingAt: (ms) => ms + (ms % 1000 >= 900 ? 150 : 0)).$1, hasLength(1));
  });

  test('another speed, or being told to, has them begin anew', () {
    final begun = <(double, int)>[];
    final together = Together((ms, percent) => begun.add((ms, percent)))
      ..follow(recording: 1000, percent: 100, instruments: -1)
      ..follow(recording: 1025, percent: 100, instruments: 25)
      ..follow(recording: 1050, percent: 50, instruments: 50);
    together
      ..renew()
      ..follow(recording: 1060, percent: 50, instruments: 20)
      // After the last note there is nothing to follow.
      ..follow(recording: 1400, percent: 50, instruments: -1);
    expect(begun, [(1000.0, 100), (1050.0, 50), (1060.0, 50)]);
  });
}
