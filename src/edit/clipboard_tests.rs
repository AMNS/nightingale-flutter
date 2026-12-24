//! Tests of cutting, copying and pasting.

use super::clipboard::{self, Clip};
use super::editor::{Editor, MouseDrag};
use super::place::{self, PagePoint};
use super::select::{self, Selected};
use super::sign_tests::{contradictions, pitches, read, samples, some_samples};
use super::EditError;
use crate::basic_types::{Link, NILINK};
use crate::draw::helpers::count_staves;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::test_scores::least;
use crate::time_stamps::{end_meas_search, measure_of};
use crate::ui::tools::ToolKind;
use std::collections::HashSet;

/// What is wrong with the links between objects, and with the flags that go with them.
pub(super) fn faults(score: &InterpretedScore) -> Vec<String> {
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    let mut wrong = Vec::new();
    let mut in_beams = HashSet::new();
    let mut in_tuplets = HashSet::new();
    for o in score.walk() {
        let key = &o.header.first_sub_obj;
        let mut to: Vec<Link> = Vec::new();
        match &o.data {
            ObjData::Slur(s) => to.extend([s.first_sync_l, s.last_sync_l]),
            ObjData::Dynamic(d) => to.push(d.first_sync_l),
            ObjData::Tempo(t) => to.push(t.first_obj_l),
            ObjData::Ending(e) => to.push(e.first_obj_l),
            ObjData::BeamSet(b) => {
                let syncs = score.notebeams[key].iter().map(|s| s.bp_sync);
                in_beams.extend(syncs.clone().map(|s| (s, b.voice)));
                to.extend(syncs);
            }
            ObjData::Tuplet(t) => {
                let syncs = score.tuplets[key].iter().map(|s| s.tp_sync);
                in_tuplets.extend(syncs.clone().map(|s| (s, t.voice)));
                to.extend(syncs);
            }
            ObjData::Ottava(_) => to.extend(score.ottavas[key].iter().map(|s| s.op_sync)),
            ObjData::Measure(m) => {
                to.extend(Some(m.l_measure).filter(|&l| l != NILINK));
                to.extend(Some(m.r_measure).filter(|&l| l != NILINK));
            }
            _ => {}
        }
        for l in to.into_iter().filter(|l| !there.contains(l)) {
            wrong.push(format!("L{} goes to L{l}, which is not there", o.index));
        }
    }
    for o in score.walk() {
        for n in place::notes_of(score, o.index) {
            let at = (o.index, n.voice);
            if n.beamed != in_beams.contains(&at) {
                wrong.push(format!("L{} voice {}: beamed {}", at.0, at.1, n.beamed));
            }
            if n.in_tuplet != in_tuplets.contains(&at) {
                wrong.push(format!("L{} voice {}: tuplet {}", at.0, at.1, n.in_tuplet));
            }
        }
    }
    wrong
}

fn measures(score: &InterpretedScore) -> Vec<Link> {
    let all = score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Measure(_)));
    all.map(|o| o.index).collect()
}

/// Everything in a measure that can be selected, on some staves.
pub(super) fn in_measure(
    score: &InterpretedScore,
    measure: Link,
    staves: (i8, i8),
) -> Vec<Selected> {
    let all = select::items(score, None).into_iter();
    let here = all.filter(|i| {
        i.link != measure
            && measure_of(score, i.link) == Some(measure)
            && (staves.0..=staves.1).contains(&i.staffn)
    });
    here.map(|i| i.what).collect()
}

/// Lines and accidentals of a measure's notes, by staff, and durations.
fn music(score: &InterpretedScore, from: Link, to: Link) -> Vec<(i8, i8, i16, u8, u8)> {
    let mut all = Vec::new();
    let links = score.walk().map(|o| o.index).skip_while(|&l| l != from);
    for l in links.take_while(|&l| l != to) {
        for n in place::notes_of(score, l) {
            // A tied note has the pitch of the one before, whatever is written.
            let acc = match n.tied_l && n.accident == 0 {
                true => 0,
                false => crate::accidentals::effective_acc(score, l, n),
            };
            let (pitch, acc, midi) = match n.rest {
                true => (0, 0, 0),
                false => (n.yqpit as i16, acc, n.note_num),
            };
            // Whole rests are whole-measure rests or not by what else is in the measure.
            let l_dur = match n.header.sub_type {
                -1 => 2,
                l_dur => l_dur,
            };
            all.push((n.header.staffn, l_dur, pitch, acc, midi));
        }
    }
    all
}

fn paste(
    score: &InterpretedScore,
    clip: &Clip,
    before: Link,
    staffn: i8,
) -> Result<(InterpretedScore, (Link, Link)), EditError> {
    let mut new = score.clone();
    let ends = clipboard::paste(&mut new, clip, before, staffn, false)?;
    new.heaps_raw = None;
    Ok((new, ends))
}

