import 'dart:typed_data' show Int32List;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'recording_player.dart' show canPlayRecordings;
import 'src/rust/api/editor.dart';
import 'src/rust/api/files.dart';
import 'system.dart';

const _about = 'About Nightingale…';
const _help = 'Nightingale Help…';
const _browser = 'Nightingale in a Browser…';
const _report = 'Report a Problem…';
const _request = 'Request a Feature…';

/// Codes of the original's menu commands that do something here: 100 times the menu,
/// plus the place in it.
abstract final class Command {
  static const about = 101;
  static const help = 102;
  static const browser = 103;
  static const report = 104;
  static const request = 105;
  static const newScore = 201;
  static const open = 202;
  static const openReadOnly = 203;
  static const close = 204;
  static const closeAll = 205;
  static const save = 207;
  static const saveAs = 208;
  static const revert = 209;
  static const importMidi = 211;
  static const exportMidi = 212;
  static const exportMusicXml = 213;
  static const exportGuitarPro = 230;
  static const openMusicXml = 214;
  static const openNotelist = 215;
  static const midiMap = 216;
  static const print = 220;
  static const savePostScript = 221;
  static const saveSelectionNotelist = 222;
  static const quit = 227;
  static const higherString = 2708;
  static const lowerString = 2709;
  static const undo = 301;
  static const cut = 303;
  static const copy = 304;
  static const paste = 305;
  static const clear = 307;
  static const selectAll = 316;
  static const pasteMerge = 306;
  static const hideStaff = 1301;
  static const deletePart = 902;
  static const respace = 515;
  static const reformat = 516;
  static const justify = 517;
  static const insertByPosition = 603;
  static const setDuration = 601;
  static const transpose = 609;
  static const transposeDiatonic = 610;
  static const deleteRedundantAccidentals = 613;
  static const addRedundantAccidentals = 614;
  static const addModifiers = 617;
  static const beam = 1102;
  static const tuplet = 1106;
  static const octaveSign = 1109;
  static const redo = 302;
  static const goToSelection = 702;
  static const reduce = 704;
  static const enlarge = 705;
  static const redraw = 717;
  static const palette = 720;
  static const playEntire = 801;
  static const playFromSelection = 802;
  static const playSelection = 803;
  static const mutePart = 804;
  static const playbackSpeed = 805;
  static const allNotesOff = 807;
  static const playWithRecording = 830;
  static const recordInsert = 809;
  static const recordMerge = 811;
  static const stepRecordInsert = 812;
  static const stepRecordMerge = 813;

  /// The first of the sizes, and what they are.
  static const firstSize = 2501;
  /// Of the scores that are open, after those of the View menu
  static const firstScore = 10700;

  static const sizes = [0.25, 0.38, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0];
}

/// What a menu command does now.
class MenuCommand {
  /// Null if it can't be used now.
  final VoidCallback? run;

  /// Shown in place of the usual text.
  final String? text;

  /// For something that is on or off.
  final bool checked;

  const MenuCommand(this.run, {this.text, this.checked = false});
}

/// Command-?, wherever that is on the keyboard
bool isHelpKey(KeyEvent event) =>
    event.logicalKey == LogicalKeyboardKey.question ||
    event.logicalKey == LogicalKeyboardKey.slash &&
        HardwareKeyboard.instance.isShiftPressed;

final _helpKey = SingleActivator(
  LogicalKeyboardKey.slash,
  meta: usesCommandKey,
  control: !usesCommandKey,
  shift: true,
);

/// Keys that a browser never gives to a page in one of its tabs
final Set<String> _keptByBrowser = {
  if (kIsWeb && isInTab()) ...['N', 'T', 'W', if (usesCommandKey) 'Q'],
};

/// The keys for a menu item, or null if it has none.
SingleActivator? shortcutFor(MenuItemDto item) {
  if (item.key.isEmpty) return null;
  if (!item.option && _keptByBrowser.contains(item.key)) return null;
  // Keys that give a character are known by it.
  final key = LogicalKeyboardKey(item.key.toLowerCase().codeUnitAt(0));
  final isMac = usesCommandKey;
  return SingleActivator(
    key,
    meta: isMac,
    control: !isMac,
    shift: item.shift,
    alt: item.option,
  );
}

const _digits = [
  PhysicalKeyboardKey.digit0, PhysicalKeyboardKey.digit1,
  PhysicalKeyboardKey.digit2, PhysicalKeyboardKey.digit3,
  PhysicalKeyboardKey.digit4, PhysicalKeyboardKey.digit5,
  PhysicalKeyboardKey.digit6, PhysicalKeyboardKey.digit7,
  PhysicalKeyboardKey.digit8, PhysicalKeyboardKey.digit9, //
];

