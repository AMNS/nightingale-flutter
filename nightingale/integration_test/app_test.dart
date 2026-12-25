// The app itself, as a user has it: real menus, mouse and keys, and the real Rust engine.
//
//   flutter test integration_test -d linux
//
// Not on a Mac, whose menu bar isn't part of the window.
//
// Pictures of the window are left in build/pictures/.

import 'dart:convert' show base64Encode;
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/about.dart';
import 'package:nightingale/file_dialogs.dart';
import 'package:nightingale/help.dart';
import 'package:nightingale/main.dart';
import 'package:nightingale/menus.dart';
import 'package:nightingale/open_scores.dart';
import 'package:nightingale/score_page.dart';
import 'package:nightingale/src/rust/frb_generated.dart';
import 'package:nightingale/tool_palette.dart';

const _window = ValueKey('window');

extension on WidgetTester {
  /// Go on until something is so. The engine works on threads of its own.
  Future<void> until(bool Function() isSo, String what) async {
    final end = DateTime.now().add(const Duration(seconds: 30));
    while (!isSo()) {
      if (DateTime.now().isAfter(end)) fail('Never: $what');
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
    final menu = code >= Command.firstScore - 1 ? 7 : code ~/ 100;
    await tap(find.byKey(ValueKey('menu-bar-$menu')));
    await pump(const Duration(milliseconds: 300));
    final item = find.byKey(ValueKey('menu-$code'));
    final text = widget<Text>(
      find.descendant(of: item, matching: find.byType(Text)).first,
    ).data!;
    await ensureVisible(item);
    await pump();
    await tap(item);
    await pump(const Duration(milliseconds: 300));
    return text;
  }

  /// What a menu item says, without choosing it
  Future<String> read(int code) async {
    final bar = find.byKey(ValueKey('menu-bar-${code ~/ 100}'));
    await tap(bar);
    await pump(const Duration(milliseconds: 300));
    final text = widget<Text>(
      find
          .descendant(
            of: find.byKey(ValueKey('menu-$code')),
            matching: find.byType(Text),
          )
          .first,
    ).data!;
    await tap(bar);
    await pump(const Duration(milliseconds: 300));
    return text;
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

  Future<void> picture(String name) async {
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
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async {
    registerLicenses();
    await RustLib.init();
  });

  final folder = Directory.systemTemp.createTempSync('nightingale-test');
  tearDownAll(() => folder.deleteSync(recursive: true));

  testWidgets('notes are entered, undone, saved and opened again', (t) async {
    await t.start();
    expect(File('${findAssets('fonts')}/Bravura.otf').existsSync(), isTrue);
    final sounds = '${findAssets('sounds')}/FluidR3Mono_GM.sf3';
    expect(File(sounds).existsSync(), isTrue, reason: sounds);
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
    final path = '${folder.path}/three.ngl';
    await t.choose(Command.saveAs);
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), path);
    await t.pump();
    await t.tap(find.text('Save').last);
    await t.until(() => t.front.path == path, 'the file');
    expect(File(path).lengthSync(), greaterThan(1000));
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
    final path = '${folder.path}/exported.musicxml';
    expect(await t.choose(Command.exportMusicXml), 'Export MusicXML File…');
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    await t.enterText(find.byType(TextField), path);
    await t.pump();
    await t.tap(find.text('Save').last);
    final file = File(path);
    await t.until(() => file.existsSync() && file.lengthSync() > 1000, 'the file');

    expect(await t.choose(Command.openMusicXml), 'Open MusicXML File…');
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

  testWidgets('the edition for others looks like the original', (t) async {
    typedPaths = true;
    await t.pumpWidget(
      const RepaintBoundary(
        key: _window,
        child: NightingaleApp(developer: false),
      ),
    );
    // It begins with asking for a file.
    await t.until(() => find.byType(TextField).evaluate().isNotEmpty, 'a dialog');
    final score = File('../tests/fixtures/15_selfsame_twin.ngl').absolute.path;
    await t.enterText(find.byType(TextField), score);
    await t.pump();
    await t.tap(find.text('Open').last);
    await t.until(() => find.byType(ScorePage).evaluate().isNotEmpty, 'a score');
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
    await t.pump(const Duration(seconds: 1));
    await t.picture('10-transposed');
    expect(find.text('Transpose Chromatic'), findsNothing);
    expect(await t.read(Command.undo), 'Undo Transpose');
  });
}
