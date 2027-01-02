//! Harp pedals: how the seven pedals of a harp are set, each for all strings of its letter. OG has nothing
//! for them.
//!
//! They are the text of a GRAPHIC of the type for chord frames, as tunings are: `HARP D C Bb E F# G A`, in the
//! order of the pedals. It is drawn as the usual diagram (`draw_chord_frame`), where a pedal is above the
//! line for a flat, on it for a natural, and below it for a sharp.

use crate::basic_types::{KsInfo, Link, NILINK};
use crate::defs::AC_NATURAL;
use crate::edit::clipboard::part_of;
use crate::edit::pitches::{letter_of, sounding_acc};
use crate::edit::{place, texts, EditError, NoteRef};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::GraphicType;
use std::fmt;

const WORD: &str = "HARP";
/// From the left foot to the right. The first three are for the left.
pub const PEDALS: [char; 7] = ['D', 'C', 'B', 'E', 'F', 'G', 'A'];
pub const LEFT: usize = 3;
/// Letters as `letter_of` counts them, from C
const LETTERS: &str = "CDEFGAB";

/// Flat, natural or sharp, as -1, 0 or 1, in the order of `PEDALS`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HarpPedals(pub [i8; 7]);

impl HarpPedals {
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        if words.next() != Some(WORD) {
            return None;
        }
        let mut new = Self::default();
        for (alter, pedal) in new.0.iter_mut().zip(PEDALS) {
            *alter = match words.next()?.strip_prefix(pedal)? {
                "b" => -1,
                "" => 0,
                "#" => 1,
                _ => return None,
            };
        }
        words.next().is_none().then_some(new)
    }

    /// As in a key signature
    fn of_key(key: &KsInfo) -> Self {
        let mut new = Self::default();
        let items = key.ks_item.iter().take(key.n_ks_items.clamp(0, 7) as usize);
        for item in items {
            // `KsItem` has letters in an order of its own.
            let letter = ['F', 'E', 'D', 'C', 'B', 'A', 'G'].get(item.letcode as usize);
            if let Some(i) = letter.and_then(|l| PEDALS.iter().position(|p| p == l)) {
                new.0[i] = if item.sharp != 0 { 1 } else { -1 };
            }
        }
        new
    }

    /// What the notes of a part need from a sync on, until its next diagram: for each letter what comes first,
    /// or if it doesn't come what the key has. Also the letters that have to change before then.
    pub fn for_notes(score: &InterpretedScore, from: Link, staffn: i8) -> (Self, Vec<char>) {
        let key = crate::context::get_context_at(score, from, staffn).ks_info;
        let mut found = [None; 7];
        let mut change = Vec::new();
        let part = part_of(score, staffn);
        let is_ours = |staffn: i8| part_of(score, staffn) == part;
        let after = score.walk().skip_while(|o| o.index != from);
        let ends = |o: &InterpretedObject| {
            let other =
                pedals_of(score, o).filter(|(_, at, staffn)| *at != from && is_ours(*staffn));
            other.is_some()
        };
        for o in after.take_while(|o| !ends(o)) {
            let notes = place::notes_of(score, o.index).iter().enumerate();
            for (index, n) in notes.filter(|(_, n)| !n.rest && is_ours(n.header.staffn)) {
                let letter = LETTERS.as_bytes()[letter_of(n) as usize] as char;
                let at = NoteRef {
                    sync: o.index,
                    index,
                };
                let alter = sounding_acc(score, at) as i8 - AC_NATURAL as i8;
                let Some(i) = PEDALS.iter().position(|p| *p == letter) else {
                    continue;
                };
                // There are no double sharps and flats on a harp.
                let is_same = *found[i].get_or_insert(alter.clamp(-1, 1)) == alter;
                if !is_same && !change.contains(&letter) {
                    change.push(letter);
                }
            }
        }
        let mut new = Self::of_key(&key);
        for (alter, found) in new.0.iter_mut().zip(found) {
            *alter = found.unwrap_or(*alter);
        }
        (new, change)
    }
}

impl fmt::Display for HarpPedals {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{WORD}")?;
        for (pedal, alter) in PEDALS.iter().zip(self.0) {
            let sign = match alter {
                -1 => "b",
                0 => "",
                _ => "#",
            };
            write!(f, " {pedal}{sign}")?;
        }
        Ok(())
    }
}

/// The diagram that an object is, if it is one, what it is at, and its staff
pub fn pedals_of(
    score: &InterpretedScore,
    o: &InterpretedObject,
) -> Option<(HarpPedals, Link, i8)> {
    let ObjData::Graphic(g) = &o.data else {
        return None;
    };
    if g.graphic_type != GraphicType::GrChordFrame as i8 || g.first_obj == NILINK {
        return None;
    }
    let text = score.graphic_strings.get(&o.header.first_sub_obj)?;
    Some((HarpPedals::parse(text)?, g.first_obj, g.ext_header.staffn))
}

/// Put a diagram at a sync, in half-lines from the top of the staff, or below it.
pub(crate) fn insert(
    score: &mut InterpretedScore,
    sync: Link,
    staffn: i8,
    pedals: &HarpPedals,
    half_ln: Option<i16>,
) -> Result<(), EditError> {
    /// Its bottom is four spaces below the staff, and its top one.
    const BELOW: i16 = 16;
    let place = texts::TextPlace::Object {
        link: sync,
        staffn,
        voice: crate::defs::NOONE,
        half_ln: half_ln.unwrap_or(BELOW),
    };
    let new = texts::harp_pedals(score, pedals).ok_or(EditError::OldHeader)?;
    texts::insert_text(score, place, &new)
}

#[cfg(test)]
#[path = "harp_tests.rs"]
mod tests;