/// The character of a key. Those of the number pad are the same as the others, as on the Mac.
String _character(LogicalKeyboardKey key) => switch (key) {
  LogicalKeyboardKey.numpadAdd => '+',
  LogicalKeyboardKey.numpadSubtract => '-',
  LogicalKeyboardKey.numpadEqual => '=',
  LogicalKeyboardKey.numpad0 => '0',
  LogicalKeyboardKey.numpad1 => '1',
  LogicalKeyboardKey.numpad2 => '2',
  LogicalKeyboardKey.numpad3 => '3',
  LogicalKeyboardKey.numpad4 => '4',
  LogicalKeyboardKey.numpad5 => '5',
  LogicalKeyboardKey.numpad6 => '6',
  LogicalKeyboardKey.numpad7 => '7',
  LogicalKeyboardKey.numpad8 => '8',
  LogicalKeyboardKey.numpad9 => '9',
  _ => key.keyLabel.toUpperCase(),
};

/// The code of the first command with these keys that can be used now, or null.
int? commandForKey(
  List<MenuDto> menus,
  Map<int, MenuCommand> commands, {
  required LogicalKeyboardKey key,
  required bool shift,
  required bool option,
  PhysicalKeyboardKey? physical,
}) {
  final typed = _character(key);
  final digit = physical == null ? -1 : _digits.indexOf(physical);
  // With the Shift key, some keys are known by another character: Command-+ is with it, and
  // so is Shift-Command-9, which then comes as a parenthesis.
  bool isFor(MenuItemDto item) {
    final own = item.key.toUpperCase();
    if (own.isEmpty || item.option != option) return false;
    final isLetter = RegExp('[A-Z]').hasMatch(own);
    return own == typed && (item.shift == shift || !item.shift && !isLetter) ||
        digit >= 0 && own == '$digit' && item.shift == shift;
  }

  for (final menu in menus) {
    for (final item in [...menu.items, ...menu.submenuItems]) {
      if (!isFor(item)) continue;
      if (commands[item.code]?.run != null) return item.code;
    }
  }
  return null;
}

/// The menus there are now: while the Master Page or Work on Page Format is open, its menu
/// takes the place of Play/Record.
List<MenuDto> menusFor(List<MenuDto> all, Map<int, MenuCommand> commands) {
  int id(MenuDto menu) => menu.items.first.code ~/ 100;
  final other = [9, 13].where((m) => commands.keys.any((c) => c ~/ 100 == m));
  final hidden = other.isEmpty ? {9, 13} : {8, 9, 13}.difference({other.first});
  return [
    for (final menu in all)
      if (!hidden.contains(id(menu)))
        canPlayRecordings || id(menu) != 8 ? menu : _without(menu, Command.playWithRecording),
  ];
}

MenuDto _without(MenuDto menu, int code) => MenuDto(
  title: menu.title,
  items: [
    for (final item in menu.items)
      if (item.code != code) item,
  ],
  submenuItems: menu.submenuItems,
);

/// The menus with the scores that are open at the end of the View menu.
List<MenuDto> withScores(List<MenuDto> menus, List<String> titles) {
  MenuItemDto item(int code, String text) => MenuItemDto(
    code: code,
    text: text,
    key: '',
    shift: false,
    option: false,
    submenu: Int32List(0),
  );
  return [
    for (final menu in menus)
      if (menu.items.first.code ~/ 100 == 7 && titles.isNotEmpty)
        MenuDto(
          title: menu.title,
          items: [
            ...menu.items,
            item(Command.firstScore - 1, ''),
            for (final (i, title) in titles.indexed)
              item(Command.firstScore + i, title),
          ],
          submenuItems: menu.submenuItems,
        )
      else
        menu,
  ];
}

