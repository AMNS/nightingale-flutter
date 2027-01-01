//! Artificial harmonics as they are written for bowed strings: the note that is stopped, and above it in
//! its chord a diamond where the string is touched. What sounds is one note, far above both.
//!
//! The stopped note has `MOD_ARTIFICIAL`, and the diamond is an ordinary note but for its head. Where
//! there is tablature they are written with letters and frets instead.

use super::clipboard::notes_mut;
use super::notes::pitch_at;
use super::place::notes_of;
use super::{add_note_to_sync, marks, note_at, remove_note, EditError, NewNote, NoteRef};
use crate::basic_types::NILINK;
use crate::context::get_context_at;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, HeadShape};
use crate::ornaments::{is_artificial, MOD_ARTIFICIAL};
use crate::pitch_utils::clef_middle_c_half_ln;

/// A perfect fourth: three steps, and five semitones
const STEPS: i16 = 3;
const SEMITONES: i16 = 5;

/// Whether they are written with diamonds on a staff
pub(crate) fn has_diamonds(score: &InterpretedScore, staffn: i8) -> bool {
    crate::follow::tab_for(score, staffn).is_none()
}

fn is_diamond(n: &ANote) -> bool {
    let shapes = [HeadShape::HarmonicShape, HeadShape::DiamondHShape];
    !n.rest && shapes.iter().any(|s| *s as u8 == n.head_shape)
}

fn is_stopped(score: &InterpretedScore, n: &ANote) -> bool {
    let mods = score.modnrs.get(&n.first_mod);
    let mut mods = mods.filter(|_| n.first_mod != NILINK).into_iter().flatten();
    !n.rest && mods.any(|m| is_artificial(m.mod_code))
}

/// Where the string is touched for a note that has an artificial harmonic: the nearest diamond above it
/// in its chord
pub(crate) fn touched_note(score: &InterpretedScore, stopped: NoteRef) -> Option<NoteRef> {
    let all = notes_of(score, stopped.sync);
    let own = all.get(stopped.index).filter(|n| is_stopped(score, n))?;
    let above = all
        .iter()
        .enumerate()
        .filter(|(_, n)| is_diamond(n) && n.voice == own.voice && n.note_num > own.note_num);
    let (index, _) = above.min_by_key(|(_, n)| n.note_num)?;
    let is_there = has_diamonds(score, own.header.staffn);
    is_there.then_some(NoteRef { index, ..stopped })
}

/// Whether a note only says where a string is touched, and so isn't heard
pub(crate) fn is_touch(score: &InterpretedScore, at: NoteRef) -> bool {
    let all = notes_of(score, at.sync);
    all.get(at.index).is_some_and(is_diamond)
        && (0..all.len()).any(|index| touched_note(score, NoteRef { index, ..at }) == Some(at))
}

/// Write these notes as artificial harmonics that are touched a fourth above, or as ordinary ones if
/// they all are harmonics.
pub(crate) fn toggle(score: &mut InterpretedScore, notes: &[NoteRef]) -> Result<(), EditError> {
    let notes: Vec<NoteRef> = notes
        .iter()
        .copied()
        .filter(|n| !is_touch(score, *n))
        .collect();
    let mut notes = notes;
    notes.sort_by_key(|n| (n.sync, n.index));
    let all_are = notes.iter().all(|n| touched_note(score, *n).is_some());
    // Diamonds come after the other notes of a chord, so that these keep their places until they go.
    for &at in notes.iter().rev() {
        let diamond = touched_note(score, at);
        let has_sign = note_at(score, at).is_ok_and(|n| is_stopped(score, n));
        match (all_are, diamond) {
            (true, Some(diamond)) => {
                remove_sign(score, at)?;
                remove_note(score, diamond)?;
            }
            (false, None) => {
                if !has_sign {
                    marks::add_with_data(score, at, MOD_ARTIFICIAL, SEMITONES as i8)?;
                }
                add_diamond(score, at)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn remove_sign(score: &mut InterpretedScore, at: NoteRef) -> Result<(), EditError> {
    let first = note_at(score, at)?.first_mod;
    let mut mods = score.modnrs.get(&first).into_iter().flatten();
    match mods.position(|m| is_artificial(m.mod_code)) {
        Some(index) => marks::remove_modifier(score, at, index),
        None => Ok(()),
    }
}

/// Add the diamond a fourth above a note, with the accidental that it needs.
fn add_diamond(score: &mut InterpretedScore, at: NoteRef) -> Result<(), EditError> {
    let own = note_at(score, at)?.clone();
    let ctx = get_context_at(score, at.sync, own.header.staffn);
    let from_top = own.yqpit as i16 / 2 + clef_middle_c_half_ln(ctx.clef_type as u8);
    let mut new = NewNote {
        staffn: own.header.staffn,
        voice: own.voice,
        half_ln: from_top - STEPS,
        accident: 0,
        l_dur: own.header.sub_type,
        ndots: own.ndots,
        rest: false,
    };
    let wanted = own.note_num as i16 + SEMITONES;
    let mut all = (0..=5)
        .filter(|&accident| pitch_at(score, at.sync, true, &NewNote { accident, ..new }) == wanted);
    new.accident = all.next().unwrap_or(0);
    let made = add_note_to_sync(score, at.sync, new)?;
    if let Some(n) = notes_mut(score, made.sync).and_then(|n| n.get_mut(made.index)) {
        n.head_shape = HeadShape::HarmonicShape as u8;
    }
    Ok(())
}

/// After a change from `old`, a note whose diamond was taken away is no harmonic any more.
pub(super) fn settle(old: &InterpretedScore, new: &mut InterpretedScore) {
    if !old
        .modnrs
        .values()
        .flatten()
        .any(|m| is_artificial(m.mod_code))
    {
        return;
    }
    let mut gone = Vec::new();
    for o in old.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
        for (index, n) in notes_of(old, o.index).iter().enumerate() {
            if touched_note(
                old,
                NoteRef {
                    sync: o.index,
                    index,
                },
            )
            .is_none()
            {
                continue;
            }
            // It can have moved itself, or others of its chord can be gone.
            let all = notes_of(new, o.index);
            let as_many = all.len() == notes_of(old, o.index).len();
            let is_it = |(i, m): (usize, &ANote)| match as_many {
                true => i == index,
                false => (m.voice, m.yqpit, m.note_num) == (n.voice, n.yqpit, n.note_num),
            };
            let now = all.iter().enumerate().position(is_it);
            let now = now.map(|index| NoteRef {
                sync: o.index,
                index,
            });
            let is_bare = |at: &NoteRef| {
                let staffn = note_at(new, *at).map_or(0, |n| n.header.staffn);
                touched_note(new, *at).is_none() && has_diamonds(new, staffn)
            };
            gone.extend(now.filter(is_bare));
        }
    }
    for at in gone {
        let _ = remove_sign(new, at);
    }
}

#[cfg(test)]
#[path = "harmonic_tests.rs"]
mod tests;
