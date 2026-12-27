//! Making a staff one of tablature. See `tablature`.

use super::master::Master;
use super::texts::{self, NewText, TextPlace};
use super::EditError;
use crate::defs::{FONT_THISITEMONLY, NOONE};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData, TextStyle};
use crate::obj_types::GraphicType;
use crate::tablature::{tuning_of, Tuning};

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
