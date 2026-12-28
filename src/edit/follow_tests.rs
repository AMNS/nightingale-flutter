//! Tablature that shows the notes of the staff above it. See `follow`.

use super::clipboard_tests::faults;
use super::editor::Editor;
use super::master_tests::{arrow, at, mouse};
use super::sign_tests::contradictions;
use super::tab_tests::{on_staff, shown, submit, use_tool};
use super::NoteRef;
use crate::follow::{followers, real, separate};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::tablature::tab_staves;

fn all_kinds() -> Editor {
    let xml = include_bytes!("../../tests/tab_examples/two_voices.musicxml");
    Editor::open_musicxml(xml).unwrap().0
}

/// Four quarter notes, C5 to F5, with tablature for a guitar below their part of two staves
fn followed() -> Editor {
    let mut e = Editor::of(super::record_tests::four_notes().score().clone());
    submit(&mut e, 2703, &["1", "0", "", "", "0", "1"]).unwrap();
    e
}

/// The fret of the second note is selected.
pub(super) fn selected_tab() -> Editor {
    let mut e = followed();
    let (_, rect) = on_staff(&e, 3)[1];
    let middle = at(
        (rect.left + rect.right) / 2.0,
        (rect.top + rect.bottom) / 2.0,
    );
    e.click(arrow(), mouse(middle, middle)).unwrap();
    e
}

fn notes(score: &InterpretedScore) -> usize {
    let all = score.walk().map(|o| super::place::notes_of(score, o.index));
    all.map(|n| n.len()).sum()
}

#[test]
fn it_has_no_notes_of_its_own() {
    let plain = super::record_tests::four_notes();
    let e = followed();
    assert_eq!(followers(e.score()), [(1, 3)]);
    assert_eq!(notes(e.score()), notes(plain.score()));
    assert_eq!(shown(e.score()), ["8", "10", "12", "13"]);
    // Those shown on the two staves are the same.
    let of = |s| on_staff(&e, s).into_iter().map(|n| n.0).collect::<Vec<_>>();
    assert_eq!(of(1), of(3));
    let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(shown(saved.score()), shown(e.score()));
    assert_eq!(followers(saved.score()), [(1, 3)]);
}

/// Whatever is done to the notes shows on both.
#[test]
fn it_follows_every_change() {
    let mut e = selected_tab();
    let (first, ..) = on_staff(&e, 1)[0];
    let second = on_staff(&e, 1)[1].0;
    let pitch = |e: &Editor, n: NoteRef| super::note_at(e.score(), n).unwrap().note_num;
    // The fret says what the note is.
    assert!(e.takes_frets());
    e.type_fret(1, false).unwrap().unwrap();
    e.type_fret(1, true).unwrap().unwrap();
    assert_eq!(pitch(&e, second), 64 + 11);
    assert_eq!(shown(e.score()), ["8", "11", "12", "13"]);
    // To the next string, as it sounds
    e.move_strings(false).unwrap();
    assert_eq!(shown(e.score()), ["8", "16", "12", "13"]);
    assert_eq!(pitch(&e, second), 64 + 11);
    // From the notation: a note is changed, and another goes away.
    let up = super::EditOp::SetNotePitch {
        note: first,
        half_ln: 2,
        accident: 0,
    };
    let mut score = e.score().clone();
    super::apply_to(&mut score, up).unwrap();
    assert_eq!(shown(&score), ["10", "16", "12", "13"]);
    let rect = on_staff(&e, 1)[3].1;
    let middle = at(
        (rect.left + rect.right) / 2.0,
        (rect.top + rect.bottom) / 2.0,
    );
    e.click(arrow(), mouse(middle, middle)).unwrap();
    // Digits choose tools here.
    assert!(!e.takes_frets());
    e.delete_selection().unwrap();
    assert_eq!(shown(e.score()), ["8", "16", "12"]);
    assert!(faults(e.score()).is_empty());
    for _ in 0..4 {
        e.undo();
    }
    assert_eq!(shown(e.score()), ["8", "10", "12", "13"]);
}

#[test]
fn notes_are_entered_above_it() {
    let mut e = followed();
    let quarter = crate::ui::tools::tool_for_code(b'q').unwrap();
    let rect = on_staff(&e, 3)[3].1;
    let place = at(rect.right + 40.0, rect.top);
    let said = e.click(quarter, mouse(place, place)).unwrap_err();
    assert!(said.contains("staff above"), "{said}");
    assert_eq!(shown(e.score()), ["8", "10", "12", "13"]);
}

