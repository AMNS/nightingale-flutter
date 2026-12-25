//! Recording from a MIDI keyboard, with messages as one would send them.

use super::clipboard_tests::faults;
use super::editor::Editor;
use super::reformat_tests::bad_structure;
use super::sign_tests::contradictions;
use super::view_tests::{editors, some_editors};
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
    for (name, mut e) in some_editors() {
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

const RECORD_INSERT: i32 = 809;
const TRANSCRIBE: i32 = 810;
const RECORD_MERGE: i32 = 811;

/// A melody of (start, end, key), in milliseconds, as messages
fn played(notes: &[(f64, f64, u8)]) -> Vec<(f64, Vec<u8>)> {
    let mut all: Vec<_> = notes.iter().map(|n| down(n.0, n.2)).collect();
    all.extend(notes.iter().map(|n| up(n.1, n.2)));
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all
}

fn record(e: &mut Editor, code: i32, notes: &[(f64, f64, u8)]) -> super::editor::Done {
    let answers = e.form(code).unwrap().answers();
    e.submit(code, &answers).unwrap();
    assert!(e.is_taking());
    let last = notes.iter().map(|n| n.1).fold(0.0, f64::max);
    e.stop_take(0.0, last + 100.0, &played(notes)).unwrap()
}

/// Quarters at 100 to the minute, not quite even: 600 ms each
const TUNE: [(f64, f64, u8); 7] = [
    (3000.0, 3500.0, 60),
    (3610.0, 4100.0, 62),
    (3620.0, 4110.0, 65),
    (4190.0, 4450.0, 64),
    (4510.0, 4760.0, 66),
    (4805.0, 5350.0, 67),
    (5400.0, 6550.0, 72),
];

#[test]
fn record_and_transcribe() {
    let mut e = new_score();
    let done = record(&mut e, RECORD_INSERT, &TUNE);
    assert_eq!((done.page, done.note.as_str()), (Some(0), ""));
    let raw = music(e.score());
    assert_eq!(raw.len(), 7);
    assert!(raw.iter().all(|n| n.2 == 0), "of unknown duration");
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    assert!(raw[0].0 == 0 && near(raw[1].0, 488), "{raw:?}");
    assert_eq!(syncs(&e).len(), 6, "D and F are a chord");
    assert!(faults(e.score()).is_empty());
    assert!(bad_structure(e.score()).is_empty());
    // It is there after saving, and plays.
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(music(again.score()), raw);
    let heard = again.perform(super::editor::PlayWhat::Entire).notes;
    assert!((heard[1].start - 610.0).abs() < 3.0, "{heard:?}");
    assert!((heard[0].end - 500.0).abs() < 3.0);

    // Eighths, without triplets
    let mut answers = e.form(TRANSCRIBE).unwrap().answers();
    answers[0] = "1".into();
    e.submit(TRANSCRIBE, &answers).unwrap();
    let expected = [
        (0, 60, 4, 0, 1),
        (480, 62, 4, 0, 1),
        (480, 65, 4, 0, 1),
        (960, 64, 5, 0, 1),
        (1200, 66, 5, 0, 1),
        (1440, 67, 4, 0, 1),
        (1920, 72, 3, 0, 1),
        (2880, 0, 3, 0, 1),
    ];
    assert_eq!(music(e.score()), expected);
    assert!(faults(e.score()).is_empty(), "{:?}", faults(e.score()));
    assert!(bad_structure(e.score()).is_empty());
    assert!(contradictions(e.score()).is_empty());
    // Those are known now.
    assert!(e.form(TRANSCRIBE).is_none());
    assert!(e.command(TRANSCRIBE, false).is_err());
    e.undo();
    e.undo();
    assert!(!e.can_undo());
}

/// Soft and short ones are left out, and what is held at the end lasts until then.
#[test]
fn noise_is_left_out() {
    let mut e = new_score();
    let answers = e.form(RECORD_INSERT).unwrap().answers();
    e.submit(RECORD_INSERT, &answers).unwrap();
    let messages = [
        (0.0, vec![0x90, 40, 3]),
        (20.0, vec![0x90, 40, 0]),
        (100.0, vec![0x91, 60, 80]),
        (200.0, vec![0x90, 62, 3]),
        (400.0, vec![0x80, 62, 3]),
    ];
    e.stop_take(0.0, 700.0, &messages).unwrap();
    let new = music(e.score());
    let new: Vec<_> = new.iter().map(|n| (n.0, n.1)).collect();
    assert_eq!(new, [(0, 60), (80, 62)]);
    let durations = e.score().notes.values().flatten();
    let mut durations: Vec<_> = durations.map(|n| n.play_dur).collect();
    durations.sort();
    assert_eq!(durations, [160, 480]);
    // Nothing played changes nothing.
    let mut e = new_score();
    e.submit(RECORD_INSERT, &answers).unwrap();
    e.stop_take(0.0, 700.0, &[]).unwrap();
    assert!(!e.can_undo() && !e.is_taking());
}

/// The left hand on the lower staff
#[test]
fn a_take_can_be_split() {
    let mut e = new_score();
    let mut answers = e.form(RECORD_INSERT).unwrap().answers();
    (answers[0], answers[1]) = ("1".into(), "60".into());
    e.submit(RECORD_INSERT, &answers).unwrap();
    let notes = [
        (0.0, 500.0, 72),
        (5.0, 500.0, 48),
        (600.0, 1100.0, 59),
        (1200.0, 1700.0, 60),
    ];
    e.stop_take(0.0, 1800.0, &played(&notes)).unwrap();
    let staves: Vec<_> = music(e.score()).iter().map(|n| (n.1, n.4)).collect();
    assert_eq!(staves, [(48, 2), (72, 1), (59, 2), (60, 1)]);
    let answers = e.form(TRANSCRIBE).unwrap().answers();
    e.submit(TRANSCRIBE, &answers).unwrap();
    assert!(faults(e.score()).is_empty());
    let both = music(e.score());
    assert!(both.contains(&(480, 59, 4, 0, 2)), "{both:?}");
    assert!(both.contains(&(960, 60, 4, 0, 1)), "{both:?}");
}

/// Playing along with what is on the upper staff
#[test]
fn record_merge() {
    let mut e = new_score();
    e.start_step(false, Some(Note(4))).unwrap();
    let keys: Vec<_> = (0..4).map(|i| down(300.0 * i as f64, 72 + i)).collect();
    e.step_midi(5000.0, &keys).unwrap();
    e.stop_step().unwrap();
    let first = syncs(&e)[0];
    let old = music(e.score());
    // Not in the middle of a measure
    let second = syncs(&e)[1];
    e.put_caret(second, 2);
    assert!(e.form(RECORD_MERGE).is_none());
    assert!(e.command(RECORD_MERGE, false).is_err());
    e.put_caret(first, 2);
    let answers = e.form(RECORD_MERGE).unwrap().answers();
    e.submit(RECORD_MERGE, &answers).unwrap();
    // A measure of 4 beats, and then the notes
    let heard = e.take_sequence().notes;
    let tune: Vec<_> = heard
        .iter()
        .filter(|n| n.key < 77 && n.end - n.start > 60.0)
        .collect();
    assert_eq!(tune.len(), 4);
    assert!((tune[0].start - 2400.0).abs() < 0.1, "{:?}", tune[0]);
    let clicks: Vec<_> = heard
        .iter()
        .filter(|n| n.key == 77)
        .map(|n| n.start)
        .collect();
    assert_eq!(clicks[..5], [0.0, 600.0, 1200.0, 1800.0, 2400.0]);
    // It began 50 ms after the clock did. The first is too soon to be one.
    let notes = [
        (500.0, 700.0, 30),
        (2430.0, 2700.0, 48),
        (2760.0, 3000.0, 50),
        (3660.0, 4850.0, 52),
    ];
    let done = e.stop_take(50.0, 5000.0, &played(&notes)).unwrap();
    assert_eq!(done.note, "");
    let next = e.take_next().unwrap();
    let answers = e.form(next).unwrap().answers();
    e.submit(next, &answers).unwrap();
    let new = music(e.score());
    assert!(old.iter().all(|n| new.contains(n)), "{new:?}");
    let new: Vec<_> = new.into_iter().filter(|n| n.4 == 2).collect();
    let expected = [
        (0, 48, 5, 0, 2),
        (240, 50, 5, 0, 2),
        (480, 0, 4, 0, 2),
        (960, 52, 3, 0, 2),
    ];
    assert_eq!(new, expected);
    assert!(faults(e.score()).is_empty());
}

/// Whole-measure rests are no hindrance to it, but anything else is.
#[test]
fn record_merge_over_rests() {
    let mut e = new_score();
    e.start_step(false, Some(Note(2))).unwrap();
    e.step_midi(5000.0, &[down(0.0, 72)]).unwrap();
    e.stop_step().unwrap();
    let fill = 607;
    let answers = e.form(fill).unwrap().answers();
    e.submit(fill, &answers).unwrap();
    assert!(
        music(e.score()).contains(&(0, 0, -1, 0, 2)),
        "{:?}",
        music(e.score())
    );
    let first = syncs(&e)[0];
    e.put_caret(first, 1);
    assert!(e.form(RECORD_MERGE).is_none(), "voice 1 is taken");
    e.put_caret(first, 2);
    let mut answers = e.form(RECORD_MERGE).unwrap().answers();
    *answers.last_mut().unwrap() = "0".into();
    e.submit(RECORD_MERGE, &answers).unwrap();
    // The second one is after the end of the score.
    let notes = [(0.0, 1200.0, 48), (2500.0, 3000.0, 50)];
    e.stop_take(0.0, 3000.0, &played(&notes)).unwrap();
    let next = e.take_next().unwrap();
    let answers = e.form(next).unwrap().answers();
    let done = e.submit(next, &answers).unwrap();
    assert!(done.note.contains("left out"));
    let expected = [(0, 48, 3, 0, 2), (0, 72, 2, 0, 1), (960, 0, 3, 0, 2)];
    assert_eq!(music(e.score()), expected);
    assert!(faults(e.score()).is_empty());
}

/// Into the middle of every sample score, and transcribed there
#[test]
fn record_into_scores() {
    for (name, mut e) in editors() {
        let syncs = syncs(&e);
        let middle = syncs[syncs.len() / 2];
        let old = music(e.score());
        let (faulty, bad) = (faults(e.score()).len(), bad_structure(e.score()).len());
        let wrong = contradictions(e.score()).len();
        let sound = |e: &Editor, what: &str| {
            assert!(faults(e.score()).len() <= faulty, "{name} {what}");
            assert!(bad_structure(e.score()).len() <= bad, "{name} {what}");
            assert!(contradictions(e.score()).len() <= wrong, "{name} {what}");
        };
        e.put_caret(middle, 1);
        // In a tuplet, there can't be a barline.
        let Some(form) = e.form(RECORD_INSERT) else {
            let why = format!("{:?}", e.command(RECORD_INSERT, false));
            assert!(why.contains("in the middle of a tuplet"), "{name} {why}");
            continue;
        };
        e.submit(RECORD_INSERT, &form.answers()).unwrap();
        e.stop_take(0.0, 9000.0, &played(&TUNE)).unwrap();
        sound(&e, "recorded");
        assert_eq!(music(e.score()).len(), old.len() + TUNE.len(), "{name}");
        let Some(form) = e.form(TRANSCRIBE) else {
            panic!("{name}: {:?}", e.command(TRANSCRIBE, false));
        };
        let answers = form.answers();
        e.submit(TRANSCRIBE, &answers).unwrap();
        sound(&e, "transcribed");
        let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!(music(again.score()), music(e.score()), "{name}");
        e.undo();
        e.undo();
        assert_eq!(music(e.score()), old, "{name}");
    }
}

/// A new score with four quarters, C to F, and the insertion point before the second
pub(super) fn four_notes() -> Editor {
    let mut e = new_score();
    e.start_step(false, Some(Note(4))).unwrap();
    let keys = [72, 74, 76, 77].iter().enumerate();
    let keys: Vec<_> = keys.map(|(i, k)| down(300.0 * i as f64, *k)).collect();
    e.step_midi(5000.0, &keys).unwrap();
    e.stop_step().unwrap();
    let second = syncs(&e)[1];
    e.put_caret(second, 1);
    e
}

/// All keys are entered, even if two can't be written apart: `AvoidUnisonsInRange`
#[test]
fn unisons_that_stay_are_said() {
    let mut e = new_score();
    e.start_step(false, Some(Note(2))).unwrap();
    // Between B and D, C and C sharp have only one place.
    let keys: Vec<_> = [59, 60, 61, 62].map(|k| down(0.0, k)).into();
    e.step_midi(5000.0, &keys).unwrap();
    let done = e.stop_step().unwrap();
    assert_eq!(
        done.note,
        "Nightingale couldn't avoid unisons in 1 chord(s) on staff 1."
    );
    let keys: Vec<_> = music(e.score()).iter().map(|n| n.1).collect();
    assert_eq!(keys, [59, 60, 61, 62]);
}
