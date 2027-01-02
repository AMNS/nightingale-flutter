// The app itself, as a user has it: real menus, mouse and keys, and the real Rust engine.
//
//   flutter test integration_test -d linux
//
// and in Chrome, by scripts/test-web.sh. Not on a Mac, whose menu bar isn't part of the window.
//
// Pictures of the window are left in build/pictures/.

import 'dart:async' show unawaited;
import 'dart:convert' show base64Encode;
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/about.dart';
import 'package:nightingale/browser_notes.dart';
import 'package:nightingale/file_dialogs.dart';
import 'package:nightingale/help.dart';
import 'package:nightingale/main.dart';
import 'package:nightingale/menus.dart';
import 'package:nightingale/open_scores.dart';
import 'package:nightingale/score_page.dart';
import 'package:nightingale/recording_bar.dart';
import 'package:nightingale/src/rust/api/editor.dart' show pretendKeyboard;
import 'package:nightingale/src/rust/frb_generated.dart';
import 'package:nightingale/system.dart';
import 'package:nightingale/tool_palette.dart';

import 'files.dart';
import 'pretend_player.dart';

const _window = ValueKey('window');

/// Extract Parts, and codes of two tools
const extractParts = 210;
const noteTool = 0x71;
const threader = threaderTool;

extension on WidgetTester {
  /// Go on until something is so. The engine works on threads of its own.
  Future<void> until(bool Function() isSo, String what) async {
    final end = DateTime.now().add(const Duration(seconds: 30));
    while (!isSo()) {
      if (DateTime.now().isAfter(end)) {
        await picture('never-$what'.replaceAll(RegExp('[^a-z]+'), '-'));
        fail('Never: $what');
      }
      await pump(const Duration(milliseconds: 50));
    }
    await pump(const Duration(milliseconds: 100));
  }

  Future<void> start() async {
    typedPaths = true;
    await pumpWidget(
      RepaintBoundary(
        key: _window,
        child: NightingaleApp(key: UniqueKey(), developer: true),
      ),
    );
    await until(() => find.byType(ScorePage).evaluate().isNotEmpty, 'a score');
    await until(() => message.isNotEmpty, 'a message');
  }

  ScorePage get page => widget<ScorePage>(find.byType(ScorePage).first);

  String get message {
    final found = find.byKey(const ValueKey('message'));
    if (found.evaluate().isEmpty) return '';
    return widget<RichText>(
      find.descendant(of: found, matching: find.byType(RichText)),
    ).text.toPlainText();
  }

  List<OpenScore> get scores =>
      widget<ScoreTabs>(find.byType(ScoreTabs)).scores;

  OpenScore get front => widget<ScoreTabs>(find.byType(ScoreTabs)).front!;

  /// Where a place on the first page that is shown is on the screen
  Offset onScreen(Offset at) =>
      getTopLeft(find.byType(ScorePage).first) + at * page.zoom;

  /// Choose from the menu bar. What the item said, for those that change.
  Future<String> choose(int code) async {
    final item = await _inMenu(code);
    final text = widget<Text>(
      find.descendant(of: item, matching: find.byType(Text)).first,
    ).data!;
    await ensureVisible(item);
    await pump();
    await tap(item);
    await pump(const Duration(milliseconds: 300));
    return text;
  }

  /// Open the menu that an item is in, and find it. On a slow computer the click can come while another menu is
  /// still closing.
  Future<Finder> _inMenu(int code) async {
    final menu = code >= Command.firstScore - 1 ? 7 : code ~/ 100;
    final item = find.byKey(ValueKey('menu-$code'));
    for (var times = 0; times < 3; times++) {
      await tap(find.byKey(ValueKey('menu-bar-$menu')));
      for (var i = 0; i < 10; i++) {
        await pump(const Duration(milliseconds: 100));
        // It moves while it opens.
        if (i > 1 && item.evaluate().isNotEmpty) return item;
      }
    }
    fail('There is no $code');
  }

  /// What a menu item says, without choosing it
  Future<String> read(int code) async {
    final item = await _inMenu(code);
    final text = widget<Text>(
      find
          .descendant(
            of: item,
            matching: find.byType(Text),
          )
          .first,
    ).data!;
    await closeMenu();
    return text;
  }

  /// A long menu can cover its own title, so click where there is nothing.
  Future<void> closeMenu() async {
    final window = getRect(find.byKey(_window));
    await tapAt(window.bottomRight - const Offset(3, 3));
    await pump(const Duration(milliseconds: 300));
  }

  /// Choose from the menu bar if it can be chosen now, and answer what it asks. Whether it was.
  Future<bool> give(int code, {bool ok = true}) async {
    final item = await _inMenu(code);
    if (widget<MenuItemButton>(item).onPressed == null) {
      await closeMenu();
      return false;
    }
    await ensureVisible(item);
    await pump();
    await tap(item);
    await pump(const Duration(milliseconds: 300));
    await answer(ok: ok);
    return true;
  }

  /// Say OK to whatever is asked, or Cancel, until nothing is. Empty fields get a letter.
  Future<void> answer({bool ok = true}) async {
    for (var i = 0; i < 12; i++) {
      await pump(const Duration(milliseconds: 250));
      final dialog = find.byType(AlertDialog);
      if (dialog.evaluate().isEmpty) return;
      final fields = find.descendant(of: dialog, matching: find.byType(TextField));
      if (ok && i < 4) {
        for (final field in fields.evaluate().toList()) {
          final text = (field.widget as TextField).controller;
          if (text == null || text.text.isNotEmpty) continue;
          final now = find.byWidgetPredicate(
            (w) => w is TextField && w.controller == text,
          );
          if (now.evaluate().isNotEmpty) await enterText(now, 'A');
        }
        await pump(const Duration(milliseconds: 100));
      }
      final buttons = find.descendant(
        of: dialog,
        matching: find.byWidgetPredicate(
          (w) => w is ButtonStyleButton && w is! OutlinedButton && w.onPressed != null,
        ),
      );
      // It can be on its way out, or waiting for the engine.
      if (buttons.evaluate().isEmpty) continue;
      final cancel = find.descendant(of: dialog, matching: find.text('Cancel'));
      final button = ok && i < 4 || cancel.evaluate().isEmpty ? buttons.last : cancel;
      await tap(button, warnIfMissed: false);
    }
    await pump(const Duration(milliseconds: 250));
    expect(find.byType(AlertDialog), findsNothing);
  }

  Future<void> click(Offset at) async {
    await tapAt(onScreen(at), kind: PointerDeviceKind.mouse);
    await pump(const Duration(milliseconds: 500));
  }

  /// Type a character without modifiers, as when choosing a tool.
  Future<void> type(LogicalKeyboardKey key, String character) async {
    await sendKeyEvent(key, character: character);
    await pump(const Duration(milliseconds: 100));
  }

  /// A key with the Command key, or Control where there is none
  Future<void> command(LogicalKeyboardKey key) async {
    await sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await sendKeyEvent(key);
    await sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await pump(const Duration(milliseconds: 100));
  }

