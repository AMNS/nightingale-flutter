//! Transposing and respelling the sample scores, and their redundant accidentals.

use super::clipboard_tests::faults;
use super::pitches::{add_redundant, change_pitches, delete_redundant, out_of_range, Change};
use super::sign_tests::{samples, some_samples};
use super::{EditSession, NoteRef};
use crate::accidentals::effective_acc;
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::test_scores::least;
use std::collections::HashSet;

pub(super) fn all_notes(score: &InterpretedScore) -> Vec<NoteRef> {
    let mut all = Vec::new();
    for o in score.walk() {
        let notes = match o.data {
            ObjData::Sync(_) => score.notes.get(&o.header.first_sub_obj),
            ObjData::GrSync(_) => score.grnotes.get(&o.header.first_sub_obj),
            _ => None,
        };
        let sync = o.index;
        all.extend((0..notes.map_or(0, |v| v.len())).map(|index| NoteRef { sync, index }));
    }
    all
}

/// Of each note: where it is, its MIDI number, position, and the accidental in effect, but
/// for tied notes, which can have it from the measure before.
pub(super) type Sounding = (Link, usize, u8, i8, Option<u8>);

pub(super) fn sounding(score: &InterpretedScore) -> Vec<Sounding> {
    let mut all = Vec::new();
    for o in score.walk() {
        let notes = match o.data {
            ObjData::Sync(_) => score.notes.get(&o.header.first_sub_obj),
            ObjData::GrSync(_) => score.grnotes.get(&o.header.first_sub_obj),
            _ => None,
        };
        for (i, n) in notes.into_iter().flatten().enumerate() {
            if !n.rest {
                let acc = (!n.tied_l).then(|| effective_acc(score, o.index, n));
                all.push((o.index, i, n.note_num, n.yqpit, acc));
            }
        }
    }
    all
}

pub(super) fn opened() -> impl Iterator<Item = (String, InterpretedScore)> {
    let all = samples().into_iter();
    all.map(|(name, score)| (name, EditSession::new(score).score().clone()))
}

/// Those for tests that take long
pub(super) fn some_opened() -> impl Iterator<Item = (String, InterpretedScore)> {
    let all = some_samples().into_iter();
    all.map(|(name, score)| (name, EditSession::new(score).score().clone()))
}

const UP_A_THIRD: Change = Change::Chromatic {
    octaves: 0,
    steps: 2,
    semitones: 4,
};
const DOWN_A_THIRD: Change = Change::Chromatic {
    octaves: 0,
    steps: -2,
    semitones: -4,
};

#[test]
fn transposing_up_and_down_again_changes_nothing() {
    for (name, score) in some_opened() {
        let notes = all_notes(&score);
        let is_drum = |sync: Link, index: usize| {
            let note = &super::place::notes_of(&score, sync)[index];
            crate::drums::is_kit(&score, sync, note.header.staffn)
        };
        let mut new = score.clone();
        let odd = change_pitches(&mut new, &notes, &[], UP_A_THIRD, true).unwrap();
        assert!(faults(&new).len() <= faults(&score).len(), "{name}");
        let (before, up) = (sounding(&score), sounding(&new));
        for (a, b) in before.iter().zip(&up) {
            if is_drum(a.0, a.1) {
                assert_eq!(a, b, "{name}");
                continue;
            }
            assert_eq!((a.0, a.1, a.2 + 4), (b.0, b.1, b.2), "{name}");
            if odd.notes == 0 {
                assert_eq!(a.3 - 4, b.3, "{name}: L{}", a.0);
            }
        }
        if odd.notes > 0 {
            println!("{name}: {odd:?}");
            continue;
        }
        let again = change_pitches(&mut new, &notes, &[], DOWN_A_THIRD, true).unwrap();
        assert_eq!(again.notes, 0, "{name}");
        let back = sounding(&new);
        let other = before.iter().zip(&back).find(|(a, b)| a != b);
        assert_eq!(other, None, "{name}");
        new.heaps_raw = None;
        NglWriter::new().write_to_bytes(&new).unwrap();
    }
}

