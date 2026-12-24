//! The palette's tools for chord slashes, pedals, MIDI patches and threading.

use super::clipboard_tests::faults;
use super::editor::{Editor, MouseDrag};
use super::place::PagePoint;
use super::record_tests::four_notes;
use super::select::{self, Selected};
use super::view_tests::drawing;
use crate::ngl::interpret::ObjData;
use crate::render::{MusicGlyph, RenderCommand};
use crate::ui::tools::{tool_for_code, Tool};

fn tool(key: u8) -> &'static Tool {
    tool_for_code(key).unwrap()
}

fn click(at: PagePoint) -> MouseDrag {
    MouseDrag {
        down: at,
        pitch_y: at.y,
        accident: 0,
        up: at,
        extend: false,
        add: false,
    }
}

/// The middles of the notes
fn notes(e: &Editor) -> Vec<PagePoint> {
    let items = select::items(e.score(), None);
    let notes = items.iter().filter(|i| matches!(i.what, Selected::Note(_)));
    notes
        .map(|i| PagePoint {
            page: 0,
            x: (i.rect.left + i.rect.right) / 2.0,
            y: (i.rect.top + i.rect.bottom) / 2.0,
        })
        .collect()
}

fn glyphs(e: &Editor) -> Vec<u32> {
    let all = drawing(e).into_iter();
    all.filter_map(|c| match c {
        RenderCommand::MusicChar {
            glyph: MusicGlyph::Smufl(g),
            ..
        } => Some(g),
        _ => None,
    })
    .collect()
}

fn reopened(e: &Editor) -> Editor {
    assert!(faults(e.score()).is_empty());
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(drawing(&again), drawing(e));
    again
}

#[test]
fn chord_slashes() {
    let mut e = four_notes();
    let last = notes(&e)[3];
    let after = PagePoint {
        x: last.x + 25.0,
        ..last
    };
    e.click(tool(b'6'), click(after)).unwrap();
    assert_eq!(notes(&e).len(), 5);
    let is_slash = |e: &Editor| {
        let slashes = e.score().notes.values().flatten();
        let slashes = slashes.filter(|n| n.head_shape == 9);
        slashes
            .map(|n| (n.on_velocity, n.ystem - n.yd))
            .collect::<Vec<_>>()
    };
    assert_eq!(is_slash(&e), [(0, 0)]);
    assert_eq!(is_slash(&reopened(&e)), [(0, 0)]);
    // Not with something else in the same voice
    assert!(e.click(tool(b'6'), click(last)).is_err());
    e.undo();
    assert_eq!(notes(&e).len(), 4);
}

#[test]
fn pedals() {
    let mut e = four_notes();
    let places = notes(&e);
    let below = |p: PagePoint| MouseDrag {
        pitch_y: p.y + 40.0,
        ..click(p)
    };
    e.click(tool(0xB6), below(places[0])).unwrap();
    e.click(tool(0xFA), below(places[2])).unwrap();
    let found = glyphs(&reopened(&e));
    assert!(
        found.contains(&0xE650) && found.contains(&0xE655),
        "{found:x?}"
    );
    let nowhere = PagePoint {
        page: 0,
        x: 5.0,
        y: 700.0,
    };
    assert!(e.click(tool(0xB6), click(nowhere)).is_err());
}

#[test]
fn patches() {
    let mut e = four_notes();
    let at = notes(&e)[1];
    e.ask_patch(MouseDrag {
        pitch_y: at.y - 40.0,
        ..click(at)
    })
    .unwrap();
    let next = e.take_next().unwrap();
    let mut answers = e.form(next).unwrap().answers();
    answers[0] = "19".into();
    e.submit(next, &answers).unwrap();
    let patch = |e: &Editor| {
        let found = e.score().walk().find_map(|o| match &o.data {
            ObjData::Graphic(g) if g.graphic_type == 6 => Some(g.info),
            _ => None,
        });
        found.unwrap()
    };
    assert_eq!(patch(&e), 19);
    assert_eq!(patch(&reopened(&e)), 19);
    let shown = drawing(&e).into_iter();
    let mut shown = shown.filter_map(|c| match c {
        RenderCommand::TextString { text, x, y, .. } => Some((text, x, y)),
        _ => None,
    });
    let (_, x, y) = shown.find(|t| t.0 == "19").unwrap();
    // It can be changed by double-clicking.
    let on_it = PagePoint {
        page: 0,
        x: x + 2.0,
        y: y - 2.0,
    };
    e.open_symbol(on_it).unwrap();
    let next = e.take_next().unwrap();
    e.submit(next, &["40".to_string()]).unwrap();
    assert_eq!(patch(&e), 40);
}

#[test]
fn threading() {
    let mut e = four_notes();
    let n = notes(&e);
    e.thread(&[n[0], n[1]], false);
    assert_eq!(e.selection().len(), 2);
    e.thread(&[n[2]], true);
    assert_eq!(e.selection().len(), 3);
    e.thread(&[n[3]], false);
    assert_eq!(e.selection().len(), 1);
}