  /// Give the path that a dialog asks for.
  Future<void> giveFile(String path, {String button = 'Open'}) async {
    await until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await enterText(find.byType(TextField), path);
    await pump();
    await tap(find.widgetWithText(TextButton, button));
    await pump(const Duration(milliseconds: 300));
  }

  /// A score with four quarter notes and where the first is
  Future<Offset> fourNotes() async {
    await choose(Command.newScore);
    await until(() => front.title.startsWith('Untitled'), 'a new score');
    await until(() => page.caret != null, 'an insertion point');
    final at = page.caret!.center;
    await type(LogicalKeyboardKey.keyQ, 'q');
    for (var i = 0; i < 4; i++) {
      await click(at + Offset(45.0 * i, 0));
    }
    await until(() => front.unsaved, 'notes');
    return at;
  }

  void pick(int tool) {
    final palette = widget<ToolPalette>(find.byType(ToolPalette));
    palette.onSelected(palette.tools.firstWhere((t) => t.code == tool));
  }

  bool get isPlaying =>
      widgetList<ScorePage>(find.byType(ScorePage)).any((p) => p.playing != null);

  bool shows(String text) => find.textContaining(text).evaluate().isNotEmpty;

  Future<void> picture(String name) async {
    if (kIsWeb) return;
    await pump(const Duration(milliseconds: 500));
    final window = renderObject<RenderRepaintBoundary>(find.byKey(_window));
    final image = await window.toImage(pixelRatio: 0.75);
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    final bytes = data!.buffer.asUint8List();
    final file = File('build/pictures/$name.png');
    file.parent.createSync(recursive: true);
    file.writeAsBytesSync(bytes);
    if (Platform.environment['PRINT_PICTURES'] == '1') {
      final text = base64Encode(bytes);
      for (var i = 0; i < text.length; i += 4000) {
        final end = i + 4000 > text.length ? text.length : i + 4000;
        // ignore: avoid_print
        print('PICTURE $name ${text.substring(i, end)}');
      }
    }
  }
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  // Why something fails, for test_driver/integration_test.dart to say
  final usual = reportTestException;
  reportTestException = (details, name) {
    final stack = '${details.stack}'.split('\n').take(12).join('\n');
    (binding.reportData ??= {})[name] =
        'FAILED $name: ${details.exceptionAsString()}\n$stack';
    usual(details, name);
  };
  setUpAll(() async {
    registerLicenses();
    await RustLib.init();
    // As `main` does
    if (kIsWeb) await bringFonts();
  });

  tearDownAll(removeTestFolder);

  testWidgets('notes are entered, undone, saved and opened again', (t) async {
    await t.start();
    for (final font in ['Briard.ttf', 'Bravura.otf']) {
      expect(lengthOf('${findAssets('fonts')}/$font'), greaterThan(1000));
    }
    final sounds = '${findAssets('sounds')}/FluidR3Mono_GM.sf3';
    // A browser fetches them apart from the page.
    if (!kIsWeb) expect(lengthOf(sounds), greaterThan(1000), reason: sounds);
    await t.picture('1-start');
    await t.choose(Command.newScore);
    await t.until(() => t.front.title == 'Untitled-1', 'a new score');
    await t.until(() => t.message.contains('page 1 m.1'), 'where it is');
    await t.until(() => t.page.caret != null, 'an insertion point');

    final caret = t.page.caret!;
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    for (var i = 1; i <= 3; i++) {
      await t.click(caret.centerRight + Offset(40.0 * i, 0));
    }
    await t.until(() => t.front.unsaved, 'a change');
    expect(await t.read(Command.undo), 'Undo Insert');
    await t.picture('2-notes');

    await t.choose(Command.undo);
    await t.pump(const Duration(milliseconds: 500));
    final path = '$testFolder/three.ngl';
    await t.choose(Command.saveAs);
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), path);
    await t.pump();
    await t.tap(find.text('Save').last);
    await t.until(() => t.front.path == path, 'the file');
    expect(lengthOf(path), greaterThan(1000));
    expect(t.front.unsaved, isFalse);

