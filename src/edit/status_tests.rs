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

/// Notes that move to the other staff of a part keep their pitches, and can then be beamed
/// with those of the first.
#[test]
fn notes_move_to_another_staff() {
    use super::editor::commands::code::{QUICK_CHANGE, QUICK_VALUE};
    use super::select::Selected;
    let mut e = Editor::open(&four_notes().to_bytes().unwrap()).unwrap();
    e.select_all();
    let notes: Vec<_> = e
        .selection_for_test()
        .into_iter()
        .filter_map(|s| match s {
            Selected::Note(n) => Some(n),
            _ => None,
        })
        .collect();
    let at = |e: &Editor| {
        let n = super::note_at(e.score(), notes[1]).unwrap();
        (n.header.staffn, n.note_num, n.yqpit)
    };
    let (staffn, key, place) = at(&e);
    assert_eq!(staffn, 1);
    e.set_selected(vec![Selected::Note(notes[1])]);
    let form = e.form(QUICK_CHANGE).unwrap();
    let super::form::Kind::Menu(names) = &form.fields[0].kind else {
        panic!("a menu")
    };
    let which = names.iter().position(|n| n == "Note/Rest staff").unwrap();
    e.submit(QUICK_CHANGE, &[which.to_string()]).unwrap();
    assert_eq!(e.form(QUICK_VALUE).unwrap().answers(), ["1"]);
    let refused = e.submit(QUICK_VALUE, &["3".into()]);
    assert!(matches!(refused, Err(PasteProblem::Alert(_))));
    e.submit(QUICK_VALUE, &["2".into()]).unwrap();
    assert_eq!(at(&e), (2, key, place));
    assert_eq!(
        super::clipboard_tests::faults(e.score()),
        Vec::<String>::new()
    );
    assert_eq!(undo_text(&e), "Undo QuickChange");
}
