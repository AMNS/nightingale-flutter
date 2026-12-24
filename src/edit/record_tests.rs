//! Recording from a MIDI keyboard, with messages as one would send them.

use super::clipboard_tests::faults;
use super::editor::Editor;
use super::reformat_tests::bad_structure;
use super::sign_tests::contradictions;
use super::view_tests::editors;
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ui::tools::ToolKind::{Arrow, Note, Rest};

fn down(at: f64, key: u8) -> (f64, Vec<u8>) {
    (at, vec![0x90, key, 70])
}

fn up(at: f64, key: u8) -> (f64, Vec<u8>) {
    (at, vec![0x80, key, 64])
}

/// Every note and rest: when it is, its key, or 0, its duration, dots, and voice
fn music(score: &InterpretedScore) -> Vec<(i32, u8, i8, u8, i8)> {
    let mut all = Vec::new();
    let mut measure = 0;
    for o in score.walk() {
        match &o.data {
            ObjData::Measure(m) => measure = m.l_time_stamp,
            ObjData::Sync(s) => {
                let time = measure + s.time_stamp as i32;
                for n in score.get_notes(o.header.first_sub_obj) {
                    let key = if n.rest { 0 } else { n.note_num };
                    all.push((time, key, n.header.sub_type, n.ndots, n.voice));
                }
            }
            _ => {}
        }
    }
    all.sort();
    all
}

fn syncs(e: &Editor) -> Vec<Link> {
    let all = e.score().walk();
    all.filter(|o| matches!(o.data, ObjData::Sync(_)))
        .map(|o| o.index)
        .collect()
}

fn new_score() -> Editor {
    let mut e = Editor::new_score().unwrap();
    let tail = e.score().walk().last().unwrap().index;
    e.put_caret(tail, 1);
    e
}

#[test]
fn step_record() {
    let mut e = new_score();
    let empty = music(e.score());
    e.start_step(false, Some(Arrow)).unwrap();
    assert!(e.is_stepping());
    // Nothing yet: others may come to make a chord.
    let done = e.step_midi(10.0, &[down(0.0, 60)]).unwrap();
    assert_eq!(done.page, None);
    // An E comes in time, and is one with it. The G is later.
    let done = e.step_midi(300.0, &[down(20.0, 64), up(90.0, 60), down(250.0, 67)]);
    assert_eq!(done.unwrap().page, Some(0));
    e.step_midi(900.0, &[]).unwrap();
    // The G becomes a dotted half.
    e.step_lengthen().unwrap();
    e.step_lengthen().unwrap();
    e.step_tool(Rest(5));
    e.step_midi(2000.0, &[down(1000.0, 30)]).unwrap();
    e.step_tool(Note(5));
    // What is played while it is paused is lost.
    e.step_pause();
    e.step_midi(3000.0, &[down(2500.0, 90)]).unwrap();
    e.step_pause();
    e.step_midi(4000.0, &[down(3500.0, 61)]).unwrap();
    e.step_dot().unwrap();
    let live = music(e.score());
    let done = e.stop_step().unwrap();
    assert_eq!((done.page, done.note.as_str()), (Some(0), ""));
    let expected = [
        (0, 60, 4, 0, 1),
        (0, 64, 4, 0, 1),
        (480, 67, 3, 1, 1),
        (1920, 0, 5, 0, 1),
        (2160, 61, 5, 1, 1),
    ];
    assert_eq!(live, expected);
    assert_eq!(music(e.score()), expected);
    assert!(!e.is_stepping());
    assert!(e.has_notes(), "what was recorded is selected");
    let c_sharp = e
        .score()
        .notes
        .values()
        .flatten()
        .find(|n| n.note_num == 61);
    assert_eq!(c_sharp.unwrap().accident, 4);
    let naturals = e.score().notes.values().flatten();
    assert!(naturals
        .filter(|n| n.note_num != 61)
        .all(|n| n.accident == 0));
    assert!(faults(e.score()).is_empty());
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(music(again.score()), expected);
    // One step for Undo
    e.undo();
    assert!(!e.can_undo());
    assert_eq!(music(e.score()), empty);
}

