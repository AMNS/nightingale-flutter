import 'dart:async' show Timer, unawaited;
import 'dart:io' show Directory;
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart'
    show Float64List, Int32List, kDebugMode, kIsWeb;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'chord_frame_dialog.dart';
import 'compare_screen.dart' show rgbaToImage;
import 'edition.dart';
import 'file_dialogs.dart';
import 'form_dialog.dart';
import 'layout_dialogs.dart';
import 'menus.dart';
import 'note_dialogs.dart';
import 'pitch_dialogs.dart';
import 'play_dialogs.dart';
import 'recording_bar.dart';
import 'recording_player.dart';
import 'score_page.dart';
import 'sign_dialogs.dart';
import 'src/rust/api/editor.dart';
import 'system.dart';
import 'text_dialogs.dart';
import 'together.dart';
import 'tool_palette.dart';

/// Where a score is scrolled to, while another is in front.
class ScorePlace {
  double down = 0;
  double across = 0;
}

/// The score in front, with the tool palette beside it.
///
/// The score itself is in Rust. This passes on mouse and key events, and redraws
/// the page that changed.
class ScoreEditor extends StatefulWidget {
  final EditorPagesDto pages;
  final ScorePlace place;
  final String title;
  final String fontDir;

  /// Screen pixels per point.
  final double zoom;

  /// The file it is from, or null if it is not from one that can be saved.
  final String? path;

  /// Opened so that it can only be saved as another file.
  final bool readOnly;

  /// Whether the palette is beside the score, with buttons for a few commands. Otherwise it
  /// floats, as in the original.
  final bool developer;

  /// Told whether there are unsaved changes, after every action.
  final ValueChanged<bool> onUnsavedChanged;

  /// Told the menu commands for the score, whenever they change.
  final ValueChanged<Map<int, MenuCommand>> onCommandsChanged;

  /// Told the new file when the score is saved as another.
  final ValueChanged<String> onSavedAs;

  /// Told of scores that were opened behind this one.
  final ValueChanged<List<OpenedDto>> onOpened;

  const ScoreEditor({
    super.key,
    required this.pages,
    required this.place,
    required this.title,
    required this.fontDir,
    required this.zoom,
    required this.path,
    this.readOnly = false,
    required this.developer,
    required this.onUnsavedChanged,
    required this.onCommandsChanged,
    required this.onSavedAs,
    required this.onOpened,
  });

  @override
  State<ScoreEditor> createState() => ScoreEditorState();
}

/// The mouse button is down on a page. Positions are in points on the page.
class _Drag {
  final int page;
  final Offset down;

  /// The tool to use when the button comes up. Dragging with the Command key
  /// changes it.
  int tool;

  /// Where the mouse is now.
  Offset at;

  /// Height when last moved without a modifier key, which decides the pitch.
  double pitchY;
  int accidental = 0;

  /// Whether the Shift key was down at first.
  final bool extend = HardwareKeyboard.instance.isShiftPressed;

  /// For the threader: whether Caps Lock was on too, which makes it select texts
  late final bool texts =
      extend &&
      HardwareKeyboard.instance.lockModesEnabled.contains(
        KeyboardLockMode.capsLock,
      );

  /// Whether the Command key was.
  final bool add =
      HardwareKeyboard.instance.isMetaPressed ||
      HardwareKeyboard.instance.isControlPressed;

  /// For a slur: whether it curves up, or null if it does not start at a note.
  bool? curvesUp;

  /// Whether a symbol is being dragged or shaped. Rust has it, and the page is drawn with
  /// it where the mouse is.
  bool symbol = false;

  /// Where the mouse was when that was last asked for.
  Offset? pulledTo;

  /// Where the threader has been
  final List<Offset> path;

  /// The line or space it is on, or null away from the system, and what is being heard.
  int? halfLine;
  (int, int)? heard;

  /// Highest and lowest place so far. As in the original, ledger lines stay once
  /// they have been shown.
  int highest = 0;
  int lowest = 0;

  _Drag(this.page, this.down, this.tool)
    : at = down,
      pitchY = down.dy,
      path = [down];
}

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

/// Highest resolution to draw pages at. A letter page is then about 50 MB.
const double _maxDpi = 360;

class _PageImage {
  ui.Image? image;

  /// What is on the page shown, and its resolution.
  int? look;
  double dpi = 0;

  /// Number of the last drawing asked for, and of the one shown.
  int asked = 0;
  int shown = 0;
}

/// Tells when it comes on the screen, or near it, and when it leaves.
class _WhileShown extends StatefulWidget {
  /// Returns what is made for it, which [onHidden] gets back.
  final _PageImage Function() onShown;
  final ValueChanged<_PageImage> onHidden;

  /// Whether it stays when it is scrolled away
  final bool keep;
  final Widget child;

  const _WhileShown({
    super.key,
    required this.keep,
    required this.onShown,
    required this.onHidden,
    required this.child,
  });

  @override
  State<_WhileShown> createState() => _WhileShownState();
}

class _WhileShownState extends State<_WhileShown>
    with AutomaticKeepAliveClientMixin {
  late final _PageImage _image;

  @override
  void initState() {
    super.initState();
    _image = widget.onShown();
  }

  @override
  void dispose() {
    widget.onHidden(_image);
    super.dispose();
  }

  @override
  bool get wantKeepAlive => widget.keep;

  @override
  void didUpdateWidget(_WhileShown old) {
    super.didUpdateWidget(old);
    if (old.keep != widget.keep) updateKeepAlive();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return widget.child;
  }
}

class ScoreEditorState extends State<ScoreEditor> {
  double _pixelRatio = 1;
  Timer? _redraw;
  late final ScrollController _scroll;
  late final ScrollController _across;
  final FocusNode _focus = FocusNode(debugLabel: 'score');
  List<ToolDto> _tools = paletteTools();

  /// Pages that are on the screen or near it. Others are not kept, since a page
  /// can take tens of megabytes.
  final Map<int, _PageImage> _images = {};
  EditorStateDto _state = EditorStateDto(
    changedPage: -1,
    mode: 0,
    pageCount: 0,
    pageWidth: 0,
    pageHeight: 0,
    columns: 1,
    alert: '',
    selection: const [],
    commands: Int32List(0),
    checked: Int32List(0),
    names: const [],
    canPaste: false,
    hasNotes: false,
    canBeam: false,
    hasBeamed: false,
    hasTupled: false,
    takesFrets: false,
    hasOctaveSigns: false,
    canUndo: false,
    canRedo: false,
    handles: const [],
    recording: '',
    flowing: false,
    unsaved: false,
    message: const [],
    opened: const [],
    next: 0,
  );

  /// Done when the user has seen the last alert.
  Future<void> _alerted = Future.value();

  /// The tool in the palette
  int _chosen = arrowTool;

  /// The one that the mouse uses. The Master Page and Work on Page Format have no others.
  int get _tool => _state.mode == 0 ? _chosen : arrowTool;


  Offset _palettePlace = _savedPalettePlace();

  static Offset _savedPalettePlace() {
    final place = palettePlace();
    return Offset(place[0].toDouble(), place[1].toDouble());
  }

  void _showOrHidePalette() {
    setState(() => _showsPalette = !_paletteShown);
    _tellCommands();
    _focus.requestFocus();
  }

  /// Columns and rows of the palette that are shown
  (int, int) _paletteSize = _savedPaletteSize();

  static (int, int) _savedPaletteSize() {
    final size = paletteSize();
    return (size[0], size[1]);
  }

  void _tellIfWrong(String problem) {
    if (problem.isNotEmpty) unawaited(_alert(problem));
  }

  /// What Enter switches back to from the arrow.
  int _oldTool = 0x71; // quarter note

  // The last answers, to begin with the next time.
  static bool _keyOnAllStaves = true;
  static TimeSigChoice _timeSig = (
    kind: 1,
    numerator: 4,
    denominator: 4,
    allStaves: true,
  );
  static int _slashes = 2;
  static String _rehearsalMark = 'A';
  static bool _parentheses = true;
  static String _chordFrame = 'x32010';
  static TempoDto _tempo = const TempoDto(
    text: '',
    metronome: '100',
    beat: 4,
    dotted: false,
    useMm: true,
    showMm: true,
    expanded: false,
  );
  static DurationChoice _duration = const DurationChoice();
  static int _modifier = modifierTools.first;
  static TransposeChoice _chromatic = const TransposeChoice();
  static TransposeChoice _diatonic = const TransposeChoice();
  static EndingChoice _ending = (label: 1, closedLeft: true, closedRight: true);

  /// The style of the last text. It is this score's, so it is not kept for others.
  TextStyleDto? _textStyle;
  static bool? _showsPalette;

  /// On a phone it would cover the score, so there it has to be asked for.
  bool get _paletteShown => _showsPalette ??= !isSmallScreen(context);
  static bool _barline = true;
  static bool _alwaysBarline = false;
  static ReformatChoice _reformat = const ReformatChoice();
  static bool _byPosition = false;

  /// The last action asked for. The next one starts when it is done.
  Future<void> _last = Future.value();
  _Drag? _drag;

  /// The part of the window that shows pages, where the mouse is on the screen, and what
  /// scrolls while it is dragged outside
  final GlobalKey _view = GlobalKey();
  Offset? _mouse;
  Timer? _scrolling;
  EntryMark? _mark;

  /// The handles while one is being dragged
  List<PointDto>? _pulledHandles;
  Future<void>? _pulling;

  /// When and where the button went down last, to know a double click
  (DateTime, int, Offset)? _lastDown;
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