/// Copy each measure of the samples to the end of another, and see that the notes are the
/// same there, that nothing else changed its pitch, and that nothing is left dangling.
#[test]
fn a_measure_can_be_pasted_anywhere() {
    let (mut pasted, mut refused, mut notes) = (0, 0, 0);
    let mut bad = Vec::new();
    for (name, score) in some_samples() {
        let all = measures(&score);
        let n_staves = count_staves(&score) as i8;
        let old_faults = faults(&score);
        let old_wrong = contradictions(&score).len();
        let old_pitches = pitches(&score);
        for (i, &m) in all.iter().enumerate().step_by(all.len() / 6 + 1) {
            let chosen = in_measure(&score, m, (1, n_staves));
            let Ok(clip) = clipboard::copy(&score, &chosen) else {
                continue;
            };
            let to = all[(i * 7 + 3) % all.len()];
            let end = end_meas_search(&score, to);
            let (new, (first, last)) = match paste(&score, &clip, end, 1) {
                Ok(done) => done,
                Err(EditError::StavesDontFit { .. } | EditError::NestedSlurs) => {
                    refused += 1;
                    continue;
                }
                Err(e) => panic!("{name}: {e:?}"),
            };
            pasted += 1;
            let new_faults: Vec<_> = faults(&new)
                .into_iter()
                .filter(|f| !old_faults.contains(f))
                .collect();
            bad.extend(
                new_faults
                    .iter()
                    .map(|f| format!("{name} measure {i}: {f}")),
            );
            let wrong = contradictions(&new);
            if old_wrong == 0 && !wrong.is_empty() {
                bad.push(format!("{name} measure {i}: {}", wrong[0]));
            }
            // What was there sounds the same.
            let old: HashSet<Link> = score.walk().map(|o| o.index).collect();
            let mut still = pitches(&new);
            still.retain(|p| old.contains(&p.0));
            let differs = still.iter().zip(&old_pitches).find(|(a, b)| a != b);
            if still.len() != old_pitches.len() || differs.is_some() {
                bad.push(format!("{name} measure {i}: there: {differs:?}"));
            }
            // What is new sounds as it does where it is from. It may be lower down.
            let after = new.get(last).unwrap().header.right;
            let shift = |all: Vec<(i8, i8, i16, u8, u8)>| {
                let top = all.iter().map(|n| n.0).min().unwrap_or(1);
                let all = all.into_iter();
                all.map(|(s, d, p, a, m)| (s - top, d, p, a, m))
                    .collect::<Vec<_>>()
            };
            let copy = shift(music(&new, first, after));
            let original = shift(music(&score, m, end_meas_search(&score, m)));
            notes += copy.len();
            let tied = |v: &Vec<(i8, i8, i16, u8, u8)>| -> Vec<_> {
                v.iter().map(|n| (n.0, n.1, n.2, n.4)).collect()
            };
            let accs = copy.iter().zip(&original).map(|(a, b)| (a.3, b.3));
            if let Some(acc) = accs.clone().find(|(a, b)| *a != 0 && *b != 0 && a != b) {
                bad.push(format!("{name} measure {i}: accidentals {acc:?}"));
            }
            let (copy, original) = (tied(&copy), tied(&original));
            let differs = copy.iter().zip(&original).find(|(a, b)| a != b);
            if copy.len() != original.len() || differs.is_some() {
                bad.push(format!(
                    "{name} measure {i}: copied: {differs:?}, {} of {}",
                    copy.len(),
                    original.len()
                ));
            }

            let bytes = NglWriter::new().write_to_bytes(&new).expect("writes");
            let again = read(&bytes);
            assert_eq!(pitches(&again).len(), pitches(&new).len(), "{name}");
            assert!(faults(&again).len() <= old_faults.len(), "{name}");
        }
    }
    println!("{pasted} pasted with {notes} notes, {refused} refused");
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
    assert!(pasted > least(90) && notes > least(2000));
}
/// Copy part of a measure from one staff to every other staff, in the middle of one of
/// its measures: chords, beams, slurs and tuplets are divided on both sides.
#[test]
fn part_of_a_measure_can_go_to_another_staff() {
    let mut bad = Vec::new();
    let (mut pasted, mut refused) = (0, 0);
    for (name, score) in some_samples() {
        let all = measures(&score);
        let n_staves = count_staves(&score) as i8;
        let old_faults = faults(&score);
        let clean = contradictions(&score).is_empty();
        let old_pitches = pitches(&score);
        let old: HashSet<Link> = score.walk().map(|o| o.index).collect();
        for (i, &m) in all.iter().enumerate().step_by(all.len() / 5 + 1) {
            let staffn = i as i8 % n_staves + 1;
            let chosen = in_measure(&score, m, (staffn, staffn));
            // Leave out the first and the last.
            let Some(chosen) = chosen.get(1..chosen.len().max(2) - 1) else {
                continue;
            };
            let Ok(clip) = clipboard::copy(&score, chosen) else {
                continue;
            };
            for to_staff in 1..=n_staves {
                let to = all[(i * 5 + to_staff as usize) % all.len()];
                let inside = score.walk().map(|o| o.index).skip_while(|&l| l != to);
                let inside: Vec<Link> = inside
                    .take_while(|&l| l != end_meas_search(&score, to))
                    .collect();
                let before = inside[inside.len() / 2];
                let before = score.get(before).unwrap().header.right;
                let at = format!("{name} measure {i} staff {staffn} to L{before} staff {to_staff}");
                let (new, (first, last)) = match paste(&score, &clip, before, to_staff) {
                    Ok(done) => done,
                    Err(EditError::InTuplet(_) | EditError::NestedSlurs | EditError::InSpan(_)) => {
                        refused += 1;
                        continue;
                    }
                    Err(e) => panic!("{at}: {e:?}"),
                };
                pasted += 1;
                let wrong = faults(&new).into_iter().filter(|f| !old_faults.contains(f));
                bad.extend(wrong.map(|f| format!("{at}: {f}")));
                if clean {
                    bad.extend(contradictions(&new).iter().map(|f| format!("{at}: {f}")));
                }
                let mut still = pitches(&new);
                still.retain(|p| old.contains(&p.0));
                let differs = still.iter().zip(&old_pitches).find(|(a, b)| a != b);
                if still.len() != old_pitches.len() || differs.is_some() {
                    bad.push(format!("{at}: there: {differs:?}"));
                }
                // Notes keep sounding as they did, and all are on the new staff.
                let sounds = |all: Vec<(i8, i8, i16, u8, u8)>| -> Vec<u8> {
                    all.iter().map(|n| n.4).filter(|&m| m > 0).collect()
                };
                let after = new.get(last).unwrap().header.right;
                let copy = music(&new, first, after);
                let notes = chosen.iter().filter_map(|s| match s {
                    Selected::Note(n) => Some(&place::notes_of(&score, n.sync)[n.index]),
                    _ => None,
                });
                let original: Vec<u8> = notes.filter(|n| !n.rest).map(|n| n.note_num).collect();
                let staves_ok = copy.iter().all(|n| n.0 == to_staff);
                if sounds(copy) != original || !staves_ok {
                    bad.push(format!("{at}: copied"));
                }
            }
        }
    }
    println!("{pasted} pasted, {refused} refused");
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
    assert!(pasted > least(200));
}

