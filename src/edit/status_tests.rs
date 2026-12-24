//! The message box, what can be undone, Go To, and what scores share.

use super::editor::commands::code;
use super::editor::{Editor, PasteProblem};
use super::record_tests::four_notes;

fn open(name: &str) -> Editor {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    Editor::open(&std::fs::read(format!("{folder}{name}.ngl")).unwrap()).unwrap()
}

fn undo_text(e: &Editor) -> String {
    let mut names = e.names().into_iter();
    names.find(|n| n.0 == 301).unwrap().1
}

#[test]
fn undo_says_what_it_undoes() {
    let mut e = Editor::open(&four_notes().to_bytes().unwrap()).unwrap();
    assert_eq!(undo_text(&e), "Undo");
    e.select_all();
    e.command(code::FLIP_DIRECTION, false).unwrap();
    assert_eq!(undo_text(&e), "Undo Flip Direction");
    e.select_all();
    e.cut().unwrap();
    assert_eq!(undo_text(&e), "Undo Cut");
    e.undo();
    assert_eq!(undo_text(&e), "Undo Flip Direction");
    let redo = e.names().into_iter().find(|n| n.0 == 302).unwrap().1;
    assert_eq!(redo, "Redo Cut");
    e.redo();
    assert_eq!(undo_text(&e), "Undo Cut");
}

/// It starts at the first measure, as OG's insertion point does.
#[test]
fn the_message_box_says_where_the_selection_is() {
    let mut e = open("01_me_and_lucy");
    assert_eq!(e.message(), ["page 1 m.1 Guitar".to_string(), "".into()]);
    e.submit(code::LOOK_AT, &["1".into()]).unwrap();
    assert_eq!(e.message()[1], "VOICE 1 OF Guitar");
    e.command(501, false).unwrap();
    assert_eq!(e.message()[0], "Master Page");
    let new = Editor::new_score().unwrap();
    assert!(new.caret().is_some());
    assert!(new.message()[0].starts_with("page 1 m.1"));
}

#[test]
fn go_to_pages_and_measures() {
    let mut e = open("01_me_and_lucy");
    let mut go = |what: &str, number: &str| {
        let done = e.submit(code::GO_TO, &[what.into(), number.into()]);
        done.map(|_| e.take_shown().map(|r| (r.page, r.top > 0.0)))
    };
    assert_eq!(go("0", "3"), Ok(Some((2, false))));
    assert_eq!(go("1", "1"), Ok(Some((0, true))));
    let refused = |r| matches!(r, Err(PasteProblem::Alert(_)));
    assert!(refused(go("0", "0")));
    assert!(refused(go("1", "")));
    assert!(refused(go("2", "Z")));
}