/// Staves that come and go above, below and in between
#[test]
fn it_stays_with_its_staff() {
    let mut e = followed();
    let bass = crate::tablature::TUNINGS.iter().position(|t| t.0 == "Bass");
    let bass = bass.unwrap().to_string();
    submit(&mut e, 2703, &["1", &bass, "", "", "0", "0"]).unwrap();
    // The bass has gone in between, and both follow the first.
    let tabs: Vec<_> = tab_staves(e.score())
        .into_iter()
        .map(|t| (t.0, t.1.strings()))
        .collect();
    assert_eq!(tabs, [(4, 6), (3, 4)]);
    let mut all = followers(e.score());
    all.sort_unstable();
    assert_eq!(all, [(1, 3), (1, 4)]);
    // The copies of both are of the same notes.
    let shown = crate::follow::shown(e.score());
    let sync = on_staff(&e, 1)[0].0.sync;
    for index in 0..3 {
        assert_eq!(real(e.score(), NoteRef { sync, index }).index, 0);
    }
    assert_eq!(super::place::notes_of(&shown, sync).len(), 3);
    assert!(faults(&shown).is_empty(), "{:?}", faults(&shown));
    assert_eq!(contradictions(&shown), Vec::<String>::new());
}

#[test]
fn it_shows_slurs() {
    let mut score = followed().score().clone();
    let (sync, _) = on_staff(&followed(), 1)[0];
    let last = on_staff(&followed(), 1)[1].0;
    let slurs = |s: &InterpretedScore| {
        let all = s.walk().filter_map(|o| match &o.data {
            ObjData::Slur(slur) => Some(slur.ext_header.staffn),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let note = NoteRef {
        sync: sync.sync,
        index: sync.index,
    };
    crate::edit::slurs::add_slur(&mut score, note, last.sync).unwrap();
    assert_eq!(slurs(&score), [1]);
    // It is on the tablature too, and of its own when the staff is.
    assert_eq!(slurs(&crate::follow::shown(&score)).len(), 2);
    separate(&mut score, 3);
    assert_eq!(slurs(&score).len(), 2);
    assert_eq!(faults(&score), Vec::<String>::new());
    // It is clicked on where it is drawn.
    use crate::render::{CommandRenderer, RenderCommand};
    let e = Editor::of(score);
    let mut r = CommandRenderer::new();
    crate::draw::render_score(e.score(), &mut r);
    let ends = r.commands().iter().filter_map(|c| match c {
        RenderCommand::Slur { p0, p3, .. } => Some((p0.x, p3.x, p0.y.max(p3.y))),
        _ => None,
    });
    let drawn = ends.max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
    let mut all = super::select::items(e.score(), None).into_iter();
    let slur = super::MarkRef::Slur;
    let rect =
        all.find(|i| i.staffn == 3 && i.what == super::select::Selected::Mark(slur(i.link, 0)));
    let rect = rect.unwrap().rect;
    let near = |a: f32, b: f32| (a - b).abs() < 1.5;
    let is_there = near(rect.left, drawn.0) && near(rect.right, drawn.1);
    assert!(is_there && near(rect.bottom, drawn.2), "{rect:?} {drawn:?}");
}

#[test]
fn it_can_be_on_its_own() {
    for (staffn, e) in [
        (3, followed()),
        (2, {
            let mut e = all_kinds();
            submit(&mut e, 2703, &["1", "0", "", "", "0", "1"]).unwrap();
            e
        }),
    ] {
        let before = shown(e.score());
        let mut score = e.score().clone();
        separate(&mut score, staffn);
        assert!(followers(&score).is_empty());
        assert_eq!(shown(&score), before);
        assert_eq!(faults(&score), Vec::<String>::new());
        assert_eq!(contradictions(&score), Vec::<String>::new());
        assert!(notes(&score) > notes(e.score()));
        // It is silent, since the others are heard.
        let played = |s: &InterpretedScore| {
            let p = Editor::of(s.clone()).perform(super::editor::PlayWhat::Entire);
            p.notes.len()
        };
        assert_eq!(played(&score), played(e.score()));
        // Its part has them too.
        let part = super::parts::extract(e.score(), 2, None).unwrap();
        assert!(notes(&part) > 0);
        assert!(!shown(&part).contains(&"?".to_string()));
        assert!(followers(&part).is_empty());
    }
    let mut e = selected_tab();
    e.command(2704, false).unwrap();
    assert!(followers(e.score()).is_empty());
    e.undo();
    assert_eq!(followers(e.score()), [(1, 3)]);
}

/// In MusicXML both staves have notes. If they are the same, one follows the other again.
#[test]
fn it_goes_through_musicxml() {
    let mut e = selected_tab();
    e.move_strings(false).unwrap();
    let xml = e.to_musicxml("Follows");
    assert_eq!(xml.matches("<string>").count(), 4);
    let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    assert_eq!(lost, "");
    assert_eq!(followers(again.score()), [(1, 3)]);
    assert_eq!(notes(again.score()), notes(e.score()));
    assert_eq!(shown(again.score()), shown(e.score()));
    assert_eq!(tab_staves(again.score()), tab_staves(e.score()));

    // Other music stays what it is.
    let i = xml.rfind("<octave>5").unwrap();
    let other = format!("{}<octave>4{}", &xml[..i], &xml[i + 9..]);
    let again = Editor::open_musicxml(other.as_bytes()).unwrap().0;
    assert!(followers(again.score()).is_empty());
    assert!(notes(again.score()) > notes(e.score()));
}

/// What is written on tablature, and `x` for each head of that shape on any staff
fn written(score: &InterpretedScore) -> Vec<String> {
    use crate::render::types::MusicGlyph;
    use crate::render::{CommandRenderer, RenderCommand};
    let mut r = CommandRenderer::new();
    crate::draw::render_score(score, &mut r);
    let texts = r.commands().iter().filter_map(|c| match c {
        RenderCommand::TextString { text, .. } => Some(text.clone()),
        RenderCommand::MusicChar { glyph, .. } => {
            (*glyph == MusicGlyph::smufl(0xE0A9)).then(|| "x".to_string())
        }
        _ => None,
    });
    texts.collect()
}

/// The marks of guitar music are on both staves, whichever is clicked on: a harmonic is a circle
/// on notation and `<5>` on tablature, a muted note has the same x-shaped head on both, and
/// hammer-ons and pull-offs are letters over the frets.
#[test]
fn it_shows_the_marks_of_its_staff() {
    for staffn in [1, 3] {
        let mut e = followed();
        let count = |e: &Editor, what: &str| {
            let all = written(e.score()).into_iter();
            all.filter(|t| t.starts_with(what)).count()
        };
        let rect = on_staff(&e, staffn)[1].1;
        let (frets, xs) = (count(&e, "<"), count(&e, "x"));
        for (tool, what) in [(b'(', "h"), (b')', "p"), (b'o', "<"), (b'*', "x")] {
            let before = count(&e, what);
            use_tool(&mut e, tool, rect).unwrap();
            let new = if what == "x" { 2 } else { 1 };
            assert_eq!(count(&e, what), before + new, "{what} from staff {staffn}");
            assert!(faults(e.score()).is_empty());
        }
        assert_eq!(count(&e, "h"), 0, "a pull-off takes its place");
        if staffn == 3 {
            // There they can be taken off by the same tools.
            for &tool in b"*o)" {
                use_tool(&mut e, tool, rect).unwrap();
            }
            assert_eq!((count(&e, "<"), count(&e, "x")), (frets, xs));
            assert_eq!(count(&e, "p"), 0);
        }
    }
}

/// All of them come back from MusicXML as they were.
#[test]
fn it_goes_through_musicxml_with_its_marks() {
    let mut e = followed();
    for (i, &tool) in b"()o*".iter().enumerate() {
        let rect = on_staff(&e, 1)[i].1;
        use_tool(&mut e, tool, rect).unwrap();
    }
    let xml = e.to_musicxml("Marks");
    for what in ["<hammer-on", "<pull-off", "<harmonic", "<notehead>x<"] {
        assert!(xml.contains(what), "{what}");
    }
    let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let marks = |e: &Editor| -> Vec<String> {
        let all = written(e.score()).into_iter();
        all.filter(|t| t.starts_with(['h', 'p', '<', 'x']))
            .collect()
    };
    assert_eq!(marks(&again), marks(&e));
    assert!(marks(&e).len() >= 4, "{:?}", marks(&e));
}