fn open(name: &str) -> Editor {
    let path = format!("{}/tests/fixtures/{name}.ngl", env!("CARGO_MANIFEST_DIR"));
    Editor::open(&std::fs::read(path).unwrap()).unwrap()
}

/// Use the arrow from one point to another on the first page.
fn arrow(editor: &mut Editor, from: (f32, f32), to: (f32, f32)) {
    let point = |(x, y)| PagePoint { page: 0, x, y };
    let tools = crate::ui::tools::palette();
    let mut tools = tools.into_iter().filter_map(|c| c.0);
    let arrow = tools.find(|t| t.kind == ToolKind::Arrow).unwrap();
    let mouse = MouseDrag {
        down: point(from),
        pitch_y: from.1,
        accident: 0,
        up: point(to),
        extend: false,
        add: false,
    };
    editor.click(arrow, mouse).unwrap();
}

fn note_count(editor: &Editor) -> usize {
    pitches(editor.score()).len()
}

/// Cut, paste where it was, paste again after that, and undo it all.
#[test]
fn cut_and_paste_with_the_editor() {
    let mut editor = open("01_me_and_lucy");
    let nothing = editor.paste(false);
    assert_eq!(nothing, Ok(None), "the clipboard is empty");
    let score = editor.score();
    let m = measures(score)[1];
    let before = note_count(&editor);
    let start = music(score, m, end_meas_search(score, m));
    let rects: Vec<_> = select::items(score, Some(0))
        .into_iter()
        .filter(|i| measure_of(score, i.link) == Some(m) && i.link != m && i.staffn == 1)
        .map(|i| i.rect)
        .collect();
    let left = rects.iter().map(|r| r.left).fold(f32::MAX, f32::min);
    let right = rects.iter().map(|r| r.right).fold(0.0, f32::max);
    let y = rects[0].top;
    arrow(&mut editor, (left - 1.0, y), (right + 1.0, y));
    let n = editor.selection().len();
    assert!(n > 1);
    assert!(editor.caret().is_none(), "something is selected");
    editor.cut().unwrap();
    assert!(note_count(&editor) < before);
    assert!(editor.caret().is_some());

    editor.paste(false).unwrap();
    let score = editor.score();
    let mut now = music(score, m, end_meas_search(score, m));
    let mut was = start.clone();
    now.sort_unstable();
    was.sort_unstable();
    let on_staff = |v: &[(i8, i8, i16, u8, u8)]| v.iter().filter(|n| n.0 == 1).count();
    assert_eq!(on_staff(&now), on_staff(&was));
    assert_eq!(note_count(&editor), before);
    let first = editor.caret().unwrap();
    editor.paste(false).unwrap();
    assert!(note_count(&editor) > before);
    let second = editor.caret().unwrap();
    assert!(second.left > first.left, "{first:?} {second:?}");
    for _ in 0..3 {
        editor.undo().unwrap();
    }
    assert_eq!(note_count(&editor), before);
    assert!(!editor.is_changed());
}

