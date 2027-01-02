// The menus: which commands the keys choose, and what is shown. No Rust bridge calls.

import 'dart:typed_data' show Int32List;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/menus.dart';
import 'package:nightingale/src/rust/api/editor.dart';

MenuItemDto _item(
  int code,
  String text, {
  String key = '',
  bool shift = false,
  bool option = false,
  List<int> submenu = const [],
}) => MenuItemDto(
  code: code,
  text: text,
  key: key,
  shift: shift,
  option: option,
  submenu: Int32List.fromList(submenu),
);

final _menus = [
  MenuDto(
    title: 'File',
    items: [
      _item(207, 'Save', key: 'S'),
      _item(208, 'Save As…', key: 'S', shift: true),
      _item(217, ''),
      _item(227, 'Quit', key: 'Q'),
    ],
    submenuItems: const [],
  ),
  MenuDto(
    title: 'View',
    items: [
      _item(705, 'Enlarge', key: ']'),
      _item(706, 'Reduce/Enlarge to', submenu: [2501, 2502]),
    ],
    submenuItems: [
      _item(2501, '25%', key: '1', option: true),
      _item(2502, '38%', key: '2', option: true),
    ],
  ),
];

void main() {
  final commands = {
    207: MenuCommand(() {}),
    208: MenuCommand(() {}),
    705: const MenuCommand(null),
    2501: MenuCommand(() {}, checked: true),
  };

  int? pressed(LogicalKeyboardKey key, {bool shift = false, bool option = false}) =>
      commandForKey(_menus, commands, key: key, shift: shift, option: option);

  test('keys choose the command with the same modifiers', () {
    expect(pressed(LogicalKeyboardKey.keyS), 207);
    expect(pressed(LogicalKeyboardKey.keyS, shift: true), 208);
    expect(pressed(LogicalKeyboardKey.keyS, option: true), isNull);
    expect(pressed(LogicalKeyboardKey.digit1, option: true), 2501);
  });

  test('keys that give another character with Shift', () {
    final menus = [
      MenuDto(
        title: 'Notes',
        items: [
          _item(614, 'Add', key: '+'),
          _item(511, 'Add Page', key: '9', shift: true),
          _item(510, 'Add System', key: '9'),
        ],
        submenuItems: const [],
      ),
    ];
    final all = {for (final i in menus.single.items) i.code: MenuCommand(() {})};
    int? pressed(String character, PhysicalKeyboardKey key, {bool shift = true}) =>
        commandForKey(
          menus,
          all,
          key: LogicalKeyboardKey(character.codeUnitAt(0)),
          physical: key,
          shift: shift,
          option: false,
        );
    expect(pressed('+', PhysicalKeyboardKey.equal), 614);
    expect(pressed('(', PhysicalKeyboardKey.digit9), 511);
    expect(pressed('9', PhysicalKeyboardKey.digit9, shift: false), 510);
  });

  test('a command that can not be used now is not chosen', () {
    expect(pressed(LogicalKeyboardKey.bracketRight), isNull);
    expect(pressed(LogicalKeyboardKey.keyQ), isNull);
  });

  test('all of the items are there, but only some can be chosen', () {
    final bar = platformMenus(_menus, commands).cast<PlatformMenu>();
    expect(bar.map((m) => m.label), ['Nightingale', 'File', 'View', 'Help']);
    final items = <String, bool>{};
    void visit(PlatformMenuItem item) {
      if (item is PlatformMenuItemGroup) {
        item.members.forEach(visit);
      } else if (item is PlatformMenu) {
        item.menus.forEach(visit);
      } else {
        items[item.label] = item.onSelected != null;
      }
    }

    bar.skip(1).forEach(visit);
    expect(items['Save'], isTrue);
    expect(items['Enlarge'], isFalse);
    expect(items['✓ 25%'], isTrue);
    expect(items['38%'], isFalse);
    expect(items.containsKey('Quit'), isFalse);
  });

  test('sizes go up and down the original list', () {
    expect(nextSize(1.5, larger: true), 2.0);
    expect(nextSize(1.5, larger: false), 1.0);
    expect(nextSize(1.7, larger: false), 1.5);
    expect(nextSize(6, larger: true), isNull);
    expect(nextSize(0.25, larger: false), isNull);
  });

  test('the open scores are at the end of the View menu', () {
    final view = withScores(_menus, ['One', 'Two']).last.items;
    expect(view.map((i) => i.text).skip(2), ['', 'One', 'Two']);
    expect(view.last.code, Command.firstScore + 1);
    expect(withScores(_menus, const []).last.items, hasLength(2));
  });

  testWidgets('the menu bar of a window has the same commands', (tester) async {
    final done = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MenuBar(
            children: windowMenus(_menus, {
              207: MenuCommand(() => done.add('saved'), text: 'Save it'),
            }),
          ),
        ),
      ),
    );
    await tester.tap(find.text('File'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save it'));
    await tester.pumpAndSettle();
    expect(done, ['saved']);
  });

  testWidgets('Help is the last menu, with the forms for reports', (tester) async {
    final done = <int>[];
    final commands = {
      for (final code in [Command.report, Command.request])
        code: MenuCommand(() => done.add(code)),
    };
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: MenuBar(children: windowMenus(_menus, commands))),
      ),
    );
    for (final item in ['Report a Problem…', 'Request a Feature…']) {
      await tester.tap(find.text('Help'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(item));
      await tester.pumpAndSettle();
    }
    final help = platformMenus(_menus, commands).last as PlatformMenu;
    expect(help.label, 'Help');
    final [topics, reports] = help.menus.cast<PlatformMenuItemGroup>();
    expect(topics.members.single.label, 'Nightingale Help…');
    for (final item in reports.members) {
      item.onSelected!();
    }
    expect(done, [104, 105, 104, 105]);
  });
}
