// Keeps the instruments together with a recording, which goes on by itself and can be moved in its own player.

/// What is heard when it is played along
enum Hears { recording, both, instruments }

class Together {
  /// Has the instruments begin from a time in the recording on, at a percentage of its speed.
  final void Function(double ms, int percent) begin;

  Together(this.begin);

  /// In milliseconds: how far apart they can be unnoticed, more than that is another place, and the longest
  /// that the instruments can need to begin
  static const double _unnoticed = 60;
  static const double _elsewhere = 500;
  static const double _longestDelay = 400;

  /// How many times in a row they have to be apart, since a player doesn't always say exactly where it is
  static const int _times = 10;

  bool _plays = false;
  double _from = 0;
  int _percent = 100;
  double _last = 0;
  int _apart = 0;

  /// How much later than asked the instruments are heard
  double _delay = 0;

  /// They are to begin anew, if they play, since something is different.
  void renew() => _plays = false;

  /// Look at both: where the recording is, its speed, and for how long the instruments have played, 0 before they
  /// begin and -1 after their end.
  void follow({required double recording, required int percent, required double instruments}) {
    final moved = (recording - _last).abs() > _elsewhere;
    _last = recording;
    if (!_plays || moved || percent != _percent) return _begin(recording, percent);
    if (instruments <= 0) return;
    final late = recording - (_from + instruments * percent / 100);
    if (late.abs() <= _unnoticed) {
      _apart = 0;
    } else if (++_apart >= _times) {
      // The next time they begin that much further on.
      if (late.abs() < _elsewhere) _delay = (_delay + late).clamp(0.0, _longestDelay);
      _begin(recording, percent);
    }
  }

  void _begin(double recording, int percent) {
    _plays = true;
    _apart = 0;
    _last = recording;
    _percent = percent;
    _from = recording + _delay;
    begin(_from, percent);
  }
}
