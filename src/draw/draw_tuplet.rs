//! Tuplet drawing — port of Tuplet.cp.
//!
//! Draws Tuplet objects: bracket + ratio number.
//!
//! Reference: Nightingale/src/CFilesBoth/Tuplet.cp

use crate::context::ContextState;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::render::types::MusicGlyph;
use crate::render::MusicRenderer;
use crate::respace::{has_graphs, width_info};
use crate::space_time::sync_width_right;

/// Draw a Tuplet object — bracket + number.
///
/// Port of DrawTUPLET (Tuplet.cp:1587-1723) and DrawPSTupletBracket (Tuplet.cp:1368-1411).
pub fn draw_tuplet(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    let tup = match &obj.data {
        ObjData::Tuplet(t) => t,
        _ => return,
    };

    // Get the ANoteTuple subobjects to find first/last sync
    let anottuples = match score.tuplets.get(&obj.header.first_sub_obj) {
        Some(subs) if subs.len() >= 2 => subs,
        _ => return,
    };

    let first_sync_link = anottuples[0].tp_sync;
    let last_sync_link = anottuples[anottuples.len() - 1].tp_sync;

    // Find the first and last sync objects
    let first_sync = match score.objects.iter().find(|o| o.index == first_sync_link) {
        Some(obj) => obj,
        None => return,
    };
    let last_sync = match score.objects.iter().find(|o| o.index == last_sync_link) {
        Some(obj) => obj,
        None => return,
    };

    // Get context for this tuplet's staff
    let staff_ctx = match ctx.get(tup.ext_header.staffn) {
        Some(c) => c,
        None => return,
    };

    let staff_height = staff_ctx.staff_height;
    let line_space = staff_height / (staff_ctx.staff_lines as i16 - 1).max(1);
    let std = |d: i32| d * staff_height as i32 / 32;

    // GetTupletInfo. The numbers are in the middle, and stand on the line between the
    // tuplet's ends.
    let widths: Vec<_> = notes_at(score, last_sync)
        .filter(|n| n.header.staffn == tup.ext_header.staffn)
        .map(|n| width_info(n, has_graphs(score)))
        .collect();
    let last_width = std(sync_width_right(&widths, false) as i32);
    let left = staff_ctx.measure_left as i32;
    let top = staff_ctx.staff_top as i32;
    let first_x = left + (first_sync.header.xd + tup.xd_first) as i32;
    let last_x = left + (last_sync.header.xd + tup.xd_last) as i32 + last_width;
    let (first_y, last_y) = (top + tup.yd_first as i32, top + tup.yd_last as i32);
    let (mid_x, mid_y) = ((first_x + last_x) / 2, (first_y + last_y) / 2);

    // The numerator, and maybe a colon and the denominator
    let digits = |n: u8| {
        n.to_string()
            .bytes()
            .map(|b| 0xE880 + (b - b'0') as u32)
            .collect()
    };
    let mut glyphs: Vec<u32> = digits(tup.acc_num);
    if tup.denom_vis != 0 {
        glyphs.push(COLON);
        glyphs.extend::<Vec<u32>>(digits(tup.acc_denom));
    }
    // The width of a numeral of OG's music font, and of the colon
    let glyph_width = |&g: &u32| match g {
        COLON => 0.4 * line_space as f32,
        _ => 0.76 * line_space as f32,
    };
    let width: f32 = glyphs.iter().map(glyph_width).sum();
    let pt = |d: f32| d / 16.0;
    if tup.num_vis != 0 {
        let mut x = mid_x as f32 - width / 2.0;
        for g in &glyphs {
            renderer.music_char(pt(x), pt(mid_y as f32), MusicGlyph::smufl(*g), 100.0);
            x += glyph_width(g);
        }
    }
    if tup.brack_vis == 0 {
        return;
    }

    // Which way the ends of the bracket point: to the notes
    let note_y = |sync| {
        let notes: Vec<_> = notes_at(score, sync)
            .filter(|n| n.voice == tup.voice)
            .collect();
        let main = notes.iter().find(|n| n.ystem != n.yd).or(notes.first());
        main.map_or((0, 0), |n| (n.header.staffn, n.yd as i32))
    };
    let (first_note, last_note) = (note_y(first_sync), note_y(last_sync));
    let (first_up, last_up) = if first_note.0 != last_note.0 {
        let y = |(staffn, yd): (i8, i32)| yd + ctx.get(staffn).map_or(0, |c| c.staff_top as i32);
        (y(first_note) <= first_y, y(last_note) <= last_y)
    } else {
        (tup.yd_first > 0, tup.yd_first > 0)
    };

    // DrawPSTupletBracket. BRACKETUP and TUPLE_CUTOFFLEN are both half a space.
    let (first_y, last_y) = (first_y - std(4), last_y - std(4));
    let cutoff = |up: bool| if up { -std(4) } else { std(4) };
    let thickness = (6 * line_space / 50) as f32;
    let mut line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        renderer.line(pt(x0), pt(y0), pt(x1), pt(y1), pt(thickness));
    };
    let (x0, y0, x1, y1) = (first_x as f32, first_y as f32, last_x as f32, last_y as f32);
    // NUMMARGIN is 3 points. If there is no room for the numbers, there is no bracket.
    let gap = width / 2.0 + 48.0;
    let (gap_from, gap_to) = (mid_x as f32 - gap, mid_x as f32 + gap);
    if gap_from <= x0 {
        return;
    }
    let at = |x: f32| y0 + (y1 - y0) * (x - x0) / (x1 - x0);
    line(x0, y0 + cutoff(first_up) as f32, x0, y0);
    if tup.num_vis != 0 {
        line(x0, y0, gap_from, at(gap_from));
        line(gap_to, at(gap_to), x1, y1);
    } else {
        line(x0, y0, x1, y1);
    }
    line(x1, y1, x1, y1 + cutoff(last_up) as f32);
}

/// `tupletColon`.
const COLON: u32 = 0xE88A;

fn notes_at<'a>(
    score: &'a InterpretedScore,
    sync: &InterpretedObject,
) -> impl Iterator<Item = &'a crate::obj_types::ANote> {
    let notes = score.notes.get(&sync.header.first_sub_obj);
    notes.into_iter().flatten()
}
