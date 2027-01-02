//! The menu bar, from the original's resources.
//!
//! Commands are known by their menu's resource ID and place in it, as in OG's
//! NResourceID.h: 302 is the second item of the Edit menu, and so on.

use super::menus::load_menus;
use super::og_ui::Menu;
use std::sync::LazyLock;

/// The menus in the bar, in the order that OG adds them (Initialize.cp), but for Apple's
/// and the Test menu, which is not in the released application.
const BAR: [i16; 7] = [2, 3, 5, 6, 11, 7, 8];

/// Marks an item whose `mark` is the ID of its submenu (`hMenuCmd`).
const SUBMENU: char = '\u{1b}';

/// Keys with the Shift or the Option key beside the Command key, from the `xmnu`
/// resources: menu, item, and the modifier. In 6.0, 821 has lost its Option key, which was
/// left at 820, so that it has the same key as 620; here it still has it.
const SHIFT: [(i16, usize); 9] = [
    (2, 8),
    (2, 19),
    (5, 11),
    (6, 6),
    (6, 11),
    (8, 4),
    (8, 5),
    (8, 6),
    (11, 3),
];
const OPTION: [(i16, usize); 22] = [
    (2, 3),
    (2, 5),
    (2, 10),
    (2, 21),
    (3, 6),
    (3, 9),
    (3, 12),
    (3, 17),
    (3, 21),
    (3, 23),
    (3, 24),
    (5, 2),
    (5, 8),
    (5, 18),
    (5, 23),
    (5, 24),
    (6, 10),
    (7, 2),
    (7, 9),
    (7, 12),
    (8, 21),
    (11, 1),
];

/// Items for files of programs that are long gone, and what is in their places here.
const INSTEAD: [((i16, usize), &str); 2] = [
    ((2, 13), "Export MusicXML File…"),
    ((2, 14), "Open MusicXML or Guitar Pro File…"),
];

/// Items that OG doesn't have, by the code of the one that each comes after
const ADDED: [(i32, i32, &str); 11] = [
    (213, 230, "Export Guitar Pro File…"),
    (214, 231, "Scan PDF or Picture…"),
    (517, 530, "End Staves with the Music"),
    (606, 630, "Repeat-Measure Sign"),
    (630, 631, "Cue Size"),
    (631, 632, "Line from Text to Note"),
    (632, 633, "Segno, Coda, D.C., D.S.…"),
    (805, 830, "Play with Recording…"),
    (1104, 1130, "Feather Beam"),
    (1130, 1132, "Stemlets on Rests"),
    (1132, 1131, "Tremolo Between Notes…"),
];

/// One line of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// 100 times the menu's ID, plus its place, from 1.
    pub code: i32,
    /// Empty for a separator.
    pub text: String,
    /// The key to press with the Command key.
    pub key: Option<char>,
    pub shift: bool,
    pub option: bool,
    /// What it opens, if it is not a command.
    pub submenu: Vec<Item>,
}

/// One menu of the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarMenu {
    pub title: String,
    pub items: Vec<Item>,
}

/// A menu that OG doesn't have, with its commands and their keys, which take the
/// Shift key too. Empty names are for separators.
const TAB: [(i32, &str, Option<char>); 11] = [
    (2701, "Make Staff Tablature…", Some('M')),
    (2702, "Make Staff Notation", Some('N')),
    (2703, "Add Tablature Below…", Some('A')),
    (2704, "Unlink Tablature", Some('U')),
    (2700, "", None),
    (2705, "Tuning…", None),
    (2706, "Fret and String…", Some('F')),
    (2707, "Pedals and Levers…", Some('L')),
    (2700, "", None),
    (2710, "Copedent Editor…", None),
    (2711, "Harp Pedals…", None),
];

fn tab_menu() -> BarMenu {
    let item = |(code, text, key): (i32, &str, Option<char>)| Item {
        code,
        text: text.to_owned(),
        key,
        shift: key.is_some(),
        option: false,
        submenu: Vec::new(),
    };
    BarMenu {
        title: "Tab".to_owned(),
        items: TAB.into_iter().map(item).collect(),
    }
}

