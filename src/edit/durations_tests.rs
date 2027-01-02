//! Setting durations and removing gaps in the sample scores.

use super::clipboard_tests::faults;
use super::durations::{by_voice, notes_of, remove_gaps, set, ByVoice, NewDuration, SetDuration};
use super::pitches_tests::{all_notes, opened, some_opened};
use super::sign_tests::read;
use super::spans::{main_note, voice_notes};
use super::EditError;
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::test_scores::least;
use crate::time_stamps::{calc_note_l_dur, measure_of, object_times};

/// Of each note of a voice: its measure, when it begins there, how long it is, and the MIDI
/// number of the lowest of a chord.
fn heard(score: &InterpretedScore, voice: i8) -> Vec<(Link, i32, i32, u8)> {
    let mut all = Vec::new();
    for o in score.walk() {
        let ObjData::Measure(_) = o.data else {
            continue;
        };
        for (sync, time) in object_times(score, o.index).0 {
            if let Some(n) = main_note(score, sync, voice) {
                let chord = voice_notes(score, sync, voice).into_iter();
                let lowest = chord.map(|n| n.note_num).min().unwrap_or(0);
                all.push((o.index, time, calc_note_l_dur(score, n, sync), lowest));
            }
        }
    }
    all
}

/// Notes that begin after the one before them ends.
fn gaps(score: &InterpretedScore, voice: i8) -> usize {
    let all = heard(score, voice);
    let gap = |w: &[(Link, i32, i32, u8)]| w[0].0 == w[1].0 && w[1].1 > w[0].1 + w[0].2 + 3;
    all.windows(2).filter(|w| gap(w)).count()
}

fn check(name: &str, old: &InterpretedScore, new: &mut InterpretedScore) {
    new.heaps_raw = None;
    let wrong = faults(new);
    assert!(wrong.len() <= faults(old).len(), "{name}: {wrong:?}");
    let saved = read(&NglWriter::new().write_to_bytes(new).unwrap());
    assert_eq!(all_notes(&saved).len(), all_notes(old).len(), "{name}");
}

const HOW: SetDuration = SetDuration {
    written: Some(NewDuration::Halve),
    compact: true,
    played: Some(95),
};

#[test]
fn halving_one_voice_leaves_the_others_and_no_gaps() {
    let (mut tried, mut refused) = (0, 0);
    for (name, score) in opened() {
        let voices = by_voice(&score, &all_notes(&score));
        for (&voice, syncs) in voices.iter().take(3) {
            let name = format!("{name}, voice {voice}");
            let some = &syncs[syncs.len() / 3..syncs.len() / 3 + syncs.len().min(12) / 2];
            if some.is_empty() {
                continue;
            }
            let chosen = ByVoice::from([(voice, some.to_vec())]);
            let mut new = score.clone();
            let after = match set(&mut new, chosen, &HOW) {
                Ok(after) => after,
                Err(EditError::PartOfTuplet | EditError::ShortestAlready) => {
                    refused += 1;
                    continue;
                }
                Err(e) => panic!("{name}: {e:?}"),
            };
            tried += 1;
            check(&name, &score, &mut new);
            assert_eq!(after[&voice].len(), some.len(), "{name}");
            assert!(!notes_of(&new, &after).is_empty(), "{name}");
            // Each is half as long, and begins when the one before ends.
            let length = |score: &InterpretedScore, sync: Link| {
                let n = main_note(score, sync, voice).unwrap();
                (n.header.sub_type > 0).then(|| calc_note_l_dur(score, n, sync))
            };
            for (&a, &b) in some.iter().zip(&after[&voice]) {
                if let (Some(a), Some(b)) = (length(&score, a), length(&new, b)) {
                    assert!((a - 2 * b).abs() <= 2, "{name}: {a} {b}");
                }
            }
            let time = |sync: Link| {
                let times = object_times(&new, measure_of(&new, sync).unwrap()).0;
                times.into_iter().find(|t| t.0 == sync).unwrap().1
            };
            for w in after[&voice].windows(2) {
                if measure_of(&new, w[0]) == measure_of(&new, w[1]) {
                    let n = main_note(&new, w[0], voice).unwrap();
                    let end = time(w[0]) + calc_note_l_dur(&new, n, w[0]);
                    assert!(time(w[1]) <= end + 3, "{name}: L{} {end}", w[1]);
                }
            }
            for (&other, _) in voices.iter().filter(|(&v, _)| v != voice) {
                let notes = |s: &InterpretedScore| -> Vec<(Link, i32, u8)> {
                    let all = heard(s, other).into_iter();
                    all.map(|n| (n.0, n.2, n.3)).collect()
                };
                assert!(notes(&new) == notes(&score), "{name}: voice {other}");
            }
        }
    }
    println!("{tried} {refused}");
    assert!(tried > 60, "{tried} {refused}");
}