/// Nothing changes until something is played, and without an insertion point it can't start.
#[test]
fn step_record_needs_a_place() {
    let mut e = new_score();
    e.start_step(false, None).unwrap();
    e.step_lengthen().unwrap();
    e.stop_step().unwrap();
    assert!(!e.can_undo());
    e.select_all();
    assert!(e.start_step(false, None).is_err());
    assert!(!e.is_stepping());
}

fn time_of(e: &Editor, sync: Link) -> i32 {
    super::record::Timeline::from(e.score(), sync)
        .unwrap()
        .start()
}

/// Into the middle of every sample score, on every staff
#[test]
fn step_record_into_scores() {
    let mut clear = 0;
    for (name, mut e) in editors() {
        let staves = crate::draw::helpers::count_staves(e.score()) as i8;
        let syncs = syncs(&e);
        let middle = syncs[syncs.len() / 2];
        let old = music(e.score());
        let (faulty, bad) = (faults(e.score()).len(), bad_structure(e.score()).len());
        let wrong = contradictions(e.score()).len();
        for staffn in 1..=staves {
            for merge in [false, true] {
                e.put_caret(middle, staffn);
                e.start_step(merge, Some(Note(5))).unwrap();
                let keys = [60, 62, 63, 66, 71, 72, 73, 60];
                let played = keys.iter().enumerate();
                let played: Vec<_> = played.map(|(i, k)| down(200.0 * i as f64, *k)).collect();
                e.step_midi(5000.0, &played).unwrap();
                let done = e.stop_step().unwrap();
                assert_eq!(done.note, "", "{name} {staffn} {merge}");
                let new = music(e.score());
                let what = format!("{name}, staff {staffn}, merge: {merge}");
                // Those that the voice has something at already come after that, and move
                // what is later.
                let start = time_of(&e, middle);
                let until = start + (keys.len() as i32 - 1) * 240;
                let in_way = |n: &&(i32, u8, i8, u8, i8)| {
                    n.4 == staffn && (n.0 >= start - 7680 && n.0 < until)
                };
                if merge && !old.iter().any(|n| in_way(&n)) {
                    clear += 1;
                    let lost = old.iter().filter(|n| !new.contains(n)).count();
                    assert_eq!(lost, 0, "{what}");
                }
                assert!(new.len() >= old.len() + keys.len() - 1, "{what}");
                assert!(faults(e.score()).len() <= faulty, "{what}");
                assert!(bad_structure(e.score()).len() <= bad, "{what}");
                assert!(contradictions(e.score()).len() <= wrong, "{what}");
                e.undo();
                assert_eq!(music(e.score()), old, "{what}");
            }
        }
    }
    assert!(clear > 0);
}

/// Eighths on the lower staff against quarters on the upper one, going on after them
#[test]
fn step_record_merge() {
    let mut e = new_score();
    e.start_step(false, Some(Note(4))).unwrap();
    e.step_midi(5000.0, &[down(0.0, 72), down(500.0, 74)])
        .unwrap();
    e.stop_step().unwrap();
    let first = syncs(&e)[0];
    e.put_caret(first, 2);
    e.start_step(true, Some(Note(5))).unwrap();
    let played: Vec<_> = (0..5).map(|i| down(200.0 * i as f64, 48 + i)).collect();
    e.step_midi(5000.0, &played).unwrap();
    e.stop_step().unwrap();
    let mut expected = vec![(0, 72, 4, 0, 1), (480, 74, 4, 0, 1)];
    expected.extend((0..5).map(|i| (240 * i, 48 + i as u8, 5, 0, 2)));
    expected.sort();
    assert_eq!(music(e.score()), expected);
    assert_eq!(syncs(&e).len(), 5);
    assert!(faults(e.score()).is_empty());
}
