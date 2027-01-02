//! That everything in the original's menus is there.

use super::editor::commands::code;
use super::editor::Editor;
use super::master::Master;
use super::master_tests::{arrow, at, mouse};
use super::select::Selected;
use super::view_tests::some_editors;
use crate::draw::helpers::count_staves;
use crate::ngl::interpret::ObjData;
use crate::ui::menu_bar::{bar, other_menus, Item};
use std::collections::BTreeSet;

/// Only offered in circumstances that the tests of these set up: Search Again, Fancy Tuplet and
/// Show All Staves
const ELSEWHERE: [i32; 3] = [324, 1107, 1302];

/// What the app does itself, from `Command` in menus.dart
fn in_the_app() -> BTreeSet<i32> {
    let dart = include_str!("../../nightingale/lib/menus.dart");
    let codes = dart.lines().filter_map(|l| {
        let l = l.trim().strip_prefix("static const ")?;
        l.split_once(" = ")?.1.strip_suffix(';')?.parse().ok()
    });
    codes.collect()
}

fn commands(items: &[Item]) -> Vec<(i32, &str)> {
    let mut all = Vec::new();
    for i in items {
        match i.submenu.is_empty() {
            true if !i.text.is_empty() => all.push((i.code, &*i.text)),
            _ => all.extend(commands(&i.submenu)),
        }
    }
    all
}

#[test]
fn every_command_can_be_given() {
    let mut can = in_the_app();
    assert!(can.contains(&201) && can.len() > 40);
    // The other sizes come after the first.
    can.extend(2501..=2510);
    can.extend(ELSEWHERE);
    let mut offered = |e: &Editor| can.extend(e.commands());
    for (_, mut e) in some_editors() {
        let is_sync =
            |o: &&crate::ngl::interpret::InterpretedObject| matches!(o.data, ObjData::Sync(_));
        let syncs: Vec<_> = e.score().walk().filter(is_sync).map(|o| o.index).collect();
        e.put_caret(syncs[syncs.len() / 2], 1);
        offered(&e);
        e.submit(code::LOOK_AT, &["1".into()]).unwrap();
        offered(&e);
        e.command(code::ALL_VOICES, false).unwrap();
        e.select_all();
        offered(&e);
        // On the Master Page, with one staff selected and with all
        e.command(501, false).unwrap();
        for staff in 1..=count_staves(e.score()) as i8 {
            let m = Master::of(e.score()).unwrap();
            let ([left, _, right, _], (top, bottom)) = (m.system(), m.staff(staff).unwrap());
            let on = at((left + right) as f32 / 32.0, (top + bottom) as f32 / 32.0);
            let mut click = mouse(on, on);
            click.extend = staff > 1;
            e.click(arrow(), click).unwrap();
            offered(&e);
        }
        if e.submit(904, &["0".into(), "1".into()]).is_ok() {
            offered(&e);
        }
    }
    // Two notes that are alike
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let mut two = Editor::open_musicxml(xml).unwrap().0;
    let syncs = two.score().walk();
    let syncs = syncs.filter(|o| matches!(o.data, ObjData::Sync(_)));
    let syncs: Vec<_> = syncs.map(|o| o.index).collect();
    for pair in syncs.windows(2) {
        let note = |sync| Selected::Note(super::NoteRef { sync, index: 0 });
        two.set_selected(pair.iter().map(|s| note(*s)).collect());
        can.extend(two.commands());
    }
    // A text and a note
    two.set_selected(vec![Selected::Note(super::NoteRef {
        sync: syncs[0],
        index: 0,
    })]);
    two.submit(633, &["0".into()]).unwrap();
    let text = two.score().walk().find(|o| match &o.data {
        ObjData::Graphic(g) => g.graphic_type == crate::obj_types::GraphicType::GrString as i8,
        ObjData::Tempo(_) => true,
        _ => false,
    });
    let text = Selected::Mark(super::MarkRef::Text(text.unwrap().index));
    for sync in &syncs {
        two.set_selected(vec![
            text,
            Selected::Note(super::NoteRef {
                sync: *sync,
                index: 0,
            }),
        ]);
        can.extend(two.commands());
    }
    let (tab, selected) = super::tab_tests::with_a_fret_selected();
    assert!(selected);
    can.extend(tab.commands());
    can.extend(super::follow_tests::selected_tab().commands());
    let (bar, other) = (bar(), other_menus());
    let all = bar.iter().chain(&other).flat_map(|m| commands(&m.items));
    let missing: Vec<_> = all.filter(|(code, _)| !can.contains(code)).collect();
    println!("{missing:?}");
    let codes: Vec<i32> = missing.iter().map(|m| m.0).collect();
    assert!(codes.is_empty(), "{missing:?}");
}
