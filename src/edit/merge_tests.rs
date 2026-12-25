//! Double Selection and Paste Merge, on the sample scores.

use super::clipboard;
use super::clipboard_tests::{faults, in_measure};
use super::merge::{double, merge};
use super::pitches_tests::opened;
use super::sign_tests::contradictions;
use super::{place, remove_all, EditError, EditSession, NoteRef};
use crate::accidentals::effective_acc;
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::time_stamps::{end_meas_search, measure_of, object_times};

/// When each note on a staff in a measure is, what it is, and how long.
fn music(score: &InterpretedScore, measure: Link, staffn: i8) -> Vec<(i32, i16, u8, i8, u8, bool)> {
    let (times, _) = object_times(score, measure);
    let mut all = Vec::new();
    for (link, time) in times {
        for n in place::notes_of(score, link) {
            if n.header.staffn == staffn {
                let acc = if n.rest {
                    0
                } else {
                    effective_acc(score, link, n)
                };
                // A tied note has the pitch of the one before.
                let acc = if n.tied_l { 0 } else { acc };
                let pitch = if n.rest { 0 } else { n.yqpit as i16 };
                all.push((time, pitch, acc, n.header.sub_type, n.ndots, n.beamed));
            }
        }
    }
    all.sort();
    all
}

/// What is on a staff now, without the accidentals of notes that were tied to something that
/// was not copied.
fn same(
    new: &InterpretedScore,
    bar: Link,
    into: i8,
    old: &InterpretedScore,
    from: i8,
) -> Vec<(i32, i16, u8, i8, u8, bool)> {
    let mut all = music(new, bar, into);
    for (a, b) in all.iter_mut().zip(music(old, bar, from)) {
        if b.2 == 0 {
            a.2 = 0;
        }
    }
    all
}

/// Some measures of a score, with one staff cleared, and what is on another.
pub(super) fn cases() -> Vec<(String, InterpretedScore, Link, i8, i8)> {
    let mut found = Vec::new();
    for (name, score) in opened() {
        let staves = crate::draw::helpers::count_staves(&score) as i8;
        if staves < 2 {
            continue;
        }
        let bars = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)));
        let bars: Vec<Link> = bars.map(|o| o.index).collect();
        for (i, &bar) in bars.iter().enumerate().step_by(bars.len() / 6 + 1) {
            let from = i as i8 % staves + 1;
            let into = from % staves + 1;
            let mut session = EditSession::new(score.clone());
            let there = in_measure(&score, bar, (into, into));
            let cleared = session.change(|s| remove_all(s, there.clone()));
            let score = session.score().clone();
            let there = score.walk().any(|o| o.index == bar);
            let left = there && music(&score, bar, into).is_empty();
            if cleared.is_ok() && left && !music(&score, bar, from).is_empty() {
                found.push((
                    format!("{name} bar {i}, {from} to {into}"),
                    score,
                    bar,
                    from,
                    into,
                ));
            }
        }
    }
    found
}

fn check(what: &str, before: &InterpretedScore, after: &InterpretedScore, new: &[NoteRef]) {
    let (old, now) = (faults(before), faults(after));
    assert!(now.len() <= old.len(), "{what}: {now:?}");
    let (old, now) = (contradictions(before), contradictions(after));
    assert!(
        now.len() <= old.len() + new.len().min(2 * old.len()),
        "{what}: {now:?}"
    );
}

#[test]
fn doubled_notes_are_the_same_on_the_other_staff() {
    let mut done = 0;
    for (what, score, bar, from, into) in cases() {
        let clip = clipboard::copy(&score, &in_measure(&score, bar, (from, from))).unwrap();
        let mut new = score.clone();
        let made = match double(&mut new, &clip, into - from) {
            Ok(made) => made,
            // A voice of the part may be there, on another staff.
            Err(EditError::MergeConflict(_) | EditError::CrossPart) => continue,
            Err(e) => panic!("{what}: {e:?}"),
        };
        done += 1;
        check(&what, &score, &new, &made);
        assert_eq!(
            same(&new, bar, into, &score, from),
            music(&score, bar, from),
            "{what}"
        );
        assert_eq!(music(&new, bar, from), music(&score, bar, from), "{what}");
    }
    assert!(done > 40, "{done}");
}

#[test]
fn merged_notes_go_where_they_are_in_time() {
    let mut done = 0;
    let mut made_new = 0;
    for (what, score, bar, from, into) in cases() {
        let there = in_measure(&score, bar, (from, from));
        let clip = clipboard::copy(&score, &there).unwrap();
        // With the staff they come from cleared too, there are fewer syncs to go to.
        let mut session = EditSession::new(score.clone());
        let end = end_meas_search(&score, bar);
        if session.change(|s| remove_all(s, there.clone())).is_err() {
            continue;
        }
        let score_before = session.score().clone();
        let Some(first) = score_before.get(bar).map(|o| o.header.right) else {
            continue;
        };
        let was = music(&score, bar, from)[0].0;
        if was != 0 || measure_of(&score_before, first) != Some(bar) && first != end {
            continue;
        }
        let mut new = score_before.clone();
        let syncs = |s: &InterpretedScore| {
            s.walk()
                .filter(|o| matches!(o.data, ObjData::Sync(_)))
                .count()
        };
        let made = match merge(&mut new, &clip, first, into, false) {
            Ok(made) => made,
            Err(EditError::MergeConflict(_) | EditError::CrossPart | EditError::NothingToCopy) => {
                continue
            }
            Err(e) => panic!("{what}: {e:?}"),
        };
        done += 1;
        made_new += syncs(&new) - syncs(&score_before);
        check(&what, &score_before, &new, &made);
        assert_eq!(
            same(&new, bar, into, &score, from),
            music(&score, bar, from),
            "{what}"
        );
    }
    assert!(done > 30 && made_new > 30, "{done} {made_new}");
}
