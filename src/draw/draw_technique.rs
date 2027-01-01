//! Drawing how a string is played: palm mute and let ring, with a dashed line over all the notes that
//! they are for, and letters, ghost notes, harmonics and the vibrato bar for single ones. See
//! `ornaments`.
//!
//! They are above the staff, whatever the notes are, and above the marks that are there. A staff of
//! notation with linked tablature leaves them to that.

use super::draw_nrgr::{get_modnr_info, size_of};
use super::draw_tab::{mark_place, music_size, top_of};
use super::helpers::d2r_sum3;
use super::view::voice_color;
use crate::basic_types::{Link, NILINK};
use crate::context::ContextState;
use crate::edit::harmonics::touched_note;
use crate::edit::slurs::{next_in_voice, voice_notes};
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{AModNr, ANote, Context};
use crate::ornaments::*;
use crate::render::text_width::text_width;
use crate::render::types::{ddist_to_render, MusicGlyph, Point, TextFont};
use crate::render::{Color, MusicRenderer};
use crate::utility::acc_x_offset;

/// SMuFL's `noteheadParenthesisLeft` and `noteheadParenthesisRight`
const LEFT: u32 = 0xE0F5;
const RIGHT: u32 = 0xE0F6;
/// In spaces: how high the letters are, and from one row to the next
const LETTERS: f32 = 1.5;
const ROW: f32 = 1.7;

/// Draw those of a sync, for all staves.
pub(super) fn draw_techniques(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    let notes = score.notes.get(&obj.header.first_sub_obj);
    for note in notes.into_iter().flatten() {
        let mods = score.modnrs.get(&note.first_mod);
        let mods = mods
            .filter(|_| note.first_mod != NILINK)
            .into_iter()
            .flatten();
        for m in mods.filter(|m| m.visible && is_technique(m.mod_code)) {
            renderer.set_color(voice_color(score, &ctx.view, note.voice));
            draw_technique(score, obj, ctx, note, m, renderer);
            renderer.set_color(Color::BLACK);
        }
    }
}

