import 'dart:async' show Timer, unawaited;
import 'dart:io' show Directory, File, Platform;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' show AppExitResponse, AppExitType;

import 'package:flutter/foundation.dart' show debugPrint, kIsWeb;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyEvent, KeyUpEvent, ServicesBinding;
import 'src/rust/api/editor.dart';
import 'src/rust/frb_generated.dart';
import 'about.dart';
import 'browser_dialogs.dart';
import 'browser_files.dart';
import 'browser_notes.dart';
import 'developer_panel.dart';
import 'dialog_keys.dart';
import 'edition.dart';
import 'file_dialogs.dart';
import 'form_dialog.dart';
import 'help.dart';
import 'mac_window.dart';
import 'menus.dart';
import 'open_scores.dart';
import 'report.dart';
import 'scan_dialog.dart';
import 'score_editor.dart';
import 'system.dart';

/// `arguments` are files to open.
Future<void> main([List<String> arguments = const []]) async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  final problem = loadPreferences();
  if (problem.isNotEmpty) debugPrint('[Nightingale] $problem');
  if (kIsWeb) await bringFonts();
  registerLicenses();
  runApp(NightingaleApp(files: arguments));
}

class NightingaleApp extends StatelessWidget {
  /// To open first, instead of a sample
  final List<String> files;

  /// Whether to show what is only for developers
  final bool developer;

  static final _navigator = GlobalKey<NavigatorState>();

  const NightingaleApp({
    super.key,
    this.files = const [],
    this.developer = developerMode,
  });

  static ThemeData _developerTheme(Brightness brightness) => ThemeData(
    colorSchemeSeed: Colors.indigo,
    useMaterial3: true,
    brightness: brightness,
    fontFamily: kIsWeb ? webFont : null,
  );

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Nightingale',
      navigatorKey: _navigator,
      builder: (context, child) =>
          CancelKey(navigator: _navigator, child: child!),
      debugShowCheckedModeBanner: developer,
      theme: developer ? _developerTheme(Brightness.light) : plainTheme(),
      darkTheme: developer ? _developerTheme(Brightness.dark) : null,
      home: ScoreBrowser(files: files, developer: developer),
    );
  }
}

// ── Score browser: sidebar + viewer ──────────────────────────────

/// Where the fonts or the instruments (`sounds`) are: in the project, or in the app.
String? findAssets(String name) {
  if (kIsWeb) return 'assets/$name';
  final root = projectRoot();
  final beside = File(Platform.resolvedExecutable).parent.path;
  final places = [
    if (root.isNotEmpty) ...[
      '$root/assets/$name',
      '$root/nightingale/assets/$name',
    ],
    '$beside/../Frameworks/App.framework/Resources/flutter_assets/assets/$name',
    '$beside/data/flutter_assets/assets/$name',
  ];
  final found = places.where((p) => Directory(p).existsSync()).firstOrNull;
  if (found == null) {
    debugPrint('[Nightingale] WARNING: could not find the $name');
  }
  return found;
}

class ScoreBrowser extends StatefulWidget {
  final List<String> files;

  final bool developer;

  const ScoreBrowser({
    super.key,
    this.files = const [],
    required this.developer,
  });

  @override
  State<ScoreBrowser> createState() => _ScoreBrowserState();
}

class _ScoreBrowserState extends State<ScoreBrowser> {
  /// The scores that are open, in the order they were opened, and the one in front
  final List<OpenScore> _scores = [];
  OpenScore? _front;
  String _status = '';
  bool _loading = false;
  String _fontDir = '';

  final List<MenuDto> _menus = menuBar();

