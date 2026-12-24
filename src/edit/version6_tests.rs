//! What Nightingale 6.0 has that 5.6 did not.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::Editor;
use super::record_tests::four_notes;
use super::select::{self, Selected};
use super::view_tests::{drawing, editors};
use super::{MarkRef, NoteRef};
use crate::draw::view::GraphMode;
use crate::ngl::interpret::ObjData;
use crate::render::{Color, RenderCommand};

fn notes(e: &Editor) -> Vec<NoteRef> {
    let items = select::items(e.score(), None).into_iter();
    let notes = items.filter_map(|i| match i.what {
        Selected::Note(n) => Some(n),
        _ => None,
    });
    notes.collect()
}

fn colors(e: &Editor) -> Vec<Color> {
    let all = drawing(e).into_iter();
    all.filter_map(|c| match c {
        RenderCommand::SetColor(c) => Some(c),
        _ => None,
    })
    .collect()
}

/// Notehead graphs are wider than noteheads, on the page and to click on, come back when the
/// score is opened again and aren't something to undo. Pianoroll is the other choice.
#[test]
fn graph_mode() {
    let mut e = Editor::open(&four_notes().to_bytes().unwrap()).unwrap();
    let before = drawing(&e);
    let form = e.form(code::GRAPH_MODE).unwrap();
    assert_eq!(form.answers()[1], "0");
    e.submit(code::GRAPH_MODE, &["0".into(), "0".into()])
        .unwrap();
    assert_eq!(e.view().graph, GraphMode::NoteheadGraphs);
    assert!(drawing(&e) != before);
    assert!(e.checked().contains(&code::GRAPH_MODE) && !e.can_undo());
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(drawing(&again), drawing(&e));

    let width = |e: &Editor| {
        let first = select::items(e.score(), None);
        let first = first.iter().find(|i| matches!(i.what, Selected::Note(_)));
        first.map(|i| i.rect.right - i.rect.left).unwrap()
    };
    let wide = width(&e);
    let place = |e: &Editor| {
        let last = notes(e).last().unwrap().sync;
        e.score().get(last).unwrap().header.xd
    };
    // Close together, they need more room than noteheads do.
    e.select_all();
    e.respace(30, true).unwrap();
    let with_graphs = place(&e);
    assert!(e.form(code::GRAPH_MODE).is_none());
    e.command(code::GRAPH_MODE, false).unwrap();
    assert!(width(&e) < wide);
    e.select_all();
    e.respace(30, true).unwrap();
    assert!(place(&e) < with_graphs, "{} {with_graphs}", place(&e));

    e.submit(code::GRAPH_MODE, &["1".into(), "0".into()])
        .unwrap();
    assert_eq!(e.view().graph, GraphMode::Pianoroll);
    e.undo();
    assert_eq!(e.view().graph, GraphMode::of(e.score()));
}

/// The colours of a graph come from a Notelist or from Get Info, and white can't be first.
#[test]
fn segments() {
    let text = "%%Notelist-V2 file='x' partstaves=1 0 startmeas=1\nC stf=1 type=3\n\
        K stf=1 KS=0\nT stf=1 num=4 denom=4\n\
        N t=0 v=1 npt=1 stf=1 dur=2 dots=0 nn=60 acc=0 eAcc=3 pDur=1824 vel=75 ...... \
        appear=1 segs=1,3,8\n/ t=1920 type=1\n\
        N t=1920 v=1 npt=1 stf=1 dur=4 dots=0 nn=60 acc=0 eAcc=3 pDur=400 vel=75 ...... \
        appear=1 segs=2\n/ t=2400 type=5\n";
    let mut e = Editor::open_notelist(text.as_bytes()).unwrap();
    let segments = |e: &Editor| super::note_at(e.score(), notes(e)[0]).unwrap().nh_segment;
    assert_eq!(segments(&e), [1, 3, 8, 0, 0, 0]);
    let second = super::note_at(e.score(), notes(&e)[1]).unwrap();
    assert_eq!(second.nh_segment[0], 2);
    e.submit(code::GRAPH_MODE, &["0".into(), "0".into()])
        .unwrap();
    e.command(code::DURATION_PROBLEMS, false).unwrap();
    // Three stripes, the hole in a whole note and black again; then one, and black
    assert_eq!(colors(&e).len(), 5 + 2);

    e.select_all();
    let what = notes(&e)[0];
    e.set_selected(vec![Selected::Note(what)]);
    let mut answers = e.form(code::GET_INFO).unwrap().answers();
    let first = answers.iter().rposition(|a| a == "3").unwrap() - 1;
    assert_eq!(answers[first..first + 3], ["1", "3", "8"]);
    answers[first] = "8".into();
    assert!(e.submit(code::GET_INFO, &answers).is_err());
    answers[first] = "6".into();
    e.submit(code::GET_INFO, &answers).unwrap();
    assert_eq!(segments(&e), [6, 3, 8, 0, 0, 0]);
}