/// Draw one, or say that it is something else or isn't drawn here.
pub(crate) fn draw_technique(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    note: &ANote,
    m: &AModNr,
    renderer: &mut dyn MusicRenderer,
) -> bool {
    let staffn = note.header.staffn;
    let Some(staff) = ctx.get(staffn).filter(|c| c.visible) else {
        return false;
    };
    if !is_technique(m.mod_code) || !note.header.visible {
        return false;
    }
    let tuning = ctx.tuning(staffn);
    let space = music_size(ctx) / 4.0;
    let head = 1.125 * space;
    let left = d2r_sum3(staff.measure_left, obj.header.xd, note.xd);
    let left = left + (m.xstd as f32 - 16.0) * space / 8.0;
    let y = ddist_to_render(staff.staff_top) + ddist_to_render(note.yd);
    match m.mod_code {
        MOD_GHOST if tuning.is_some() => return false, // That is part of the fret.
        MOD_GHOST => {
            let size = size_of(note);
            let scale = size / 100.0;
            // They are around the accidental, too. Its place is as in `draw_note`.
            let accidental = match note.accident {
                0 => 0.0,
                _ => {
                    let x = acc_x_offset(
                        note.xmove_acc as i16,
                        staff.staff_height,
                        staff.staff_lines as i16,
                    );
                    ddist_to_render(x)
                }
            };
            let from = left - (accidental + 0.75 * space) * scale;
            let to = left + (head + 0.2 * space) * scale;
            renderer.music_char(from, y, MusicGlyph::smufl(LEFT), size);
            renderer.music_char(to, y, MusicGlyph::smufl(RIGHT), size);
            return true;
        }
        MOD_LAISSEZ_VIBRER => {
            let y = match tuning {
                Some(_) => {
                    let notes = &score.notes[&obj.header.first_sub_obj];
                    let place = ctx.tuning(staffn).map(|t| (staff, t));
                    let Some(place) = place else { return false };
                    let [_, _, top, bottom] =
                        super::draw_tab::fret_box(score, (obj, note, notes), place);
                    (top + bottom) / 2.0
                }
                None => y,
            };
            // Away from the stem, as a tie
            let way = if note.ystem < note.yd { 1.0 } else { -1.0 };
            let (from, to) = (left + head + 0.1 * space, left + head + 2.2 * space);
            let point = |x: f32, up: f32| Point {
                x,
                y: y + way * up * space,
            };
            let third = (to - from) / 3.0;
            let (start, end) = (0.45, 0.45);
            renderer.slur(
                point(from, start),
                point(from + third, start + 0.8),
                point(to - third, end + 0.8),
                point(to, end),
                false,
            );
            return true;
        }
        _ => {}
    }
    if has_linked_tab(ctx, staffn) {
        return false;
    }
    if is_span(m.mod_code) {
        return draw_span(score, obj, ctx, (staff, note), (m.mod_code, left), renderer);
    }
    let spans = [MOD_PALM_MUTE, MOD_LET_RING];
    let spans = spans
        .iter()
        .filter(|c| has(score, obj.index, note, **c))
        .count();
    let base = top_at(score, obj, ctx, staff, note) - (0.6 + ROW * spans as f32) * space;
    let middle = left + head / 2.0;
    let font = TextFont::new("Helvetica", LETTERS * space);
    if matches!(m.mod_code, MOD_BAR_DIVE | MOD_BAR_DIP) {
        // Down for a dive, and up again for a dip, with how far that is. The other way if it is
        // pulled up
        let (deep, half) = (1.3 * space, 0.8 * space);
        let width = 0.14 * space;
        let top = base - deep;
        let (from, to) = if m.data < 0 { (base, top) } else { (top, base) };
        renderer.line(middle - half, from, middle, to, width);
        if m.mod_code == MOD_BAR_DIP {
            renderer.line(middle, to, middle + half, from, width);
        }
        let text = bar_label(m.data);
        let x = middle - text_width(&text, &font) / 2.0;
        renderer.text_string(x, top - 0.3 * space, &text, &font);
        return true;
    }
    let Some(text) = letters(m.mod_code) else {
        return false;
    };
    // Where there is no tablature, a diamond in the chord says it.
    let all = crate::edit::place::notes_of(score, obj.index);
    let index = all.iter().position(|n| std::ptr::eq(n, note));
    let at = index.map(|index| NoteRef {
        sync: obj.index,
        index,
    });
    if is_artificial(m.mod_code) && at.and_then(|at| touched_note(score, at)).is_some() {
        return true;
    }
    let x = middle - text_width(text, &font) / 2.0;
    renderer.text_string(x, base, text, &font);
    true
}

/// Palm mute or let ring from the first note that has it, as far as the last before one that doesn't.
/// Nothing is drawn for the others.
fn draw_span(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    (staff, note): (&Context, &ANote),
    (code, left): (u8, f32),
    renderer: &mut dyn MusicRenderer,
) -> bool {
    if !is_first(score, obj, note, code) {
        return false;
    }
    let space = music_size(ctx) / 4.0;
    let head = 1.125 * space;
    let x_of = |sync: Link| {
        let first = voice_notes(score, sync, note.voice).into_iter().next();
        let xd = first.map_or(0, |(_, n)| n.xd as i32);
        (staff.staff_left as i32 + score.sys_rel_xd(sync) + xd) as f32 / 16.0
    };
    let mut top = top_at(score, obj, ctx, staff, note);
    let (mut last, mut both) = (obj.index, has(score, obj.index, note, MOD_PALM_MUTE));
    while let Some(next) = next_in_system(score, last, note.voice) {
        if !has(score, next, note, code) {
            break;
        }
        last = next;
        both |= has(score, next, note, MOD_PALM_MUTE);
        if let Some(o) = score.get(next) {
            for (_, n) in voice_notes(score, next, note.voice) {
                top = top.min(top_at(score, o, ctx, staff, n));
            }
        }
    }
    let row = (code == MOD_LET_RING && both) as u8;
    let y = top - (0.6 + ROW * row as f32) * space;
    let (text, font) = match code {
        MOD_PALM_MUTE => ("P.M.", TextFont::new("Helvetica", LETTERS * space)),
        _ => (
            "let ring",
            TextFont::new("Helvetica", LETTERS * space).italic(true),
        ),
    };
    renderer.text_string(left, y, text, &font);
    let from = left + text_width(text, &font) + 0.4 * space;
    let to = x_of(last) + head + 0.4 * space;
    if last != obj.index && to > from {
        let (line, width, dash) = (y - 0.5 * space, 0.13 * space, 0.7 * space);
        let mut x = from;
        while x < to {
            renderer.line(x, line, (x + dash).min(to), line, width);
            x += 1.8 * dash;
        }
        renderer.line(to, line - 0.05 * space, to, line + 0.7 * space, width);
    }
    true
}

