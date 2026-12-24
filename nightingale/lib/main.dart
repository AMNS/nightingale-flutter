import 'dart:async' show unawaited;
import 'dart:io' show Directory, File, Platform;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' show AppExitResponse, AppExitType;

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyEvent, KeyUpEvent, ServicesBinding, rootBundle;
import 'src/rust/api/editor.dart';
import 'src/rust/api/score.dart';
import 'src/rust/frb_generated.dart';
import 'file_dialogs.dart';
import 'dialog_keys.dart';
import 'form_dialog.dart';
import 'menus.dart';
import 'open_scores.dart';
import 'score_editor.dart';
import 'compare_screen.dart';
import 'qa_compare_screen.dart';

/// `arguments` are files to open.
Future<void> main([List<String> arguments = const []]) async {
  await RustLib.init();
  final problem = loadPreferences();
  if (problem.isNotEmpty) debugPrint('[Nightingale] $problem');
  runApp(NightingaleApp(files: arguments));
}

class NightingaleApp extends StatelessWidget {
  /// To open first, instead of a sample
  final List<String> files;

  static final _navigator = GlobalKey<NavigatorState>();

  const NightingaleApp({super.key, this.files = const []});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Nightingale',
      navigatorKey: _navigator,
      builder: (context, child) =>
          CancelKey(navigator: _navigator, child: child!),
      theme: ThemeData(
        colorSchemeSeed: Colors.indigo,
        useMaterial3: true,
        brightness: Brightness.light,
      ),
      darkTheme: ThemeData(
        colorSchemeSeed: Colors.indigo,
        useMaterial3: true,
        brightness: Brightness.dark,
      ),
      home: ScoreBrowser(files: files),
    );
  }
}

// ── Bundled score catalog ──────────────────────────────────────────

/// A bundled score entry with a display title and asset path.
class _BundledScore {
  final String title;
  final String assetPath;
  final String format; // "ngl" or "nl"

  const _BundledScore({
    required this.title,
    required this.assetPath,
    required this.format,
  });
}