/// The original's menus, for a window that has a menu bar of its own, as on Linux and Windows.
/// `onOpen` and `onClose` are called for each menu of the bar.
List<Widget> windowMenus(
  List<MenuDto> menus,
  Map<int, MenuCommand> commands, {
  VoidCallback? onOpen,
  VoidCallback? onClose,
}) {
  Widget item(MenuDto menu, MenuItemDto i) {
    if (i.text.isEmpty) return const Divider(height: 8);
    if (i.submenu.isNotEmpty) {
      return SubmenuButton(
        menuChildren: [
          for (final s in menu.submenuItems)
            if (i.submenu.contains(s.code)) item(menu, s),
        ],
        child: Text(i.text),
      );
    }
    final command = commands[i.code];
    return MenuItemButton(
      key: ValueKey('menu-${i.code}'),
      shortcut: shortcutFor(i),
      onPressed: command?.run,
      leadingIcon: Icon(
        Icons.check,
        size: 16,
        color: command?.checked ?? false ? null : Colors.transparent,
      ),
      child: Text(command?.text ?? i.text),
    );
  }

  return [
    for (final menu in menus)
      SubmenuButton(
        key: ValueKey('menu-bar-${menu.items.first.code ~/ 100}'),
        onOpen: onOpen,
        onClose: onClose,
        menuChildren: [for (final i in menu.items) item(menu, i)],
        child: Text(menu.title),
      ),
    // Only a Mac has a menu for the application itself.
    SubmenuButton(
      key: const ValueKey('menu-bar-1'),
      onOpen: onOpen,
      onClose: onClose,
      menuChildren: [
        MenuItemButton(
          key: const ValueKey('menu-${Command.about}'),
          onPressed: commands[Command.about]?.run,
          child: const Text(_about),
        ),
        MenuItemButton(
          key: const ValueKey('menu-${Command.help}'),
          shortcut: _helpKey,
          onPressed: commands[Command.help]?.run,
          child: const Text(_help),
        ),
        if (commands[Command.browser] case final browser?)
          MenuItemButton(
            key: const ValueKey('menu-${Command.browser}'),
            onPressed: browser.run,
            child: const Text(_browser),
          ),
        const Divider(height: 8),
        MenuItemButton(
          key: const ValueKey('menu-${Command.report}'),
          onPressed: commands[Command.report]?.run,
          child: const Text(_report),
        ),
        MenuItemButton(
          key: const ValueKey('menu-${Command.request}'),
          onPressed: commands[Command.request]?.run,
          child: const Text(_request),
        ),
      ],
      child: const Text('Help'),
    ),
  ];
}

/// The original's menus, for the Mac's menu bar. What isn't in [commands] is there, but
/// can't be chosen.
List<PlatformMenuItem> platformMenus(
  List<MenuDto> menus,
  Map<int, MenuCommand> commands,
) {
  PlatformMenuItem item(MenuDto menu, MenuItemDto i) {
    if (i.submenu.isNotEmpty) {
      return PlatformMenu(
        label: i.text,
        menus: [
          for (final s in menu.submenuItems)
            if (i.submenu.contains(s.code)) item(menu, s),
        ],
      );
    }
    final command = commands[i.code];
    final text = command?.text ?? i.text;
    return PlatformMenuItem(
      // Flutter's menus have no check marks of their own.
      label: command?.checked ?? false ? '✓ $text' : text,
      shortcut: shortcutFor(i),
      onSelected: command?.run,
    );
  }

  return [
    PlatformMenu(
      label: 'Nightingale',
      menus: [
        PlatformMenuItemGroup(
          members: [
            // Not the Mac's own, which has no room for licenses
            PlatformMenuItem(
              label: _about,
              onSelected: commands[Command.about]?.run,
            ),
            PlatformMenuItem(
              label: _help,
              shortcut: _helpKey,
              onSelected: commands[Command.help]?.run,
            ),
          ],
        ),
        PlatformMenuItemGroup(
          members: [
            PlatformProvidedMenuItem(type: PlatformProvidedMenuItemType.hide),
            PlatformProvidedMenuItem(
              type: PlatformProvidedMenuItemType.hideOtherApplications,
            ),
          ],
        ),
        PlatformProvidedMenuItem(type: PlatformProvidedMenuItemType.quit),
      ],
    ),
    for (final menu in menus)
      PlatformMenu(
        label: menu.title,
        menus: [
          for (final group in _groups(menu.items))
            PlatformMenuItemGroup(
              members: [for (final i in group) item(menu, i)],
            ),
        ],
      ),
    PlatformMenu(
      label: 'Help',
      menus: [
        PlatformMenuItem(
          label: _report,
          onSelected: commands[Command.report]?.run,
        ),
        PlatformMenuItem(
          label: _request,
          onSelected: commands[Command.request]?.run,
        ),
      ],
    ),
  ];
}

/// The items between separators. Quit is in the application's own menu on a Mac.
List<List<MenuItemDto>> _groups(List<MenuItemDto> items) {
  final groups = [<MenuItemDto>[]];
  for (final item in items) {
    if (item.text.isEmpty) {
      groups.add([]);
    } else if (item.code != Command.quit) {
      groups.last.add(item);
    }
  }
  return groups.where((g) => g.isNotEmpty).toList();
}

/// The size before or after [now] in the original's list, or null at the end of it.
double? nextSize(double now, {required bool larger}) {
  if (larger) {
    return Command.sizes.where((s) => s > now + 0.001).firstOrNull;
  }
  return Command.sizes.where((s) => s < now - 0.001).lastOrNull;
}
