//! Drums: which is written where, and what one sounds like that is entered or moved there.
//!
//! In OG, a note with a percussion clef has the pitch that it would have with a treble clef, and
//! that is what it still has on any MIDI channel but 10. On that one, a note number is not a pitch
//! but a drum. There the drum of a new note is that of another in the part that is at the same
//! place and has the same head, so that a score can have its own kit, or else what is usually
//! written there. Notes that nobody moves keep what they have.

use crate::basic_types::Link;
use crate::context::get_context_at;
use crate::defs::PERC_CLEF;
use crate::edit::clipboard::part_of;
use crate::edit::{place, NoteRef};
use crate::ngl::interpret::InterpretedScore;
use crate::obj_types::HeadShape;

/// Where drums of General MIDI are written: the step and octave as with a treble clef, and what the
/// head looks like
const DRUMS: [(u8, char, i8, &str); 28] = [
    (36, 'F', 4, "normal"),
    (35, 'E', 4, "normal"),
    (38, 'C', 5, "normal"),
    (40, 'C', 5, "normal"),
    (91, 'C', 5, "normal"),
    (37, 'C', 5, "x"),
    (41, 'G', 4, "normal"),
    (43, 'A', 4, "normal"),
    (45, 'B', 4, "normal"),
    (47, 'D', 5, "normal"),
    (48, 'D', 5, "normal"),
    (50, 'E', 5, "normal"),
    (44, 'D', 4, "x"),
    (42, 'G', 5, "x"),
    (46, 'G', 5, "x"),
    (92, 'G', 5, "x"),
    (49, 'A', 5, "x"),
    (52, 'A', 5, "x"),
    (55, 'A', 5, "x"),
    (57, 'A', 5, "x"),
    (51, 'F', 5, "x"),
    (59, 'F', 5, "x"),
    (93, 'F', 5, "x"),
    (53, 'F', 5, "diamond"),
    (54, 'E', 5, "x"),
    (56, 'E', 5, "diamond"),
    (39, 'B', 4, "x"),
    (75, 'B', 4, "diamond"),
];

pub(crate) fn drum(key: u8) -> (char, i8, Option<&'static str>) {
    let known = DRUMS.iter().find(|d| d.0 == key);
    let (_, step, octave, head) = known.unwrap_or(&(0, 'B', 4, "normal"));
    (*step, *octave, (*head != "normal").then_some(head))
}

/// On which line a drum is, from the highest and in half spaces, and what its head looks like
pub(crate) fn drum_place(key: u8) -> (i32, &'static str) {
    let (step, octave, head) = drum(key);
    let above = "CDEFGAB".find(step).unwrap_or(0) as i32 + 7 * (octave as i32 - 5);
    (3 - above, head.unwrap_or("normal"))
}

/// The drum that is written at a place, or the nearest one there is
pub(crate) fn drum_at(step: char, octave: i8, head: &str) -> u8 {
    let place =
        |step: char, octave: i8| "CDEFGAB".find(step).unwrap_or(0) as i32 + 7 * octave as i32;
    let far = |d: &(u8, char, i8, &str)| {
        let far = (place(d.1, d.2) - place(step, octave)).abs();
        2 * far + (d.3 != head) as i32 * 3
    };
    DRUMS.iter().min_by_key(|d| far(d)).map_or(38, |d| d.0)
}

/// Whether notes on a staff are drums: at an object, it has a percussion clef, and its part has
/// the MIDI channel for them.
pub(crate) fn is_kit(score: &InterpretedScore, at: Link, staffn: i8) -> bool {
    let part = score.part_infos.get(part_of(score, staffn));
    part.is_some_and(|p| p.channel == 10)
        && get_context_at(score, at, staffn).clef_type as u8 == PERC_CLEF
}

/// Which drum is written at a place, in quarter-spaces below middle C as with a treble clef, with
/// a kind of head
pub(crate) fn usual(yqpit: i8, head: u8) -> u8 {
    let up = -(yqpit as i32).div_euclid(2);
    let step = b"CDEFGAB"[up.rem_euclid(7) as usize] as char;
    let head = match crate::noteheads::like(head) {
        h if h == HeadShape::XShape as u8 => "x",
        h if h == HeadShape::HarmonicShape as u8 => "diamond",
        h if h == HeadShape::DiamondHShape as u8 => "diamond",
        h if h == HeadShape::DiamondFShape as u8 => "diamond",
        _ => "normal",
    };
    drum_at(step, 4 + up.div_euclid(7) as i8, head)
}

/// The pitch that a note has where a drum is written, and its head
pub(crate) fn place_and_head(key: u8) -> (u8, u8) {
    let (step, octave, head) = drum(key);
    let semitones = [0, 2, 4, 5, 7, 9, 11];
    let step = semitones["CDEFGAB".find(step).unwrap_or(0)];
    let head = match head {
        Some("x") => HeadShape::XShape,
        Some("diamond") => HeadShape::DiamondHShape,
        _ => HeadShape::NormalVis,
    };
    (12 * (octave as u8 + 1) + step, head as u8)
}

/// Say which drums the notes are that a MIDI file had.
pub(crate) fn name(score: &mut InterpretedScore, drums: &crate::midi::import::Drums) {
    for (key, time) in crate::edit::notes::times_of(score) {
        for n in score.notes.get_mut(&key).into_iter().flatten() {
            if let Some(drum) = drums.get(&(time, n.header.staffn, n.note_num)) {
                n.note_num = *drum;
            }
        }
    }
}

/// The drum that a note is, by its staff, `yqpit` and head. It is at the object `at`, or will be:
/// `there` is itself, if it is in the score. `None` if it is no drum.
pub(crate) fn drum_of(
    score: &InterpretedScore,
    at: Link,
    (staffn, yqpit, head): (i8, i8, u8),
    there: Option<NoteRef>,
) -> Option<u8> {
    if !is_kit(score, at, staffn) {
        return None;
    }
    let part = part_of(score, staffn);
    for o in score.walk() {
        for (index, n) in place::notes_of(score, o.index).iter().enumerate() {
            let is_like = !n.rest && (n.yqpit, n.head_shape) == (yqpit, head);
            let itself = there.is_some_and(|t| (t.sync, t.index) == (o.index, index));
            let staffn = n.header.staffn;
            if is_like
                && !itself
                && part_of(score, staffn) == part
                && is_kit(score, o.index, staffn)
            {
                return Some(n.note_num);
            }
        }
    }
    Some(usual(yqpit, head))
}

/// Give notes the sounds of the drums where they are now, if they are drums.
pub(crate) fn settle(score: &mut InterpretedScore, notes: &[NoteRef]) {
    for at in notes {
        let note = place::notes_of(score, at.sync).get(at.index);
        let what = note.filter(|n| !n.rest);
        let what = what.map(|n| (n.header.staffn, n.yqpit, n.head_shape));
        let Some(drum) = what.and_then(|n| drum_of(score, at.sync, n, Some(*at))) else {
            continue;
        };
        let notes = crate::edit::clipboard::notes_mut(score, at.sync);
        if let Some(n) = notes.and_then(|v| v.get_mut(at.index)) {
            n.note_num = drum;
        }
    }
}

#[cfg(test)]
#[path = "drum_tests.rs"]
mod tests;