#[test]
fn halving_everything_and_doubling_it_again_changes_nothing() {
    let mut tried = 0;
    for (name, score) in some_opened() {
        let voices = by_voice(&score, &all_notes(&score));
        let mut new = score.clone();
        let Ok(halved) = set(&mut new, voices.clone(), &HOW) else {
            continue;
        };
        check(&name, &score, &mut new);
        let double = SetDuration {
            written: Some(NewDuration::Double),
            ..HOW
        };
        set(&mut new, halved, &double).unwrap();
        check(&name, &score, &mut new);
        for &voice in voices.keys() {
            let (a, b) = (heard(&score, voice), heard(&new, voice));
            let other = a.iter().zip(&b).find(|(a, b)| (a.2, a.3) != (b.2, b.3));
            assert_eq!(other, None, "{name}, voice {voice}");
        }
        tried += 1;
    }
    println!("{tried}");
    assert!(tried > least(20), "{tried}");
}

#[test]
fn removing_gaps_leaves_none() {
    let mut found = 0;
    for (name, score) in opened() {
        let voices = by_voice(&score, &all_notes(&score));
        let had: usize = voices.keys().map(|&v| gaps(&score, v)).sum();
        let mut new = score.clone();
        remove_gaps(&mut new, &voices);
        check(&name, &score, &mut new);
        let left: Vec<(i8, usize)> = voices.keys().map(|&v| (v, gaps(&new, v))).collect();
        let left: Vec<(i8, usize)> = left.into_iter().filter(|l| l.1 > 0).collect();
        println!("{name}: {had}, left {left:?}");
        assert!(left.is_empty(), "{name}: {left:?} of {had}");
        found += had;
    }
    assert!(found > 0);
}

#[test]
fn tuplets_are_halved_whole_or_not_at_all() {
    let (mut part, mut whole) = (0, 0);
    for (name, score) in some_opened() {
        for o in score.walk() {
            let ObjData::Tuplet(t) = &o.data else {
                continue;
            };
            let syncs = super::spans::members(&score, o.index);
            let to = SetDuration {
                written: Some(NewDuration::To(4, 0)),
                ..HOW
            };
            let all = ByVoice::from([(t.voice, syncs.clone())]);
            let first = ByVoice::from([(t.voice, syncs[..1].to_vec())]);
            let mut new = score.clone();
            set(&mut new, first, &to).unwrap();
            check(&name, &score, &mut new);
            let note = &main_note(&new, syncs[0], t.voice).unwrap();
            assert!(note.in_tuplet && note.header.sub_type == 4, "{name}");
            let some = ByVoice::from([(t.voice, syncs[1..].to_vec())]);
            let result = set(&mut score.clone(), some, &HOW);
            assert_eq!(result, Err(EditError::PartOfTuplet), "{name}");
            part += 1;
            let mut new = score.clone();
            if set(&mut new, all, &HOW).is_ok() {
                check(&name, &score, &mut new);
                whole += 1;
            }
        }
    }
    println!("{part} {whole}");
    assert!(part > 10 && whole > 5, "{part} {whole}");
}

/// Notes that move to the other side of a clef keep their pitches in the clef there.
#[test]
fn notes_that_cross_a_clef_when_gaps_go() {
    use super::change_tests;
    use super::sign_tests::contradictions;
    use super::signs::{insert_clef, SignPlace};
    use crate::time_stamps::measure_of;
    let mut crossed = 0;
    for (name, e) in super::view_tests::some_editors() {
        if !contradictions(e.score()).is_empty() {
            continue;
        }
        for at in change_tests::notes(&e).into_iter().step_by(7).take(20) {
            let mut score = e.score().clone();
            let note = super::note_at(&score, at).unwrap().clone();
            let clef = if note.header.staffn % 2 == 0 { 3 } else { 10 };
            if insert_clef(
                &mut score,
                SignPlace::Before(at.sync),
                note.header.staffn,
                clef,
            )
            .is_err()
                || !contradictions(&score).is_empty()
            {
                continue;
            }
            // A gap before it, from the note before being shorter
            let earlier = change_tests::notes(&e).into_iter().filter(|n| {
                let same = super::note_at(&score, *n).is_ok_and(|n| n.voice == note.voice);
                same && measure_of(&score, n.sync) == measure_of(&score, at.sync)
            });
            let Some(earlier) = earlier.take_while(|n| *n != at).last() else {
                continue;
            };
            let shorter = SetDuration {
                written: Some(NewDuration::Halve),
                compact: false,
                played: None,
            };
            let voices = by_voice(&score, &[earlier]);
            if set(&mut score, voices, &shorter).is_err() {
                continue;
            }
            let voices = by_voice(&score, &[at]);
            if remove_gaps(&mut score, &voices) {
                let wrong = contradictions(&score);
                assert!(wrong.is_empty(), "{name} {at:?}: {:?}", &wrong[..1]);
                crossed += 1;
            }
        }
    }
    assert!(crossed > 5, "{crossed}");
}