/// All bundled scores, grouped by format.
/// NGL files are loaded as bytes; Notelist files as UTF-8 text.
const List<_BundledScore> _bundledScores = [
  // ── NGL fixtures (Geoff's songs) ──
  _BundledScore(title: 'Me and Lucy', assetPath: 'assets/scores/01_me_and_lucy.ngl', format: 'ngl'),
  _BundledScore(title: 'Cloning Frank Blacks', assetPath: 'assets/scores/02_cloning_frank_blacks.ngl', format: 'ngl'),
  _BundledScore(title: 'Holed Up in Penjinskya', assetPath: 'assets/scores/03_holed_up_in_penjinskya.ngl', format: 'ngl'),
  _BundledScore(title: 'Eating Humble Pie', assetPath: 'assets/scores/04_eating_humble_pie.ngl', format: 'ngl'),
  _BundledScore(title: 'Abigail', assetPath: 'assets/scores/05_abigail.ngl', format: 'ngl'),
  _BundledScore(title: 'Melyssa with a Y', assetPath: 'assets/scores/06_melyssa_with_a_y.ngl', format: 'ngl'),
  _BundledScore(title: 'New York Debutante', assetPath: 'assets/scores/07_new_york_debutante.ngl', format: 'ngl'),
  _BundledScore(title: 'Darling Sunshine', assetPath: 'assets/scores/08_darling_sunshine.ngl', format: 'ngl'),
  _BundledScore(title: 'Swiss Ann', assetPath: 'assets/scores/09_swiss_ann.ngl', format: 'ngl'),
  _BundledScore(title: 'Ghost of Fusion Bob', assetPath: 'assets/scores/10_ghost_of_fusion_bob.ngl', format: 'ngl'),
  _BundledScore(title: 'Philip', assetPath: 'assets/scores/11_philip.ngl', format: 'ngl'),
  _BundledScore(title: 'What Do I Know', assetPath: 'assets/scores/12_what_do_i_know.ngl', format: 'ngl'),
  _BundledScore(title: 'Miss B', assetPath: 'assets/scores/13_miss_b.ngl', format: 'ngl'),
  _BundledScore(title: 'Chrome Molly', assetPath: 'assets/scores/14_chrome_molly.ngl', format: 'ngl'),
  _BundledScore(title: 'Selfsame Twin', assetPath: 'assets/scores/15_selfsame_twin.ngl', format: 'ngl'),
  _BundledScore(title: 'Esmerelda', assetPath: 'assets/scores/16_esmerelda.ngl', format: 'ngl'),
  _BundledScore(title: 'Capital Regiment March', assetPath: 'assets/scores/17_capital_regiment_march.ngl', format: 'ngl'),
  // ── NGL fixtures (Geoff's wedding music, with extracted parts) ──
  _BundledScore(title: '01 Mothers', assetPath: 'assets/scores/wedding_01_mothers.ngl', format: 'ngl'),
  _BundledScore(title: '02 Attendants', assetPath: 'assets/scores/wedding_02_attendants.ngl', format: 'ngl'),
  _BundledScore(title: '03 Bride', assetPath: 'assets/scores/wedding_03_bride.ngl', format: 'ngl'),
  _BundledScore(title: '04 Short Cue', assetPath: 'assets/scores/wedding_04_short_cue.ngl', format: 'ngl'),
  _BundledScore(title: '05 Short Cue Another', assetPath: 'assets/scores/wedding_05_short_cue_another.ngl', format: 'ngl'),
  _BundledScore(title: '06 Recessional', assetPath: 'assets/scores/wedding_06_recessional.ngl', format: 'ngl'),
  _BundledScore(title: '07 Postlude', assetPath: 'assets/scores/wedding_07_postlude.ngl', format: 'ngl'),
  _BundledScore(title: '08 Introduction', assetPath: 'assets/scores/wedding_08_introduction.ngl', format: 'ngl'),
  _BundledScore(title: '08 Introduction: Trumpet', assetPath: 'assets/scores/wedding_08_introduction_trumpet.ngl', format: 'ngl'),
  _BundledScore(title: '09 Yet Another Brief Cue', assetPath: 'assets/scores/wedding_09_yet_another_brief_cue.ngl', format: 'ngl'),
  _BundledScore(title: '10 Super Brief Cue', assetPath: 'assets/scores/wedding_10_super_brief_cue.ngl', format: 'ngl'),
  _BundledScore(title: '11 Penjinskya', assetPath: 'assets/scores/wedding_11_penjinskya.ngl', format: 'ngl'),
  _BundledScore(title: '11 Penjinskya: Cello', assetPath: 'assets/scores/wedding_11_penjinskya_cello.ngl', format: 'ngl'),
  _BundledScore(title: '11 Penjinskya: Viola', assetPath: 'assets/scores/wedding_11_penjinskya_viola.ngl', format: 'ngl'),
  _BundledScore(title: '11 Penjinskya: Violin I', assetPath: 'assets/scores/wedding_11_penjinskya_violin_i.ngl', format: 'ngl'),
  _BundledScore(title: '11 Penjinskya: Violin II', assetPath: 'assets/scores/wedding_11_penjinskya_violin_ii.ngl', format: 'ngl'),
  _BundledScore(title: '12 Swiss Ann', assetPath: 'assets/scores/wedding_12_swiss_ann.ngl', format: 'ngl'),
  _BundledScore(title: '12 Swiss Ann: Cello', assetPath: 'assets/scores/wedding_12_swiss_ann_cello.ngl', format: 'ngl'),
  _BundledScore(title: '12 Swiss Ann: Viola', assetPath: 'assets/scores/wedding_12_swiss_ann_viola.ngl', format: 'ngl'),
  _BundledScore(title: '12 Swiss Ann: Violin I', assetPath: 'assets/scores/wedding_12_swiss_ann_violin_i.ngl', format: 'ngl'),
  _BundledScore(title: '12 Swiss Ann: Violin II', assetPath: 'assets/scores/wedding_12_swiss_ann_violin_ii.ngl', format: 'ngl'),
  _BundledScore(title: '13 Prelude B', assetPath: 'assets/scores/wedding_13_prelude_b.ngl', format: 'ngl'),
  _BundledScore(title: '14 Wedding Invitation', assetPath: 'assets/scores/wedding_14_wedding_invitation.ngl', format: 'ngl'),
  _BundledScore(title: '15 Slowly', assetPath: 'assets/scores/wedding_15_slowly.ngl', format: 'ngl'),
  _BundledScore(title: '16 Prelude A', assetPath: 'assets/scores/wedding_16_prelude_a.ngl', format: 'ngl'),
  _BundledScore(title: '17 Prelude C', assetPath: 'assets/scores/wedding_17_prelude_c.ngl', format: 'ngl'),
  _BundledScore(title: '18 Prelude D', assetPath: 'assets/scores/wedding_18_prelude_d.ngl', format: 'ngl'),
  _BundledScore(title: '19 Yet Yet Another Brief Cue', assetPath: 'assets/scores/wedding_19_yet_yet_another_brief_cue.ngl', format: 'ngl'),
  _BundledScore(title: '20 Lovekit Machine', assetPath: 'assets/scores/wedding_20_lovekit_machine.ngl', format: 'ngl'),
  _BundledScore(title: '96 Don\'t Stop The Wedding', assetPath: 'assets/scores/wedding_96_dont_stop_the_wedding.ngl', format: 'ngl'),
  _BundledScore(title: '97 Short Vamp', assetPath: 'assets/scores/wedding_97_short_vamp.ngl', format: 'ngl'),
  _BundledScore(title: '98 Short And Nasty', assetPath: 'assets/scores/wedding_98_short_and_nasty.ngl', format: 'ngl'),
  // ── Notelist examples (classical/modern repertoire) ──
  _BundledScore(title: 'Bach: Eb Sonata', assetPath: 'assets/scores/BachEbSonata_20.nl', format: 'nl'),
  _BundledScore(title: 'Bach: St. Anne', assetPath: 'assets/scores/BachStAnne_63.nl', format: 'nl'),
  _BundledScore(title: 'Binchois: De Plus en Plus', assetPath: 'assets/scores/BinchoisDePlus-17.nl', format: 'nl'),
  _BundledScore(title: 'Debussy: Images', assetPath: 'assets/scores/Debussy.Images_9.nl', format: 'nl'),
  _BundledScore(title: 'Goodbye Pork Pie Hat', assetPath: 'assets/scores/GoodbyePorkPieHat.nl', format: 'nl'),
  _BundledScore(title: 'Happy Birthday (multivoice)', assetPath: 'assets/scores/HBD_33.nl', format: 'nl'),
  _BundledScore(title: 'Killing Me Softly', assetPath: 'assets/scores/KillingMe_36.nl', format: 'nl'),
  _BundledScore(title: 'Mahler: Lied von der Erde', assetPath: 'assets/scores/MahlerLiedVonDE_25.nl', format: 'nl'),
  _BundledScore(title: 'Mendelssohn: Op. 7 No. 1', assetPath: 'assets/scores/MendelssohnOp7N1_2.nl', format: 'nl'),
  _BundledScore(title: 'Ravel: Scarbo', assetPath: 'assets/scores/RavelScarbo_15.nl', format: 'nl'),
  _BundledScore(title: 'Schenker: Chopin Diagram', assetPath: 'assets/scores/SchenkerDiagram_Chopin_6.nl', format: 'nl'),
  _BundledScore(title: 'Schoenberg: Op. 19 No. 1', assetPath: 'assets/scores/SchoenbergOp19N1-21.nl', format: 'nl'),
  _BundledScore(title: 'Webern: Op. 5 No. 3', assetPath: 'assets/scores/Webern.Op5N3_22.nl', format: 'nl'),
];

