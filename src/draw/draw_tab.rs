//! Drawing staves of tablature: their clef, and the frets of notes on their strings. See
//! `tablature`. Of what shows rhythm, there is nothing yet.

use super::helpers::{d2r_sum, d2r_sum3, lnspace_for_staff};
use super::view::voice_color;
use crate::context::ContextState;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, Context};
use crate::render::text_width::text_width;
use crate::render::types::{ddist_to_render, Color, MusicGlyph, TextFont};
use crate::render::MusicRenderer;
use crate::tablature::{label, Tuning};

/// SMuFL's `6stringTabClef` and `4stringTabClef`, with how high they are and how far that goes
/// up in Bravura, where 1 is the size of the font
const CLEF_6: (u32, f32, f32) = (0xE06D, 1.512, 0.764);
const CLEF_4: (u32, f32, f32) = (0xE06E, 1.012, 0.504);
/// How high numerals are, where 1 is the size of the font
const NUMERAL: f32 = 0.72;

fn space(ctx: &Context) -> f32 {
    lnspace_for_staff(ctx.staff_height, ctx.staff_lines)
}

/// The size of the music font. All staves share it, so that of tablature counts only if there
/// is nothing else.
pub(super) fn music_size(ctx: &ContextState) -> f32 {
    let staves = 1..=ctx.num_staves() as i8;
    let others = staves.rev().filter(|s| ctx.tuning(*s).is_none());
    let other = others.filter_map(|s| ctx.get(s)).next();
    match (other, ctx.get(1)) {
        (Some(c), _) => ddist_to_render(c.staff_height),
        (None, Some(c)) => 4.0 * space(c),
        _ => 0.0,
    }
}

/// Whether a beam, slur or the like isn't drawn, since it is on tablature
pub(super) fn is_left_out(obj: &InterpretedObject, ctx: &ContextState) -> bool {
    let staffn = match &obj.data {
        ObjData::BeamSet(o) => o.ext_header.staffn,
        ObjData::Tuplet(o) => o.ext_header.staffn,
        ObjData::Slur(o) => o.ext_header.staffn,
        ObjData::Ottava(o) => o.ext_header.staffn,
        _ => return false,
    };
    ctx.tuning(staffn).is_some()
}

/// The clef, as high as the staff but for a little
pub(super) fn draw_tab_clef(x: f32, ctx: &Context, size: f32, renderer: &mut dyn MusicRenderer) {
    let height = ddist_to_render(ctx.staff_height);
    let (glyph, high, up) = if ctx.staff_lines < 6 { CLEF_4 } else { CLEF_6 };
    let new_size = 0.9 * height / high;
    // From the middle of the staff to the glyph's origin
    let y = ddist_to_render(ctx.staff_top) + height / 2.0 + (up - high / 2.0) * new_size;
    let percent = 100.0 * new_size / size.max(1.0);
    renderer.music_char(x, y, MusicGlyph::smufl(glyph), percent);
}

/// The frets of what a sync has on a staff. Notes that are tied to others before aren't played
/// again, so they aren't shown.
pub(super) fn draw_frets(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    (staff, tuning): (&Context, &Tuning),
    notes: &[&ANote],
    renderer: &mut dyn MusicRenderer,
) {
    let space = space(staff);
    let height = 0.8 * space;
    let head_width = 1.125 * music_size(ctx) / 4.0;
    let font = TextFont::new("Helvetica", height / NUMERAL);
    let pitch = |n: &&ANote| crate::midi::performance::sounding_key(score, n);
    let asked: Vec<_> = notes.iter().map(|n| (pitch(n), n.string())).collect();
    for (note, place) in notes.iter().zip(tuning.places(&asked)) {
        if note.tied_l || !note.header.visible {
            continue;
        }
        // What can't be played goes on the string that it is nearest to.
        let (string, text) = match place {
            Some(p) => (p.string, label(p.fret)),
            None => (tuning.nearest(pitch(note)), "?".into()),
        };
        let middle = d2r_sum3(staff.measure_left, obj.header.xd, note.xd) + head_width / 2.0;
        let y = d2r_sum(staff.staff_top, 0) + (string - 1) as f32 * space;
        let width = text_width(&text, &font);
        // A gap in the line
        renderer.set_color(Color::rgb(1.0, 1.0, 1.0));
        let (up, down) = (y - height / 2.0, y + height / 2.0);
        renderer.line_horizontal_thick(middle, up, middle, down, width + 0.3 * space);
        renderer.set_color(voice_color(score, &ctx.view, note.voice));
        renderer.text_string(middle - width / 2.0, down, &text, &font);
    }
    renderer.set_color(Color::BLACK);
}
