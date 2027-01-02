//! Tablature that shows the notes of the staff above it. See `follow`.

use super::clipboard_tests::faults;
use super::editor::Editor;
use super::master_tests::{arrow, at, mouse};
use super::reformat_tests::drawing;
use super::select::Selected;
use super::sign_tests::contradictions;
use super::tab_tests::{on_staff, set_tuning, shown, tuning_answers, use_tool};
use super::NoteRef;
use crate::follow::{followers, real, separate};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::tablature::tab_staves;

fn all_kinds() -> Editor {
    let xml = include_bytes!("../../tests/tab_examples/two_voices.musicxml");
    Editor::open_musicxml(xml).unwrap().0
}

/// Add tablature for a guitar, with rhythm below, to a score.
fn add_guitar(e: &mut Editor) {
    set_tuning(e, 2703, "Guitar", ["0", "1"]);
}

/// Four quarter notes, C5 to F5, with tablature for a guitar below their part of two staves
fn followed() -> Editor {
    let mut e = Editor::of(super::record_tests::four_notes().score().clone());
    add_guitar(&mut e);
    e
}

/// The fret of the second note is selected.
pub(super) fn selected_tab() -> Editor {
    let mut e = followed();
    let (_, rect) = on_staff(&e, 3)[1];
    let middle = rect.middle();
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
    let middle = rect.middle();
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

/// Notes and rests entered on it are those of the staff above, on the string that was clicked on.
#[test]
fn notes_are_entered_on_it() {
    let mut e = followed();
    let tool = |code| crate::ui::tools::tool_for_code(code).unwrap();
    let on = |e: &Editor| on_staff(e, 1).len();
    let (n, before) = (notes(e.score()), on(&e));
    // A lower string at the first note: they are a chord.
    let rects: Vec<_> = on_staff(&e, 3).into_iter().map(|n| n.1).collect();
    let line = {
        let ctx = crate::context::get_context_at(e.score(), on_staff(&e, 3)[0].0.sync, 3);
        ctx.staff_height as f32 / 16.0 / 5.0
    };
    let middle = |i: usize, down: f32| {
        let r = rects[i];
        at(
            (r.left + r.right) / 2.0,
            (r.top + r.bottom) / 2.0 + down * line,
        )
    };
    let place = middle(0, 2.0);
    let heard = e.feedback_note(tool(b'q'), mouse(place, place)).unwrap();
    e.click(tool(b'q'), mouse(place, place)).unwrap();
    assert_eq!((notes(e.score()), on(&e)), (n + 1, before + 1));
    assert_eq!(shown(e.score()).len(), 5);
    // The open third string, G3, which is written an octave higher or not as the part says
    let Selected::Note(new) = e.what_is_selected()[0] else {
        panic!()
    };
    let (string, fret, _) = super::tab::played(e.score(), new).unwrap();
    assert_eq!((string, fret), (3, Some(0)));
    assert_eq!(super::note_at(e.score(), new).unwrap().header.staffn, 1);
    assert_eq!(heard.key, 55);
    // It is selected, so that its fret can be typed.
    e.type_fret(2, false).unwrap().unwrap();
    assert_eq!(super::tab::played(e.score(), new).unwrap().1, Some(2));
    // That string is taken now.
    assert!(e.click(tool(b'q'), mouse(place, place)).is_err());
    // After the last note
    let last = middle(3, 0.0);
    let place = at(last.x + 40.0, last.y);
    e.click(tool(b'q'), mouse(place, place)).unwrap();
    assert_eq!(on(&e), before + 2);
    e.undo();
    assert_eq!(on(&e), before + 1);
    assert!(faults(e.score()).is_empty(), "{:?}", faults(e.score()));
    assert_eq!(contradictions(e.score()), Vec::<String>::new());
}

/// Straight lines that aren't level or upright, with where they end
fn slides(score: &InterpretedScore) -> Vec<[f32; 4]> {
    use crate::render::{CommandRenderer, RenderCommand};
    let mut r = CommandRenderer::new();
    crate::draw::render_score(score, &mut r);
    let lines = r.commands().iter().filter_map(|c| match c {
        RenderCommand::Line { x0, y0, x1, y1, .. } => Some([*x0, *y0, *x1, *y1]),
        _ => None,
    });
    lines.collect()
}

/// A slide is OG's line from note to note. It is on both staves, from fret to fret on tablature,
/// and stays with them.
#[test]
fn slides_go_from_fret_to_fret() {
    for staffn in [1, 3] {
        let mut e = followed();
        let none = slides(e.score()).len();
        let rects: Vec<_> = on_staff(&e, staffn).into_iter().map(|n| n.1).collect();
        let middle = |i: usize| {
            let r = rects[i];
            r.middle()
        };
        let line = crate::ui::tools::TOOLS.iter();
        let line = { line }.find(|t| t.kind == crate::ui::tools::ToolKind::Line);
        e.click(line.unwrap(), mouse(middle(0), middle(1))).unwrap();
        let all = slides(e.score());
        assert_eq!(all.len(), none + 2, "from staff {staffn}");
        let on_tab = |e: &Editor| {
            let all = slides(e.score()).into_iter();
            all.max_by(|a, b| a[1].total_cmp(&b[1])).unwrap()
        };
        let frets = |e: &Editor| {
            let all = on_staff(e, 3);
            [all[0].1, all[1].1].map(|r| (r.left, r.right, (r.top + r.bottom) / 2.0))
        };
        let check = |e: &Editor| {
            let ([x1, y1, x2, y2], [a, b]) = (on_tab(e), frets(e));
            assert!(
                a.1 - 1.0 < x1 && x1 < x2 && x2 < b.0 + 1.0,
                "{x1} {x2} {a:?} {b:?}"
            );
            assert!(
                (y1 - a.2).abs() < 4.0 && (y2 - b.2).abs() < 4.0,
                "{y1} {y2} {a:?} {b:?}"
            );
            assert!(y1 > y2, "up to the higher fret");
        };
        check(&e);
        let xml = e.to_musicxml("Slides");
        // On both staves
        assert_eq!(xml.matches("<slide ").count(), 4);
        assert!(!xml.contains("<bracket"));
        let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!(lost, "");
        assert_eq!(followers(again.score()), [(1, 3)]);
        assert_eq!(slides(again.score()).len(), all.len());
        // Of its own, it keeps the slide.
        let mut score = e.score().clone();
        separate(&mut score, 3);
        assert_eq!(slides(&score).len(), all.len());
        assert_eq!(faults(&score), Vec::<String>::new());
    }
}

/// Notes keep their frets in another tuning if that is asked for, or their pitches.
#[test]
fn frets_can_stay_in_another_tuning() {
    let pitches = |e: &Editor| {
        let all = on_staff(e, 1).into_iter();
        all.map(|n| super::note_at(e.score(), n.0).unwrap().note_num as i32)
            .collect::<Vec<_>>()
    };
    for keep in ["0", "1"] {
        let mut e = selected_tab();
        let (before, was) = (shown(e.score()), pitches(&e));
        let mut answers = tuning_answers(&e, 2705, "Guitar, half step down", ["0", "1"]);
        *answers.last_mut().unwrap() = keep.into();
        e.submit(2705, &answers).unwrap();
        let down: Vec<_> = was.iter().map(|p| p - 1).collect();
        match keep {
            "1" => assert_eq!((shown(e.score()), pitches(&e)), (before, down)),
            _ => {
                assert_eq!(pitches(&e), was);
                assert_ne!(shown(e.score()), before);
            }
        }
        assert!(faults(e.score()).is_empty());
        assert_eq!(contradictions(e.score()), Vec::<String>::new());
    }
}

/// The arrow keys with the Option key
#[test]
fn keys_change_strings() {
    let mut e = selected_tab();
    let before = shown(e.score());
    assert!(e.commands().contains(&2709));
    e.command(2709, false).unwrap();
    assert_ne!(shown(e.score()), before);
    e.command(2708, false).unwrap();
    assert_eq!(shown(e.score()), before);
}

/// Staves that come and go above, below and in between
#[test]
fn it_stays_with_its_staff() {
    let mut e = followed();
    set_tuning(&mut e, 2703, "Bass", ["0", "0"]);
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
            add_guitar(&mut e);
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

/// Tablature and what it follows have a bracket until they are unlinked. Other groups stay.
#[test]
fn a_bracket_shows_that_they_are_linked() {
    use super::master::{Master, BRACKET};
    let groups = |score: &InterpretedScore| {
        let mut m = Master::of(score).unwrap();
        m.selected = (1..=m.staves()).collect();
        m.groups()
    };
    let is_right = |e: &Editor| {
        assert_eq!(faults(e.score()), Vec::<String>::new());
        assert_eq!(contradictions(e.score()), Vec::<String>::new());
    };
    let click = |e: &mut Editor, staffn: i8| {
        let on = on_staff(e, staffn)[0].1.middle();
        e.click(arrow(), mouse(on, on)).unwrap();
    };
    // A part of two staves
    let plain = super::record_tests::four_notes();
    let before = drawing(plain.score()).len();
    let mut e = followed();
    assert_eq!(groups(e.score()), [(1, 3)]);
    is_right(&e);
    // With MusicXML too
    let again = Editor::open_musicxml(e.to_musicxml("Bracket").as_bytes());
    assert_eq!(groups(again.unwrap().0.score()), [(1, 3)]);
    // Another goes into the bracket, which goes with the last of them.
    set_tuning(&mut e, 2703, "Bass", ["0", "0"]);
    assert_eq!(groups(e.score()), [(1, 4)]);
    for (staffn, then) in [(4, vec![(1, 4)]), (3, vec![])] {
        click(&mut e, staffn);
        e.command(2704, false).unwrap();
        assert_eq!(groups(e.score()), then);
        is_right(&e);
    }
    e.undo();
    assert_eq!(groups(e.score()), [(1, 4)]);
    // So it does when it becomes a staff of notation.
    let mut e = followed();
    click(&mut e, 3);
    e.command(2702, false).unwrap();
    assert_eq!(groups(e.score()), []);
    is_right(&e);
    assert!(drawing(e.score()).len() > before);
    // A group that was there already is as it was, and has no other in it.
    let mut m = Master::of(plain.score()).unwrap();
    m.selected.clear();
    m.add_parts(1, 1).unwrap();
    m.selected = (1..=3).collect();
    m.group(BRACKET, false);
    let mut e = Editor::of(m.apply());
    add_guitar(&mut e);
    assert_eq!(groups(e.score()), [(1, 4)]);
    click(&mut e, 3);
    e.command(2704, false).unwrap();
    assert_eq!(groups(e.score()), [(1, 4)]);
    is_right(&e);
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

/// How many texts there are that start so
fn count(e: &Editor, what: &str) -> usize {
    let all = written(e.score()).into_iter();
    all.filter(|t| t.starts_with(what)).count()
}

/// How many slurs the score has, without the copies on tablature
fn slurs(e: &Editor) -> usize {
    let is_slur =
        |o: &&crate::ngl::interpret::InterpretedObject| matches!(o.data, ObjData::Slur(_));
    e.score().walk().filter(is_slur).count()
}

/// The marks of guitar music are on both staves, whichever is clicked on: a harmonic is a circle
/// on notation and `<5>` on tablature, and a muted note has the same x-shaped head on both.
#[test]
fn it_shows_the_marks_of_its_staff() {
    for staffn in [1, 3] {
        let mut e = followed();
        let rect = on_staff(&e, staffn)[1].1;
        for (tool, what, new) in [(b'o', "<", 1), (b'*', "x", 2)] {
            use_tool(&mut e, tool, rect).unwrap();
            assert_eq!(count(&e, what), new, "{what} from staff {staffn}");
            assert!(faults(e.score()).is_empty());
        }
        if staffn == 3 {
            // There they can be taken off by the same tools.
            for &tool in b"*o" {
                use_tool(&mut e, tool, rect).unwrap();
            }
            assert_eq!((count(&e, "<"), count(&e, "x")), (0, 0));
        }
    }
}

/// Hammer-ons and pull-offs are slurs with letters: drawn as slurs are, from either staff, on
/// both, and gone with them.
#[test]
fn hammer_ons_are_slurs() {
    for staffn in [1, 3] {
        let mut e = followed();
        let rects: Vec<_> = on_staff(&e, staffn).into_iter().map(|n| n.1).collect();
        let middle = |i: usize| {
            let r = rects[i];
            r.middle()
        };
        let tool = |code| crate::ui::tools::tool_for_code(code).unwrap();
        // A click is enough for the next note, and a drag goes farther.
        use_tool(&mut e, b'(', rects[0]).unwrap();
        assert_eq!((slurs(&e), count(&e, "H")), (1, 2), "from staff {staffn}");
        let drag = mouse(middle(1), middle(3));
        e.click(tool(b')'), drag).unwrap();
        assert_eq!((slurs(&e), count(&e, "H"), count(&e, "P")), (2, 2, 2));
        assert!(faults(e.score()).is_empty(), "{:?}", faults(e.score()));
        // On a slur that is there, it is only about the letter.
        use_tool(&mut e, b')', rects[0]).unwrap();
        assert_eq!((slurs(&e), count(&e, "H"), count(&e, "P")), (2, 0, 4));
        use_tool(&mut e, b')', rects[0]).unwrap();
        assert_eq!((slurs(&e), count(&e, "P")), (2, 2));
        // It is kept in files, and comes back from an undo.
        let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!((slurs(&saved), count(&saved, "P")), (2, 2));
        e.undo();
        e.undo();
        e.undo();
        assert_eq!((slurs(&e), count(&e, "H"), count(&e, "P")), (1, 2, 0));
        // Without it there is no letter either.
        e.undo();
        assert_eq!((slurs(&e), count(&e, "H")), (0, 0));
    }
}

/// A plain slur gets a letter, and a hammer-on needs no tablature.
#[test]
fn slurs_get_letters() {
    let mut e = Editor::of(super::record_tests::four_notes().score().clone());
    let rect = on_staff(&e, 1)[0].1;
    use_tool(&mut e, b'`', rect).unwrap();
    assert_eq!((slurs(&e), count(&e, "H")), (1, 0));
    use_tool(&mut e, b'(', rect).unwrap();
    assert_eq!((slurs(&e), count(&e, "H")), (1, 1));
}

/// All of them come back from MusicXML as they were.
#[test]
fn it_goes_through_musicxml_with_its_marks() {
    let mut e = followed();
    for (i, tool) in [(0, b'('), (1, b')'), (2, b'o'), (3, b'*')] {
        let rect = on_staff(&e, 1)[i].1;
        use_tool(&mut e, tool, rect).unwrap();
    }
    let xml = e.to_musicxml("Marks");
    for what in [
        "<hammer-on type=\"start\" number=\"1\">H</hammer-on>",
        "<hammer-on type=\"stop\"",
        "<pull-off type=\"start\"",
        "<harmonic",
        "<notehead>x<",
    ] {
        assert!(xml.contains(what), "{what}");
    }
    let marks = |e: &Editor| -> Vec<String> {
        let all = written(e.score()).into_iter();
        all.filter(|t| t.starts_with(['H', 'P', '<', 'x']))
            .collect()
    };
    let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    assert_eq!((marks(&again), slurs(&again)), (marks(&e), 2));
    // Files can have them without slurs.
    let lines = xml
        .lines()
        .filter(|l| !l.trim_start().starts_with("<slur "));
    let bare = lines.collect::<Vec<_>>().join("\n");
    let again = Editor::open_musicxml(bare.as_bytes()).unwrap().0;
    assert_eq!((marks(&again), slurs(&again)), (marks(&e), 2));
}

/// One that goes to the next system is two slurs in OG, and has one letter.
#[test]
fn a_hammer_on_can_go_to_the_next_system() {
    use crate::edit::slurs::{letter_slur, next_in_voice, HAMMER};
    let ngl = include_bytes!("../../tests/fixtures/01_me_and_lucy.ngl");
    let mut score = Editor::open(ngl).unwrap().score().clone();
    let slurs = |s: &InterpretedScore| {
        let is_slur =
            |o: &&crate::ngl::interpret::InterpretedObject| matches!(o.data, ObjData::Slur(_));
        s.walk().filter(is_slur).count()
    };
    let letters = |s: &InterpretedScore| {
        let all = s.slurs.values().flatten();
        all.filter(|s| crate::edit::slurs::letter_of(s).is_some())
            .count()
    };
    let before = slurs(&score);
    let mut system = 0;
    let mut syncs = Vec::new();
    for o in score.walk() {
        match &o.data {
            ObjData::System(s) => system = s.system_num,
            ObjData::Sync(_) => syncs.push((o.index, system)),
            _ => {}
        }
    }
    let on = |link| syncs.iter().find(|s| s.0 == link).map(|s| s.1);
    let across = syncs.iter().flat_map(|&(sync, system)| {
        let notes = super::place::notes_of(&score, sync).iter().enumerate();
        let score = &score;
        notes
            .filter(|(_, n)| !n.rest)
            .filter_map(move |(index, n)| {
                let to = next_in_voice(score, sync, n.voice)?;
                (on(to) != Some(system)).then_some((NoteRef { sync, index }, to))
            })
    });
    let across: Vec<_> = across.collect();
    let done = across.into_iter().find(|(note, to)| {
        let mut new = score.clone();
        let is_new = letter_slur(&mut new, *note, *to, HAMMER).is_ok();
        let is_new = is_new && slurs(&new) == before + 2;
        if is_new {
            score = new;
        }
        is_new
    });
    let (note, to) = done.expect("two notes with no slur between them");
    assert_eq!(letters(&score), 1);
    letter_slur(&mut score, note, to, HAMMER).unwrap();
    assert_eq!((letters(&score), slurs(&score)), (0, before + 2));
}

/// Falls, doits, scoops, plops and bends can be clicked on wherever they are drawn, on notation,
/// on tablature and on tablature that follows a staff. There a double click asks about them, as
/// it does for a chord frame, and they go to the side when they are dragged.
#[test]
fn ornaments_open_where_they_are_drawn() {
    use crate::ornaments::{is_bend, MOD_FALL, MOD_PREBEND_RELEASE, MOD_WAVY};
    use crate::render::{text_width::text_width, CommandRenderer, RenderCommand};
    // Points of what is drawn: ends of lines, the middle of text, and the origins of symbols
    let points = |score: &InterpretedScore| {
        let mut r = CommandRenderer::new();
        crate::draw::render_score(score, &mut r);
        let all = r.commands().iter().filter_map(|c| match c {
            RenderCommand::Line { x0, y0, x1, y1, .. } => {
                Some((x0.midpoint(*x1), y0.midpoint(*y1)))
            }
            RenderCommand::TextString { x, y, text, font } => {
                Some((x + text_width(text, font) / 2.0, y - font.size / 3.0))
            }
            RenderCommand::MusicChar { x, y, .. } => Some((x + 0.5, *y)),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let guitar = crate::tablature::Tuning::parse("TAB E2 A2 D3 G3 B3 E4").unwrap();
    let four = super::record_tests::four_notes();
    let own = super::tab::make_tab(four.score(), 1, &guitar).unwrap();
    let linked = followed().score().clone();
    // With a sharp, which a scoop is before
    let mut sharp = four.score().clone();
    let note = on_staff(&Editor::of(sharp.clone()), 1)[1].0;
    let notes = super::clipboard::notes_mut(&mut sharp, note.sync).unwrap();
    notes[note.index].accident = 4;
    // Other notes are to stay where they are.
    let [own, linked, sharp] = [own, linked, sharp].map(|mut s| {
        crate::respace::set_automatic(&mut s, false);
        s
    });
    let codes = (MOD_FALL..=MOD_PREBEND_RELEASE).filter(|c| *c != MOD_WAVY);
    for (score, staffn, is_linked) in [
        (&own, 1, false),
        (&sharp, 1, false),
        (&linked, 1, true),
        (&linked, 3, true),
    ] {
        for (code, data) in codes.clone().flat_map(|c| [(c, 0i8), (c, 2)]) {
            let what = format!("{code} {data} on {staffn}");
            let before = points(score);
            let note = on_staff(&Editor::of(score.clone()), staffn)[1].0;
            let mut new = score.clone();
            super::marks::toggle(&mut new, &[note], code, None).unwrap();
            let key = super::note_at(&new, note).unwrap().first_mod;
            new.modnrs.get_mut(&key).unwrap()[0].data = data.max(is_bend(code) as i8);
            let mark = Selected::Mark(super::MarkRef::Modifier(note, 0));
            let find = |s: &InterpretedScore| {
                let all = super::select::items(s, None).into_iter();
                let found: Vec<_> = all
                    .filter(|i| i.what == mark && i.staffn == staffn)
                    .collect();
                assert_eq!(found.len(), 1, "{what}");
                found[0].rect
            };
            let rect = find(&new);
            let half = {
                let ctx = crate::context::get_context_at(&new, note.sync, 2);
                (ctx.staff_top + ctx.staff_height) as f32 / 16.0
            };
            let drawn: Vec<_> = points(&new)
                .into_iter()
                .filter(|p| !before.contains(p))
                .collect();
            // Those of the staff that was asked about
            let here = drawn
                .iter()
                .filter(|p| !is_linked || (p.1 > half) == (staffn == 3));
            let here: Vec<_> = here.collect();
            assert!(!here.is_empty(), "{what}");
            for p in here {
                assert!(
                    rect.contains(at(p.0, p.1)),
                    "{what}: {p:?} is outside {rect:?}"
                );
            }
            let mut e = Editor::of(new);
            let middle = rect.middle();
            e.open_symbol(middle).unwrap();
            let next = e.take_next().expect(&what);
            assert_eq!(e.what_is_selected(), [mark], "{what}");
            // OK alone changes nothing.
            let was = drawing(e.score());
            let answers = e.form(next).unwrap().answers();
            e.submit(next, &answers).unwrap();
            assert_eq!(drawing(e.score()), was, "{what}");
            // Sideways only
            let thing = super::drag::Thing::Item(mark);
            let mut moved = e.score().clone();
            let (from, to) = (middle, at(middle.x + 4.0, middle.y + 9.0));
            let (whole, both) = (super::drag::Grip::Whole, super::drag::Axis::Both);
            super::drag::drag(&mut moved, thing, whole, both, (from, to), false).unwrap();
            let there = find(&moved);
            assert!(
                (there.left - rect.left - 4.0).abs() < 1.0,
                "{what}: {rect:?} {there:?}"
            );
            assert_eq!((there.top, there.bottom), (rect.top, rect.bottom), "{what}");
        }
    }
}

/// A double click on a fret asks for its string and fret, but not one on a notehead.
#[test]
fn a_double_click_opens_a_fret() {
    for (staffn, next) in [(3, Some(2706)), (1, None)] {
        let mut e = followed();
        let (note, rect) = on_staff(&e, staffn)[1];
        let middle = rect.middle();
        e.open_symbol(middle).unwrap();
        assert_eq!(e.take_next(), next);
        if let Some(next) = next {
            let mut answers = e.form(next).unwrap().answers();
            assert_eq!(answers[..2], ["1", "10"]);
            answers[1] = "7".into();
            e.submit(next, &answers).unwrap();
            assert_eq!(super::tab::played(e.score(), note).unwrap().1, Some(7));
        }
    }
}

/// Where a page has no room for another staff, the dialog offers smaller ones.
#[test]
fn staves_get_smaller_for_it() {
    use crate::edit::master::Master;
    let path = "/tests/fixtures/07_new_york_debutante.ngl";
    let bytes = std::fs::read(format!("{}{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut e = Editor::open(&bytes).unwrap();
    let before = e.to_bytes().unwrap().len();
    let size = |e: &Editor| Master::of(e.score()).unwrap().staff_size();
    let staves = |e: &Editor| Master::of(e.score()).unwrap().staves();
    let (old_size, old_staves) = (size(&e), staves(&e));
    let needed = super::tab::size_for_tab(e.score()).unwrap();
    assert!(needed > old_size);

    let mut answers = e.form(2703).unwrap().answers();
    assert_eq!(answers.last().map(String::as_str), Some("1"));
    // Not if one doesn't want it: then it says why it can't be.
    *answers.last_mut().unwrap() = "0".into();
    let Err(why) = e.submit(2703, &answers) else {
        panic!("there is no room");
    };
    let why = format!("{why:?}");
    assert!(why.contains("to add a staff."), "{why}");
    assert!(why.contains(&format!("staff size {needed}.")), "{why}");
    assert_eq!((size(&e), staves(&e)), (old_size, old_staves));

    *answers.last_mut().unwrap() = "1".into();
    e.submit(2703, &answers).unwrap();
    assert_eq!((size(&e), staves(&e)), (needed, old_staves + 1));
    let page = Master::of(e.score()).unwrap().margins.bottom as i32 * 16 + 16;
    for o in e.score().walk() {
        if let ObjData::System(s) = &o.data {
            assert!(s.system_rect.bottom as i32 <= page);
        }
    }
    assert_eq!(faults(e.score()), Vec::<String>::new());
    e.undo();
    assert_eq!((size(&e), staves(&e)), (old_size, old_staves));
    assert_eq!(e.to_bytes().unwrap().len(), before);
    // With room there is no such question.
    assert_eq!(
        followed().form(2703).unwrap().answers().len(),
        answers.len() - 1
    );
}

/// A slide to a note after a line break is drawn in two parts, on notation and on the tablature below
/// it, and is still one when its notes are in one system again.
#[test]
fn slides_go_over_line_breaks() {
    use crate::ngl::interpret::InterpretedObject;
    let stop = r#"<slide type="stop" number="1"/>"#;
    let start = r#"<slide type="start" number="1"/>"#;
    let count = 24;
    let measure = |i: usize| {
        let clef = r#"<attributes><divisions>1</divisions><time><beats>4</beats>
<beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#;
        let step = ["G", "B"][i % 2];
        let note = |step: &str, slides: &str| {
            format!(
                "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>2</duration>
<voice>1</voice><type>half</type><notations>{slides}</notations></note>"
            )
        };
        format!(
            r#"<measure number="{}">{}{}{}</measure>"#,
            i + 1,
            if i == 0 { clef } else { "" },
            note(step, if i > 0 { stop } else { "" }),
            note(step, if i + 1 < count { start } else { "" }),
        )
    };
    let measures: String = (0..count).map(measure).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
    );
    let (mut e, message) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    assert_eq!(message, "");
    add_guitar(&mut e);
    let lines = |e: &Editor| -> Vec<InterpretedObject> {
        let is_line = |o: &&InterpretedObject| {
            matches!(&o.data, ObjData::Graphic(g)
                if super::tab::slide_notes(e.score(), g, o.header.yd).is_some())
        };
        e.score().walk().filter(is_line).cloned().collect()
    };
    let crosses = |o: &&InterpretedObject| match &o.data {
        ObjData::Graphic(g) => {
            super::cross_system::crosses_system(e.score(), g.first_obj, g.last_obj)
        }
        _ => false,
    };
    let all = lines(&e);
    assert_eq!(all.len(), count - 1);
    let across = all.iter().filter(crosses).count();
    assert!(across > 0);
    // Those have two parts, on each of the two staves.
    let slides = slides(e.score());
    assert_eq!(
        slides.len(),
        2 * (all.len() + across),
        "{across} {slides:?}"
    );
    assert!(slides.iter().all(|[x0, _, x1, _]| x1 > x0), "{slides:?}");
    assert!(faults(e.score()).is_empty());
    let xml = e.to_musicxml("");
    let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    assert_eq!(lines(&again).len(), all.len());
}

/// Slides on notation stay with their notes when these get other pitches, also when that is undone.
#[test]
fn slides_move_with_their_notes() {
    let e = super::record_tests::four_notes();
    let syncs = e
        .score()
        .walk()
        .filter(|o| matches!(o.data, ObjData::Sync(_)));
    let syncs: Vec<_> = syncs.map(|o| o.index).collect();
    let note = |i: usize| NoteRef {
        sync: syncs[i],
        index: 0,
    };
    let mut score = e.score().clone();
    super::texts::insert_line(&mut score, note(0), note(1), Default::default()).unwrap();
    let mut e = super::EditSession::new(score);
    let slide = |score: &InterpretedScore| {
        let mut all = score.walk().filter_map(|o| match &o.data {
            ObjData::Graphic(g) => super::tab::slide_notes(score, g, o.header.yd),
            _ => None,
        });
        all.next()
    };
    let there = Some((note(0), note(1)));
    let places = |s: &InterpretedScore| slides(s);
    let before = places(e.score());
    assert_eq!(slide(e.score()), there);
    // Each of its notes far up and down
    let mut times = 0;
    for (i, half_ln) in [(1, -4), (0, 9), (1, 12), (0, -3)] {
        let op = super::EditOp::SetNotePitch {
            note: note(i),
            half_ln,
            accident: 0,
        };
        e.apply(op).unwrap();
        times += 1;
        assert_eq!(slide(e.score()), there, "{half_ln}");
        assert_ne!(places(e.score()), before);
    }
    for _ in 0..times {
        assert!(e.undo());
    }
    assert_eq!(places(e.score()), before);
}

/// The line tool draws a slide to a note in the next system, dragged either way, but not to one
/// further on.
#[test]
fn the_line_tool_goes_over_line_breaks() {
    use super::cross_system::crosses_system;
    use super::master_tests::{middle, mouse};
    use super::select;
    let measure = |i: usize| {
        let clef = r#"<attributes><divisions>1</divisions><time><beats>4</beats>
<beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#;
        let note = "<note><pitch><step>B</step><octave>4</octave></pitch><duration>2</duration>
<voice>1</voice><type>half</type></note>";
        let clef = if i == 0 { clef } else { "" };
        format!(
            r#"<measure number="{}">{clef}{note}{note}</measure>"#,
            i + 1
        )
    };
    let measures: String = (0..40).map(measure).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
    );
    let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let notes: Vec<_> = select::items(e.score(), None)
        .into_iter()
        .filter_map(|i| match i.what {
            Selected::Note(n) => Some((n.sync, middle(&i.rect))),
            _ => None,
        })
        .filter(|(_, at)| at.page == 0)
        .collect();
    let score = e.score().clone();
    let crossing = |w: &[(crate::basic_types::Link, super::place::PagePoint)]| {
        crosses_system(&score, w[0].0, w[1].0)
    };
    let breaks: Vec<usize> = (0..notes.len() - 1)
        .filter(|&i| crossing(&notes[i..i + 2]))
        .collect();
    assert!(breaks.len() > 1);
    let line = crate::ui::tools::tool_for_code(b'_').unwrap();
    let (last, next) = (notes[breaks[0]].1, notes[breaks[0] + 1].1);
    let far = notes[breaks[1] + 1].1;
    let count = |e: &Editor| {
        let all = e.score().walk().filter(|o| {
            matches!(&o.data, ObjData::Graphic(g)
                if super::tab::slide_notes(e.score(), g, o.header.yd).is_some())
        });
        all.count()
    };
    for drag in [mouse(last, next), mouse(next, last)] {
        assert!(e.click(line, drag).unwrap().is_some());
        assert_eq!(count(&e), 1);
        assert_eq!(slides(e.score()).len(), 2);
        assert!(faults(e.score()).is_empty());
        e.undo().unwrap();
        assert_eq!(count(&e), 0);
    }
    assert!(e.click(line, mouse(last, far)).is_err());
}

/// One part with a staff and its tablature, as other programs have it, gets a bracket, and a piano keeps its
/// brace.
#[test]
fn tablature_has_a_bracket_in_any_file() {
    use crate::edit::editor::Editor;
    let kinds = |e: &Editor| -> Vec<u8> {
        let all = e.score().connects.values().flatten();
        let mut all: Vec<u8> = all
            .filter(|c| c.conn_level != 0)
            .map(|c| c.connect_type)
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let read = |name: &str| {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tab_examples/");
        std::fs::read(format!("{dir}{name}")).unwrap()
    };
    let (bracket, brace) = (2, 3);
    // One that was saved with a brace
    let old = Editor::open(&read("pedal_steel.ngl")).unwrap();
    assert_eq!(kinds(&old), [bracket]);
    let xml = old.to_musicxml("");
    assert!(xml.contains("<staves>2</staves>"));
    let from_xml = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    assert_eq!(kinds(&from_xml), [bracket]);
    let gp = old.to_guitar_pro("").unwrap();
    assert_eq!(kinds(&Editor::open_guitar_pro(&gp).unwrap().0), [bracket]);
    let again = Editor::open(&old.to_bytes().unwrap()).unwrap();
    assert_eq!(kinds(&again), [bracket]);
    let all = |e: &Editor| {
        e.score()
            .connects
            .values()
            .flatten()
            .map(|c| c.xd)
            .collect::<Vec<_>>()
    };
    assert_eq!(all(&again), all(&old));
    let piano = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time>
<beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number="1"><sign>G</sign><line>2</line>
</clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>4</duration>
<voice>1</voice><type>whole</type><staff>1</staff></note></measure></part></score-partwise>"#;
    let piano = Editor::open_musicxml(piano.as_bytes()).unwrap().0;
    assert_eq!(kinds(&piano), [brace]);
    // Its lower staff as tablature, and as notation again
    let tuning = crate::tablature::Tuning::parse("TAB E2 A2 D3 G3 B3 E4").unwrap();
    let mut session = super::EditSession::new(piano.score().clone());
    let to_tab = |s: &mut InterpretedScore| {
        *s = super::tab::make_tab(s, 2, &tuning)?;
        Ok(())
    };
    session.change(to_tab).unwrap();
    assert_eq!(kinds(&Editor::of(session.score().clone())), [bracket]);
    let back = |s: &mut InterpretedScore| {
        *s = super::tab::make_notation(s, 2)?;
        Ok(())
    };
    session.change(back).unwrap();
    assert_eq!(kinds(&Editor::of(session.score().clone())), [brace]);
}