/// The Master Page menu and that of Work on Page Format, which take the place of Play/Record
/// while they are on.
pub fn other_menus() -> Vec<BarMenu> {
    menus(&[9, 13])
}

/// The menu bar.
pub fn bar() -> Vec<BarMenu> {
    let mut all = menus(&BAR);
    all.push(tab_menu());
    all
}

fn menus(ids: &[i16]) -> Vec<BarMenu> {
    // Reading them takes 10 ms, and what they say is asked for after everything that is done.
    static ALL: LazyLock<Vec<Menu>> = LazyLock::new(|| load_menus().unwrap_or_default());
    let find = |id: i16| ALL.iter().find(|m| m.id == id);
    let menus = ids.iter().filter_map(|&id| find(id));
    menus
        .map(|m| BarMenu {
            title: m.title.clone(),
            items: items(m, &find),
        })
        .collect()
}

fn items<'a>(menu: &Menu, find: &dyn Fn(i16) -> Option<&'a Menu>) -> Vec<Item> {
    let all = menu.items.iter().enumerate();
    let own = all.map(|(i, item)| {
        let place = (menu.id, i + 1);
        let opens = item.cmd_key == Some(SUBMENU);
        let submenu = if opens { find(item.mark as i16) } else { None };
        let instead = INSTEAD.iter().find(|(p, _)| *p == place);
        // The sizes have the Option key too.
        let is_size = menu.id == 25;
        Item {
            code: menu.id as i32 * 100 + place.1 as i32,
            text: match item.is_separator() {
                true => String::new(),
                false => instead.map_or(&*item.text, |(_, text)| text).to_owned(),
            },
            key: item.cmd_key.filter(|_| !opens),
            shift: SHIFT.contains(&place),
            option: is_size && item.cmd_key.is_some() || OPTION.contains(&place),
            submenu: submenu.map_or(Vec::new(), |m| items(m, find)),
        }
    });
    let added = |after: &Item| {
        let new = ADDED.iter().find(|a| a.0 == after.code)?;
        Some(Item {
            code: new.1,
            text: new.2.to_owned(),
            key: None,
            shift: false,
            option: false,
            submenu: Vec::new(),
        })
    };
    own.flat_map(|item| {
        // One that is added can have another after it.
        std::iter::successors(Some(item), |i| added(i))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_the_originals() {
        let bar = bar();
        let titles: Vec<_> = bar.iter().map(|m| m.title.as_str()).collect();
        let expected = [
            "File",
            "Edit",
            "Score",
            "Notes/Rests",
            "Groups",
            "View",
            "Play/Rec",
            "Tab",
        ];
        assert_eq!(titles, expected);
        let item = |code: i32| {
            let mut all = bar.iter().flat_map(|m| &m.items);
            all.find(|i| i.code == code).unwrap()
        };
        // Places from NResourceID.h
        assert_eq!(item(207).text, "Save");
        assert_eq!(item(212).text, "Export MIDI File…");
        assert_eq!(item(213).text, "Export MusicXML File…");
        assert_eq!(item(230).text, "Export Guitar Pro File…");
        assert_eq!(item(231).text, "Scan PDF or Picture…");
        assert_eq!(item(214).text, "Open MusicXML or Guitar Pro File…");
        assert_eq!(item(305).text, "Paste Insert");
        assert_eq!(item(1102).text, "Beam Notes");
        assert_eq!(item(1106).text, "Create Tuplet");
        assert_eq!(item(705).text, "Enlarge");
        assert_eq!(item(803).text, "Play Selection");
        assert_eq!(item(302).text, "");
        assert!(item(306).option && item(306).key == Some('V'));
        assert!(item(208).shift && item(208).key == Some('S'));
        assert_eq!(item(706).submenu.len(), 10);
        assert_eq!(item(706).submenu[4].text, "100%");
        assert_eq!(item(706).key, None);
    }

    #[test]
    fn no_two_commands_have_the_same_keys() {
        let bar = bar();
        let mut seen = std::collections::HashMap::new();
        for i in bar
            .iter()
            .flat_map(|m| &m.items)
            .filter(|i| i.key.is_some())
        {
            let before = seen.insert((i.key, i.shift, i.option), &i.text);
            assert!(before.is_none(), "{before:?}, {}", i.text);
        }
    }
}