/// A click where nothing is puts the insertion point there.
#[test]
fn the_caret_goes_where_you_click() {
    let mut editor = open("01_me_and_lucy");
    assert!(editor.caret().is_some(), "at the start");
    let all = select::items(editor.score(), Some(0));
    let notes: Vec<_> = all
        .iter()
        .filter(|i| matches!(i.what, Selected::Note(_)))
        .collect();
    let (a, b) = (notes[0].rect, notes[0].staffn);
    let next = notes
        .iter()
        .find(|i| i.staffn == b && i.rect.left > a.right + 6.0);
    let next = next.unwrap().rect;
    arrow(
        &mut editor,
        (next.left - 2.0, a.top - 9.0),
        (next.left - 2.0, a.top - 9.0),
    );
    let caret = editor.caret().unwrap();
    assert!(
        caret.left < next.left && caret.left > a.left,
        "{caret:?} {a:?} {next:?}"
    );
    assert!(caret.bottom - caret.top > 20.0);
}

/// Dynamics and the like can't be copied without what they are attached to, and music
/// for several staves asks first if there are not enough below.
#[test]
fn what_cant_be_copied_or_pasted_says_so() {
    let samples = samples();
    let (_, score) = samples
        .iter()
        .find(|(n, _)| n == "17_capital_regiment_march")
        .unwrap();
    let mark = select::items(score, None)
        .into_iter()
        .find(|i| matches!(i.what, Selected::Mark(_)));
    let only = clipboard::copy(score, &[mark.unwrap().what]);
    assert_eq!(only.err(), Some(EditError::NothingToCopy));
    let clip = clipboard::copy(score, &in_measure(score, measures(score)[1], (1, 3))).unwrap();
    let last = count_staves(score) as i8;
    let before = end_meas_search(score, measures(score)[2]);
    let error = paste(score, &clip, before, last).err();
    assert_eq!(error, Some(EditError::StavesDontFit { clip: 3, below: 1 }));
    let mut new = score.clone();
    let (first, end) = clipboard::paste(&mut new, &clip, before, last, true).unwrap();
    let after = new.get(end).unwrap().header.right;
    let staves: Vec<i8> = music(&new, first, after).iter().map(|n| n.0).collect();
    assert_eq!(staves.iter().min(), Some(&(last - 2)));
    assert_eq!(staves.iter().max(), Some(&last));
}

/// Copying several measures copies the barlines between them, and those are new ones.
#[test]
fn barlines_are_copied_too() {
    for (name, mut score) in samples() {
        // In one file, a measure number is out of date.
        super::barlines::number_measures(&mut score, None);
        let all = measures(&score);
        let numbers = |score: &InterpretedScore| {
            let last = *measures(score).last().unwrap();
            score.measures[&score.get(last).unwrap().header.first_sub_obj][0].measure_num
        };
        let Some(&[a, b, c]) = all.windows(3).find(|w| {
            w[1..]
                .iter()
                .all(|&m| !super::barlines::starts_system(&score, m))
                && !in_measure(&score, w[0], (1, 99)).is_empty()
                && !in_measure(&score, w[1], (1, 99)).is_empty()
        }) else {
            continue;
        };
        let mut chosen = in_measure(&score, a, (1, 99));
        chosen.extend(in_measure(&score, b, (1, 99)));
        let clip = clipboard::copy(&score, &chosen).unwrap();
        let Ok((new, _)) = paste(&score, &clip, score.get(c).unwrap().header.right, 1) else {
            continue;
        };
        assert_eq!(measures(&new).len(), all.len() + 1, "{name}");
        assert_eq!(numbers(&new), numbers(&score) + 1, "{name}");
        assert!(faults(&new).len() <= faults(&score).len(), "{name}");
    }
}