  /// The menu commands for the score that is open.
  final ValueNotifier<Map<int, MenuCommand>> _commands = ValueNotifier(const {});
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      onExitRequested: () async =>
          await _closeAll() ? AppExitResponse.exit : AppExitResponse.cancel,
    );
    _resolveFontDir();
    unawaited(_openFirst());
  }

  @override
  void dispose() {
    _soundsSoon?.cancel();
    _lifecycle.dispose();
    _commands.dispose();
    super.dispose();
  }

  Future<void> _openAll(List<String> files) async {
    for (final file in files) {
      await _openPath(file);
    }
  }

  Future<void> _openFirst() async {
    MacWindow.onOpened(_openAll);
    await _openAll([...widget.files, ...await MacWindow.files()]);
    await _bringBackDrafts();
    if (_scores.isNotEmpty || !mounted) return;
    if (kIsWeb) {
      // Browsers only let the user ask for a file. `?score=` in the address is a sample's.
      final asked = Uri.base.queryParameters['score'];
      final sample = samples.indexWhere((s) => s.file == asked);
      if (sample >= 0 || widget.developer) {
        await _loadScore(sample < 0 ? 0 : sample);
      } else {
        await _newScore();
      }
    } else if (widget.developer) {
      await _loadScore(0);
    } else {
      // `DoOpenApplication`
      await WidgetsBinding.instance.endOfFrame;
      if (mounted) await _openFile();
    }
  }

  /// Do something with drafts. If nothing may be kept, there are none.
  Future<void> _withDrafts(Future<void> Function() action) async {
    if (typedPaths) return;
    try {
      await action();
    } catch (e) {
      debugPrint('[Nightingale] No drafts: $e');
    }
  }

  /// Keep a score with changes that aren't saved, a moment after the last one.
  void _draftSoon(OpenScore score) {
    if (typedPaths) return;
    score.draft?.cancel();
    score.draft = Timer(const Duration(seconds: 2), () {
      unawaited(
        _withDrafts(() async {
          final data = score.unsaved ? await editorBytes(id: score.id) : null;
          if (data == null) return dropDraft(score.id);
          await keepDraft(score.id, score.title, data);
        }),
      );
    });
  }

  /// Ask about scores with changes that weren't saved when their page or the app went away.
  Future<void> _bringBackDrafts() => _withDrafts(() async {
    // Safari's storage sometimes never answers. The app has to start anyway.
    final drafts = await lostDrafts().timeout(const Duration(seconds: 3));
    if (drafts.isEmpty) return;
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted) return;
    final yes = await askDrafts(context, drafts);
    if (yes == null) return;
    for (final draft in yes ? drafts : const <KeptFile>[]) {
      await _load(title: draft.title, read: () async => draft.data);
      final score = _front;
      if (score == null) continue;
      await editorMarkUnsaved();
      setState(() => score.unsaved = true);
      // Before the old ones go
      await keepDraft(score.id, draft.title, draft.data);
    }
    await dropLostDrafts();
  });

  /// All that the menus can do now.
  Map<int, MenuCommand> _allCommands(Map<int, MenuCommand> editor) {
    // Not from under a dialog, as the Mac's menus would.
    MenuCommand guarded(MenuCommand c) {
      final run = c.run;
      return MenuCommand(
        run == null
            ? null
            : () {
                if (ModalRoute.of(context)?.isCurrent ?? true) run();
              },
        text: c.text,
        checked: c.checked,
      );
    }

    final front = _front;
    final shown = front != null;
    final scale = front?.zoom ?? 1;
    final (smaller, larger) = (
      nextSize(scale, larger: false),
      nextSize(scale, larger: true),
    );
    final all = {
      Command.about: MenuCommand(() => unawaited(showAbout(context))),
      Command.help: MenuCommand(() => unawaited(showHelp(context))),
      if (kIsWeb)
        Command.browser: MenuCommand(
          () => unawaited(showBrowserNotes(context)),
        ),
      Command.report: MenuCommand(
        () => unawaited(showReport(context, problem: true)),
      ),
      Command.request: MenuCommand(
        () => unawaited(showReport(context, problem: false)),
      ),
      Command.newScore: MenuCommand(_newScore),
      Command.open: MenuCommand(_openFile),
      Command.openReadOnly: MenuCommand(() => _openFile(readOnly: true)),
      Command.openNotelist: MenuCommand(_openFile),
      Command.openMusicXml: MenuCommand(_openFile),
      Command.scan: MenuCommand(_openFile),
      Command.importMidi: MenuCommand(_openFile),
      Command.close: MenuCommand(shown ? () => _close(front) : null),
      Command.closeAll: MenuCommand(shown ? _closeAll : null),
      Command.revert: MenuCommand(
        shown && front.unsaved && !front.readOnly ? _revert : null,
      ),
      Command.reduce: MenuCommand(
        shown && smaller != null ? () => _zoom(smaller) : null,
      ),
      Command.enlarge: MenuCommand(
        shown && larger != null ? () => _zoom(larger) : null,
      ),
      for (final (i, size) in Command.sizes.indexed)
        Command.firstSize + i: MenuCommand(
          shown ? () => _zoom(size) : null,
          checked: (scale - size).abs() < 0.001,
        ),
      Command.quit: MenuCommand(
        () => kIsWeb
            ? _alert(
                'A page can’t close itself. To quit, close its tab or window: if there are '
                'changes that you haven’t saved, the browser asks first.',
              )
            : ServicesBinding.instance.exitApplication(AppExitType.cancelable),
      ),
      for (final (i, score) in _scores.indexed)
        Command.firstScore + i: MenuCommand(
          () => _bringToFront(score),
          checked: score == front,
        ),
      if (shown) ...editor,
    };
    return all.map((code, c) => MapEntry(code, guarded(c)));
  }

  /// As in the original, but so that a page fits on a phone
  double _firstZoom(double pageWidth) => isSmallScreen(context)
      ? MediaQuery.sizeOf(context).width / (pageWidth + 20)
      : 1.5;

  void _zoom(double scale) => setState(() => _front?.zoom = scale);

  /// The menus as they are now, with the open scores at the end of View: `AddWindowList`
  List<MenuDto> _menusNow(Map<int, MenuCommand> editor) =>
      withScores(menusFor(_menus, editor), [for (final s in _scores) s.title]);

  /// How many menus of the menu bar are open
  int _openMenus = 0;

  /// Keys are for the score again once no menu is open. If a dialog has opened, that has them.
  /// Without this, nothing gets them in a browser.
  void _menuClosed() {
    _openMenus--;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _openMenus > 0 || Navigator.of(context).canPop()) return;
      _front?.editor.currentState?.takeKeys();
    });
  }

  /// Keys for menu commands. On a Mac, its menus only get those that nothing here takes.
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        !(keyboard.isMetaPressed || keyboard.isControlPressed)) {
      return KeyEventResult.ignored;
    }
    final commands = _allCommands(_commands.value);
    if (isHelpKey(event)) {
      commands[Command.help]!.run!();
      return KeyEventResult.handled;
    }
    final code = commandForKey(
      _menusNow(_commands.value),
      commands,
      key: event.logicalKey,
      physical: event.physicalKey,
      shift: keyboard.isShiftPressed,
      option: keyboard.isAltPressed,
    );
    if (code == null) return KeyEventResult.ignored;
    commands[code]!.run!();
    return KeyEventResult.handled;
  }

  void _resolveFontDir() {
    _fontDir = findAssets('fonts') ?? '';
    final sounds = findAssets('sounds');
    if (sounds != null) loadSounds(folder: sounds);
  }

  /// `DocumentSaved`: ask whether to save changes, and do so. False if not to go on.
  Future<bool> _saveChanges(OpenScore score) async {
    if (!score.unsaved) return true;
    await _bringToFront(score);
    if (!mounted) return false;
    final save = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text('Save changes to “${score.title}”?'),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Discard'),
          ),
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    if (save == null) return false;
    if (!save) return true;
    return await score.editor.currentState?.save() ?? false;
  }

  /// `DoSelectWindow`
  Future<void> _bringToFront(OpenScore score) async {
    if (score == _front || _loading) return;
    await _front?.editor.currentState?.settle();
    await editorBringToFront(id: score.id);
    if (!mounted) return;
    setState(() => _front = score);
    // So that its editor is there
    await WidgetsBinding.instance.endOfFrame;
  }

  Future<void> _loadScore(int index) async {
    final score = samples[index];
    final open = _scores.where((s) => s.sample == index).firstOrNull;
    if (open != null) return _bringToFront(open);
    // Another sample takes the place of one that was only looked at.
    final front = _front;
    await _load(
      instead: front != null && front.sample >= 0 && !front.unsaved
          ? front
          : null,
      title: score.title,
      sample: index,
      read: () => sampleBytes(index),
    );
  }

  Future<void> _newScore() {
    final untitled = _scores.where(
      (s) => s.path == null && s.title.startsWith('Untitled-'),
    );
    return _load(
      title: 'Untitled-${untitled.length + 1}',
      read: () async => Uint8List(0),
    );
  }

  /// Ask for a file, and open it.
  Future<void> _openFile({bool readOnly = false}) async {
    final path = await askOpenPath(context, kept: 'ngl');
    if (path == null || !mounted) return;
    if (RegExp(r'\.midi?$', caseSensitive: false).hasMatch(path)) {
      return _importMidi(path);
    }
    if (RegExp(r'\.(pdf|png|jpe?g)$', caseSensitive: false).hasMatch(path)) {
      return _scan(path);
    }
    await _openPath(path, readOnly: readOnly);
  }

  /// Ask how to transcribe a MIDI file, and open what comes of it as a new score.
  Future<void> _importMidi(String path) async {
    final Uint8List bytes;
    try {
      bytes = await readFile(path);
    } catch (e) {
      return _alert('This file can’t be read: $e');
    }
    if (!mounted) return;
    final asked = midiForm(data: bytes, name: path.split(RegExp(r'[/\\]')).last);
    final form = asked.form;
    if (form == null) return _alert(asked.alert);
    final answers = await askForm(
      context,
      form,
      onInfo: () => showMidiInfo(context, asked.info),
    );
    if (answers == null || !mounted) return;
    await _load(
      title: _titleOf(path),
      read: () async => bytes,
      answers: answers,
    );
  }

  /// Read a printed score, and open what comes of it as a new one.
  Future<void> _scan(String path) async {
    final Uint8List bytes;
    try {
      bytes = await readFile(path);
    } catch (e) {
      return _alert('This file can’t be read: $e');
    }
    if (!mounted) return;
    final alert = await scanWithProgress(context, bytes);
    if (alert == null || !mounted) return;
    if (alert.isNotEmpty) return _alert(alert);
    await _load(title: _titleOf(path), read: () async => bytes);
  }

  /// `DoCloseDocument`. False if the user thinks better of it.
  Future<bool> _close(OpenScore score) async {
    if (_loading || !await _saveChanges(score) || !mounted) return false;
    await _forget(score);
    return true;
  }

  Future<bool> _closeAll() async {
    for (final score in _scores.toList()) {
      if (!await _close(score)) return false;
    }
    await _withDrafts(closeDrafts);
    return true;
  }

  /// Close it, whatever has not been saved.
  Future<void> _forget(OpenScore score) async {
    final wasInFront = score == _front;
    if (wasInFront) await score.editor.currentState?.settle();
    if (!mounted) return;
    setState(() {
      _scores.remove(score);
      if (wasInFront) _front = null;
    });
    if (wasInFront) _commands.value = const {};
    await editorClose(id: score.id);
    score.draft?.cancel();
    await _withDrafts(() => dropDraft(score.id));
    final next = _scores.lastOrNull;
    if (wasInFront && next != null) await _bringToFront(next);
  }

  Future<void> _alert(String text) => showDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      content: Text(text),
      actions: [
        TextButton(
          autofocus: true,
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('OK'),
        ),
      ],
    ),
  );

  Future<void> _openPath(String path, {bool readOnly = false}) async {
    // `AlreadyInUse`
    final open = _scores.where((s) => s.path == path).firstOrNull;
    if (open != null) return _bringToFront(open);
    await _load(
      title: _titleOf(path),
      path: path,
      readOnly: readOnly,
      read: () => readFile(path),
    );
  }

  static String _titleOf(String path) {
    final name = path.split(RegExp(r'[/\\]')).last;
    final dot = name.lastIndexOf('.');
    return dot > 0 ? name.substring(0, dot) : name;
  }

  Future<void> _revert() async {
    final score = _front;
    if (score == null) return;
    final path = score.path ?? score.notelist;
    if (path == null && score.sample < 0) return;
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text('Discard changes to “${score.title}”?'),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Discard'),
          ),
        ],
      ),
    );
    if (!(yes ?? false)) return;
    await _load(
      title: path == null ? score.title : _titleOf(path),
      path: path,
      sample: score.sample,
      instead: score,
      read: () async => path == null
          ? sampleBytes(score.sample)
          : readFile(path),
    );
  }

  /// Open a score in front of the others. If that goes well, `instead` is closed.
  Future<void> _load({
    required String title,
    required Future<Uint8List> Function() read,
    int sample = -1,
    String? path,
    bool readOnly = false,
    List<String> answers = const [],
    OpenScore? instead,
  }) async {
    if (_loading) return;
    setState(() {
      _loading = true;
      _status = 'Opening $title...';
    });
    String? problem;
    try {
      final bytes = await read();
      // Notelist files are text, and start with a percent sign.
      final isNotelist = bytes.isNotEmpty && bytes.first == 0x25;
      // Others, but for MusicXML, start with their version: N105 and so on. A score from
      // MusicXML has no file of its own yet.
      final isOwn = bytes.isNotEmpty && bytes.first == 0x4E;
      final before = editorFront();
      await _front?.editor.currentState?.settle();
      final opened = await editorOpen(data: bytes, answers: answers);
      // There can be something to say about a score that did open.
      if (opened.alert.isNotEmpty) problem = opened.alert;
      if (editorFront() != before) {
        if (!mounted) return;
        final pages = editorPages();
        final score = OpenScore(
          id: editorFront(),
          pages: pages,
          title: title,
          path: isOwn ? path : null,
          notelist: isNotelist ? path : null,
          readOnly: readOnly,
          sample: sample,
          zoom: _front?.zoom ?? _firstZoom(pages.width),
        )..unsaved = opened.unsaved;
        setState(() {
          final at = instead == null ? -1 : _scores.indexOf(instead);
          if (at < 0) {
            _scores.add(score);
          } else {
            _scores[at] = score;
          }
          _front = score;
        });
        if (instead != null) await editorClose(id: instead.id);
      }
    } catch (e, stackTrace) {
      debugPrint('[Nightingale] Error loading $title: $e\n$stackTrace');
      problem = '“$title” can’t be opened: $e';
    }
    if (!mounted) return;
    setState(() {
      _loading = false;
      _status = '';
    });
    if (kIsWeb && _front != null) _fetchSoundsSoon();
    if (problem != null) await _alert(problem);
  }

  Timer? _soundsSoon;

  /// Have a browser fetch the instruments once the score is shown, so that Play needn't wait for them.
  void _fetchSoundsSoon() => _soundsSoon ??= Timer(const Duration(seconds: 1), fetchSounds);

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: _commands,
      builder: (context, editor, child) => isMacApp
          ? PlatformMenuBar(
              menus: platformMenus(_menusNow(editor), _allCommands(editor)),
              child: child,
            )
          : Material(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  MenuBar(
                    children: windowMenus(
                      _menusNow(editor),
                      _allCommands(editor),
                      onOpen: () => _openMenus++,
                      onClose: _menuClosed,
                    ),
                  ),
                  Expanded(child: child!),
                ],
              ),
            ),
      child: Focus(
        autofocus: true,
        onKeyEvent: _onKey,
        child: _body(context),
      ),
    );
  }

  /// The Mac's window says which score it is, if there is only one.
  bool get _showsTabs =>
      widget.developer || _scores.length > 1 || !isMacApp;

  Widget _body(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return Scaffold(
      body: Row(
        children: [
          if (widget.developer)
            DeveloperPanel(
              chosen: _front?.sample,
              onChosen: _loadScore,
              zoom: _front?.zoom ?? 1,
              onZoom: _front == null ? null : _zoom,
            ),

          if (widget.developer)
            VerticalDivider(width: 1, color: colorScheme.outlineVariant),

          // ── Score viewer ────────────────────────────────────
          Expanded(
            child: Column(
              children: [
                if (_showsTabs) ScoreTabs(
                  scores: _scores,
                  front: _front,
                  onChosen: _bringToFront,
                  // As in the original, with the Option key it is for all.
                  onClosed: (score) => HardwareKeyboard.instance.isAltPressed
                      ? _closeAll()
                      : _close(score),
                ),
                if (_loading) const LinearProgressIndicator(minHeight: 2),

                // Score canvas
                Expanded(
                  child: _front != null
                      ? _editor(_front!)
                      : Center(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Text(
                                _status.isEmpty
                                    ? 'Open a score, or choose a sample'
                                    : _status,
                                style: TextStyle(color: colorScheme.outline),
                              ),
                            ],
                          ),
                        ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _editor(OpenScore score) {
    MacWindow.show(score.title, score.path, changed: score.unsaved);
    return AbsorbPointer(
      // Not while another score is loading.
      absorbing: _loading,
      child: ScoreEditor(
        key: score.editor,
        pages: score.pages,
        place: score.place,
        title: score.title,
        path: score.path,
        readOnly: score.readOnly,
        developer: widget.developer,
        fontDir: _fontDir,
        zoom: score.zoom,
        onUnsavedChanged: (unsaved) {
          if (unsaved != score.unsaved) {
            setState(() => score.unsaved = unsaved);
          }
          _draftSoon(score);
        },
        onCommandsChanged: (commands) {
          if (score == _front) _commands.value = commands;
        },
        onOpened: (opened) => setState(() {
          for (final part in opened) {
            _scores.add(
              OpenScore(
                id: part.id,
                pages: part.pages,
                title: part.title,
                zoom: score.zoom,
              )..unsaved = true,
            );
          }
        }),
        onSavedAs: (path) => setState(() {
          score
            ..path = path
            ..readOnly = false
            ..title = _titleOf(path)
            ..sample = -1;
        }),
      ),
    );
  }


}