#[test]
fn transposing_some_notes_leaves_the_others() {
    let mut tried = 0;
    for (name, score) in some_opened() {
        let notes = all_notes(&score);
        // Every third chord, so that accidentals matter to what is in between
        let mut chords: Vec<Link> = notes.iter().map(|n| n.sync).collect();
        chords.dedup();
        let chords: HashSet<Link> = chords.into_iter().step_by(3).collect();
        let some: Vec<NoteRef> = notes
            .into_iter()
            .filter(|n| chords.contains(&n.sync))
            .collect();
        for change in [
            UP_A_THIRD,
            Change::Diatonic {
                octaves: 0,
                steps: 1,
            },
            Change::Respell,
        ] {
            let mut new = score.clone();
            change_pitches(&mut new, &some, &[], change, true).unwrap();
            let changed = |s: &Sounding| {
                some.contains(&NoteRef {
                    sync: s.0,
                    index: s.1,
                })
            };
            for (a, b) in sounding(&score).iter().zip(&sounding(&new)) {
                if changed(a) {
                    tried += 1;
                    if change == Change::Respell {
                        assert_eq!(a.2, b.2, "{name}");
                    }
                } else {
                    assert_eq!(a, b, "{name}, {change:?}");
                }
            }
        }
    }
    assert!(tried > least(10_000), "{tried}");
}

/// MIDI numbers of notes as they are written, to see whether they agree with the ones they
/// have.
pub(super) fn disagreeing(score: &InterpretedScore) -> usize {
    let mut n = 0;
    for (sync, i, num, yqpit, acc) in sounding(score) {
        let Some(acc) = acc else { continue };
        let grace = super::grace::is_grace(score, sync);
        let key = super::grace::key_of(score, sync);
        let all = if grace { &score.grnotes } else { &score.notes };
        let staffn = all[&key][i].header.staffn;
        let octave = super::notes::ottava_offset(score, sync, staffn);
        let pos = octave - crate::pitch_utils::qd2half_ln(yqpit);
        n += (crate::pitch_utils::pitch_to_midi(pos, acc) != num as i16) as usize;
    }
    n
}

#[test]
fn notes_sound_as_they_are_written_after_a_change() {
    for (name, score) in some_opened() {
        let had = disagreeing(&score);
        let notes = all_notes(&score);
        for change in [
            UP_A_THIRD,
            Change::Diatonic {
                octaves: -1,
                steps: -3,
            },
            Change::Respell,
        ] {
            let mut new = score.clone();
            if change_pitches(&mut new, &notes, &[], change, true).is_err() {
                continue;
            }
            assert!(
                disagreeing(&new) <= had,
                "{name}, {change:?}: {} {had}",
                disagreeing(&new)
            );
        }
    }
}

#[test]
fn redundant_accidentals_come_and_go() {
    let (mut added, mut deleted) = (0, 0);
    let count = |score: &InterpretedScore| {
        let notes = score.notes.values().chain(score.grnotes.values());
        notes.flatten().filter(|n| n.accident != 0).count()
    };
    for (name, score) in some_opened() {
        let notes = all_notes(&score);
        let before = sounding(&score);
        let mut new = score.clone();
        delete_redundant(&mut new, &notes, false);
        assert!(sounding(&new) == before, "{name}");
        let least = count(&new);
        deleted += count(&score) - least;
        add_redundant(&mut new, &notes, true);
        added += count(&new) - least;
        let missing = new.walk().any(|o| {
            matches!(o.data, ObjData::Sync(_))
                && new.notes[&o.header.first_sub_obj]
                    .iter()
                    .any(|n| !n.rest && n.accident == 0)
        });
        assert!(!missing, "{name}");
        assert!(sounding(&new) == before, "{name}");
        delete_redundant(&mut new, &notes, false);
        assert!(sounding(&new) == before, "{name}");
        add_redundant(&mut new, &notes, false);
        assert!(sounding(&new) == before, "{name}");
        delete_redundant(&mut new, &notes, false);
        assert_eq!(count(&new), least, "{name}");
        println!("{name}: {} out of range", out_of_range(&score).len());
    }
    println!("{added} {deleted}");
    assert!(
        added > least(10_000) && deleted > least(10),
        "{added} {deleted}"
    );
}