/// Whether any note of a voice in a sync has a modifier
fn has(score: &InterpretedScore, sync: Link, note: &ANote, code: u8) -> bool {
    let notes = voice_notes(score, sync, note.voice).into_iter();
    let here = notes.filter(|(_, n)| n.header.staffn == note.header.staffn);
    let mut mods = here.filter_map(|(_, n)| {
        score
            .modnrs
            .get(&n.first_mod)
            .filter(|_| n.first_mod != NILINK)
    });
    mods.any(|m| m.iter().any(|m| m.mod_code == code && m.visible))
}

/// The next sync of a voice, if it is in the same system
fn next_in_system(score: &InterpretedScore, sync: Link, voice: i8) -> Option<Link> {
    let next = next_in_voice(score, sync, voice)?;
    let mut cur = score.get(sync)?.header.right;
    while cur != next {
        let obj = score.get(cur)?;
        if matches!(obj.data, ObjData::System(_)) {
            return None;
        }
        cur = obj.header.right;
    }
    Some(next)
}

/// Whether what a note has begins with it: in its chord it is the first that has it, and the notes
/// before that in the system don't.
pub(crate) fn is_first(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    note: &ANote,
    code: u8,
) -> bool {
    let here = voice_notes(score, obj.index, note.voice).into_iter();
    let here = here.filter(|(_, n)| n.header.staffn == note.header.staffn);
    let has_it = |n: &ANote| {
        let mods = score
            .modnrs
            .get(&n.first_mod)
            .filter(|_| n.first_mod != NILINK);
        mods.is_some_and(|m| m.iter().any(|m| m.mod_code == code))
    };
    let first = { here }.find(|(_, n)| has_it(n));
    if !first.is_some_and(|(_, n)| n.first_mod == note.first_mod) {
        return false;
    }
    let mut cur = obj.header.left;
    while let Some(o) = score.get(cur) {
        if matches!(o.data, ObjData::System(_)) {
            break;
        }
        if !voice_notes(score, cur, note.voice).is_empty() {
            return !has(score, cur, note, code);
        }
        cur = o.header.left;
    }
    true
}

/// Whether the notes of a staff are on tablature below it too
fn has_linked_tab(ctx: &ContextState, staffn: i8) -> bool {
    let next = ctx
        .tabs
        .iter()
        .filter(|(s, _)| *s > staffn)
        .min_by_key(|(s, _)| *s);
    ctx.tuning(staffn).is_none() && next.is_some_and(|(s, t)| t.follows && *s == staffn + 1)
}

/// Above all that a chord has there
fn top_at(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    staff: &Context,
    note: &ANote,
) -> f32 {
    let space = music_size(ctx) / 4.0;
    let staff_top = ddist_to_render(staff.staff_top);
    let is_tab = ctx.tuning(note.header.staffn).is_some();
    let mut top = match is_tab {
        // Half of a fret is above the highest line.
        true => top_of(score, obj, ctx, staff, note).min(staff_top - 0.6 * space),
        false => staff_top,
    };
    let chord = voice_notes(score, obj.index, note.voice).into_iter();
    for (_, n) in chord.filter(|(_, n)| n.header.staffn == note.header.staffn) {
        if !is_tab {
            let high = n.yd.min(n.ystem);
            top = top.min(staff_top + ddist_to_render(high) - 0.5 * space);
        }
        let mods = score
            .modnrs
            .get(&n.first_mod)
            .filter(|_| n.first_mod != NILINK);
        for (i, m) in mods
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, m)| m.visible)
        {
            if is_technique(m.mod_code) {
                continue;
            }
            let mark = match is_tab {
                true => mark_place(score, obj, ctx, n, i).map(|p| p.0),
                false => get_modnr_info(m.mod_code, true, false)
                    .map(|_| staff_top + m.ystdpit as f32 * space / 8.0),
            };
            top = top.min(mark.map_or(top, |y| y - 0.8 * space));
            if m.mod_code == MOD_WAVY || is_bend(m.mod_code) {
                top = top.min(staff_top - 2.6 * space);
            }
        }
    }
    top
}