#[test]
fn play_durations() {
    let mut e = four_notes();
    e.select_all();
    let played = |e: &Editor| {
        let all = notes(e).into_iter();
        all.map(|n| super::note_at(e.score(), n).unwrap().play_dur)
            .collect::<Vec<_>>()
    };
    assert_eq!(e.form(code::PLAY_DURATION).unwrap().answers(), ["95"]);
    e.submit(code::PLAY_DURATION, &["50".into()]).unwrap();
    let half = played(&e);
    e.submit(code::PLAY_DURATION, &["100".into()]).unwrap();
    assert!(half.iter().zip(played(&e)).all(|(h, p)| h * 2 == p));
    assert_eq!(e.form(code::PLAY_DURATION).unwrap().answers(), ["100"]);
}

/// Every system that starts with a new time signature gets it at the end of the one before,
/// once.
#[test]
fn cautionary_time_signatures() {
    let mut added = 0;
    for (name, mut e) in editors() {
        let faulty = faults(e.score()).len();
        let count = |e: &Editor| {
            let all = e.score().walk();
            all.filter(|o| matches!(o.data, ObjData::TimeSig(_)))
                .count()
        };
        let before = count(&e);
        let done = e.command(code::CAUTIONARY, false).unwrap();
        let new = count(&e) - before;
        assert_eq!(faults(e.score()).len(), faulty, "{name}");
        assert_eq!(
            new > 0,
            done.note.contains("Added"),
            "{name}: {}",
            done.note
        );
        added += new;
        let again = e.command(code::CAUTIONARY, false).unwrap();
        assert!(!again.note.contains("Added"), "{name}: {}", again.note);
        if new > 0 {
            e.undo();
            assert_eq!(count(&e), before);
        }
    }
    assert!(added > 0);
}

/// Notes go only sideways; slurs, dynamics and texts anywhere; clefs nowhere. It is a pixel,
/// so less of the page if that is enlarged.
#[test]
fn nudging() {
    let mut e = four_notes();
    let at = notes(&e)[1];
    let xd = |e: &Editor| super::note_at(e.score(), at).unwrap().xd;
    let before = xd(&e);
    e.set_selected(vec![Selected::Note(at)]);
    e.nudge(1, 0, 1.0).unwrap();
    e.nudge(1, 0, 2.0).unwrap();
    assert_eq!(xd(&e), before + 16 + 8);
    assert!(e.nudge(0, 1, 1.0).unwrap().page.is_none());
    e.set_selected(notes(&e).into_iter().map(Selected::Note).collect());
    assert!(e.nudge(1, 0, 1.0).unwrap().page.is_none());

    let mut kinds = std::collections::HashSet::new();
    for (name, mut e) in editors() {
        for item in select::items(e.score(), None) {
            let kind = match item.what {
                Selected::Mark(MarkRef::Slur(..)) => 0,
                Selected::Mark(MarkRef::Dynamic(_)) => 1,
                Selected::Mark(MarkRef::Text(_)) => 2,
                Selected::Sign(_) => 3,
                _ => continue,
            };
            if !kinds.insert(kind) {
                continue;
            }
            e.set_selected(vec![item.what]);
            let was = drawing(&e);
            let page = e.nudge(0, 1, 1.0).unwrap().page;
            assert_eq!(page.is_some(), kind != 3, "{name} {:?}", item.what);
            assert_eq!(drawing(&e) != was, kind != 3, "{name} {:?}", item.what);
        }
    }
    assert_eq!(kinds.len(), 4);
}

/// With only the clef at the start of a system selected, Respace is about the space there.
#[test]
fn space_before_the_first_measure() {
    let mut e = four_notes();
    e.select_all();
    assert!(e.form(code::RESPACE).is_none());
    let clef = select::items(e.score(), None)
        .into_iter()
        .find(|i| matches!(i.what, Selected::Sign(_)))
        .unwrap();
    e.set_selected(vec![clef.what]);
    let bar = |e: &Editor| {
        let mut all = e.score().walk();
        let first = all.find(|o| matches!(o.data, ObjData::Measure(_)));
        first.unwrap().header.xd
    };
    let now: i16 = e.form(code::RESPACE).unwrap().answers()[0].parse().unwrap();
    assert_eq!(now, bar(&e));
    e.submit(code::RESPACE, &[(now + 40).to_string()]).unwrap();
    assert_eq!(bar(&e), now + 40);
    assert!(faults(e.score()).is_empty());
}

