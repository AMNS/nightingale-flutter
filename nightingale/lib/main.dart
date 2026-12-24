import 'dart:io' show Directory, File, Platform;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' show AppExitResponse;

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyEvent, KeyUpEvent, rootBundle;
import 'src/rust/api/editor.dart';
import 'src/rust/api/score.dart';
import 'src/rust/frb_generated.dart';
import 'file_dialogs.dart';
import 'form_dialog.dart';
import 'menus.dart';
import 'score_editor.dart';
import 'compare_screen.dart';
import 'qa_compare_screen.dart';

Future<void> main() async {
  await RustLib.init();
  final problem = loadPreferences();
  if (problem.isNotEmpty) debugPrint('[Nightingale] $problem');
  runApp(const NightingaleApp());
}

class NightingaleApp extends StatelessWidget {
  const NightingaleApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Nightingale',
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
      home: const ScoreBrowser(),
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
  const ScoreBrowser({super.key});

  @override
  State<ScoreBrowser> createState() => _ScoreBrowserState();
}

class _ScoreBrowserState extends State<ScoreBrowser> {
  /// Pages of the score that is open.
  EditorPagesDto? _open;
  String _status = 'Select a score';
  bool _loading = false;
  double _scale = 1.5;
  /// Which of the bundled scores is shown, or -1.
  int _selectedIndex = -1;
  String _title = '';

  /// The file the score is from, or null for a bundled one.
  String? _path;

  /// Whether it was opened so that it can only be saved as another file.
  bool _readOnly = false;

  /// The Notelist file it was made from. Saving asks for a new file, as in OG.
  String? _notelist;
  String _fontDir = '';

  bool _unsaved = false;

  final List<MenuDto> _menus = menuBar();