  /// What Play plays, if there is a recording
  Hears _hears = Hears.recording;
  late final Together _together = Together(_beginAlong);

  /// What of the recording is played again and again, if anything
  RangeDto? _loop;

  /// Where the recording is to stop, or -1 for the end
  double _recordingUntil = -1;
  String _recordingProblem = '';

  /// There is one player, so only one score has a recording.
  static ScoreEditorState? _withRecording;

  /// While recording: looks whether anything has been played, or it has been too long.
  Timer? _listening;

  /// Whether that is in real time, not Step Record
  bool _inRealTime = false;
  bool get _isRecording => _listening != null;

  /// Looks where what is played is now. Not with every frame, or the whole window would be drawn again for
  /// each, even while nothing moves.
  Timer? _clock;
  ui.Image? _cursors;

  @override
  void initState() {
    super.initState();
    final place = widget.place;
    _scroll = ScrollController(initialScrollOffset: place.down);
    _across = ScrollController(initialScrollOffset: place.across);
    _scroll.addListener(() => place.down = _scroll.offset);
    _across.addListener(() => place.across = _across.offset);
    _loadCursors();
    editorSetPath(path: widget.path);
    // Not while the menus may be being built. This also tells what was copied from the
    // score that was open before.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _act(() => editorSetInsertByPosition(byPosition: _byPosition));
      // So the keys that choose tools work before the first click.
      _focus.requestFocus();
    });
  }

  /// Finish what is being done, before another score comes to the front.
  Future<void> settle() async {
    if (_isRecording) await _stopRecording();
    if (_state.flowing) await _askThen((_) => editorFlowStop());
    _stop();
    await _pulling;
    if (mounted && _drag != null) _cancelDrag();
    await _last;
  }

  /// `FixMenus`: what can be done now.
  void _tellCommands() {
    if (!mounted) return;
    final selected = _state.selection.isNotEmpty;
    final names = {for (final n in _state.names) n.code: n.text};
    VoidCallback? when(bool can, Future<EditorStateDto> Function() action) =>
        can ? () => _act(action) : null;
    if (_isRecording || _state.flowing) {
      widget.onCommandsChanged({});
      return;
    }
    if (_state.mode != 0) {
      widget.onCommandsChanged({
        // Its menu is there even when nothing in it can be used.
        if (_state.mode == 2) Command.hideStaff: const MenuCommand(null),
        for (final code in _state.commands)
          code: MenuCommand(
            () => _command(code),
            text: names[code],
            checked: _state.checked.contains(code),
          ),
        Command.undo: MenuCommand(
          when(_state.canUndo, editorUndo),
          text: names[Command.undo],
        ),
        Command.redraw: MenuCommand(_redrawAll),
      });
      return;
    }
    widget.onCommandsChanged({
      Command.save: MenuCommand(widget.readOnly ? null : save),
      Command.saveAs: MenuCommand(_saveAs),
      Command.exportMidi: MenuCommand(() => _export(Command.exportMidi, 'mid')),
      Command.exportMusicXml: MenuCommand(
        () => _export(Command.exportMusicXml, 'musicxml'),
      ),
      Command.exportGuitarPro: MenuCommand(
        () => _export(Command.exportGuitarPro, 'gp'),
      ),
      Command.midiMap: MenuCommand(_midiMap),
      Command.print: MenuCommand(_print),
      // There are PDFs now for what PostScript files were for.
      Command.savePostScript: MenuCommand(
        () => _export(Command.savePostScript, 'pdf'),
        text: 'Save PDF...',
      ),
      Command.saveSelectionNotelist: MenuCommand(
        selected ? () => _export(Command.saveSelectionNotelist, 'nl') : null,
      ),
      Command.undo: MenuCommand(
        when(_state.canUndo, editorUndo),
        text: names[Command.undo],
      ),
      Command.cut: MenuCommand(when(selected, editorCut)),
      Command.copy: MenuCommand(when(selected, editorCopy)),
      Command.paste: MenuCommand(
        // There may be something from another window, which only pasting can tell.
        _state.mode == 0 ? _paste : null,
        text: names[Command.paste],
      ),
      Command.clear: MenuCommand(when(selected, editorDelete)),
      Command.selectAll: MenuCommand(when(true, editorSelectAll)),
      Command.respace: MenuCommand(_respace),
      Command.reformat: MenuCommand(_askAndReformat),
      Command.justify: MenuCommand(
        () => _askThen((yes) => editorJustify(anyway: yes)),
      ),
      Command.insertByPosition: MenuCommand(
        () => _setByPosition(!_byPosition),
        checked: _byPosition,
      ),
      Command.beam: MenuCommand(
        when(_state.canBeam, editorBeam),
        text: _state.hasBeamed ? 'Unbeam Notes' : 'Beam Notes',
      ),
      Command.tuplet: MenuCommand(
        when(_state.hasNotes, editorTuplet),
        text: _state.hasTupled ? 'Remove Tuplet' : 'Create Tuplet',
      ),
      for (final code in _state.commands)
        code: MenuCommand(
          switch (code) {
            Command.setDuration => _setDuration,
            Command.transpose => () => _transpose(diatonic: false),
            Command.transposeDiatonic => () => _transpose(diatonic: true),
            Command.deleteRedundantAccidentals => _deleteRedundant,
            Command.addRedundantAccidentals => _addRedundant,
            Command.addModifiers => _addModifiers,
            Command.recordInsert || Command.recordMerge => () => _record(code),
            Command.octaveSign when !_state.hasOctaveSigns => _addOctaveSign,
            _ => () => _command(code),
          },
          text: code == Command.octaveSign && _state.hasOctaveSigns
              ? 'Remove Octave Sign'
              : names[code],
          checked: _state.checked.contains(code),
        ),
      Command.goToSelection: MenuCommand(
        selected || _state.caret != null ? _goToSelection : null,
      ),
      Command.redraw: MenuCommand(_redrawAll),
      Command.palette: MenuCommand(
        _showOrHidePalette,
        text: _paletteShown ? 'Hide Palette' : 'Show Palette',
      ),
      Command.playEntire: MenuCommand(() => _play(1)),
      Command.playFromSelection: MenuCommand(() => _play(2)),
      Command.playSelection: MenuCommand(selected ? () => _play(3) : null),
      // The original says these are on where it shows the measure being played.
      Command.mutePart: MenuCommand(
        _mutePart,
        checked: (editorMuteInfo()?.muted ?? 0) > 0,
      ),
      Command.playbackSpeed: MenuCommand(
        _setPlaybackSpeed,
        checked: playbackSpeed() != 100,
      ),
      Command.allNotesOff: MenuCommand(_allNotesOff),
      Command.playWithRecording: MenuCommand(
        _showRecording,
        checked: _recording != null,
      ),
      Command.stepRecordInsert: MenuCommand(() => _stepRecord(merge: false)),
      Command.stepRecordMerge: MenuCommand(() => _stepRecord(merge: true)),
    });
  }

  void _setByPosition(bool byPosition) {
    setState(() => _byPosition = byPosition);
    _act(() => editorSetInsertByPosition(byPosition: byPosition));
    _focus.requestFocus();
  }

  void _redrawAll() {
    for (final entry in _images.entries) {
      entry.value.look = null;
      _drawPage(entry.key);
    }
  }

  // ── Playing ───────────────────────────────────────────────

  /// Play all of the score (1), from the selection or insertion point on (2), or just
  /// what is selected (3). Or play from the notes `from` on. It is the recording that is played, if there
  /// is one and the user hasn't chosen the instruments.
  Future<void> _play(int what, {int? from}) async {
    _stop();
    // Not until what was done before is there.
    await _last;
    if (!mounted) return;
    if (_recording != null && _hears != Hears.instruments) return _playRecording(what);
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
      _stopAlong();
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
      _hears = Hears.recording;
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
    _stopAlong();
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
    _together.renew();
  }

  /// What came of a change of its barlines
  void _barlinesChanged(RecordingDto now) {
    setState(() => _recording = now);
    _together.renew();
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
    if (plays != _recordingPlays) {
      setState(() => _recordingPlays = plays);
      // It can have been stopped in its own player.
      if (!plays) _stopAlong();
    }
    if (!plays) return;
    final ms = recordingPosition();
    // Only just past it: what it says just after going somewhere else can still be from before.
    final until = _recordingUntil;
    if (until >= 0 && ms >= until && ms < until + 1000) {
      final loop = _loop;
      if (loop == null) return _stop();
      _together.renew();
      seekRecording(loop.from);
      return;
    }
    if (_hears == Hears.both) {
      _together.follow(
        recording: ms,
        percent: recordingSpeed(),
        instruments: playPosition().toDouble(),
      );
      final awaited = soundsAwaited();
      if (awaited != _soundsAwaited) setState(() => _soundsAwaited = awaited);
    }
    final barline = barlineAt(recording.barlines, ms);
    if (barline != _atBarline) {
      if (_barlineClicks && barline > _atBarline) clickForBarline();
      setState(() => _atBarline = barline);
    }
    _showPlayed(along, recordingInScore(ms: ms));
  }

  /// Have the instruments play along from there on.
  Future<void> _beginAlong(double ms, int percent) async {
    final problem = await recordingPlayAlong(ms: ms, percent: percent);
    // It can have been stopped since.
    if (!mounted || !_recordingPlays || _hears != Hears.both) return _stopAlong();
    if (problem.isEmpty) return;
    _hearWhat(Hears.recording);
    _tellIfWrong(problem);
  }

  void _stopAlong() {
    _together.renew();
    if (_playing == null) stopPlaying();
    _soundsAwaited = -1;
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
    if (range != null && _hears != Hears.instruments) seekRecording(range.from);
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
    _together.renew();
    setRecordingSpeed(playbackSpeed());
    seekRecording(math.max(0.0, range.from));
    playRecording();
    _focus.requestFocus();
  }

  /// The button in its bar: on from where it is, or for the instruments from the selection or insertion point
  void _playOrPause() {
    if (_hears == Hears.instruments) {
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

  /// Change between the recording, the instruments and both. If one is being heard, the other goes on from there.
  void _hearWhat(Hears what) {
    final before = _hears;
    if (what == before) return;
    if (what != Hears.instruments && before != Hears.instruments) {
      // The recording goes on.
      _stopAlong();
      setState(() => _hears = what);
      return;
    }
    final playing = before == Hears.instruments ? _playing : (_recordingPlays ? _along : null);
    final link = playing == null || playing.now < 0 ? null : playing.notes[playing.now].link;
    _stop();
    setState(() => _hears = what);
    if (link == null) return;
    if (what == Hears.instruments) {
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
    _together.renew();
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
      playing: _hears == Hears.instruments ? _playing != null : _recordingPlays,
      hears: _hears,
      speed: playbackSpeed(),
      loops: _loop != null,
      clicks: _barlineClicks,
      busy: _finding,
      onPlay: () {
        _playOrPause();
        _focus.requestFocus();
      },
      onHears: (what) {
        _hearWhat(what);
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

  /// Do a menu command, after asking what it needs to know.
  Future<void> _command(int code) async {
    await _last;
    if (!mounted) return;
    final form = editorForm(code: code);
    if (form == null) {
      return _askThen((yes) => editorCommand(code: code, anyway: yes));
    }
    List<String>? answers;
    while (true) {
      if (!mounted) return;
      answers = await askForm(
        context,
        form,
        before: answers,
        changed: (answers, changed) =>
            editorChangedForm(code: code, answers: answers, changed: changed),
      );
      if (answers == null) break;
      final given = answers;
      var refused = false;
      var next = 0;
      await _askThen((_) async {
        final result = await editorSubmit(code: code, answers: given);
        refused = result.refused;
        next = result.next;
        return result;
      });
      if (next != 0) return _command(next);
      if (!refused) break;
      // Something was wrong with an answer. Let the user change it.
      await _alerted;
    }
    _focus.requestFocus();
  }

  Future<void> _mutePart() async {
    await _last;
    if (!mounted) return;
    final now = editorMuteInfo();
    if (now == null) return;
    final mute = await askMutePart(context, part: now.number, name: now.name);
    if (mute != null) {
      editorMute(number: mute ? now.number : 0);
      _tellCommands();
    }
    _focus.requestFocus();
  }

  Future<void> _midiMap() async {
    await _last;
    if (!mounted) return;
    await showMidiMap(
      context,
      text: editorMidiMapText,
      install: () async {
        final path = await askOpenPath(context);
        if (path != null) await _act(() => editorSetMidiMap(path: path));
      },
      clear: () => _act(() => editorSetMidiMap(path: null)),
    );
    _focus.requestFocus();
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

  // ── Recording ─────────────────────────────────────────────

  /// Returns why that can't be, or empty. A browser asks the user first.
  Future<String> _openKeyboard() async {
    final problem = kIsWeb ? await allowKeyboards() : '';
    return problem.isEmpty ? openKeyboard() : problem;
  }

  /// Record Insert or Record Merge: in real time, after asking how.
  Future<void> _record(int code) async {
    _stop();
    await _last;
    if (!mounted || _isRecording) return;
    // If it can't be done here, this says why.
    if (editorForm(code: code) == null) return _command(code);
    final problem = await _openKeyboard();
    if (!mounted) return closeKeyboard();
    if (problem.isNotEmpty) {
      await _alert(problem);
      return;
    }
    await _command(code);
    if (!mounted || _state.recording.isEmpty) return closeKeyboard();
    setState(() {
      _inRealTime = true;
      _listening = Timer.periodic(const Duration(milliseconds: 200), (_) {
        if (editorTakeIsFull()) _stopTake(full: true);
      });
    });
    _tellCommands();
    _focus.requestFocus();
    final alert = await editorTakeStart();
    if (alert.isNotEmpty && mounted) {
      await _stopTake();
      if (mounted) await _alert(alert);
    }
  }

  Future<void> _stopTake({bool full = false}) async {
    if (!_isRecording) return;
    _listening?.cancel();
    _listening = null;
    var next = 0;
    await _askThen((_) async {
      final result = await editorTakeStop();
      next = result.next;
      return result;
    });
    closeKeyboard();
    if (!mounted) return;
    setState(() => _inRealTime = false);
    _tellCommands();
    if (full) await _alert("You've reached the time limit for one take.");
    if (next != 0) await _command(next);
    _focus.requestFocus();
  }

  // ── Step Record ───────────────────────────────────────────

  /// Enter what is played on a MIDI keyboard, with durations from the computer's.
  Future<void> _stepRecord({required bool merge}) async {
    _stop();
    await _last;
    if (!mounted || _isRecording) return;
    final tool = _tool == arrowTool ? _oldTool : _tool;
    final problem = await _openKeyboard();
    if (!mounted) return closeKeyboard();
    if (problem.isNotEmpty) {
      await _alert(problem);
      return;
    }
    await _askThen((_) => editorStepStart(merge: merge, tool: tool));
    if (_state.recording.isEmpty || !mounted) return closeKeyboard();
    var busy = false;
    setState(() {
      _listening = Timer.periodic(const Duration(milliseconds: 25), (_) async {
        if (busy || !editorStepWaiting()) return;
        busy = true;
        await _askThen((_) => editorStepPlay());
        busy = false;
        _checkRecording();
      });
    });
    _tellCommands();
    _focus.requestFocus();
  }

  /// It ends by itself when there is no room for more.
  void _checkRecording() {
    if (!_isRecording) return;
    final at = _state.caret;
    if (_state.recording.isNotEmpty) {
      if (at != null) {
        _bringIntoView(at);
        _bringAcross(at, evenIfFar: true);
      }
      return;
    }
    _endListening();
    if (mounted) setState(() {});
    _tellCommands();
  }

  void _endListening() {
    _listening?.cancel();
    _listening = null;
    closeKeyboard();
  }

  Future<void> _stopRecording() async {
    if (_inRealTime) return _stopTake();
    if (!_isRecording) return;
    _listening?.cancel();
    await _askThen((_) => editorStepStop());
    _checkRecording();
  }

  /// A key of the computer's keyboard while recording. Those for notes and rests also pick
  /// the tool.
  void _stepKey(KeyEvent event) {
    if (event is! KeyDownEvent) return;
    final escape = event.logicalKey == LogicalKeyboardKey.escape;
    final character = escape ? '\u001b' : _typed(event);
    if (character == null || character.isEmpty) return;
    final own = escape || character == ' ' || character == '.';
    final code = own ? -1 : toolCodeForKey(character: character);
    if (!own && !_tools.any((t) => t.code == code && t.ready)) return;
    if (!own) _pickTool(code);
    _stepTool(character, code);
  }

  Future<void> _stepTool(String character, int code) async {
    await _askThen((_) => editorStepKey(character: character, tool: code));
    _checkRecording();
  }

  /// Play the note that is being entered or moved, when it becomes another.
  void _sound(_Drag drag) {
    final halfLine = drag.halfLine;
    final now = halfLine == null ? null : (halfLine, drag.accidental);
    if (now == drag.heard) return;
    drag.heard = now;
    editorSilence();
    if (now == null) return;
    editorSound(
      tool: drag.tool,
      page: drag.page,
      x: drag.down.dx,
      y: drag.down.dy,
      pitchY: drag.pitchY,
      accidental: drag.accidental,
    );
  }

  // ── Moving around ─────────────────────────────────────────

  static const double _pageGap = 16;
  static const double _pageMargin = 24;

  /// Show a place on a page, with some room above it.
  void _scrollTo(int page, double y) {
    if (!_scroll.hasClients) return;
    final height = _pageSize.height * widget.zoom + _pageGap;
    final position = _scroll.position;
    final room = y == 0 ? 0.0 : position.viewportDimension / 4;
    final to = _pageMargin + page ~/ _columns * height + y * widget.zoom - room;
    _scroll.jumpTo(
      to.clamp(position.minScrollExtent, position.maxScrollExtent),
    );
  }

  /// Show a system, if it is not on the screen as a whole.
  void _bringIntoView(PageRectDto system) {
    if (!_scroll.hasClients) return;
    final position = _scroll.position;
    final page = _pageSize.height * widget.zoom + _pageGap;
    final start = _pageMargin + system.page ~/ _columns * page;
    final top = start + system.top * widget.zoom;
    final bottom = start + system.bottom * widget.zoom;
    final shown = position.pixels;
    if (top >= shown && bottom <= shown + position.viewportDimension) return;
    _scroll.jumpTo(
      (top - _pageGap).clamp(position.minScrollExtent, position.maxScrollExtent),
    );
  }

  /// Scroll sideways to something on a page that is wider than the window, if it is just
  /// past the edge.
  void _bringAcross(PageRectDto rect, {required bool evenIfFar}) {
    if (!_across.hasClients) return;
    final position = _across.position;
    final room = position.viewportDimension;
    final width = _pageSize.width * widget.zoom;
    final row = _columns * (width + _pageGap) - _pageGap;
    final page =
        (math.max(room, row + 2 * _pageMargin) - row) / 2 +
        rect.page % _columns * (width + _pageGap);
    final (left, right) = (
      page + rect.left * widget.zoom,
      page + rect.right * widget.zoom,
    );
    final shown = position.pixels;
    if (left >= shown && right <= shown + room) return;
    if (!evenIfFar && (left > shown + 1.5 * room || right < shown - room / 2)) return;
    _across.jumpTo(
      (left - room / 6).clamp(position.minScrollExtent, position.maxScrollExtent),
    );
  }

  /// Page Setup changes it.
  Size get _pageSize => _state.pageWidth > 0
      ? Size(_state.pageWidth, _state.pageHeight)
      : Size(widget.pages.width, widget.pages.height);

  /// Pages side by side, from Screen Page Layout
  int get _columns => math.max(1, _state.columns);

  /// Reformatting changes how many there are.
  int get _pageCount =>
      _state.pageCount > 0 ? _state.pageCount : widget.pages.count;

  /// `ScrollToPage` and `ScrollToLink`
  void _show(PageRectDto at) {
    if (!mounted) return;
    _scrollTo(at.page, at.top);
    if (at.right > at.left) _bringAcross(at, evenIfFar: true);
  }

  void _goToSelection() {
    final at = _state.selection.firstOrNull ?? _state.caret;
    if (at != null) _scrollTo(at.page, at.top);
  }

  @override
  void didUpdateWidget(ScoreEditor oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.readOnly != widget.readOnly) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _tellCommands());
    }
    if (oldWidget.zoom != widget.zoom) {
      _redrawSoon();
      // Stay at the same place in the score.
      if (_scroll.hasClients) {
        final to = _scroll.offset * widget.zoom / oldWidget.zoom;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted && _scroll.hasClients) _scroll.jumpTo(to);
        });
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final ratio = MediaQuery.devicePixelRatioOf(context);
    if (ratio != _pixelRatio) {
      _pixelRatio = ratio;
      _redrawSoon();
    }
  }

  Future<void> _loadCursors() async {
    final data = await rootBundle.load('assets/tool_cursors.png');
    final codec = await ui.instantiateImageCodec(data.buffer.asUint8List());
    final image = (await codec.getNextFrame()).image;
    codec.dispose();
    if (mounted) {
      setState(() => _cursors = image);
    } else {
      image.dispose();
    }
  }

  @override
  void dispose() {
    _cursors?.dispose();
    _redraw?.cancel();
    _scrolling?.cancel();
    if (_playing != null) stopPlaying();
    _endRecording();
    if (_isRecording) {
      _endListening();
      stopPlaying();
    }
    _stopClock();
    _scroll.dispose();
    _across.dispose();
    for (final page in _images.values) {
      page.image?.dispose();
    }
    _focus.dispose();
    super.dispose();
  }

  /// Resolution at which a page has one pixel for each of the screen's.
  double get _dpi => math.min(72 * widget.zoom * _pixelRatio, _maxDpi);

  /// Draw the visible pages again once the zoom has settled. Until then they are
  /// stretched.
  void _redrawSoon() {
    _redraw?.cancel();
    _redraw = Timer(const Duration(milliseconds: 150), () {
      for (final page in _images.keys.toList()) {
        _drawPage(page);
      }
    });
  }

  _PageImage _pageShown(int page) {
    final shown = _images[page] = _PageImage();
    _drawPage(page);
    return shown;
  }

  void _pageHidden(int page, _PageImage shown) {
    // It may be in another row by now.
    if (_images[page] == shown) _images.remove(page);
    final old = shown.image;
    // It may still be in the frame being built.
    if (old != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
    }
  }

  /// Draw a page as it is now, if it is visible.
  Future<void> _drawPage(int index) async {
    final page = _images[index];
    if (page == null) return;
    final turn = ++page.asked;
    final dpi = _dpi;
    final bitmap = await editorRenderPage(
      page: index,
      fontDir: widget.fontDir,
      dpi: dpi,
      shown: page.dpi == dpi ? page.look : null,
    );
    // Nothing on it has changed.
    if (bitmap.width == 0) return;
    final image = await rgbaToImage(bitmap.rgba, bitmap.width, bitmap.height);
    // It may have been hidden meanwhile, or a later drawing may be there already.
    if (!mounted || _images[index] != page || turn < page.shown) {
      image.dispose();
      return;
    }
    final old = page.image;
    setState(() {
      page.image = image;
      page.shown = turn;
      page.look = bitmap.look;
      page.dpi = dpi;
    });
    old?.dispose();
  }

  /// Do something to the score, then show the result. Actions run one at a time,
  /// in order, so quick clicks are not lost.
  Future<void> _act(Future<EditorStateDto> Function() action) {
    _stop();
    return _last = _last.then((_) => _run(action));
  }

  Future<void> _run(Future<EditorStateDto> Function() action) async {
    if (!mounted) return;
    final time = Stopwatch()..start();
    try {
      final state = await action();
      final problem = await deliverWritten();
      await _tellClipboard();
      if (state.changedPage >= 0) {
        await _drawPage(state.changedPage);
        if (kDebugMode) {
          debugPrint('[Nightingale] Redrawn in ${time.elapsedMilliseconds} ms');
        }
        // A tie or slur can go on to the next page.
        for (final page in _images.keys.toList()) {
          if (page != state.changedPage) unawaited(_drawPage(page));
        }
      }
      if (!mounted) return;
      setState(() => _state = state);
      if (state.changedPage >= 0) await _renewRecording();
      if (!mounted) return;
      if (state.opened.isNotEmpty) widget.onOpened(state.opened);
      final show = state.bringIntoView;
      if (show != null) {
        // There may be more pages now.
        WidgetsBinding.instance.addPostFrameCallback((_) => _show(show));
      }
      widget.onUnsavedChanged(state.unsaved);
      _tellCommands();
      final alerts = [state.alert, problem].where((a) => a.isNotEmpty);
      if (alerts.isNotEmpty) _alerted = _alert(alerts.join('\n\n'));
    } catch (e) {
      // Later actions must still run.
      debugPrint('[Nightingale] Edit failed: $e');
      if (mounted) _alert('Something went wrong: $e');
    }
  }

  Future<void> _alert(String message) {
    return showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text(message),
        actions: [
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }

  /// What a window put into the system's clipboard last. All scores of a window have one clipboard.
  static String _ownClip = '';

  /// Have other windows know what was just copied, if anything was.
  Future<void> _tellClipboard() async {
    final text = await editorNewClip();
    if (text.isEmpty) return;
    _ownClip = text;
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } catch (e) {
      // A browser may not allow it. Then it can only be pasted here.
      debugPrint('[Nightingale] Not in the system’s clipboard: $e');
    }
  }

  /// If another window copied something last, have that here.
  Future<void> _askClipboard() async {
    // A browser asks the user, which tests can't answer.
    if (kIsWeb && typedPaths) return;
    try {
      final text = (await Clipboard.getData(Clipboard.kTextPlain))?.text ?? '';
      // The ends of lines can have become others.
      final same = text.replaceAll('\r\n', '\n').trim() == _ownClip.trim();
      if (same || !isClip(text: text)) return;
      if (await editorTakeClip(text: text)) _ownClip = text;
    } catch (e) {
      debugPrint('[Nightingale] The system’s clipboard can’t be read: $e');
    }
  }

  /// Paste, after asking if there are too few staves below the insertion point.
  Future<void> _paste() async {
    await _last;
    await _askClipboard();
    if (!mounted) return;
    await _askThen((yes) => editorPaste(pin: yes));
  }

  /// Do something that may have to ask first: then it is asked again, with the answer yes.
  Future<void> _askThen(Future<AskedDto> Function(bool yes) action) async {
    var question = '';
    Future<EditorStateDto> run({required bool yes}) async {
      final result = await action(yes);
      question = result.question;
      return result.state;
    }

    await _act(() => run(yes: false));
    if (question.isEmpty || !mounted) return;
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text(question),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('OK'),
          ),
        ],
      ),
    );
    if (yes ?? false) await _act(() => run(yes: true));
    _focus.requestFocus();
  }

  Future<void> _respace() async {
    // Not until what was done before is there.
    await _last;
    if (!mounted) return;
    // With only a clef or key signature at the start of a system, it is about that.
    if (editorForm(code: Command.respace) != null) {
      return _command(Command.respace);
    }
    final now = editorSpacing();
    if (now == null) return;
    final percent = await askSpacing(context, least: now.least, most: now.most);
    if (percent != null && mounted) {
      await _askThen((yes) => editorRespace(percent: percent, reformat: yes));
    }
    _focus.requestFocus();
  }

  Future<void> _askAndReformat() async {
    await _last;
    if (!mounted) return;
    final range = editorReformatRange();
    if (range == null) return;
    final choice = await askReformat(
      context,
      title: range.title,
      titleMargin: range.hasFirst ? range.titleMargin : null,
      last: _reformat,
    );
    if (choice != null && mounted) {
      _reformat = choice;
      final how = ReformatDto(
        systems: choice.systems,
        measures: choice.limitMeasures ? choice.measures : 0,
        exactly: choice.exactly,
        justify: choice.justify,
        systemsPerPage: choice.limitSystems ? choice.systemsPerPage : 0,
        titleMargin: choice.titleMargin,
      );
      await _askThen((yes) => editorReformat(how: how, anyway: yes));
    }
    _focus.requestFocus();
  }

  Future<void> _transpose({required bool diatonic}) async {
    await _last;
    if (!mounted) return;
    final choice = await askTranspose(
      context,
      diatonic: diatonic,
      last: diatonic ? _diatonic : _chromatic,
    );
    if (choice != null && mounted) {
      if (diatonic) {
        _diatonic = choice;
      } else {
        _chromatic = choice;
      }
      final sign = choice.up ? 1 : -1;
      final interval = chromaticIntervals[diatonic ? 0 : choice.interval];
      await _askThen(
        (_) => editorTranspose(
          diatonic: diatonic,
          octaves: sign * choice.octaves,
          steps: sign * (diatonic ? choice.interval : interval.steps),
          semitones: sign * interval.semitones,
          slashes: choice.slashes,
        ),
      );
    }
    _focus.requestFocus();
  }

  static int _toolForKey(String character) =>
      toolCodeForKey(character: character);

  Future<void> _setDuration() async {
    await _last;
    if (!mounted) return;
    final choice = await askDuration(
      context,
      tools: _tools,
      last: _duration,
      toolForKey: _toolForKey,
    );
    if (choice != null && mounted) {
      _duration = choice;
      final how = SetDurationDto(
        written: choice.written,
        duration: choice.duration,
        dots: choice.dots,
        compact: choice.compact,
        played: choice.setPlayed ? choice.played : 0,
      );
      await _askThen((yes) => editorSetDuration(how: how, anyway: yes));
    }
    _focus.requestFocus();
  }

  Future<void> _addOctaveSign() async {
    await _last;
    if (!mounted) return;
    final kind = await askOctaveSign(context, above: editorOctaveSignAbove());
    if (kind != null && mounted) {
      await _askThen((_) => editorAddOctaveSign(kind: kind));
    }
    _focus.requestFocus();
  }

  Future<void> _addModifiers() async {
    await _last;
    if (!mounted) return;
    final tool = await askModifier(
      context,
      tools: _tools,
      last: _modifier,
      toolForKey: _toolForKey,
    );
    if (tool != null && mounted) {
      _modifier = tool;
      await _askThen((_) => editorAddModifiers(tool: tool));
    }
    _focus.requestFocus();
  }

  Future<void> _deleteRedundant() async {
    await _last;
    if (!mounted) return;
    final onlySoft = await askDeleteRedundant(context);
    if (onlySoft != null && mounted) {
      await _askThen(
        (_) => editorDeleteRedundantAccidentals(onlySoft: onlySoft),
      );
    }
    _focus.requestFocus();
  }

  Future<void> _addRedundant() async {
    await _last;
    if (!mounted) return;
    final naturals = await askAddRedundant(context);
    if (naturals != null && mounted) {
      await _askThen((_) => editorAddRedundantAccidentals(naturals: naturals));
    }
    _focus.requestFocus();
  }

  /// Save in the file the score is from, or ask where. False if it isn't saved.
  Future<bool> save() async {
    final path = widget.path;
    if (path == null || widget.readOnly) return _saveAs();
    await _act(() => editorSave(path: path));
    return !_state.unsaved;
  }

  Future<bool> _saveAs() async {
    final path = widget.path;
    var to = await askSavePath(
      context,
      name: '${widget.title}.ngl',
      directory: path == null ? null : folderOf(path),
    );
    if (to == null || !mounted) return false;
    if (!to.toLowerCase().endsWith('.ngl')) to = '$to.ngl';
    final file = to;
    await _act(() async {
      final state = await editorSave(path: file);
      if (state.alert.isEmpty) widget.onSavedAs(file);
      return state;
    });
    _focus.requestFocus();
    return !_state.unsaved;
  }

  Future<EditorStateDto> _exportTo(int code, String path) => editorExport(
    code: code,
    path: path,
    title: widget.title,
    fontDir: widget.fontDir,
  );

  /// Ask for a file, and save the score or what is selected there in another format.
  Future<void> _export(int code, String extension) async {
    final path = widget.path;
    final to = await askSavePath(
      context,
      name: '${widget.title}.$extension',
      directory: path == null ? null : folderOf(path),
    );
    if (to == null) return;
    await _act(() => _exportTo(code, to));
    _focus.requestFocus();
  }

  /// Print from the system's PDF viewer, which has the dialogs for it.
  Future<void> _print() async {
    final name = widget.title.replaceAll(RegExp(r'[/\\:]'), '_');
    if (kIsWeb) {
      var made = false;
      await _act(() async {
        final state = await _exportTo(Command.print, '/$name.pdf');
        made = state.alert.isEmpty;
        return state;
      });
      if (made && mounted) {
        await _alert('“$name.pdf” has been downloaded. Open it to print it.');
      }
      return _focus.requestFocus();
    }
    await _act(() async {
      final folder = await Directory.systemTemp.createTemp('nightingale');
      final file = '${folder.path}/$name.pdf';
      final state = await _exportTo(Command.print, file);
      if (state.alert.isEmpty) await openInViewer(file);
      return state;
    });
    _focus.requestFocus();
  }

  /// Keys are for the score from now on.
  void takeKeys() => _focus.requestFocus();

  void _pickTool(int code) {
    if (_state.mode != 0) return;
    setState(() {
      if (_tool != arrowTool) _oldTool = _tool;
      _chosen = code;
    });
  }

  /// The character of a key. With the Shift key, the digits of the number pad are for those
  /// above the letters, which give rests: `TranslatePalChar`.
  static String? _typed(KeyEvent event) {
    final character = event.character;
    final digit = _numberPad.indexOf(event.physicalKey);
    final shifted = HardwareKeyboard.instance.isShiftPressed;
    return digit >= 0 && shifted ? ')!@#\$%^&*('[digit] : character;
  }

  static const _numberPad = [
    PhysicalKeyboardKey.numpad0, PhysicalKeyboardKey.numpad1,
    PhysicalKeyboardKey.numpad2, PhysicalKeyboardKey.numpad3,
    PhysicalKeyboardKey.numpad4, PhysicalKeyboardKey.numpad5,
    PhysicalKeyboardKey.numpad6, PhysicalKeyboardKey.numpad7,
    PhysicalKeyboardKey.numpad8, PhysicalKeyboardKey.numpad9, //
  ];

  // ── Keyboard ──────────────────────────────────────────────

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    if (_isRecording) {
      if (keyboard.isMetaPressed || keyboard.isControlPressed) {
        return KeyEventResult.ignored;
      }
      if (_inRealTime) {
        if (event is KeyDownEvent) _stopTake();
      } else {
        _stepKey(event);
      }
      return KeyEventResult.handled;
    }
    final key = event.logicalKey;
    if (_recordingPlays && !keyboard.isMetaPressed && !keyboard.isControlPressed) {
      if (key == LogicalKeyboardKey.keyT || key == LogicalKeyboardKey.escape) {
        if (event is KeyDownEvent) {
          key == LogicalKeyboardKey.keyT ? _tapBarline() : _stop();
        }
        return KeyEventResult.handled;
      }
    }
    if (_state.flowing) {
      _flowKey(event);
      return KeyEventResult.handled;
    }
    // The original needs a command or a click to stop. As after a click, what was heard is selected, so that it
    // can go on from there. A recording stays where it is anyway.
    final plays = _playing != null || _recordingPlays;
    if (key == LogicalKeyboardKey.space && (plays || _recording != null)) {
      if (event is KeyDownEvent) plays ? _stop(select: _playing != null) : _playOrPause();
      return KeyEventResult.handled;
    }
    if (_playing != null || _recordingPlays) {
      // Command-period stops, and Command-slash also selects what was being played.
      final command = keyboard.isMetaPressed || keyboard.isControlPressed;
      final select = command && key == LogicalKeyboardKey.slash;
      if (select ||
          command && key == LogicalKeyboardKey.period ||
          key == LogicalKeyboardKey.escape) {
        _stop(select: select);
        return KeyEventResult.handled;
      }
    }
    if (keyboard.isMetaPressed || keyboard.isControlPressed) {
      final arrow = switch (key) {
        LogicalKeyboardKey.arrowLeft => (-1, 0),
        LogicalKeyboardKey.arrowRight => (1, 0),
        LogicalKeyboardKey.arrowUp => (0, -1),
        LogicalKeyboardKey.arrowDown => (0, 1),
        _ => null,
      };
      if (arrow != null) {
        final (right, down) = arrow;
        final zoom = widget.zoom;
        unawaited(
          _askThen((_) => editorNudge(right: right, down: down, zoom: zoom)),
        );
        return KeyEventResult.handled;
      }
      // The menus have the others. The original has no Redo there: its Undo undoes
      // itself.
      if (key != LogicalKeyboardKey.keyZ || !keyboard.isShiftPressed) {
        return KeyEventResult.ignored;
      }
      _act(editorRedo);
      return KeyEventResult.handled;
    }
    // With the Option key they move notes of tablature to the next string.
    final string = switch (key) {
      LogicalKeyboardKey.arrowUp when keyboard.isAltPressed => Command.higherString,
      LogicalKeyboardKey.arrowDown when keyboard.isAltPressed => Command.lowerString,
      _ => null,
    };
    if (string != null && _state.commands.contains(string)) {
      unawaited(_command(string));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.backspace || key == LogicalKeyboardKey.delete) {
      // In the Master Page, it is for the selected part.
      if (_state.mode == 1) {
        if (_state.commands.contains(Command.deletePart)) {
          unawaited(_command(Command.deletePart));
        }
        return KeyEventResult.handled;
      }
      _act(editorDelete);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.numpadEnter) {
      _pickTool(_tool == arrowTool ? _oldTool : arrowTool);
      return KeyEventResult.handled;
    }
    final character = _typed(event);
    if (character == null || character.isEmpty) return KeyEventResult.ignored;
    if (_state.takesFrets && character.length == 1) {
      final digit = int.tryParse(character);
      if (digit != null) {
        _typeFret(digit);
        return KeyEventResult.handled;
      }
    }
    final code = toolCodeForKey(character: character);
    final ready = _tools.any((t) => t.code == code && t.ready);
    if (!ready) return KeyEventResult.ignored;
    _pickTool(code);
    return KeyEventResult.handled;
  }

  /// When the last digit of a fret was typed
  DateTime? _digitAt;

  /// Two digits soon after each other are one fret.
  void _typeFret(int digit) {
    final now = DateTime.now();
    final last = _digitAt;
    final soon = last != null && now.difference(last).inMilliseconds < 1000;
    _digitAt = now;
    unawaited(_askThen((_) => editorTypeFret(digit: digit, soon: soon)));
  }

  // ── Flow In Text ──────────────────────────────────────────

  /// Where the button went down while words are flowed in, and where the mouse is
  ({int page, Offset down, Offset at})? _flowDown;

  static bool get _again => HardwareKeyboard.instance.isAltPressed;
  static bool get _centered => !HardwareKeyboard.instance.isShiftPressed;

  /// The keys of `FlowInTextObjects`. Others do nothing.
  void _flowKey(KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    final command = keyboard.isMetaPressed || keyboard.isControlPressed;
    final (again, centered) = (_again, _centered);
    switch (event.logicalKey) {
      case LogicalKeyboardKey.escape:
      case LogicalKeyboardKey.period when command:
        unawaited(_askThen((_) => editorFlowStop()));
      case LogicalKeyboardKey.tab:
        unawaited(
          _askThen((_) => editorFlowNext(again: again, centered: centered)),
        );
      case LogicalKeyboardKey.backspace:
        unawaited(_askThen((_) => editorFlowBack()));
      default:
    }
  }

  void _flowClick() {
    final mouse = _flowDown;
    _flowDown = null;
    setState(() => _attached = const {});
    if (mouse == null) return;
    final (:page, :down, :at) = mouse;
    final dragged = (at.dy - down.dy).abs() * widget.zoom > 2;
    final (again, centered) = (_again, _centered);
    unawaited(
      _askThen(
        (_) => editorFlowClick(
          page: page,
          x: down.dx,
          y: down.dy,
          pitchY: dragged ? at.dy : null,
          again: again,
          centered: centered,
        ),
      ),
    );
  }

  // ── Mouse ─────────────────────────────────────────────────

  /// `AutoScroll`: while something is dragged outside of what is shown of the score, scroll
  /// that way. Not when entering notes, which is given up there.
  void _scrollAlong() {
    final drag = _drag;
    final mouse = _mouse;
    final view = _view.currentContext?.findRenderObject();
    if (drag == null || mouse == null || view is! RenderBox) return;
    if (!drag.symbol && _feedback(drag) != null) return;
    final at = view.globalToLocal(mouse);
    const unit = 24.0;
    double along(ScrollController controller, double at, double room) {
      if (!controller.hasClients || at >= 0 && at < room) return 0;
      final position = controller.position;
      final before = position.pixels;
      controller.jumpTo(
        (before + (at < 0 ? -unit : unit))
            .clamp(position.minScrollExtent, position.maxScrollExtent),
      );
      return position.pixels - before;
    }

    final moved = Offset(
      along(_across, at.dx, view.size.width),
      along(_scroll, at.dy, view.size.height),
    );
    if (moved != Offset.zero) _onMove(drag.at + moved / widget.zoom);
  }

  void _startScrolling() {
    _scrolling?.cancel();
    _scrolling = Timer.periodic(
      const Duration(milliseconds: 50),
      (_) => _scrollAlong(),
    );
  }

  void _onDown(int page, Offset at) {
    _focus.requestFocus();
    if (_isRecording) {
      _stopRecording();
      return;
    }
    if (_playing != null || _recordingPlays) {
      _stop(select: true);
      return;
    }
    if (_state.flowing) {
      _flowDown = (page: page, down: at, at: at);
      setState(() => _attached = _attachedWith(_tool, page, at, at));
      return;
    }
    // As in the original, dragging with the Option key moves things.
    final option = HardwareKeyboard.instance.isAltPressed;
    if (_tool == arrowTool && _state.mode == 0) {
      final now = DateTime.now();
      final last = _lastDown;
      _lastDown = (now, page, at);
      if (last != null &&
          last.$2 == page &&
          (last.$3 - at).distance * widget.zoom < 4 &&
          now.difference(last.$1) < const Duration(milliseconds: 400)) {
        _lastDown = null;
        // What it is attached to is shown until the button comes up.
        _opening = (page: page, at: at, since: now);
        setState(() => _attached = _attachMarks(
          editorAttachmentsAt(page: page, x: at.dx, y: at.dy),
        ));
        return;
      }
      if (editorGrab(page: page, x: at.dx, y: at.dy, option: option)) {
        setState(() => _drag = _Drag(page, at, arrowTool)..symbol = true);
        _startScrolling();
        return;
      }
    }
    final drag = _Drag(page, at, option && _tool == arrowTool && _state.mode == 0 ? dragTool : _tool);
    if (slurTools.contains(drag.tool)) {
      drag.curvesUp = editorSlurCurvesUp(page: page, x: at.dx, y: at.dy);
    }
    setState(() {
      _drag = drag;
      _mark = _feedback(drag)?.mark;
      _attached = _attachedWith(drag.tool, page, at, at);
    });
    _startScrolling();
    _sound(drag);
  }

  /// What was double-clicked, until the button comes up
  ({int page, Offset at, DateTime since})? _opening;

  /// By their pages, the lines that show what something is attached to
  Map<int, List<AttachMark>> _attached = const {};

  static Map<int, List<AttachMark>> _attachMarks(List<AttachLineDto> all) {
    final marks = <int, List<AttachMark>>{};
    for (final l in all) {
      marks.putIfAbsent(l.page, () => []).add((
        x: l.x,
        top: l.top,
        bottom: l.bottom,
        staffTop: l.staffTop,
        staffBottom: l.staffBottom,
      ));
    }
    return marks;
  }

  Map<int, List<AttachMark>> _attachedWith(
    int tool,
    int page,
    Offset down,
    Offset at,
  ) => _attachMarks(
    editorAttachedWith(
      tool: tool,
      page: page,
      x: down.dx,
      y: down.dy,
      toX: at.dx,
      toY: at.dy,
    ),
  );

  /// `HILITE_TICKS`: the lines are there for a fifth of a second at least.
  Future<void> _openWhenSeen(({int page, Offset at, DateTime since}) it) async {
    if (_attached.isNotEmpty) {
      final left =
          const Duration(milliseconds: 200) -
          DateTime.now().difference(it.since);
      if (left > Duration.zero) await Future<void>.delayed(left);
      if (!mounted) return;
      setState(() => _attached = const {});
    }
    await _openSymbol(it.page, it.at);
  }

  /// Double-clicking shows the handles of a slur, hairpin, line or beam, and asks how to
  /// change most other things.
  Future<void> _openSymbol(int page, Offset at) async {
    var next = 0;
    await _askThen((_) async {
      final result = await editorOpenSymbol(page: page, x: at.dx, y: at.dy);
      next = result.next;
      return result;
    });
    if (next != 0) await _command(next);
  }

  Future<PulledDto> _pullTo(_Drag drag) {
    final keyboard = HardwareKeyboard.instance;
    drag.pulledTo = drag.at;
    return editorPull(
      page: drag.page,
      x: drag.at.dx,
      y: drag.at.dy,
      shift: keyboard.isShiftPressed,
      option: keyboard.isAltPressed,
    );
  }

  /// Draw the page with what is being dragged where the mouse is, as often as that can be
  /// done.
  Future<void> _pull(_Drag drag) async {
    // So that `_pulling` is set before this ends.
    await Future<void>.value();
    try {
      while (mounted && _drag == drag && drag.pulledTo != drag.at) {
        final pulled = await _pullTo(drag);
        if (pulled.pitch) {
          // A note going up or down has its own way to show it.
          drag.symbol = false;
          drag.tool = dragTool;
          if (mounted && _drag == drag) _onMove(drag.at);
          return;
        }
        if (!mounted || _drag != drag) break;
        if (pulled.page < 0) continue;
        await _drawPage(pulled.page);
        if (mounted) setState(() => _pulledHandles = pulled.handles);
      }
    } finally {
      _pulling = null;
    }
  }

  Future<void> _letGo(_Drag drag) async {
    _scrolling?.cancel();
    setState(() => _drag = null);
    await _pulling;
    await _act(() async {
      // Where the button came up.
      if (!drag.symbol || (await _pullTo(drag)).pitch) {
        return editorClick(
          tool: dragTool,
          page: drag.page,
          x: drag.down.dx,
          y: drag.down.dy,
          pitchY: drag.at.dy,
          accidental: 0,
          upX: drag.at.dx,
          upY: drag.at.dy,
          extend: false,
          add: false,
        );
      }
      return (await editorLetGo()).state;
    });
    if (mounted) setState(() => _pulledHandles = null);
  }

  void _onMove(Offset at) {
    if (_flowDown case final mouse?) {
      _flowDown = (page: mouse.page, down: mouse.down, at: at);
      return;
    }
    final drag = _drag;
    if (drag == null) return;
    drag.at = at;
    if (drag.symbol) {
      _pulling ??= _pull(drag);
      return;
    }
    if (drag.tool == threaderTool) {
      setState(() => drag.path.add(at));
      return;
    }
    final keyboard = HardwareKeyboard.instance;
    // Drags with a modifier key are measured in screen pixels.
    final accidental = keyboard.isShiftPressed
        ? dragAccidental(
            tool: drag.tool,
            dy: (at.dy - drag.pitchY) * widget.zoom,
          )
        : null;
    if (slurTools.contains(drag.tool) || drag.tool == arrowTool) {
      drag.pitchY = at.dy;
    } else if (accidental != null) {
      drag.accidental = accidental;
    } else if (drag.tool != dragTool &&
        (keyboard.isMetaPressed || keyboard.isControlPressed)) {
      drag.tool = dragDuration(
        tool: _tool,
        dx: (at.dx - drag.down.dx) * widget.zoom,
      );
    } else {
      drag.pitchY = at.dy;
      drag.accidental = 0;
      if (drag.tool != dragTool) drag.tool = _tool;
    }
    final mark = _feedback(drag)?.mark;
    setState(() {
      _mark = mark;
      _attached = _attachedWith(drag.tool, drag.page, drag.down, at);
    });
    _sound(drag);
  }

  void _onUp(Offset at) {
    if (_opening case final opening?) {
      _opening = null;
      unawaited(_openWhenSeen(opening));
      return;
    }
    if (_flowDown != null) return _flowClick();
    final drag = _drag;
    if (drag == null) return;
    drag.at = at;
    if (drag.symbol) {
      unawaited(_letGo(drag));
      return;
    }
    final feedback = _feedback(drag);
    _cancelDrag();
    // Letting go of a note away from the system cancels it.
    if (feedback != null && !feedback.inside) return;
    if (drag.tool != _tool && drag.tool != dragTool) _pickTool(drag.tool);
    if (textTools.contains(drag.tool) || drag.tool == chordFrameTool) {
      unawaited(_askAndAddText(drag));
      return;
    }
    if (drag.tool == threaderTool) {
      _act(
        () => editorThread(
          page: drag.page,
          xs: Float64List.fromList([for (final p in drag.path) p.dx]),
          ys: Float64List.fromList([for (final p in drag.path) p.dy]),
          extend: drag.extend,
          texts: drag.texts,
        ),
      );
      return;
    }
    if (drag.tool == patchTool || drag.tool == panTool) {
      unawaited(_addPatch(drag));
      return;
    }
    final asksSlashes = drag.tool == tremoloTool && feedback != null;
    if (asksSlashes ||
        drag.tool == keySigTool ||
        drag.tool == timeSigTool ||
        maybeBarlineTools.contains(drag.tool)) {
      unawaited(_askAndAdd(drag));
      return;
    }
    unawaited(_enter(drag));
  }

  Future<void> _enter(_Drag drag) async {
    var next = 0;
    await _act(() async {
      final state = await editorClick(
        tool: drag.tool,
        page: drag.page,
        x: drag.down.dx,
        y: drag.down.dy,
        pitchY: drag.pitchY,
        accidental: drag.accidental,
        upX: drag.at.dx,
        upY: drag.at.dy,
        extend: drag.extend,
        add: drag.add,
      );
      next = state.next;
      return state;
    });
    // A tie that carries an accidental asks first.
    if (next != 0) await _command(next);
  }

  /// Enter what the original asks about first.
  Future<void> _askAndAdd(_Drag drag) async {
    final (page, x, y) = (drag.page, drag.down.dx, drag.down.dy);
    if (drag.tool == keySigTool) {
      final choice = await askKeySig(context, allStaves: _keyOnAllStaves);
      if (choice == null) return;
      _keyOnAllStaves = choice.allStaves;
      await _act(
        () => editorAddKeySig(
          page: page,
          x: x,
          y: y,
          sharps: choice.sharps,
          allStaves: choice.allStaves,
        ),
      );
    } else if (drag.tool == timeSigTool) {
      final choice = await askTimeSig(context, _timeSig);
      if (choice == null) return;
      _timeSig = choice;
      await _act(
        () => editorAddTimeSig(
          page: page,
          x: x,
          y: y,
          kind: choice.kind,
          numerator: choice.numerator,
          denominator: choice.denominator,
          allStaves: choice.allStaves,
        ),
      );
    } else if (drag.tool == tremoloTool) {
      final slashes = await askSlashes(context, _slashes);
      if (slashes == null) return;
      _slashes = slashes;
      await _act(
        () => editorAddTremolo(page: page, x: x, y: y, slashes: slashes),
      );
    } else {
      if (!_alwaysBarline) {
        final choice = await askBarline(context, barline: _barline);
        if (choice == null) return;
        _barline = choice.barline;
        _alwaysBarline = choice.always;
      }
      final barline = _barline;
      await _act(
        () => editorAddBar(
          tool: drag.tool,
          page: page,
          x: x,
          y: y,
          barline: barline,
        ),
      );
    }
  }

  Future<void> _addPatch(_Drag drag) async {
    final mouse = MouseDto(
      page: drag.page,
      x: drag.down.dx,
      y: drag.down.dy,
      pitchY: drag.pitchY,
      upX: drag.at.dx,
      upY: drag.at.dy,
    );
    var next = 0;
    await _askThen((_) async {
      final result = await editorAskPatch(
        mouse: mouse,
        pan: drag.tool == panTool,
      );
      next = result.next;
      return result;
    });
    if (next != 0) await _command(next);
  }

  /// Enter text, a tempo mark or an ending, after asking what.
  Future<void> _askAndAddText(_Drag drag) async {
    final mouse = MouseDto(
      page: drag.page,
      x: drag.down.dx,
      y: drag.down.dy,
      pitchY: drag.pitchY,
      upX: drag.at.dx,
      upY: drag.at.dy,
    );
    // Not until what was done before is there.
    await _last;
    if (!mounted) return;
    final problem = editorTextProblem(tool: drag.tool, mouse: mouse);
    if (problem != null) {
      if (problem.isNotEmpty) await _alert(problem);
      return;
    }
    switch (drag.tool) {
      case textTool:
        final styles = editorTextStyles();
        if (styles.isEmpty) return;
        final choice = await askText(
          context,
          styles: styles,
          fonts: editorFonts(),
          last: _textStyle ?? styles.first,
        );
        if (choice == null) return;
        _textStyle = choice.style;
        await _act(
          () => editorAddText(
            mouse: mouse,
            text: choice.text,
            style: choice.style,
            expanded: choice.expanded,
          ),
        );
      case rehearsalTool:
        final text = await askRehearsalMark(context, _rehearsalMark);
        if (text == null) return;
        _rehearsalMark = text;
        await _act(
          () => editorAddLabel(
            tool: drag.tool,
            mouse: mouse,
            text: text,
            parentheses: false,
          ),
        );
      case chordSymbolTool:
        final choice = await askChordSymbol(
          context,
          parentheses: _parentheses,
        );
        if (choice == null) return;
        _parentheses = choice.parentheses;
        await _act(
          () => editorAddLabel(
            tool: drag.tool,
            mouse: mouse,
            text: choice.text,
            parentheses: choice.parentheses,
          ),
        );
      case chordFrameTool:
        final text = await askChordFrame(context, _chordFrame);
        if (text == null) return;
        _chordFrame = text;
        await _act(() => editorAddChordFrame(mouse: mouse, text: text));
      case tempoTool:
        final tempo = await askTempo(context, _tempo);
        if (tempo == null) return;
        _tempo = tempo;
        await _act(() => editorAddTempo(mouse: mouse, tempo: tempo));
      case endingTool:
        final choice = await askEnding(
          context,
          labels: endingLabels(),
          last: _ending,
        );
        if (choice == null) return;
        _ending = choice;
        await _act(
          () => editorAddEnding(
            mouse: mouse,
            label: choice.label,
            closedLeft: choice.closedLeft,
            closedRight: choice.closedRight,
          ),
        );
    }
  }

  void _cancelDrag() {
    _scrolling?.cancel();
    if (_drag?.heard != null) editorSilence();
    if (_drag?.symbol ?? false) {
      editorDrop();
      _redrawAll();
    }
    setState(() {
      _drag = null;
      _mark = null;
      _opening = null;
      _flowDown = null;
      _attached = const {};
    });
  }

  /// What to show for a note or rest being entered. The mark is null when the
  /// mouse is away from the system.
  ({EntryMark? mark, bool inside})? _feedback(_Drag drag) {
    final f = editorEntryFeedback(
      tool: drag.tool,
      page: drag.page,
      downX: drag.down.dx,
      downY: drag.down.dy,
      x: drag.at.dx,
      y: drag.at.dy,
      pitchY: drag.pitchY,
    );
    drag.halfLine = f != null && f.inside ? f.halfLine : null;
    if (f == null) return null;
    if (!f.inside) return (mark: null, inside: false);
    drag.highest = math.min(drag.highest, f.halfLine);
    drag.lowest = math.max(drag.lowest, f.halfLine);
    double height(int halfLine) => f.staffTop + halfLine * f.lineSpace / 2;
    final mark = EntryMark(
      bar: Rect.fromLTRB(f.bar.left, f.bar.top, f.bar.right, f.bar.bottom),
      ledgerLines: [
        for (var l = -2; l >= drag.highest; l -= 2) height(l),
        for (var l = 2 * f.staffLines; l <= drag.lowest; l += 2) height(l),
      ],
      ledgerLength: f.lineSpace,
      staffMiddle: height(f.staffLines - 1),
      accidental: drag.accidental,
    );
    return (mark: mark, inside: true);
  }

  // ── Layout ────────────────────────────────────────────────

  @override
  Widget build(BuildContext context) {
    final score = Column(
      children: [
        if (_isRecording) _recordingBar(),
        Expanded(child: _pages()),
        if (_recording case final recording?) _recordingPlayerBar(recording),
        _messageBox(),
      ],
    );
    return Focus(
      focusNode: _focus,
      autofocus: true,
      onKeyEvent: _onKey,
      child: widget.developer
          ? Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(child: score),
                if (_paletteShown)
                  SingleChildScrollView(
                    padding: const EdgeInsets.all(8),
                    child: _palette(),
                  ),
              ],
            )
          : Stack(
              children: [
                Positioned.fill(child: score),
                // A phone has no keys to stop it with. The bar of a recording has its own button.
                if (_playing != null && _recording == null && isSmallScreen(context))
                  Positioned(
                    right: 24,
                    bottom: 44,
                    child: FloatingActionButton(
                      tooltip: 'Stop',
                      onPressed: () => _stop(select: true),
                      child: const Icon(Icons.stop),
                    ),
                  ),
                if (_paletteShown && _state.mode == 0)
                  Positioned.fill(
                    child: FloatingPalette(
                      place: _palettePlace,
                      onMoved: (place) {
                        _palettePlace = place;
                        _tellIfWrong(
                          setPalettePlace(
                            left: place.dx.round(),
                            top: place.dy.round(),
                          ),
                        );
                      },
                      onClosed: _showOrHidePalette,
                      child: _palette(),
                    ),
                  ),
              ],
            ),
    );
  }

  /// `DrawMessageBox`: where the selection is, and how large the score is shown
  Widget _messageBox() {
    final colors = Theme.of(context).colorScheme;
    final style = TextStyle(fontSize: 11, color: colors.onSurfaceVariant);
    final [before, after] = _state.message.length == 2
        ? _state.message
        : ['', ''];
    final percent = (widget.zoom * 100).round();
    return Container(
      height: 20,
      width: double.infinity,
      color: colors.surfaceContainerLow,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      alignment: Alignment.centerLeft,
      child: Text.rich(
        key: const ValueKey('message'),
        TextSpan(
          text: percent == 100 ? before : '$before   $percent%',
          children: [
            if (_soundsAwaited >= 0)
              TextSpan(text: '   Fetching the instruments… $_soundsAwaited%'),
            if (after.isNotEmpty)
              TextSpan(
                text: '   $after',
                style: const TextStyle(fontWeight: FontWeight.bold),
              ),
          ],
        ),
        style: style,
      ),
    );
  }

  /// `RecordMessage`
  Widget _recordingBar() {
    return Container(
      width: double.infinity,
      color: Colors.black,
      padding: const EdgeInsets.all(6),
      child: Text(
        _state.recording,
        style: const TextStyle(color: Colors.white, fontSize: 13),
      ),
    );
  }

  Widget _palette() {
    return ToolPalette(
      tools: _tools,
      selected: _drag?.tool ?? _tool,
      onSelected: (tool) {
        _pickTool(tool.code);
        if (_isRecording && !_inRealTime) _stepTool('', tool.code);
        _focus.requestFocus();
      },
      size: _paletteSize,
      onResized: (across, down) => setState(() {
        _paletteSize = (across, down);
        _tellIfWrong(setPaletteSize(across: across, down: down));
      }),
      onSwapped: (one, other) => setState(() {
        _tellIfWrong(swapTools(one: one, other: other));
        _tools = paletteTools();
      }),
    );
  }

  /// What the pages lie on. The original always shows scroll bars.
  Widget _desk(Widget pages) {
    if (widget.developer) {
      return Container(key: _view, color: Colors.grey.shade200, child: pages);
    }
    Widget bar(ScrollController controller, int depth, Widget child) =>
        RawScrollbar(
          controller: controller,
          thumbVisibility: true,
          trackVisibility: true,
          thickness: 14,
          thumbColor: const Color(0xFFB0B0B0),
          trackColor: const Color(0xFFEEEEEE),
          trackBorderColor: const Color(0xFFA0A0A0),
          notificationPredicate: (n) => n.depth == depth,
          child: child,
        );
    return PaperBack(
      key: _view,
      child: ScrollConfiguration(
        behavior: ScrollConfiguration.of(context).copyWith(scrollbars: false),
        child: bar(_scroll, 1, bar(_across, 0, pages)),
      ),
    );
  }

  Widget _pages() {
    final size = _pageSize * widget.zoom;
    final columns = _columns;
    return Listener(
      onPointerDown: (event) => _mouse = event.position,
      onPointerMove: (event) => _mouse = event.position,
      child: _desk(
      LayoutBuilder(
        builder: (context, room) => SingleChildScrollView(
          controller: _across,
          scrollDirection: Axis.horizontal,
          child: SizedBox(
            width: math.max(
              room.maxWidth,
              columns * (size.width + _pageGap) - _pageGap + 2 * _pageMargin,
            ),
            height: room.maxHeight,
            child: ListView.builder(
              controller: _scroll,
              padding: const EdgeInsets.symmetric(vertical: _pageMargin),
              itemCount: (_pageCount + columns - 1) ~/ columns,
              itemExtent: size.height + _pageGap,
              itemBuilder: (context, row) => Row(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: _pageGap,
                children: [
                  for (var i = row * columns; i < (row + 1) * columns; i++)
                    if (i < _pageCount)
                      _WhileShown(
                        key: ValueKey(i),
                        keep: _drag?.page == i,
                        onShown: () => _pageShown(i),
                        onHidden: (shown) => _pageHidden(i, shown),
                        child: _page(i),
                      )
                    else
                      SizedBox(width: size.width),
                ],
              ),
            ),
          ),
        ),
      ),
      ),
    );
  }

  Widget _page(int index) {
    return ScorePage(
      image: _images[index]?.image,
      pageSize: _pageSize,
      zoom: widget.zoom,
      selection: [
        for (final r in _state.selection)
          if (r.page == index && !(_drag?.symbol ?? false)) Rect.fromLTRB(r.left, r.top, r.right, r.bottom),
      ],
      caret: _caret(index),
      wipe: _drag?.page == index ? _wipe(_drag!) : null,
      playing: _playedNow(index),
      mark: _drag?.page == index ? _mark : null,
      slur: _drag?.page == index ? _slur(_drag!) : null,
      hairpin: _drag?.page == index ? _hairpin(_drag!) : null,
      lines: _drag?.page == index ? _lines(_drag!) : const [],
      handles: [
        for (final h in _pulledHandles ?? _state.handles)
          if (h.page == index) Offset(h.x, h.y),
      ],
      attached: _attached[index] ?? const [],
      cursor: _state.flowing ? null : _cursor(_drag?.tool ?? _tool),
      onDown: (at) => _onDown(index, at),
      onMove: _onMove,
      onUp: _onUp,
      onCancel: _cancelDrag,
    );
  }

  Rect? _playedNow(int page) {
    final r = (_playing ?? _along)?.rect;
    if (r == null || r.page != page) return null;
    return Rect.fromLTRB(r.left, r.top, r.right, r.bottom);
  }

  Rect? _caret(int page) {
    final r = _playing == null ? _state.caret : null;
    if (r == null || r.page != page) return null;
    return Rect.fromLTRB(r.left, r.top, r.right, r.bottom);
  }

  /// The slur being drawn, once it is long enough not to mean the next note.
  SlurMark? _slur(_Drag drag) {
    final up = drag.curvesUp;
    if (up == null || (drag.at.dx - drag.down.dx).abs() < 2) return null;
    return SlurMark(from: drag.down, to: drag.at, curvesUp: up);
  }

  /// What the arrow has passed over, once it has moved sideways.
  Rect? _wipe(_Drag drag) {
    if (drag.tool != arrowTool && drag.tool != spaceTool || drag.symbol) {
      return null;
    }
    // Staves and margins are dragged up and down too.
    final moved = _state.mode == 0
        ? (drag.at.dx - drag.down.dx).abs()
        : (drag.at - drag.down).distance;
    if (moved < 2) return null;
    final r = editorWipe(
      page: drag.page,
      x: drag.down.dx,
      y: drag.down.dy,
      toX: drag.at.dx,
      toY: drag.at.dy,
    );
    return r == null ? null : Rect.fromLTRB(r.left, r.top, r.right, r.bottom);
  }

  /// The line or ending being drawn, once it is long enough to be entered.
  List<Offset> _lines(_Drag drag) {
    final (from, to) = (drag.down, drag.at);
    if (drag.tool == threaderTool) return List.of(drag.path);
    if (drag.tool == lineTool && (to - from).distance >= 2) return [from, to];
    if (drag.tool == endingTool && (to.dx - from.dx).abs() >= 2) {
      // Two staff spaces up, at the usual size.
      final top = from.dy - 12;
      return [
        from,
        Offset(from.dx, top),
        Offset(to.dx, top),
        Offset(to.dx, from.dy),
      ];
    }
    return const [];
  }

  /// The hairpin being drawn, once it is long enough to be entered.
  HairpinMark? _hairpin(_Drag drag) {
    if (!hairpinTools.contains(drag.tool)) return null;
    if ((drag.at.dx - drag.down.dx).abs() < 5) return null;
    return HairpinMark(
      from: drag.down,
      toX: drag.at.dx,
      opensAtEnd: drag.tool == crescendoTool,
    );
  }

  DrawnCursor? _cursor(int code) {
    final cells = _cursors;
    final tool = _tools.where((t) => t.code == code).firstOrNull;
    if (cells == null || tool == null || tool.cursorCell < 0) return null;
    return DrawnCursor(
      cells: cells,
      cell: tool.cursorCell,
      hotSpot: Offset(tool.hotX.toDouble(), tool.hotY.toDouble()),
    );
  }
}
