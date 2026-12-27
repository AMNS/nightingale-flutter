//! Making a staff one of tablature. See `tablature`.

use super::master::Master;
use super::texts::{self, NewText, TextPlace};
use super::{marks, EditError, NoteRef};
use crate::defs::{FONT_THISITEMONLY, NOONE};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData, TextStyle};
use crate::obj_types::{AModNr, GraphicType};
use crate::tablature::{tuning_of, Tuning, MOD_CHANGE, MOD_STRING, STRINGS_IN_BITS};

/// Give a staff as many lines as there are strings, and this tuning. Its notes stay as they are.
pub fn make_tab(
    score: &InterpretedScore,
    staffn: i8,
    tuning: &Tuning,
) -> Result<InterpretedScore, EditError> {
    let mut master = Master::of(score)?;
    if !(1..=master.staves()).contains(&staffn) {
        return Err(EditError::NoSuchPlace);
    }
    // Fewer than two are no lines with a space between them.
    master.set_tab_lines(staffn, tuning.strings().max(2) as i8);
    let mut score = master.apply();

    let is_old = |o: &&InterpretedObject| tuning_of(&score, o).is_some_and(|t| t.0 == staffn);
    let old = score.walk().find(is_old).map(|o| o.index);
    if let Some(old) = old {
        texts::set_text(&mut score, old, &tuning.to_string())?;
        return Ok(score);
    }
    let is_measure = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
    let first = score.walk().find(is_measure).map(|o| o.index);
    let place = TextPlace::Object {
        link: first.ok_or(EditError::NoSuchPlace)?,
        staffn,
        voice: NOONE,
        // Above the staff, where OG shows it
        half_ln: -6,
    };
    let look = score.text_styles.first().cloned();
    let look = look.ok_or(EditError::OldHeader)?;
    let new = NewText {
        kind: GraphicType::GrChordFrame,
        text: tuning.to_string(),
        style: FONT_THISITEMONLY,
        look: TextStyle {
            lyric: false,
            enclosure: 0,
            ..look
        },
        expanded: false,
    };
    texts::insert_text(&mut score, place, &new)?;
    Ok(score)
}

/// Say what string a note is on, from 1, the highest, or 0 for any.
pub fn set_string(score: &mut InterpretedScore, at: NoteRef, string: u8) -> Result<(), EditError> {
    let (bits, data) = match string {
        0..=STRINGS_IN_BITS => (string, None),
        _ => (0, i8::try_from(string).ok()),
    };
    set_data(score, at, MOD_STRING, data.as_slice())?;
    let key = super::sync_key(score, at.sync)?;
    let notes = score.notes.get_mut(&key);
    let note = notes.and_then(|v| v.get_mut(at.index));
    note.ok_or(EditError::NoSuchNote(at))?.set_string_bits(bits);
    Ok(())
}

/// Say which of a tuning's pedals and levers are down for a note, counting from 1.
pub fn set_changes(
    score: &mut InterpretedScore,
    at: NoteRef,
    changes: &[i8],
) -> Result<(), EditError> {
    set_data(score, at, MOD_CHANGE, changes)
}

/// Give a note hidden modifiers with a code, instead of those that it has.
fn set_data(
    score: &mut InterpretedScore,
    at: NoteRef,
    code: u8,
    all: &[i8],
) -> Result<(), EditError> {
    let first = super::note_at(score, at)?.first_mod;
    let has = |(_, m): &(usize, &AModNr)| m.mod_code == code;
    let old = score.modnrs.get(&first).into_iter().flatten().enumerate();
    let old: Vec<_> = old.filter(has).map(|(i, _)| i).collect();
    for i in old.into_iter().rev() {
        marks::remove_modifier(score, at, i)?;
    }
    for &data in all {
        marks::add_modifier(score, at, code, Some(0))?;
        let first = super::note_at(score, at)?.first_mod;
        if let Some(m) = score.modnrs.get_mut(&first).and_then(|m| m.last_mut()) {
            (m.data, m.visible) = (data, false);
        }
    }
    Ok(())
}
