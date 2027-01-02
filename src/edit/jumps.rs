//! Segno, coda, D.C. and the like. OG has types for them (`RPTDC` and so on) that it doesn't draw, so
//! they are texts, or signs of the music font, which playing follows (`midi/repeats.rs`). This puts
//! them where they belong.

use super::texts::{insert_text, style, NewText, TextPlace};
use super::EditError;
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{FONT_R1, FONT_R3, NOONE};
use crate::draw::draw_object::style_font;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::GraphicType;
use crate::render::text_width::text_width;
use crate::time_stamps::{end_meas_search, measure_of};

/// What there is, with the text that it is and whether that is for the start of a measure. The
/// signs are in Sonata's characters.
const JUMPS: [(&str, &str, bool); 10] = [
    ("Segno", "%", true),
    ("Coda", "\u{fb01}", true),
    ("To Coda", "To Coda", false),
    ("Fine", "Fine", false),
    ("D.C.", "D.C.", false),
    ("D.C. al Fine", "D.C. al Fine", false),
    ("D.C. al Coda", "D.C. al Coda", false),
    ("D.S.", "D.S.", false),
    ("D.S. al Fine", "D.S. al Fine", false),
    ("D.S. al Coda", "D.S. al Coda", false),
];

/// Half-lines from the top of the staff
const ABOVE: i16 = -6;

pub fn names() -> Vec<String> {
    JUMPS.iter().map(|j| j.0.to_owned()).collect()
}

/// Put one of them over the top staff, at the start of the measure that `near` is in or, for those
/// that say where to go on, up to its end.
pub fn insert(score: &mut InterpretedScore, near: Link, which: usize) -> Result<(), EditError> {
    let &(_, text, at_start) = JUMPS.get(which).ok_or(EditError::NoSuchPlace)?;
    let measure = measure_of(score, near).ok_or(EditError::NoSuchPlace)?;
    let is = |l: Link, f: fn(&ObjData) -> bool| score.get(l).is_some_and(|o| f(&o.data));
    let end = end_meas_search(score, measure);
    let (at, to_end) = if at_start {
        let inside = std::iter::successors(score.get(measure), |o| score.get(o.header.right));
        let mut inside = inside.take_while(|o| o.index != end);
        let first = inside.find(|o| matches!(o.data, ObjData::Sync(_)));
        (first.map_or(near, |o| o.index), false)
    } else if is(end, |d| matches!(d, ObjData::Measure(_))) {
        (end, true)
    } else {
        (near, false)
    };
    let is_sign = at_start;
    let number = if is_sign { FONT_R3 } else { FONT_R1 };
    let look = style(score, number).ok_or(EditError::NoSuchPlace)?;
    let width = {
        let space = get_context_at(score, at, 1).staff_height / 4;
        (text_width(text, &style_font(&look, space)) * 16.0) as Ddist
    };
    let new = NewText {
        kind: GraphicType::GrString,
        text: text.to_owned(),
        style: number,
        look,
        expanded: false,
    };
    let place = TextPlace::Object {
        link: at,
        staffn: 1,
        voice: NOONE,
        half_ln: ABOVE,
    };
    insert_text(score, place, &new)?;
    // It is right before what it belongs to.
    let text = score.get(at).map_or(NILINK, |o| o.header.left);
    if let Some(o) = score.get_mut(text).filter(|_| to_end) {
        o.header.xd -= width;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::editor::Editor;
    use crate::edit::select::Selected;
    use crate::edit::NoteRef;
    use crate::midi::repeats::{signs, Sign, Until};

    /// They are where playing looks for them, whichever note of the measure is selected.
    #[test]
    fn jumps_are_played() {
        let note = "<note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><type>half</type></note>";
        let measure = |n: i32| format!("<measure number=\"{n}\">{note}{note}</measure>");
        let first = "<attributes><divisions>1</divisions></attributes>";
        let xml = format!(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part></part-list>\
             <part id=\"P1\">{}{}{}</part></score-partwise>",
            measure(1).replacen("><", &format!(">{first}<"), 1),
            measure(2),
            measure(3)
        );
        let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let all = e.score().walk();
        let all = all.filter(|o| matches!(o.data, ObjData::Sync(_)));
        let syncs: Vec<Link> = all.map(|o| o.index).collect();
        for (sync, which) in [(3, 0), (3, 3), (4, 8)] {
            let note = NoteRef {
                sync: syncs[sync],
                index: 0,
            };
            e.set_selected(vec![Selected::Note(note)]);
            e.submit(633, &[which.to_string()]).unwrap();
        }
        let found: Vec<Sign> = signs(e.score()).iter().map(|s| s.2).collect();
        let all = [Sign::Segno, Sign::Fine, Sign::FromSegno(Until::Fine)];
        assert_eq!(found, all);
        // The first two measures, all three, and the second again
        let played = crate::midi::repeats::perform_repeats(e.score(), syncs[0], None);
        assert_eq!(played.notes.len(), 8);
    }
}