    await t.choose(Command.close);
    await t.until(() => t.scores.every((s) => s.path != path), 'it is closed');
    await t.choose(Command.open);
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), path);
    await t.pump();
    await t.tap(find.text('Open').last);
    await t.until(() => t.front.path == path, 'it is open again');
    await t.choose(Command.selectAll);
    await t.until(() => t.page.selection.isNotEmpty, 'a selection');
    await t.picture('3-opened-again');
  });

  testWidgets('it says who made it, and whose work is in it', (t) async {
    await t.start();
    expect(await t.choose(Command.about), 'About Nightingale…');
    await t.until(() => find.byType(AboutBox).evaluate().isNotEmpty, 'the box');
    await t.picture('about');
    await t.tap(find.text('Licenses…'));
    final first = find.textContaining('allo-isolate');
    await t.until(
      () {
        final lists = find.byType(Scrollable).evaluate();
        if (first.evaluate().isEmpty && lists.isNotEmpty) {
          final list = t.state<ScrollableState>(find.byType(Scrollable).last);
          list.position.jumpTo(
            (list.position.pixels + 200).clamp(
              0,
              list.position.maxScrollExtent,
            ),
          );
        }
        return first.evaluate().isNotEmpty;
      },
      'the licenses',
    );
    await t.picture('licenses');
  });

  testWidgets('what is copied in one score is pasted in another', (t) async {
    await t.start();
    final first = t.front;
    await t.choose(Command.newScore);
    await t.until(() => t.front != first, 'a new score');
    final empty = t.front;
    expect(t.scores.length, greaterThan(1));

    // By its name in the View menu
    final name = await t.choose(Command.firstScore + t.scores.indexOf(first));
    expect(name, first.title);
    await t.until(() => t.front == first, 'the first score in front');
    await t.until(() => t.page.caret != null, 'its insertion point');

    // The first measure: from the insertion point on
    final caret = t.page.caret!;
    final mouse = await t.startGesture(
      t.onScreen(caret.centerLeft + const Offset(2, 0)),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveBy(const Offset(150, 0));
    await t.pump(const Duration(milliseconds: 100));
    await t.picture('4-dragging');
    await mouse.up();
    await t.until(() => t.page.selection.isNotEmpty, 'a selection');
    await t.choose(Command.copy);
    await t.tap(find.byKey(ValueKey('tab-${empty.id}')));
    await t.until(() => t.front == empty, 'the new score in front');
    await t.until(() => t.page.caret != null, 'an insertion point');
    await t.choose(Command.paste);
    await t.pump(const Duration(seconds: 1));
    // There may be fewer staves.
    if (find.text('OK').evaluate().isNotEmpty) {
      await t.tap(find.text('OK'));
    }
    await t.until(() => empty.unsaved, 'something pasted');
    expect(await t.read(Command.undo), 'Undo Paste');
    await t.picture('5-pasted');

    // Closing asks first.
    await t.choose(Command.close);
    await t.until(() => find.text('Discard').evaluate().isNotEmpty, 'a question');
    await t.tap(find.text('Cancel'));
    await t.pump(const Duration(milliseconds: 500));
    expect(t.scores, contains(empty));
    await t.choose(Command.close);
    await t.until(() => find.text('Discard').evaluate().isNotEmpty, 'a question');
    await t.tap(find.text('Discard'));
    await t.until(() => !t.scores.contains(empty), 'it is closed');
  });

  testWidgets('words are flowed in, note by note', (t) async {
    await t.start();
    await t.choose(Command.newScore);
    await t.until(() => t.front.title.startsWith('Untitled'), 'a new score');
    await t.until(() => t.page.caret != null, 'an insertion point');
    final caret = t.page.caret!;
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    for (var i = 1; i <= 3; i++) {
      await t.click(caret.centerRight + Offset(40.0 * i, 0));
    }
    await t.until(() => t.front.unsaved, 'notes');

    await t.choose(513);
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField).last, 'glo-ri-a\nin');
    await t.pump();
    await t.tap(find.widgetWithText(TextButton, 'Flow'));
    await t.until(() => t.message.contains('CMD-. TO EXIT'), 'the words');
    expect(t.message, startsWith('glo-'));
    // The spacing has put the first note where the insertion point was.
    await t.click(caret.center);
    await t.until(() => t.message.startsWith('ri-'), 'the second syllable');
    await t.sendKeyEvent(LogicalKeyboardKey.tab);
    await t.until(() => t.message.startsWith('a'), 'the third');
    await t.sendKeyEvent(LogicalKeyboardKey.backspace);
    await t.until(() => t.message.startsWith('ri-'), 'the second again');
    await t.sendKeyEvent(LogicalKeyboardKey.tab);
    await t.until(() => t.message.startsWith('a'), 'the third again');
    await t.sendKeyEvent(LogicalKeyboardKey.tab);
    await t.until(() => t.message.startsWith('in'), 'the last');
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.until(() => !t.message.contains('CMD-.'), 'the end of it');
    expect(await t.read(Command.undo), startsWith('Undo Flow'));
    await t.picture('words');
  });

  testWidgets('help, and lines to what a symbol is attached to', (t) async {
    await t.start();
    expect(await t.choose(Command.help), 'Nightingale Help…');
    await t.until(() => find.byType(HelpBox).evaluate().isNotEmpty, 'the help');
    await t.tap(find.text('Next'));
    await t.until(
      () => find.text('Quarter note').evaluate().isNotEmpty,
      'the tools',
    );
    await t.picture('help');
    await t.tap(find.text('Done'));
    await t.pump(const Duration(milliseconds: 500));

    await t.choose(Command.newScore);
    await t.until(() => t.front.title.startsWith('Untitled'), 'a new score');
    await t.until(() => t.page.caret != null, 'an insertion point');
    final at = t.page.caret!.center;
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    await t.click(at);
    await t.until(() => t.front.unsaved, 'a note');
    await t.type(LogicalKeyboardKey.keyF, 'f');
    final mouse = await t.startGesture(
      t.onScreen(at),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveBy(const Offset(0, 60));
    await t.pump(const Duration(milliseconds: 100));
    expect(t.page.attached, hasLength(1));
    await t.picture('attached');
    await mouse.up();
    await t.pump(const Duration(milliseconds: 500));
    expect(t.page.attached, isEmpty);
  });

  testWidgets('MusicXML is exported and opened', (t) async {
    await t.start();
    final first = t.front;
    final path = '$testFolder/exported.musicxml';
    expect(await t.choose(Command.exportMusicXml), 'Export MusicXML File…');
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), path);
    await t.pump();
    await t.tap(find.text('Save').last);
    await t.until(() => lengthOf(path) > 1000, 'the file');

    expect(await t.choose(Command.openMusicXml), 'Open MusicXML or Guitar Pro File…');
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), path);
    await t.pump();
    await t.tap(find.text('Open').last);
    await t.until(() => t.front != first, 'a score from it');
    // It says so if something couldn't come along.
    await t.pump(const Duration(milliseconds: 500));
    if (find.text('OK').evaluate().isNotEmpty) await t.tap(find.text('OK'));
    expect(t.front.title, 'exported');
    expect(t.front.path, isNull, reason: 'it has no file of its own yet');
    await t.until(() => t.front.unsaved, 'that it is not saved');
    await t.picture('5b-musicxml');
  });

  testWidgets('Go To, and scrolling along with a drag', (t) async {
    await t.start();
    await t.until(() => t.page.caret != null, 'an insertion point');
    double top() => t.getTopLeft(find.byType(ScorePage).first).dy;
    final before = top();

    final view = t.getRect(find.byType(ListView).last);
    final mouse = await t.startGesture(
      t.onScreen(t.page.caret!.centerRight + const Offset(30, 40)),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveTo(Offset(view.center.dx, view.bottom + 10));
    for (var i = 0; i < 10; i++) {
      await t.pump(const Duration(milliseconds: 60));
    }
    await mouse.up();
    await t.pump(const Duration(milliseconds: 300));
    expect(top(), lessThan(before - 20), reason: 'it scrolls');

    await t.choose(701);
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'Go To');
    await t.enterText(find.byType(TextField), '3');
    await t.pump();
    await t.picture('6-go-to');
    await t.tap(find.widgetWithText(TextButton, 'Go To'));
    await t.pump(const Duration(seconds: 1));
    await t.picture('7-gone-there');
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('every tool can be used', (t) async {
    await t.start();
    await t.choose(Command.newScore);
    await t.until(() => t.front.title.startsWith('Untitled'), 'a new score');
    await t.until(() => t.page.caret != null, 'an insertion point');
    final at = t.page.caret!.center;
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    for (var i = 0; i < 4; i++) {
      await t.click(at + Offset(45.0 * i, 0));
    }
    await t.until(() => t.front.unsaved, 'notes');
    await t.type(LogicalKeyboardKey.keyM, 'm');

    ToolPalette palette() => t.widget<ToolPalette>(find.byType(ToolPalette));
    final did = <String>{};
    for (final tool in palette().tools.where((tool) => tool.ready)) {
      palette().onSelected(tool);
      await t.pump(const Duration(milliseconds: 50));
      final before = t.page.image;
      final mouse = await t.startGesture(
        t.onScreen(at),
        kind: PointerDeviceKind.mouse,
      );
      await mouse.moveBy(const Offset(35, -4));
      await t.pump(const Duration(milliseconds: 50));
      await mouse.moveBy(const Offset(35, -4));
      await t.pump(const Duration(milliseconds: 50));
      await mouse.up();
      await t.answer();
      // A browser may take a while to draw it, more so in debug mode.
      for (var i = 0; kIsWeb && i < 30 && t.page.image == before; i++) {
        await t.pump(const Duration(milliseconds: 50));
      }
      // Drawn again only if something is different
      if (t.page.image != before) did.add(tool.name);
    }
    await t.picture('every-tool');
    // ignore: avoid_print
    print('Tools that did something: $did');
    expect(did.length, greaterThan(40), reason: 'Only these did: $did');

    // The size of the palette, and two tools that change places
    final (across, down) = palette().size;
    palette().onResized!(across, 3);
    await t.pump(const Duration(milliseconds: 100));
    expect(palette().size, (across, 3));
    palette().onResized!(across, down);
    final first = palette().tools.first.code;
    palette().onSwapped!(0, 1);
    await t.pump(const Duration(milliseconds: 100));
    expect(palette().tools[1].code, first);
    palette().onSwapped!(0, 1);
    await t.pump(const Duration(milliseconds: 100));
  });

  testWidgets('commands ask what they need, and do it', (t) async {
    await t.start();
    await t.until(() => t.page.caret != null, 'an insertion point');
    final given = <int>[];
    for (final code in [
      // Look, play, and what is about the whole score
      704, 705, 710, 711, 712, 713, 714, 715, 715, 717, 603, 603, 804, 805,
      801, 807, 802, 807, 224, 505, 507, 508, 518, 326,
      // With everything selected
      316, 803, 807, 515, 516, 517, 601, 602, 604, 609, 610, 612, 613, 614, 615,
      617, 618, 621, 319, 320, 1101, 1103, 1102, 1102, 1106, 1109, 702, 708, 709,
      // Systems and pages
      312, 510, 311, 314, 511, 313, 521, 522, 523, 524,
    ]) {
      if (await t.give(code)) given.add(code);
      if (code > 600 && code < 622 || code == 319) await t.choose(Command.selectAll);
    }
    // ignore: avoid_print
    print('Given: $given');
    expect(given.length, greaterThan(45));
    await t.picture('after-many-commands');

    // For a browser, a test can't hold one key down while it presses another.
    if (kIsWeb) return;

    // Arrow keys with the Command key nudge, and there is a Redo.
    await t.choose(Command.selectAll);
    await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    for (final key in [
      LogicalKeyboardKey.arrowLeft,
      LogicalKeyboardKey.arrowRight,
      LogicalKeyboardKey.arrowUp,
      LogicalKeyboardKey.arrowDown,
    ]) {
      await t.sendKeyEvent(key);
      await t.pump(const Duration(milliseconds: 100));
    }
    await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await t.answer();
    while (await t.give(Command.undo)) {}
    await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await t.pump(const Duration(milliseconds: 500));
    expect(await t.give(Command.undo), isTrue, reason: 'it was done again');
  });

  testWidgets('the Master Page, and recording', (t) async {
    await t.start();
    await t.until(() => t.page.caret != null, 'an insertion point');
    await t.choose(501);
    await t.pump(const Duration(milliseconds: 500));
    await t.picture('master-page');
    await t.sendKeyEvent(LogicalKeyboardKey.backspace);
    await t.give(909, ok: false);
    await t.give(911);
    await t.give(501);
    await t.choose(502);
    await t.pump(const Duration(milliseconds: 500));
    await t.give(502);

    // Without a MIDI keyboard this says why not, or waits for one.
    for (final code in [Command.stepRecordInsert, Command.stepRecordMerge, Command.recordInsert]) {
      await t.give(code);
      await t.type(LogicalKeyboardKey.keyQ, 'q');
      await t.sendKeyEvent(LogicalKeyboardKey.escape);
      await t.pump(const Duration(milliseconds: 100));
      await t.click(const Offset(200, 200));
      await t.answer();
    }
    expect(await t.read(Command.selectAll), 'Select All');
  });

  testWidgets('symbols are dragged and opened', (t) async {
    await t.start();
    await t.until(() => t.page.caret != null, 'an insertion point');
    final caret = t.page.caret!.center;
    var opened = 0;
    // Clefs and signatures are to the left of it.
    for (var i = -12; i < 16; i++) {
      final at = caret + Offset(8.0 * i, i.isEven ? 0 : 6);
      await t.tapAt(t.onScreen(at), kind: PointerDeviceKind.mouse);
      await t.pump(const Duration(milliseconds: 40));
      await t.tapAt(t.onScreen(at), kind: PointerDeviceKind.mouse);
      await t.pump(const Duration(milliseconds: 400));
      if (find.byType(AlertDialog).evaluate().isNotEmpty) opened++;
      await t.answer(ok: false);
    }
    // ignore: avoid_print
    print('$opened opened');
    expect(opened, greaterThan(0));

    await t.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    for (var i = 0; i < 12; i++) {
      final mouse = await t.startGesture(
        t.onScreen(caret + Offset(20.0 * i, i.isEven ? 0 : 8)),
        kind: PointerDeviceKind.mouse,
      );
      for (var j = 0; j < 3; j++) {
        await mouse.moveBy(const Offset(4, -3));
        await t.pump(const Duration(milliseconds: 60));
      }
      await mouse.up();
      await t.pump(const Duration(milliseconds: 150));
      await t.answer(ok: false);
    }
    await t.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await t.until(() => t.front.unsaved, 'something moved');
    await t.picture('dragged');
  });

  testWidgets('scores are exported', (t) async {
    await t.start();
    await t.until(() => t.page.caret != null, 'an insertion point');
    for (final (code, name) in [
      (Command.exportMidi, 'exported.mid'),
      (Command.savePostScript, 'exported.pdf'),
      (Command.saveSelectionNotelist, 'exported.nl'),
      (Command.saveAs, 'saved.ngl'),
    ]) {
      if (code == Command.saveSelectionNotelist) await t.choose(Command.selectAll);
      await t.choose(code);
      await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
      final file = '$testFolder/$name';
      await t.enterText(find.byType(TextField), file);
      await t.pump();
      await t.tap(find.text('Save').last);
      await t.until(() => lengthOf(file) > 100, name);
      await t.answer();
    }
    // Notes are played as a MIDI Map says.
    const map = 'map.txt';
    writeText('$testFolder/$map', 'patch 1\n60 35\n');
    await t.choose(Command.midiMap);
    await t.until(() => find.text('Install…').evaluate().isNotEmpty, 'the map');
    await t.tap(find.text('Install…'));
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), '$testFolder/$map');
    await t.pump();
    await t.tap(find.text('Open').last);
    await t.until(
      () => find.textContaining('MIDI Map File: map.txt').evaluate().isNotEmpty,
      'what is in it',
    );
    await t.picture('midi-map');
    await t.tap(find.text('Clear'));
    await t.until(() => find.textContaining('No MIDI Map').evaluate().isNotEmpty, 'none');
    await t.answer();

    // What it was is there again.
    await t.choose(Command.selectAll);
    await t.give(Command.clear);
    await t.until(() => t.front.unsaved, 'a change');
    await t.give(Command.revert);
    await t.until(() => !t.front.unsaved, 'the file as it was');

    for (final (code, name) in [
      (Command.importMidi, 'exported.mid'),
      (Command.openNotelist, 'exported.nl'),
    ]) {
      final before = t.front;
      await t.choose(code);
      await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
      await t.enterText(find.byType(TextField), '$testFolder/$name');
      await t.pump();
      await t.tap(find.text('Open').last);
      for (var i = 0; i < 40 && t.front == before; i++) {
        await t.answer();
      }
      expect(t.front, isNot(before), reason: name);
      await t.answer();
    }
  });

  testWidgets('scores are played', (t) async {
    await t.start();
    await t.until(() => t.page.caret != null, 'an insertion point');
    Future<void> play(int code) async {
      await t.choose(code);
      await t.until(() => t.isPlaying || t.shows('OK'), 'that it plays');
    }

    await play(Command.playEntire);
    if (!t.isPlaying) {
      // ignore: avoid_print
      print('There is no sound here.');
      if (devicesExpected) fail('It has no sound: ${t.message}');
      return t.answer();
    }
    await t.picture('playing');
    await t.command(LogicalKeyboardKey.period);
    expect(t.isPlaying, isFalse);
    expect(t.page.selection, isEmpty);

    // What was being heard is selected, by Command-slash or a click.
    await play(Command.playFromSelection);
    await t.command(LogicalKeyboardKey.slash);
    expect(t.isPlaying, isFalse);
    await t.until(() => t.page.selection.isNotEmpty, 'a selection');
    await t.choose(Command.selectAll);
    await t.pump(const Duration(milliseconds: 300));
    await play(Command.playSelection);
    await t.click(const Offset(200, 200));
    await t.until(() => !t.isPlaying, 'that it stops');

    await play(Command.playEntire);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.pump(const Duration(milliseconds: 100));
    expect(t.isPlaying, isFalse);
    await play(Command.playEntire);
    await t.choose(Command.allNotesOff);
    expect(t.isPlaying, isFalse);

    // Another score stops it. That one is played to its end.
    await play(Command.playEntire);
    await t.fourNotes();
    expect(t.isPlaying, isFalse);
    await play(Command.playEntire);
    await t.until(() => !t.isPlaying, 'the end');
  }, skip: kIsWeb);

  testWidgets('a recording is played along', (t) async {
    final player = PretendPlayer();
    pretendViewer = player.open;
    addTearDown(() async {
      pretendViewer = null;
      await player.close();
    });
    await t.start();
    await t.fourNotes();
    Future<void> tap(Finder what) async {
      await t.ensureVisible(what);
      await t.pump();
      await t.tap(what);
      await t.pump(const Duration(milliseconds: 200));
    }

    RecordingBar bar() => t.widget<RecordingBar>(find.byType(RecordingBar));

    await t.choose(Command.playWithRecording);
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), 'https://example.com/four.mp3');
    await t.pump();
    await t.tap(find.text('OK'));
    await t.until(() => player.address == 'https://example.com/four.mp3', 'its player');
    await t.until(() => t.shows('It plays in the player’s window'), 'that it is ready');

    // There are no barlines to go by, until some are marked while it plays.
    await tap(find.text('Loop the selection'));
    await t.answer();
    expect(bar().loops, isFalse);
    await tap(find.byTooltip('Play (space bar)'));
    await t.until(() => bar().playing, 'that it plays');
    await tap(find.text('Click at barlines'));
    await tap(find.text('Barline (T)'));
    await t.pump(const Duration(seconds: 2));
    await t.sendKeyEvent(LogicalKeyboardKey.keyT);
    await t.until(() => bar().recording.barlines.where((b) => b.at >= 0).length == 2, 'two barlines');
    await t.picture('recording');

    // What is selected, again and again
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.until(() => !player.plays, 'that it stops');
    await t.choose(Command.selectAll);
    await t.pump(const Duration(milliseconds: 300));
    await tap(find.text('Loop the selection'));
    expect(bar().loops, isTrue);
    await tap(find.byTooltip('Play (space bar)'));
    final sought = player.sought;
    await t.until(() => player.sought > sought + 1, 'that it is played again and again');
    await tap(find.text('Loop the selection'));
    await tap(find.byTooltip('Pause (space bar)'));

    await tap(find.text('Speed 100%'));
    await t.enterText(find.byType(TextField), '50');
    await t.pump();
    await t.tap(find.text('OK'));
    await t.until(() => player.speed == 50, 'another speed');
    await tap(find.text('Speed 50%'));
    await t.enterText(find.byType(TextField), '100');
    await t.pump();
    await t.tap(find.text('OK'));
    await t.pump(const Duration(milliseconds: 300));

    // Barlines are chosen and moved.
    await tap(find.byTooltip('The barline before'));
    final at = bar().recording.barlines[bar().chosen].at;
    await tap(find.text('+0.1 s'));
    await t.until(() => bar().recording.barlines[bar().chosen].at == at + 100, 'that it moved');

    // From the recording to the instruments and back
    await t.choose(Command.playEntire);
    await t.until(() => bar().playing, 'that it plays');
    await tap(find.text('Instruments'));
    await t.answer();
    await t.until(() => !player.plays, 'that the recording stops');
    await tap(find.text('Recording'));
    await t.sendKeyEvent(LogicalKeyboardKey.escape);

    // This is no sound.
    writeText('$testFolder/four.txt', 'No sound');
    await tap(find.text('Find Barlines…'));
    await t.tap(find.text('Choose File…'));
    await t.giveFile('$testFolder/four.txt');
    await t.until(() => t.shows('OK'), 'what is wrong');
    await t.answer();
    player.problem = 'It is gone.';
    await t.until(() => t.shows('It is gone.'), 'what the player says');
    player.problem = '';
    await t.answer();

    // Put away, shown again and removed
    await tap(find.text('Close'));
    expect(find.byType(RecordingBar), findsNothing);
    await t.choose(Command.playWithRecording);
    await t.until(() => find.byType(RecordingBar).evaluate().isNotEmpty, 'it again');
    expect(bar().recording.barlines.where((b) => b.at >= 0), hasLength(2));
    await tap(find.text('Remove…'));
    await t.tap(find.text('Remove').last);
    await t.until(() => find.byType(RecordingBar).evaluate().isEmpty, 'that it is gone');
  }, skip: kIsWeb);

  testWidgets('a MIDI keyboard is played', (t) async {
    await t.start();
    // One that isn't there
    pretendKeyboard(message: const [0xFE]);
    Future<void> press(List<int> keys) async {
      for (final on in [true, false]) {
        for (final key in keys) {
          pretendKeyboard(message: [on ? 0x90 : 0x80, key, 80]);
        }
        await t.pump(const Duration(milliseconds: 200));
      }
    }

    Future<void> begin() async {
      final before = t.front;
      await t.choose(Command.newScore);
      await t.until(() => t.front != before, 'a new score');
      await t.until(() => t.page.caret != null, 'an insertion point');
    }

    // Two quarter notes, and a chord of eighths
    await begin();
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    await t.choose(Command.stepRecordInsert);
    await t.until(() => t.shows('RECORDING. Type'), 'that it records');
    await press([60]);
    await t.until(() => t.front.unsaved, 'a note');
    await press([62]);
    await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.keyB);
    await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await t.type(LogicalKeyboardKey.keyE, 'e');
    await press([64, 67]);
    await t.pump(const Duration(milliseconds: 300));
    await t.picture('step-record');
    // While it is paused, nothing comes in.
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.until(() => t.shows('PAUSED'), 'a pause');
    await press([72]);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.until(() => t.shows('RECORDING'), 'that it goes on');
    await t.type(LogicalKeyboardKey.period, '.');
    // A click ends it.
    await t.click(const Offset(200, 200));
    await t.until(() => !t.shows('RECORDING'), 'the end of it');
    await t.choose(Command.selectAll);
    await t.until(() => t.page.selection.length >= 4, 'four notes');
    await t.choose(Command.undo);
    await t.pump(const Duration(milliseconds: 500));

    // Without anything played
    await begin();
    await t.choose(Command.stepRecordInsert);
    await t.until(() => t.shows('RECORDING. Type'), 'that it records');
    await t.click(const Offset(200, 200));
    await t.until(() => !t.shows('RECORDING'), 'the end of it');
    await t.answer();

    // In real time, and a key ends it.
    await begin();
    await t.choose(Command.recordInsert);
    await t.answer();
    await t.until(() => t.shows('RECORDING. Click'), 'that it records');
    for (final key in [60, 64, 67]) {
      await press([key]);
    }
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    await t.until(() => !t.shows('RECORDING'), 'the end of it');
    await t.answer();
    expect(await t.read(Command.undo), 'Undo Record');
    await t.picture('recorded');

    // Another score ends it as well.
    await begin();
    await t.choose(Command.stepRecordInsert);
    await t.until(() => t.shows('RECORDING. Type'), 'that it records');
    await t.tap(find.text(t.scores.first.title).first);
    await t.until(() => !t.shows('RECORDING'), 'the end of it');
    await t.answer();
  }, skip: kIsWeb);

  testWidgets('files that are there twice, that are none, or are locked', (t) async {
    await t.start();
    await t.fourNotes();
    final untitled = t.front;

    // The extension is added, and a file is only replaced if that is meant.
    await t.choose(Command.saveAs);
    await t.giveFile('$testFolder/notes', button: 'Save');
    await t.until(() => t.front.path == '$testFolder/notes.ngl', 'the file');
    await t.choose(Command.saveAs);
    await t.giveFile('$testFolder/notes.ngl', button: 'Replace');
    await t.answer();
    expect(t.front, untitled);

    // It is open already.
    final count = t.scores.length;
    await t.choose(Command.newScore);
    await t.until(() => t.front != untitled, 'another score');
    await t.choose(Command.open);
    await t.giveFile('$testFolder/notes.ngl');
    await t.until(() => t.front == untitled, 'the one that is open');
    expect(t.scores, hasLength(count + 1));

    // Read-only, it can only be saved as another.
    await t.choose(Command.close);
    await t.until(() => !t.scores.contains(untitled), 'it is closed');
    await t.choose(Command.openReadOnly);
    await t.giveFile('$testFolder/notes.ngl');
    await t.until(() => t.front.readOnly, 'it is there');
    expect(await t.give(Command.save), isFalse);
    await t.choose(Command.saveAs);
    await t.giveFile('$testFolder/other.ngl', button: 'Save');
    await t.until(() => !t.front.readOnly, 'one that is not');

    // What is no score, and no MIDI file
    writeText('$testFolder/junk', 'This is a letter.');
    writeText('$testFolder/junk.mid', 'So is this.');
    for (final name in ['junk', 'junk.mid']) {
      await t.choose(Command.open);
      await t.giveFile('$testFolder/$name');
      await t.until(() => t.shows('OK'), 'why not');
      await t.answer();
    }

    // What a MIDI file has can be looked at first.
    await t.choose(Command.exportMidi);
    await t.giveFile('$testFolder/notes.mid', button: 'Save');
    await t.until(() => lengthOf('$testFolder/notes.mid') > 20, 'the file');
    await t.choose(Command.importMidi);
    await t.giveFile('$testFolder/notes.mid');
    await t.until(() => t.shows('Info…'), 'how');
    await t.tap(find.text('Info…'));
    await t.until(() => t.shows('ticks per quarter'), 'the table');
    await t.tap(find.text('OK').last);
    await t.pump(const Duration(milliseconds: 300));
    await t.answer(ok: false);

    // Quitting asks about what is not saved, and so does closing all.
    await t.fourNotes();
    final quits = t.binding.handleRequestAppExit();
    await t.until(() => t.shows('Save changes'), 'a question');
    await t.tap(find.text('Cancel'));
    await t.pump(const Duration(milliseconds: 300));
    expect(await quits, ui.AppExitResponse.cancel);
    await t.choose(Command.closeAll);
    await t.until(() => t.shows('Save changes'), 'a question');
    await t.tap(find.text('Save'));
    await t.giveFile('$testFolder/last.ngl', button: 'Save');
    while (find.byType(ScorePage).evaluate().isNotEmpty) {
      await t.pump(const Duration(milliseconds: 200));
      // One question can still be fading out when the next one is there.
      if (t.shows('Discard')) {
        await t.tap(find.text('Discard').last, warnIfMissed: false);
      }
    }
    expect(lengthOf('$testFolder/last.ngl'), greaterThan(1000));
    expect(t.shows('Open a score, or choose'), isTrue);
    await t.picture('nothing-open');
  }, skip: kIsWeb);

  testWidgets('parts are extracted into scores of their own', (t) async {
    await t.start();
    await t.choose(Command.open);
    await t.giveFile(await fixture('15_selfsame_twin.ngl'));
    await t.until(() => t.front.title == '15_selfsame_twin', 'the score');
    final before = t.scores.length;
    await t.choose(Command.selectAll);
    await t.pump(const Duration(milliseconds: 300));
    await t.choose(extractParts);
    await t.until(() => t.shows('Leave open'), 'how');
    await t.tap(find.text('Leave open'));
    await t.pump();
    await t.answer();
    await t.pump(const Duration(seconds: 1));
    await t.answer();
    // ignore: avoid_print
    print('Parts: ${[for (final s in t.scores.skip(before)) s.title]}');
    expect(t.scores.length, greaterThan(before));
    final part = t.scores[before];
    await t.tap(find.byKey(ValueKey('tab-${part.id}')));
    await t.until(() => t.front == part, 'a part');
    await t.until(() => t.page.image != null, 'it is drawn');
    await t.picture('a-part');

    // With the Option key, the button closes all.
    await t.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await t.tap(find.byTooltip('Close').first);
    await t.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    for (var i = 0; i < 100 && find.byType(ScorePage).evaluate().isNotEmpty; i++) {
      await t.pump(const Duration(milliseconds: 200));
      // One question can still be fading out when the next one is there.
      if (t.shows('Discard')) {
        await t.tap(find.text('Discard').last, warnIfMissed: false);
      }
    }
    expect(find.byType(ScorePage), findsNothing);
  }, skip: kIsWeb);

  testWidgets('keys change what a drag does', (t) async {
    await t.start();
    final at = await t.fourNotes();
    Future<void> drag(
      Offset from,
      List<Offset> moves, {
      LogicalKeyboardKey? key,
      LogicalKeyboardKey? before,
    }) async {
      if (before != null) await t.sendKeyDownEvent(before);
      final mouse = await t.startGesture(
        t.onScreen(from),
        kind: PointerDeviceKind.mouse,
      );
      if (key != null) await t.sendKeyDownEvent(key);
      for (final move in moves) {
        await mouse.moveBy(move);
        await t.pump(const Duration(milliseconds: 60));
      }
      await mouse.up();
      if (key != null) await t.sendKeyUpEvent(key);
      if (before != null) await t.sendKeyUpEvent(before);
      await t.pump(const Duration(milliseconds: 300));
      await t.answer();
    }

    // Up with the Shift key it gets an accidental, and sideways with the Command key another
    // duration.
    var last = t.page.image;
    for (final (key, move) in [
      (LogicalKeyboardKey.shiftLeft, const Offset(0, -9)),
      (LogicalKeyboardKey.controlLeft, const Offset(9, 0)),
      (LogicalKeyboardKey.controlLeft, const Offset(-9, 0)),
    ]) {
      t.pick(noteTool);
      await drag(at + const Offset(20, 0), [move, move], key: key);
      await t.until(() => t.page.image != last, 'a note');
      last = t.page.image;
    }
    await t.picture('accidentals-and-durations');

    // The threader selects what it touches, and the arrow with the Shift key adds to that.
    t.pick(threader);
    await drag(at - const Offset(12, 0), List.filled(12, const Offset(15, 0)));
    await t.until(() => t.page.selection.isNotEmpty, 'a selection');
    t.pick(arrowTool);
    await t.pump();
    await drag(at, const [], before: LogicalKeyboardKey.shiftLeft);
    await drag(at, const [], before: LogicalKeyboardKey.controlLeft);

    // Enter goes from a tool to the arrow and back.
    int tool() => t.widget<ToolPalette>(find.byType(ToolPalette)).selected;
    await t.type(LogicalKeyboardKey.keyE, 'e');
    final eighth = tool();
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect(tool(), isNot(eighth));
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect(tool(), eighth);

    // A note is pulled up, with the Option key.
    await t.choose(Command.newScore);
    await t.until(() => t.front.title == 'Untitled-2', 'a new score');
    await t.until(() => t.page.caret != null, 'an insertion point');
    final one = t.page.caret!.center;
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    await t.click(one);
    await t.until(() => t.front.unsaved, 'a note');
    t.pick(arrowTool);
    await t.pump();
    last = t.page.image;
    await drag(
      one,
      List.filled(5, const Offset(0, -4)),
      before: LogicalKeyboardKey.altLeft,
    );
    await t.until(() => t.page.image != last, 'it is somewhere else');
    // Given up
    await t.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    final mouse = await t.startGesture(t.onScreen(one), kind: PointerDeviceKind.mouse);
    await mouse.moveBy(const Offset(5, 5));
    await t.pump(const Duration(milliseconds: 60));
    await mouse.cancel();
    await t.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await t.pump(const Duration(milliseconds: 300));
  }, skip: kIsWeb); // A test can't hold one key down there while it does something else.

  testWidgets('what is about notes is asked for', (t) async {
    await t.start();
    await t.fourNotes();
    for (final code in [
      Command.setDuration, Command.transpose, Command.transposeDiatonic,
      Command.addRedundantAccidentals, Command.deleteRedundantAccidentals,
      Command.addModifiers, Command.octaveSign, Command.tuplet, Command.respace,
      Command.reformat, Command.justify, Command.goToSelection, Command.mutePart,
      Command.playbackSpeed, Command.redraw,
    ]) {
      await t.choose(Command.selectAll);
      await t.until(() => t.page.selection.isNotEmpty, 'a selection');
      expect(await t.give(code), isTrue, reason: '$code');
    }
    expect(await t.read(Command.octaveSign), 'Remove Octave Sign');
    for (final code in [Command.reduce, Command.reduce, Command.enlarge]) {
      final before = t.page.zoom;
      await t.give(code);
      await t.pump(const Duration(milliseconds: 500));
      expect(t.page.zoom, isNot(before));
    }
    await t.picture('small');
  });

  testWidgets('tablature is made, clicked on and typed', (t) async {
    await t.start();
    final at = await t.fourNotes();
    // The dialog has the pedals of a steel guitar, in a table to read.
    await t.tap(find.byKey(const ValueKey('menu-bar-27')));
    await t.pump(const Duration(milliseconds: 300));
    await t.tap(find.byKey(const ValueKey('menu-2701')));
    await t.until(() => t.shows('Instrument'), 'the dialog');
    await t.pump(const Duration(milliseconds: 300));
    String cell(int row, int column) {
      final found = find.byKey(ValueKey('copedent-$row-$column'));
      return t.widget<TextField>(found).controller!.text;
    }

    expect((cell(1, 0), cell(6, 0)), ('E4', 'E2'));
    expect(find.byKey(const ValueKey('copedent-0-1')), findsNothing);
    await t.picture('tuning-guitar');
    await t.tap(find.byTooltip('Choose'));
    await t.pump(const Duration(milliseconds: 500));
    await t.ensureVisible(find.text('Pedal steel guitar, E9'));
    await t.pump(const Duration(milliseconds: 300));
    await t.tap(find.text('Pedal steel guitar, E9'));
    await t.until(() => find.byKey(const ValueKey('copedent-0-1')).evaluate().isNotEmpty, 'the pedals of an E9');
    expect((cell(5, 0), cell(5, 1)), ('B3', '++C#'));
    await t.picture('tuning-steel');
    await t.answer(ok: false);

    // One's own, which is among the instruments then
    await t.choose(2710);
    await t.until(() => t.shows('Copedent Editor'), 'the editor');
    await t.ensureVisible(find.byTooltip('Add a Pedal or Lever'));
    await t.tap(find.byTooltip('Add a Pedal or Lever'));
    await t.pump(const Duration(milliseconds: 300));
    await t.enterText(find.byKey(const ValueKey('copedent-1-1')), 'F#');
    await t.pump();
    await t.tap(find.byTooltip('Up a semitone'));
    await t.pump();
    expect(cell(1, 1), '+3G');
    await t.enterText(find.byKey(const ValueKey('combo-Instrument')), 'Mine');
    await t.enterText(find.byKey(const ValueKey('copedent-2-1')), 'x');
    await t.pump();
    final problem = find.byKey(const ValueKey('copedent-problem'));
    expect(problem, findsOneWidget);
    await t.picture('copedent-problem');
    await t.tap(find.byTooltip('Undo'));
    await t.pump();
    expect(cell(2, 1), '');
    expect(problem, findsNothing);
    await t.picture('copedent-editor');
    await t.tap(find.text('Keep'));
    await t.until(() => find.byType(AlertDialog).evaluate().isEmpty, 'that it is kept');
    await t.choose(2710);
    await t.until(() => t.shows('Copedent Editor'), 'the editor again');
    await t.tap(find.byTooltip('Choose'));
    await t.pump(const Duration(milliseconds: 500));
    await t.ensureVisible(find.text('Mine'));
    await t.pump(const Duration(milliseconds: 300));
    await t.tap(find.text('Mine'));
    final pedal = find.byKey(const ValueKey('copedent-1-1'));
    await t.until(() => pedal.evaluate().isNotEmpty, 'what was kept');
    expect(cell(1, 1), '+3G');
    final forget = find.byTooltip('Take “Mine” off the list');
    await t.tap(forget);
    await t.pump();
    expect(cell(1, 1), '+3G');
    expect(forget, findsNothing);
    await t.answer(ok: false);

    // Make Staff Tablature, as the dialog has it
    var last = t.page.image;
    expect(await t.give(2701), isTrue);
    await t.until(() => t.page.image != last, 'tablature');

    // A note on a string, which is selected then
    await t.type(LogicalKeyboardKey.keyQ, 'q');
    await t.click(at + const Offset(180, 0));
    await t.until(() => t.page.selection.isNotEmpty, 'a note');
    // Keys are for the score again after a look at a menu, also in a browser.
    expect(await t.read(Command.undo), 'Undo Insert');
    last = t.page.image;
    await t.type(LogicalKeyboardKey.digit1, '1');
    await t.type(LogicalKeyboardKey.digit2, '2');
    await t.until(() => t.page.image != last, 'a fret');
    expect(await t.read(Command.undo), 'Undo Set Fret');
    await t.picture('tablature');

    // Fret and String, and a bend from the palette
    expect(await t.give(2706), isTrue);
    last = t.page.image;
    final fret = t.page.selection.single.center;
    await t.type(LogicalKeyboardKey.keyN, 'n');
    await t.click(fret);
    await t.until(() => t.page.image != last, 'an ornament');
    await t.picture('tablature-ornament');
  });

  testWidgets('samples take each other’s place', (t) async {
    await t.start();
    final first = t.front;
    final other = find.byWidgetPredicate((w) => w is ListTile && !w.selected);
    await t.tap(other.at(1));
    await t.until(() => t.front != first, 'another');
    expect(t.scores, hasLength(1));
    await t.drag(find.byType(ListView).first, const Offset(0, -6000));
    await t.pump(const Duration(milliseconds: 300));
    final before = t.front;
    await t.tap(find.byType(ListTile).last);
    await t.until(() => t.front != before, 'one from a Notelist');
    await t.answer();

    final context = t.element(find.byType(ScorePage).first);
    unawaited(showBrowserNotes(context));
    await t.until(() => t.shows('Nightingale in a Browser'), 'the notes');
    await t.answer();
  });

  testWidgets('the comparison with the original opens', (t) async {
    await t.start();
    await t.tap(find.text('OG Compare'));
    await t.until(() => find.text('QA Compare').evaluate().isNotEmpty, 'it');
    await t.until(
      () => find.byIcon(Icons.check_circle).evaluate().isNotEmpty,
      'the scores that have one',
    );
    // On Linux, Poppler's programs draw the original's PDFs, if they are there.
    await t.until(() => t.shows('% diff') || t.shows('Failed'), 'a comparison');
    for (final mode in ['Blink', 'Slider', 'Diff', 'Side by Side']) {
      await t.tap(find.text(mode).first);
      await t.pump(const Duration(milliseconds: 200));
      if (mode == 'Blink' && t.shows('Ours (Modern)')) {
        await t.sendKeyEvent(LogicalKeyboardKey.space);
        await t.pump();
        expect(t.shows('OG (Nightingale)'), isTrue);
        await t.tapAt(t.getCenter(find.byType(RawImage)));
        await t.pump();
        expect(t.shows('Ours (Modern)'), isTrue);
      }
      if (mode == 'Slider' && find.byType(Slider).evaluate().isNotEmpty) {
        await t.drag(find.byType(Slider), const Offset(60, 0));
        await t.pump();
      }
    }
    await t.picture('compare');
    if (devicesExpected) expect(t.shows('% diff'), isTrue);
    for (final name in ['Next page', 'Previous page']) {
      final button = find.widgetWithIcon(
        IconButton,
        name == 'Next page' ? Icons.chevron_right : Icons.chevron_left,
      );
      if (t.widget<IconButton>(button).onPressed == null) continue;
      await t.tap(button);
      await t.pump(const Duration(milliseconds: 100));
      await t.until(() => t.shows('% diff'), name);
    }
    await t.tap(find.byIcon(Icons.check_circle).last);
    await t.until(() => t.shows('% diff') || t.shows('Failed'), 'another');
    await t.tap(find.text('Scores'));
    await t.pump(const Duration(seconds: 1));
    expect(find.text('QA Compare'), findsNothing);
  }, skip: kIsWeb); // The original's PDFs are files of the project.

  testWidgets('the edition for others looks like the original', (t) async {
    typedPaths = true;
    await t.pumpWidget(
      const RepaintBoundary(
        key: _window,
        child: NightingaleApp(developer: false),
      ),
    );
    // It begins with asking for a file, which in a browser only the user can have it do.
    if (kIsWeb) {
      await t.until(() => find.byType(ScorePage).evaluate().isNotEmpty, 'a score');
      await t.until(() => t.page.image != null, 'it is drawn');
      expect(await t.choose(Command.browser), startsWith('Nightingale in a'));
      await t.until(() => find.text('MIDI keyboards').evaluate().isNotEmpty, 'notes');
      await t.answer();
      await t.give(Command.quit);
      await t.choose(Command.open);
    }
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    final score = await fixture('15_selfsame_twin.ngl');
    await t.enterText(find.byType(TextField), score);
    await t.pump();
    await t.tap(find.text('Open').last);
    await t.until(() => find.byType(ScorePage).evaluate().isNotEmpty, 'a score');
    await t.until(() => t.front.path == score, 'the score that was asked for');
    await t.until(() => t.page.image != null, 'it is drawn');
    expect(find.text('OG Compare'), findsNothing);

    // The palette can be moved, closed and brought back.
    final bar = find.byKey(const ValueKey('palette-bar'));
    final before = t.getTopLeft(bar);
    await t.drag(bar, const Offset(120, 60), kind: PointerDeviceKind.mouse);
    await t.pump(const Duration(milliseconds: 300));
    expect(t.getTopLeft(bar).dx, greaterThan(before.dx + 60));
    await t.picture('8-plain');
    await t.drag(bar, const Offset(-120, -60), kind: PointerDeviceKind.mouse);
    await t.pump(const Duration(milliseconds: 300));
    await t.tap(find.byKey(const ValueKey('palette-close')));
    await t.pump(const Duration(milliseconds: 300));
    expect(find.byType(ToolPalette), findsNothing);
    expect(await t.choose(Command.palette), 'Show Palette');
    await t.pump(const Duration(milliseconds: 300));
    expect(find.byType(ToolPalette), findsOneWidget);

    await t.choose(Command.selectAll);
    await t.pump(const Duration(seconds: 1));
    await t.choose(Command.transpose);
    await t.until(() => find.byType(AlertDialog).evaluate().isNotEmpty, 'a dialog');
    await t.picture('9-plain-dialog');
    // Up a minor second: the first arrow key only chooses the menu.
    for (var i = 0; i < 4; i++) {
      await t.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await t.pump(const Duration(milliseconds: 100));
    }
    expect(find.text('= 1 semitones'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.until(
      () => find.text('Transpose Chromatic').evaluate().isEmpty,
      'the end of the dialog',
    );
    await t.pump(const Duration(seconds: 1));
    await t.picture('10-transposed');
    expect(await t.read(Command.undo), 'Undo Transpose');
  });
}