  /// The menu commands for the score that is open.
  final ValueNotifier<Map<int, MenuCommand>> _commands = ValueNotifier(const {});
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      onExitRequested: () async => await _discardChanges()
          ? AppExitResponse.exit
          : AppExitResponse.cancel,
    );
    _resolveFontDir();
    // Auto-load the first score
    _loadScore(0);
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _commands.dispose();
    super.dispose();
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

    final shown = _open != null;
    final (smaller, larger) = (
      nextSize(_scale, larger: false),
      nextSize(_scale, larger: true),
    );
    void zoom(double scale) => setState(() => _scale = scale);
    final all = {
      Command.newScore: MenuCommand(_newScore),
      Command.open: MenuCommand(_openFile),
      Command.openReadOnly: MenuCommand(() => _openFile(readOnly: true)),
      Command.openNotelist: MenuCommand(_openFile),
      Command.importMidi: MenuCommand(_openFile),
      Command.close: MenuCommand(shown ? _close : null),
      Command.closeAll: MenuCommand(shown ? _close : null),
      Command.revert: MenuCommand(
        shown && _unsaved && !_readOnly ? _revert : null,
      ),
      Command.reduce: MenuCommand(
        shown && smaller != null ? () => zoom(smaller) : null,
      ),
      Command.enlarge: MenuCommand(
        shown && larger != null ? () => zoom(larger) : null,
      ),
      for (final (i, size) in Command.sizes.indexed)
        Command.firstSize + i: MenuCommand(
          shown ? () => zoom(size) : null,
          checked: (_scale - size).abs() < 0.001,
        ),
      if (_open != null) ...editor,
    };
    return all.map((code, c) => MapEntry(code, guarded(c)));
  }

  /// Keys for menu commands. On a Mac, its menus only get those that nothing here takes.
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        !(keyboard.isMetaPressed || keyboard.isControlPressed)) {
      return KeyEventResult.ignored;
    }
    final commands = _allCommands(_commands.value);
    final code = commandForKey(
      menusFor(_menus, _commands.value),
      commands,
      key: event.logicalKey,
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

  /// Ask whether to go on and lose unsaved changes.
  Future<bool> _discardChanges() async {
    if (!_unsaved) return true;
    final discard = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        content: Text('Discard the changes to "$_title"?'),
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
    return discard ?? false;
  }

  Future<void> _loadScore(int index) async {
    final score = _bundledScores[index];
    await _load(
      title: score.title,
      index: index,
      read: () async {
        final data = await rootBundle.load(score.assetPath);
        return data.buffer.asUint8List();
      },
    );
  }

  Future<void> _newScore() => _load(
    title: 'Untitled',
    read: () async => Uint8List(0),
  );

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
      setState(() => _status = 'Error loading $path: $e');
      return;
    }
    if (!mounted) return;
    final asked = midiForm(data: bytes, name: path.split('/').last);
    final form = asked.form;
    if (form == null) {
      setState(() => _status = asked.alert);
      return;
    }
    final answers = await askForm(context, form);
    if (answers == null || !mounted) return;
    await _load(
      title: _titleOf(path),
      read: () async => bytes,
      answers: answers,
    );
  }

  Future<void> _close() async {
    if (_loading || !await _discardChanges() || !mounted) return;
    setState(() {
      _open = null;
      _unsaved = false;
      _selectedIndex = -1;
      _path = null;
      _notelist = null;
      _status = 'Select a score';
    });
  }

  Future<void> _openPath(String path, {bool readOnly = false}) => _load(
    title: _titleOf(path),
    path: path,
    readOnly: readOnly,
    read: () => File(path).readAsBytes(),
  );

  static String _titleOf(String path) {
    final name = path.split('/').last;
    final dot = name.lastIndexOf('.');
    return dot > 0 ? name.substring(0, dot) : name;
  }

  Future<void> _revert() async {
    final path = _path ?? _notelist;
    if (path != null) {
      await _openPath(path);
    } else if (_selectedIndex >= 0) {
      await _loadScore(_selectedIndex);
    }
  }

  /// Show a score, in place of the one shown now.
  Future<void> _load({
    required String title,
    required Future<Uint8List> Function() read,
    int index = -1,
    String? path,
    bool readOnly = false,
    List<String> answers = const [],
  }) async {
    if (_loading || !await _discardChanges() || !mounted) return;
    setState(() {
      _selectedIndex = index;
      _title = title;
      _path = path;
      _readOnly = readOnly;
      _notelist = null;
      _loading = true;
      _status = 'Rendering $title...';
    });

    try {
      final bytes = await read();
      // Notelist files are text, and start with a percent sign.
      final isNotelist = bytes.isNotEmpty && bytes.first == 0x25;
      debugPrint('[Nightingale] Loading $title (${bytes.length} bytes)');

      final opened = await editorOpen(data: bytes, answers: answers);
      if (opened.alert.isNotEmpty) throw opened.alert;
      final open = editorPages();
      final count = open.count;
      debugPrint('[Nightingale] Got $count pages for $title');

      setState(() {
        _open = open;
        if (isNotelist) {
          _path = null;
          _notelist = path;
        }
        _unsaved = false;
        _loading = false;
        if (count == 0) {
          _status = 'Error: no pages rendered for $title';
        } else {
          final format = isNotelist ? 'NL' : 'NGL';
          _status = '$title  [$format]  |  '
              '$count page${count > 1 ? 's' : ''}';
        }
      });
    } catch (e, stackTrace) {
      debugPrint('[Nightingale] Error loading $title: $e');
      debugPrint('[Nightingale] Stack trace: $stackTrace');
      setState(() {
        _loading = false;
        // What was open may be closed by now.
        _open = null;
        _unsaved = false;
        _status = 'Error loading $title: $e';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder(
      valueListenable: _commands,
      builder: (context, editor, child) => Platform.isMacOS
          ? PlatformMenuBar(
              menus: platformMenus(menusFor(_menus, editor), _allCommands(editor)),
              child: child,
            )
          : child!,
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
                      final selected = index == _selectedIndex;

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
                          value: _scale,
                          min: Command.sizes.first,
                          max: Command.sizes.last,
                          label: '${(_scale * 100).round()}%',
                          onChanged: (v) => setState(() => _scale = v),
                        ),
                      ),
                      Text('${(_scale * 100).round()}%',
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
                // Status bar
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
                  decoration: BoxDecoration(
                    color: colorScheme.surfaceContainerLow,
                    border: Border(
                      bottom: BorderSide(color: colorScheme.outlineVariant),
                    ),
                  ),
                  child: Row(
                    children: [
                      if (_loading)
                        const SizedBox(
                          width: 14, height: 14,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        ),
                      if (_loading) const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          _status,
                          style: TextStyle(
                            fontSize: 12,
                            color: colorScheme.onSurfaceVariant,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),

                // Score canvas
                Expanded(
                  child: _open != null
                      ? _editor(_open!)
                      : Center(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Icon(Icons.music_note, size: 48, color: colorScheme.outlineVariant),
                              const SizedBox(height: 16),
                              Text(
                                'Select a score from the sidebar',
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

  Widget _editor(EditorPagesDto open) {
    return AbsorbPointer(
      // Not while another score is loading.
      absorbing: _loading,
      child: ScoreEditor(
        key: ObjectKey(open),
        pages: open,
        title: _title,
        path: _path,
        readOnly: _readOnly,
        fontDir: _fontDir,
        zoom: _scale,
        onUnsavedChanged: (unsaved) => _unsaved = unsaved,
        onCommandsChanged: (commands) => _commands.value = commands,
        onSavedAs: (path) => setState(() {
          _path = path;
          _readOnly = false;
          _title = _titleOf(path);
          _selectedIndex = -1;
          _status = _title;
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