/// The Clipboard and the Search Pattern, shown in place of the score
#[test]
fn clipboard_and_search_pattern() {
    use super::select::items;
    let bytes = std::fs::read("tests/fixtures/03_holed_up_in_penjinskya.ngl").unwrap();
    let mut e = Editor::open(&bytes).unwrap();
    let before = e.to_bytes().unwrap();
    let notes = |e: &Editor| -> Vec<Selected> {
        let all = items(e.score(), None).into_iter().map(|i| i.what);
        all.filter(|w| matches!(w, Selected::Note(_))).collect()
    };
    let numbers = |e: &Editor| -> Vec<u8> {
        let all = notes(e).into_iter();
        let nums = all.filter_map(|w| match w {
            Selected::Note(n) => super::note_at(e.score(), n).ok(),
            _ => None,
        });
        nums.filter(|n| !n.rest).map(|n| n.note_num).collect()
    };
    let count = notes(&e).len();
    let some: Vec<Selected> = notes(&e).into_iter().skip(10).take(6).collect();
    e.set_selected(some.clone());
    let wanted = {
        let nums = some.iter().filter_map(|w| match w {
            Selected::Note(n) => super::note_at(e.score(), *n).ok(),
            _ => None,
        });
        let mut nums: Vec<u8> = nums.filter(|n| !n.rest).map(|n| n.note_num).collect();
        nums.sort_unstable();
        nums
    };
    e.copy().unwrap();

    // The clipboard has just those, and nothing can be done to it.
    e.command(code::CLIPBOARD, false).unwrap();
    assert_eq!(e.mode(), 3);
    let mut there = numbers(&e);
    there.sort_unstable();
    assert_eq!(there, wanted);
    assert_eq!(e.commands(), [code::CLIPBOARD, code::SEARCH_PATTERN]);
    assert!(e.checked().contains(&code::CLIPBOARD));
    assert!(e.to_bytes().unwrap()[8..] == before[8..], "what is saved");
    e.command(code::CLIPBOARD, false).unwrap();
    assert_eq!((e.mode(), notes(&e).len()), (0, count));

    // The search pattern is a score of its own. It has two staves.
    let on_first = items(e.score(), None).into_iter();
    let on_first = on_first.filter(|i| i.staffn == 1).map(|i| i.what);
    let on_first = on_first.filter(|w| matches!(w, Selected::Note(_)));
    // The first isn't tied to one that is left out.
    e.set_selected(on_first.skip(11).take(5).collect());
    e.copy().unwrap();
    e.command(code::SEARCH_PATTERN, false).unwrap();
    assert!(notes(&e).is_empty());
    assert!(e.command(code::SEARCH, false).is_err());
    let tail = e.score().walk().last().unwrap().index;
    e.put_caret(tail, 1);
    e.paste(true).unwrap();
    assert!(e.can_undo() && !e.is_changed());
    let pattern = notes(&e).len();
    e.command(code::SEARCH_PATTERN, false).unwrap();
    assert!(notes(&e).len() == count && !e.can_undo());
    e.command(code::SEARCH_PATTERN, false).unwrap();
    assert_eq!(notes(&e).len(), pattern, "it is still there");
    e.command(code::SEARCH_PATTERN, false).unwrap();

    // Searching for it finds at least where it came from.
    let start = e.score().walk().next().unwrap().index;
    e.put_caret(start, 1);
    let mut answers = e.form(code::SEARCH).unwrap().answers();
    e.submit(code::SEARCH, &answers).unwrap();
    assert!(!e.selection().is_empty());
    *answers.last_mut().unwrap() = "1".into();
    e.submit(code::SEARCH, &answers).unwrap();
    assert_eq!(e.take_next(), Some(code::FOUND));
    let found = e.form(code::FOUND).unwrap();
    let all = match &found.fields[0].kind {
        super::form::Kind::Menu(all) => all.len(),
        other => panic!("{other:?}"),
    };
    assert!(all >= 1, "{found:?}");
    e.submit(code::FOUND, &found.answers()).unwrap();
    // Without pitch, there is more of it; without either, nothing to look for.
    let with = |e: &mut Editor, pitch: &str, duration: &str| {
        let mut a = answers.clone();
        (a[0], a[5]) = (pitch.into(), duration.into());
        e.submit(code::SEARCH, &a).map(|_| {
            e.take_next();
            match e.form(code::FOUND).unwrap().fields.first().map(|f| &f.kind) {
                Some(super::form::Kind::Menu(all)) => all.len(),
                _ => 0,
            }
        })
    };
    assert!(with(&mut e, "0", "1").unwrap() >= all);
    assert!(with(&mut e, "1", "0").unwrap() >= all);
    assert!(with(&mut e, "0", "0").is_err());

    // It is kept for the next score.
    let mut next = Editor::new_score().unwrap();
    next.give_shared(e.take_shared());
    next.command(code::SEARCH_PATTERN, false).unwrap();
    assert_eq!(notes(&next).len(), pattern);
}
