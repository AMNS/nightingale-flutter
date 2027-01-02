part of 'score_editor.dart';

// Playing: the instruments, or a recording along with the score.

/// The score is being played.
class _Playing {
  /// Notes that are played together, in order.
  final List<PlayedDto> notes;
  final bool selectedOnly;

  /// Which of them are being heard, or -1 before the first.
  int now = -1;

  _Playing(this.notes, {required this.selectedOnly});

  PageRectDto? get rect => now < 0 ? null : notes[now].rect;
}

mixin _Plays on State<ScoreEditor> {
  // What it needs of the editor
  FocusNode get _focus;
  Future<void> get _last;
  Future<void> _act(Future<EditorStateDto> Function() action);
  Future<void> _alert(String message);
  void _tellIfWrong(String problem);
  void _tellCommands();
  void _bringIntoView(PageRectDto system);
  void _bringAcross(PageRectDto rect, {required bool evenIfFar});

  _Playing? _playing;

  /// How much of the instruments is there, in percent, while playing waits for them, or -1
  int _soundsAwaited = -1;

  /// The recording that is played along, and what of the score is heard in it
  RecordingDto? _recording;
  _Playing? _along;
  int _atBarline = -1;
  bool _barlineClicks = false;
  bool _finding = false;
  bool _recordingPlays = false;

  /// Whether Play plays the recording, or else the instruments
  bool _hearsRecording = true;

  /// What of the recording is played again and again, if anything
  RangeDto? _loop;

  /// Where the recording is to stop, or -1 for the end
  double _recordingUntil = -1;
  String _recordingProblem = '';

  /// There is one player, so only one score has a recording.
  static _Plays? _withRecording;

  /// Looks where what is played is now. Not with every frame, or the whole window would be drawn again for
  /// each, even while nothing moves.
  Timer? _clock;

  /// Play all of the score (1), from the selection or insertion point on (2), or just
  /// what is selected (3). Or play from the notes `from` on. It is the recording that is played, if there
  /// is one and the user hasn't chosen the instruments.
  Future<void> _play(int what, {int? from}) async {
    _stop();
    // Not until what was done before is there.
    await _last;
    if (!mounted) return;
    if (_recording != null && _hearsRecording) return _playRecording(what);
    final result = from == null
        ? await editorPlay(what: what)
        : await editorPlayFrom(link: from);
    if (!mounted) return stopPlaying();
    if (result.alert.isNotEmpty) {
      await _alert(result.alert);
      return;
    }
    if (result.played.isEmpty) return;
    setState(() => _playing = _Playing(result.played, selectedOnly: what == 3));
    _startClock();
    _focus.requestFocus();
  }

  void _startClock() => _clock ??= Timer.periodic(
    const Duration(milliseconds: 25),
    (_) => _followPlaying(),
  );

  void _stopClock() {
    _clock?.cancel();
    _clock = null;
  }

  /// Show which notes are being heard now.
  void _followPlaying() {
    final playing = _playing;
    if (playing == null) return _followRecording();
    final awaited = soundsAwaited();
    if (awaited != _soundsAwaited) setState(() => _soundsAwaited = awaited);
    final time = playPosition();
    if (time < 0) {
      final problem = soundsProblem();
      if (_loop != null && playing.selectedOnly && problem.isEmpty) {
        unawaited(_play(3));
        return;
      }
      _stop();
      _tellIfWrong(problem);
      return;
    }
    _showPlayed(playing, time.toDouble());
  }

  /// Show which notes of these are heard at a time.
  void _showPlayed(_Playing playing, double time) {
    var now = playing.now;
    while (now + 1 < playing.notes.length && playing.notes[now + 1].start <= time) {
      now++;
    }
    while (now >= 0 && playing.notes[now].start > time) {
      now--;
    }
    if (now == playing.now) return;
    final before = playing.rect;
    setState(() => playing.now = now);
    final rect = playing.rect;
    if (rect == null) return;
    // As in the original, the user can look elsewhere until it goes on to the next
    // system.
    final sameSystem = before?.page == rect.page && before?.top == rect.top;
    if (!sameSystem) _bringIntoView(rect);
    _bringAcross(rect, evenIfFar: !sameSystem);
  }

  /// Stop playing, if it is being played. With `select`, select the notes that were
  /// being heard.
  void _stop({bool select = false}) {
    final along = _along;
    final (playing, isRecording) = switch (_playing) {
      null when along != null && isRecordingPlaying() => (along, true),
      final playing => (playing, false),
    };
    if (playing == null) return;
    if (isRecording) {
      pauseRecording();
      setState(() => _recordingPlays = false);
    } else {
      stopPlaying();
      if (along == null) _stopClock();
      setState(() {
        _playing = null;
        _soundsAwaited = -1;
      });
    }
    if (!select || playing.now < 0) return;
    _act(
      () => editorSelectPlayed(
        link: playing.notes[playing.now].link,
        selectedOnly: playing.selectedOnly,
      ),
    );
  }

  // ── Playing along with a recording ────────────────────────

  Future<void> _askRecording() async {
    await _last;
    if (!mounted) return;
    final from = await askRecording(context);
    if (from != null) await _openRecording(from);
    _focus.requestFocus();
  }

  /// Show the one that goes with the score, or ask for one. If it is shown, put it away.
  Future<void> _showRecording() async {
    await _last;
    if (!mounted) return;
    if (_recording != null) return _closeRecording();
    if (!recordingKept()) return _askRecording();
    await _openRecording('');
    _focus.requestFocus();
  }

  Future<void> _removeRecording() async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: const SizedBox(
          width: 360,
          child: Text(
            'Remove the recording’s address and its barlines from this score? This can’t be undone.',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (!(yes ?? false) || !mounted) return;
    _closeRecording();
    widget.onUnsavedChanged(recordingRemove());
  }

  /// From an address, or if that is empty, the one that the score has
  Future<void> _openRecording(String from) async {
    _stop();
    final opened = await recordingOpen(from: from);
    if (!mounted) return;
    if (opened.alert.isNotEmpty) return _alert(opened.alert);
    if (_withRecording != this) _withRecording?._closeRecording();
    _withRecording = this;
    setState(() {
      _recording = opened;
      _along = _Playing(opened.played, selectedOnly: false);
      _hearsRecording = true;
      _loop = null;
      _recordingUntil = -1;
      _atBarline = -1;
      _recordingProblem = '';
    });
    widget.onUnsavedChanged(opened.unsaved);
    _tellCommands();
    _startClock();
  }

  /// Be done with the player.
  void _endRecording() {
    if (_recording == null) return;
    closeRecordingPlayer();
    if (_withRecording != this) return;
    _withRecording = null;
    recordingClose();
  }

  void _closeRecording() {
    if (_recording == null) return;
    _endRecording();
    if (_playing == null) _stopClock();
    if (!mounted) return;
    setState(() {
      _recording = null;
      _loop = null;
      _along = null;
      _recordingPlays = false;
    });
    _tellCommands();
  }

  /// After a change of the score, its barlines can be others.
  Future<void> _renewRecording() async {
    if (_recording == null) return;
    final renewed = await recordingOpen(from: '');
    if (!mounted || _recording == null) return;
    if (renewed.alert.isNotEmpty) return _closeRecording();
    setState(() {
      _recording = renewed;
      _along = _Playing(renewed.played, selectedOnly: false);
      _loop = null;
    });
  }

  /// What came of a change of its barlines
  void _barlinesChanged(RecordingDto now) {
    setState(() => _recording = now);
    widget.onUnsavedChanged(now.unsaved);
    if (now.alert.isNotEmpty) unawaited(_alert(now.alert));
  }

  void _followRecording() {
    final (recording, along) = (_recording, _along);
    if (recording == null || along == null) return;
    final problem = recordingProblem();
    if (problem != _recordingProblem) {
      _recordingProblem = problem;
      if (problem.isNotEmpty) unawaited(_alert(problem));
    }
    final plays = isRecordingPlaying();
    if (plays != _recordingPlays) setState(() => _recordingPlays = plays);
    if (!plays) return;
    final ms = recordingPosition();
    // Only just past it: what it says just after going somewhere else can still be from before.
    final until = _recordingUntil;
    if (until >= 0 && ms >= until && ms < until + 1000) {
      final loop = _loop;
      if (loop == null) return _stop();
      seekRecording(loop.from);
      return;
    }
    final barline = barlineAt(recording.barlines, ms);
    if (barline != _atBarline) {
      if (_barlineClicks && barline > _atBarline) clickForBarline();
      setState(() => _atBarline = barline);
    }
    _showPlayed(along, recordingInScore(ms: ms));
  }

  /// Play what is selected again and again, or no more.
  void _loopSelection(bool on) {
    final range = on ? recordingRange(what: 3) : null;
    if (range != null && (range.from < 0 || range.until <= range.from)) {
      unawaited(_alert('Select what to play again and again first. Its barlines have to be marked.'));
      return;
    }
    setState(() => _loop = range);
    _recordingUntil = range?.until ?? -1;
    if (range != null && _hearsRecording) seekRecording(range.from);
  }

  /// As `_play` does
  void _playRecording(int what) {
    final range = recordingRange(what: what);
    if (range.from < 0 && what != 1) {
      unawaited(
        _alert('Mark the barlines of the recording first, or find them. Then it can be played from anywhere.'),
      );
      return;
    }
    _recordingUntil = range.until;
    setRecordingSpeed(playbackSpeed());
    seekRecording(math.max(0.0, range.from));
    playRecording();
    _focus.requestFocus();
  }

  /// The button in its bar: on from where it is, or for the instruments from the selection or insertion point
  void _playOrPause() {
    if (!_hearsRecording) {
      if (_playing != null) return _stop(select: true);
      unawaited(_play(_loop == null ? 2 : 3));
    } else if (isRecordingPlaying()) {
      _stop();
    } else {
      _recordingUntil = _loop?.until ?? -1;
      setRecordingSpeed(playbackSpeed());
      playRecording();
    }
  }

  /// Change between the recording and the instruments. If one is being heard, the other goes on from there.
  void _hearRecording(bool recording) {
    if (recording == _hearsRecording) return;
    final playing = _hearsRecording ? (_recordingPlays ? _along : null) : _playing;
    final link = playing == null || playing.now < 0 ? null : playing.notes[playing.now].link;
    _stop();
    setState(() => _hearsRecording = recording);
    if (link == null) return;
    if (!recording) {
      unawaited(_play(1, from: link));
      return;
    }
    final at = recordingAt(link: link);
    if (at < 0) return;
    _recordingUntil = _loop?.until ?? -1;
    setRecordingSpeed(playbackSpeed());
    seekRecording(at);
    playRecording();
  }

  void _tapBarline() => _barlinesChanged(recordingTap(at: recordingPosition()));

  /// Choose a barline, and go there in the recording.
  void _chooseBarline(int index) {
    final recording = _recording;
    if (recording == null) return;
    setState(() => _atBarline = index);
    final at = recording.barlines[index].at;
    if (at < 0) return;
    seekRecording(at);
    final along = _along;
    if (along != null) _showPlayed(along, recordingInScore(ms: at));
  }

  void _nudgeBarline(double by) {
    final recording = _recording;
    if (recording == null || _atBarline < 0) return;
    _barlinesChanged(
      recordingNudge(bar: recording.barlines[_atBarline].bar, by: by),
    );
  }

  Future<void> _findBarlines() async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Find Barlines'),
        content: const SizedBox(
          width: 440,
          child: Text(
            'Players on the web don’t give their sound to Nightingale. So choose the same recording as a '
            'file, such as an MP3. It is compared with the score here on your device. It isn’t '
            'sent anywhere or kept, and what you hear is still the one on the web.',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Choose File…'),
          ),
        ],
      ),
    );
    if (!(yes ?? false) || !mounted) return;
    final path = await askOpenPath(context);
    if (path == null || !mounted) return;
    setState(() => _finding = true);
    try {
      final found = await findBarlinesIn(await readFile(path));
      if (mounted) _barlinesChanged(found);
    } catch (e) {
      debugPrint('[Nightingale] No barlines: $e');
      if (mounted) unawaited(_alert('This file can’t be read as sound.'));
    }
    if (mounted) setState(() => _finding = false);
    _focus.requestFocus();
  }

  Widget _recordingPlayerBar(RecordingDto recording) {
    return RecordingBar(
      recording: recording,
      player: recordingPlayer(recording.address),
      chosen: _atBarline,
      playing: _hearsRecording ? _recordingPlays : _playing != null,
      hearsRecording: _hearsRecording,
      speed: playbackSpeed(),
      loops: _loop != null,
      clicks: _barlineClicks,
      busy: _finding,
      onPlay: () {
        _playOrPause();
        _focus.requestFocus();
      },
      onHears: (recording) {
        _hearRecording(recording);
        _focus.requestFocus();
      },
      onSpeed: _setPlaybackSpeed,
      onLoops: (on) {
        _loopSelection(on);
        _focus.requestFocus();
      },
      onTap: _tapBarline,
      onChosen: _chooseBarline,
      onNudge: _nudgeBarline,
      onClicks: (on) => setState(() => _barlineClicks = on),
      onWithoutRepeats: (on) =>
          _barlinesChanged(recordingLeaveOutRepeats(leaveOut: on)),
      onFind: _findBarlines,
      onChange: _askRecording,
      onRemove: _removeRecording,
      onClose: _closeRecording,
    );
  }

  Future<void> _setPlaybackSpeed() async {
    final percent = await askPlaybackSpeed(context, now: playbackSpeed());
    if (percent != null) {
      setPlaybackSpeed(percent: percent);
      if (_recording != null) setState(() => setRecordingSpeed(percent));
      _tellCommands();
    }
    _focus.requestFocus();
  }

  void _allNotesOff() {
    _stop();
    stopPlaying();
  }
}