// ── Score browser: sidebar + viewer ──────────────────────────────

class ScoreBrowser extends StatefulWidget {
  final List<String> files;

  const ScoreBrowser({super.key, this.files = const []});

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
    _lifecycle.dispose();
    _commands.dispose();
    super.dispose();
  }

  Future<void> _openFirst() async {
    for (final file in widget.files) {
      await _openPath(file);
    }
    if (_scores.isEmpty) await _loadScore(0);
  }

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
      Command.newScore: MenuCommand(_newScore),
      Command.open: MenuCommand(_openFile),
      Command.openReadOnly: MenuCommand(() => _openFile(readOnly: true)),
      Command.openNotelist: MenuCommand(_openFile),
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
        () => ServicesBinding.instance.exitApplication(AppExitType.cancelable),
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

  void _zoom(double scale) => setState(() => _front?.zoom = scale);

  /// The menus as they are now, with the open scores at the end of View: `AddWindowList`
  List<MenuDto> _menusNow(Map<int, MenuCommand> editor) =>
      withScores(menusFor(_menus, editor), [for (final s in _scores) s.title]);

  /// Keys for menu commands. On a Mac, its menus only get those that nothing here takes.
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        !(keyboard.isMetaPressed || keyboard.isControlPressed)) {
      return KeyEventResult.ignored;
    }
    final commands = _allCommands(_commands.value);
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

  /// Resolve the font directory. Tries project root first (dev mode),
  /// then falls back to the macOS .app bundle path (release builds).
  void _resolveFontDir() {
    // Try 1: project root (works with `flutter run`)
    var root = findProjectRoot(startPath: Directory.current.path);
    if (root.isEmpty) {
      root = findProjectRoot(startPath: Platform.resolvedExecutable);
    }
    if (root.isNotEmpty) {
      final dir = '$root/assets/fonts';
      if (Directory(dir).existsSync()) {
        _fontDir = dir;
        debugPrint('[Nightingale] fontDir=$_fontDir (project root)');
        return;
      }
    }

    // Try 2: macOS .app bundle — fonts are at:
    //   .app/Contents/Frameworks/App.framework/Resources/flutter_assets/assets/fonts/
    if (Platform.isMacOS) {
      final exe = Platform.resolvedExecutable;
      // exe = /path/to/Nightingale.app/Contents/MacOS/Nightingale
      final contentsDir = File(exe).parent.parent.path;
      final bundleFontDir = '$contentsDir/Frameworks/App.framework/Resources/flutter_assets/assets/fonts';
      if (Directory(bundleFontDir).existsSync()) {
        _fontDir = bundleFontDir;
        debugPrint('[Nightingale] fontDir=$_fontDir (app bundle)');
        return;
      }
    }

    debugPrint('[Nightingale] WARNING: could not find font directory');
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
    final score = _bundledScores[index];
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
      read: () => _sampleBytes(index),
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
    final path = await askOpenPath(context);
    if (path == null || !mounted) return;
    if (RegExp(r'\.midi?$', caseSensitive: false).hasMatch(path)) {
      return _importMidi(path);
    }
    await _openPath(path, readOnly: readOnly);
  }

  /// Ask how to transcribe a MIDI file, and open what comes of it as a new score.
  Future<void> _importMidi(String path) async {
    final Uint8List bytes;
    try {
      bytes = await File(path).readAsBytes();
    } catch (e) {
      return _alert('This file can’t be read: $e');
    }
    if (!mounted) return;
    final asked = midiForm(data: bytes, name: path.split('/').last);
    final form = asked.form;
    if (form == null) return _alert(asked.alert);
    final answers = await askForm(context, form);
    if (answers == null || !mounted) return;
    await _load(
      title: _titleOf(path),
      read: () async => bytes,
      answers: answers,
    );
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
      read: () => File(path).readAsBytes(),
    );
  }

  static String _titleOf(String path) {
    final name = path.split('/').last;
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
          ? _sampleBytes(score.sample)
          : File(path).readAsBytes(),
    );
  }

  Future<Uint8List> _sampleBytes(int index) async {
    final data = await rootBundle.load(_bundledScores[index].assetPath);
    return data.buffer.asUint8List();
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
      await _front?.editor.currentState?.settle();
      final opened = await editorOpen(data: bytes, answers: answers);
      if (opened.alert.isNotEmpty) {
        problem = opened.alert;
      } else {
        final score = OpenScore(
          id: editorFront(),
          pages: editorPages(),
          title: title,
          path: isNotelist ? null : path,
          notelist: isNotelist ? path : null,
          readOnly: readOnly,
          sample: sample,
          zoom: _front?.zoom ?? 1.5,
        );
        if (!mounted) return;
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
    if (problem != null) await _alert(problem);
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: _commands,
      builder: (context, editor, child) => Platform.isMacOS
          ? PlatformMenuBar(
              menus: platformMenus(_menusNow(editor), _allCommands(editor)),
              child: child,
            )
          : Material(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  MenuBar(
                    children: windowMenus(_menusNow(editor), _allCommands(editor)),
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

  Widget _body(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;

    return Scaffold(
      body: Row(
        children: [
          // ── Sidebar ─────────────────────────────────────────
          SizedBox(
            width: 260,
            child: Column(
              children: [
                // App header
                Container(
                  padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
                  decoration: BoxDecoration(
                    color: colorScheme.primaryContainer,
                  ),
                  child: Row(
                    children: [
                      Icon(Icons.music_note, color: colorScheme.onPrimaryContainer),
                      const SizedBox(width: 8),
                      Text(
                        'Nightingale',
                        style: TextStyle(
                          fontSize: 18,
                          fontWeight: FontWeight.w600,
                          color: colorScheme.onPrimaryContainer,
                        ),
                      ),
                    ],
                  ),
                ),

                // Score list
                Expanded(
                  child: ListView.builder(
                    itemCount: _bundledScores.length,
                    itemBuilder: (context, index) {
                      final score = _bundledScores[index];
                      final selected = index == _front?.sample;

                      // Section headers, before the first score of each kind
                      Widget? header;
                      if (index == 0) {
                        header = _sectionHeader('NGL Scores', colorScheme);
                      } else if (index == 17) {
                        header = _sectionHeader('Wedding Scores', colorScheme);
                      } else if (score.format == 'nl' &&
                          _bundledScores[index - 1].format != 'nl') {
                        header = _sectionHeader('Notelist Scores', colorScheme);
                      }

                      final tile = ListTile(
                        dense: true,
                        visualDensity: VisualDensity.compact,
                        selected: selected,
                        selectedTileColor: colorScheme.primaryContainer.withValues(alpha: 0.5),
                        leading: Icon(
                          score.format == 'ngl' ? Icons.description : Icons.text_snippet,
                          size: 18,
                          color: selected
                              ? colorScheme.primary
                              : score.format == 'ngl'
                                  ? colorScheme.primary.withValues(alpha: 0.6)
                                  : colorScheme.tertiary.withValues(alpha: 0.6),
                        ),
                        title: Text(
                          score.title,
                          style: TextStyle(
                            fontSize: 13,
                            fontWeight: selected ? FontWeight.w600 : FontWeight.normal,
                          ),
                          overflow: TextOverflow.ellipsis,
                        ),
                        onTap: () => _loadScore(index),
                      );

                      if (header != null) {
                        return Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [header, tile],
                        );
                      }
                      return tile;
                    },
                  ),
                ),

                // QA Compare button (OG vs Modern)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
                  child: SizedBox(
                    width: double.infinity,
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.compare, size: 16),
                      label: const Text('OG Compare', style: TextStyle(fontSize: 12)),
                      onPressed: () {
                        // Find project root (directory containing Cargo.toml + tests/).
                        // Try current directory first (works in dev mode: flutter run).
                        // If that fails, walk up from executable (works in some release builds).
                        var root = findProjectRoot(startPath: Directory.current.path);
                        if (root.isEmpty) {
                          root = findProjectRoot(startPath: Platform.resolvedExecutable);
                        }
                        if (root.isNotEmpty) {
                          Navigator.of(context).push(
                            MaterialPageRoute(
                              builder: (_) => CompareScreen(projectRoot: root),
                            ),
                          );
                        } else {
                          debugPrint('[OG Compare] Failed to find project root');
                        }
                      },
                    ),
                  ),
                ),

                // QA Compare button (Before/After)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
                  child: SizedBox(
                    width: double.infinity,
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.difference, size: 16),
                      label: const Text('QA Diff', style: TextStyle(fontSize: 12)),
                      onPressed: () {
                        // Find project root
                        var root = findProjectRoot(startPath: Directory.current.path);
                        if (root.isEmpty) {
                          root = findProjectRoot(startPath: Platform.resolvedExecutable);
                        }
                        if (root.isNotEmpty) {
                          Navigator.of(context).push(
                            MaterialPageRoute(
                              builder: (_) => QaCompareScreen(projectRoot: root),
                            ),
                          );
                        } else {
                          debugPrint('[QA Diff] Failed to find project root');
                        }
                      },
                    ),
                  ),
                ),

                // Zoom slider
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                  decoration: BoxDecoration(
                    border: Border(top: BorderSide(color: colorScheme.outlineVariant)),
                  ),
                  child: Row(
                    children: [
                      const Text('Zoom', style: TextStyle(fontSize: 12)),
                      Expanded(
                        child: Slider(
                          value: _front?.zoom ?? 1,
                          min: Command.sizes.first,
                          max: Command.sizes.last,
                          label: '${((_front?.zoom ?? 1) * 100).round()}%',
                          onChanged: _front == null ? null : _zoom,
                        ),
                      ),
                      Text('${((_front?.zoom ?? 1) * 100).round()}%',
                          style: const TextStyle(fontSize: 11)),
                    ],
                  ),
                ),
              ],
            ),
          ),

          // ── Divider ─────────────────────────────────────────
          VerticalDivider(width: 1, color: colorScheme.outlineVariant),

          // ── Score viewer ────────────────────────────────────
          Expanded(
            child: Column(
              children: [
                ScoreTabs(
                  scores: _scores,
                  front: _front,
                  onChosen: _bringToFront,
                  onClosed: _close,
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
                              Icon(Icons.music_note, size: 48, color: colorScheme.outlineVariant),
                              const SizedBox(height: 16),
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
        fontDir: _fontDir,
        zoom: score.zoom,
        onUnsavedChanged: (unsaved) {
          if (unsaved != score.unsaved) {
            setState(() => score.unsaved = unsaved);
          }
        },
        onCommandsChanged: (commands) {
          if (score == _front) _commands.value = commands;
        },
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

  Widget _sectionHeader(String label, ColorScheme colorScheme) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
      child: Text(
        label,
        style: TextStyle(
          fontSize: 11,
          fontWeight: FontWeight.w700,
          color: colorScheme.outline,
          letterSpacing: 0.5,
        ),
      ),
    );
  }
}
