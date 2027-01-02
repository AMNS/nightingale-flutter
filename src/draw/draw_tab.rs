//! Drawing staves of tablature: their clef, the frets of notes on their strings, and rhythm. See
//! `tablature`.
//!
//! Stems are outside the staff and all as long, so beams are level. Those of half notes are half
//! as long, and longer notes have none. If the staff has two voices, that of the upper one is above
//! and that of the lower one below, wherever the tuning says others are.
//!
//! A lute has signs instead, as in a manuscript of Weiss: only where the rhythm changes and at the
//! start of measures, without beams, and with a notehead for a whole note.

use super::draw_nrgr::{
    draw_multibar_rest, draw_rest, draw_trill_accidental, get_modnr_info, MOD_TRILL,
};
use super::draw_ornament::{draw_mordent, draw_ornament, At};
use super::draw_utils::{flag_glyph, notehead_glyph};
use super::helpers::{d2r_sum, d2r_sum3, lnspace_for_staff};
use super::view::voice_color;
use crate::basic_types::Link;
use crate::context::ContextState;
use crate::defs::{HALF_L_DUR, WHOLEMR_L_DUR, WHOLE_L_DUR};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{AModNr, ANote, Context, HeadShape, XSTD_OFFSET};
use crate::objects::VoiceRole;
use crate::ornaments::{
    is_artificial, touched, MOD_CIRCLE, MOD_GHOST, MOD_TREMOLO1, MOD_TREMOLO6, MOD_WAVY,
};
use crate::render::text_width::text_width;
use crate::render::types::{ddist_to_render, Color, MusicGlyph, TextFont};
use crate::render::MusicRenderer;
use crate::tablature::{Asked, Place, Rhythm, Tuning};

/// SMuFL's `6stringTabClef` and `4stringTabClef`, with how high they are and how far that goes
/// up in Bravura, where 1 is the size of the font
const CLEF_6: (u32, f32, f32) = (0xE06D, 1.512, 0.764);
const CLEF_4: (u32, f32, f32) = (0xE06E, 1.012, 0.504);
/// How high numerals are, where 1 is the size of the font
const NUMERAL: f32 = 0.72;
/// `augmentationDot`
const DOT: u32 = 0xE1E7;
/// How much further apart the lines are than others
pub(crate) const LINES_APART: f32 = 1.5;
/// From the staff to stems, in spaces between other lines. There is room for half a numeral.
const STEM_GAP: f32 = 0.9;
/// As long as for five beams
const STEM_LENGTH: f32 = 3.5;

fn space(ctx: &Context) -> f32 {
    lnspace_for_staff(ctx.staff_height, ctx.staff_lines)
}

/// The size of the music font. All staves share it, so that of tablature counts only if there
/// is nothing else.
pub(crate) fn music_size(ctx: &ContextState) -> f32 {
    let staves = 1..=ctx.num_staves() as i8;
    let others = staves.rev().filter(|s| ctx.tuning(*s).is_none());
    let other = others.filter_map(|s| ctx.get(s)).next();
    match (other, ctx.get(1)) {
        (Some(c), _) => ddist_to_render(c.staff_height),
        (None, Some(c)) => 4.0 * space(c) / LINES_APART,
        _ => 0.0,
    }
}

/// That on one staff. OG has one size on its screen, and sizes of staves in PostScript
/// (`nonstdStfSizes`).
pub(crate) fn music_size_on(ctx: &ContextState, staffn: i8) -> f32 {
    match ctx
        .get(staffn)
        .filter(|_| ctx.mixed_sizes && ctx.tuning(staffn).is_none())
    {
        Some(staff) => 4.0 * space(staff),
        None => music_size(ctx),
    }
}

/// Draw signs in the size of a staff from here on, if staves have different ones.
pub(super) fn use_size_of(ctx: &ContextState, staffn: i8, renderer: &mut dyn MusicRenderer) {
    if ctx.mixed_sizes {
        renderer.set_music_size(music_size_on(ctx, staffn));
    }
}

/// Whether a beam, slur or the like isn't drawn, since it is on tablature: beams and tuplets if
/// that has no rhythm or they go to another staff, beams of a lute, and octave signs always.
pub(super) fn is_left_out(obj: &InterpretedObject, ctx: &ContextState) -> bool {
    let has_rhythm = |t: &Tuning| t.rhythm != Rhythm::Hidden;
    match &obj.data {
        ObjData::BeamSet(o) => {
            let staffn = o.ext_header.staffn;
            match o.cross_staff != 0 {
                true => (staffn..=staffn + 1).any(|s| ctx.tuning(s).is_some()),
                false => ctx
                    .tuning(staffn)
                    .is_some_and(|t| !has_rhythm(t) || t.letters || o.grace != 0),
            }
        }
        ObjData::Tuplet(o) => ctx
            .tuning(o.ext_header.staffn)
            .is_some_and(|t| !has_rhythm(t)),
        ObjData::Ottava(o) => ctx.tuning(o.ext_header.staffn).is_some(),
        _ => false,
    }
}

/// Where the stems of a voice are, in points down the page
#[derive(Debug, Clone, Copy)]
pub(super) struct Stems {
    pub above: bool,
    /// If it shares the staff with another
    shared: bool,
    /// Whether they are a lute's signs
    signs: bool,
    /// At the staff
    near: f32,
    pub far: f32,
    /// A space of staves of notation
    pub space: f32,
}

impl Stems {
    /// `None` if there are none, or the staff isn't tablature.
    pub fn of(score: &InterpretedScore, ctx: &ContextState, staffn: i8, voice: i8) -> Option<Self> {
        let staff = ctx.get(staffn)?;
        let tuning = ctx.tuning(staffn)?;
        let rhythm = tuning.rhythm;
        let role = crate::edit::notes::voice_role(score, voice, staffn);
        let above = match (rhythm, role) {
            (Rhythm::Hidden, _) => return None,
            (_, VoiceRole::Upper) => true,
            (_, VoiceRole::Lower) => false,
            (rhythm, VoiceRole::Single) => rhythm == Rhythm::Above,
        };
        let space = music_size(ctx) / 4.0;
        let top = ddist_to_render(staff.staff_top);
        let (edge, way) = match above {
            true => (top, -1.0),
            false => {
                // After the basses of a lute
                let basses = (tuning.strings() > tuning.lines()) as i32 as f32;
                let height = ddist_to_render(staff.staff_height);
                (top + height + basses * LINES_APART * space, 1.0)
            }
        };
        let near = edge + way * STEM_GAP * space;
        Some(Self {
            above,
            shared: role != VoiceRole::Single,
            signs: tuning.letters,
            near,
            far: near + way * STEM_LENGTH * space,
            space,
        })
    }

    /// The line that a tuplet's numbers stand on
    pub fn tuplet(&self) -> f32 {
        self.far + self.space * if self.above { -0.4 } else { 1.5 }
    }
}

/// The stems, flags, dots and rests of what a sync has on a staff
pub(super) fn draw_rhythm(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    staff: &Context,
    notes: &[&ANote],
    renderer: &mut dyn MusicRenderer,
) {
    let mut done = Vec::new();
    let is_shown = |n: &&&ANote| {
        let head = n.head_shape;
        let is_no_rest = n.rest && head == HeadShape::NoVis as u8;
        n.header.visible && !is_no_rest && head != HeadShape::NothingVis as u8
    };
    for note in notes.iter().filter(is_shown) {
        // A chord has one stem.
        if done.contains(&note.voice) {
            continue;
        }
        done.push(note.voice);
        let Some(stems) = Stems::of(score, ctx, note.header.staffn, note.voice) else {
            continue;
        };
        let x = d2r_sum3(staff.measure_left, obj.header.xd, note.xd);
        renderer.set_color(voice_color(score, &ctx.view, note.voice));
        match note.rest {
            true => draw_tab_rest(note, x, staff, &stems, renderer),
            false if stems.signs && goes_on(score, obj, note) => {}
            false => {
                let x = x + 1.125 * stems.space / 2.0;
                // Beams that go to another staff aren't drawn here, so there are flags instead.
                let has_beam = note.beamed && has_beam(score, obj.index, note);
                draw_stem(note, x, (&stems, has_beam), renderer);
                let chord = notes.iter().filter(|n| n.voice == note.voice);
                let slashes = chord.map(|n| slashes_of(score, n)).max();
                draw_slashes(note, slashes.unwrap_or(0), x, &stems, renderer);
            }
        }
    }
    renderer.set_color(Color::BLACK);
}

/// Whether a note is as long as the one before it in its voice and measure
fn goes_on(score: &InterpretedScore, obj: &InterpretedObject, note: &ANote) -> bool {
    let mut link = obj.header.left;
    while let Some(o) = score.get(link) {
        match o.data {
            ObjData::Measure(_) | ObjData::System(_) => return false,
            ObjData::Sync(_) => {
                let notes = score.notes.get(&o.header.first_sub_obj);
                let is_like =
                    |n: &&ANote| n.voice == note.voice && n.header.staffn == note.header.staffn;
                if let Some(n) = notes.into_iter().flatten().find(is_like) {
                    let length = |n: &ANote| (n.header.sub_type, n.ndots, n.in_tuplet);
                    return n.header.visible && !n.rest && length(n) == length(note);
                }
            }
            _ => {}
        }
        link = o.header.left;
    }
    false
}

/// How many slashes a note has for a tremolo
fn slashes_of(score: &InterpretedScore, note: &ANote) -> u8 {
    let mods = score.modnrs.get(&note.first_mod).into_iter().flatten();
    let codes = mods.filter(|m| m.visible).map(|m| m.mod_code);
    let tremolos = codes.filter(|c| (MOD_TREMOLO1..=MOD_TREMOLO6).contains(c));
    tremolos.map(|c| c - MOD_TREMOLO1 + 1).max().unwrap_or(0)
}

/// Those are at the end of the stem that has no flags or beams.
fn draw_slashes(note: &ANote, n: u8, x: f32, stems: &Stems, renderer: &mut dyn MusicRenderer) {
    let Stems { far, space, .. } = *stems;
    let way = if stems.above { -1.0 } else { 1.0 };
    let near = match note.header.sub_type {
        HALF_L_DUR => (stems.near + far) / 2.0,
        _ => stems.near,
    };
    for i in 0..n {
        let y = near + way * (0.4 + 0.6 * i as f32) * space;
        let (across, up) = (1.125 * space / 2.0, space / 4.0);
        renderer.line(x - across, y + up, x + across, y - up, 0.25 * space);
    }
}

/// Whether the beam of a note that has one is drawn on its staff
fn has_beam(score: &InterpretedScore, sync: Link, note: &ANote) -> bool {
    let beam = crate::edit::beaming::beam_before(score, sync, note.voice);
    let Some(beam) = beam.and_then(|b| score.get(b)) else {
        return false;
    };
    let mut subs = score
        .notebeams
        .get(&beam.header.first_sub_obj)
        .into_iter()
        .flatten();
    let is_in = subs.any(|s| s.bp_sync == sync);
    is_in && matches!(&beam.data, ObjData::BeamSet(b) if b.cross_staff == 0)
}

fn draw_stem(
    note: &ANote,
    x: f32,
    (stems, has_beam): (&Stems, bool),
    renderer: &mut dyn MusicRenderer,
) {
    let Stems {
        above, far, space, ..
    } = *stems;
    let l_dur = note.header.sub_type;
    let near = match l_dur {
        HALF_L_DUR => (stems.near + far) / 2.0,
        _ => stems.near,
    };
    if l_dur >= HALF_L_DUR {
        renderer.note_stem(x, near.min(far), near.max(far), 0.08 * space);
    }
    if let Some(flag) = flag_glyph(l_dur, above).filter(|_| !has_beam || stems.signs) {
        let y = far + crate::music_font::fit(flag).down * space;
        renderer.music_char(x, y, MusicGlyph::smufl(flag), 100.0);
    }
    // Dots are beside the stem, where there are no flags.
    let (mut x, mut y) = (x, near + 0.3 * space * if above { -1.0 } else { 1.0 });
    if stems.signs && l_dur < HALF_L_DUR {
        let glyph = MusicGlyph::smufl(notehead_glyph(HeadShape::NormalVis as u8, l_dur));
        y = (near + far) / 2.0;
        renderer.music_char(x - 1.125 * space / 2.0, y, glyph, 100.0);
        x += space;
    }
    for i in 0..note.ndots {
        let x = x + (0.5 + 0.6 * i as f32) * space;
        renderer.music_char(x, y, MusicGlyph::smufl(DOT), 100.0);
    }
}

/// Rests are in the middle of the staff, or beside the stems if there are two voices.
fn draw_tab_rest(
    note: &ANote,
    x: f32,
    staff: &Context,
    stems: &Stems,
    renderer: &mut dyn MusicRenderer,
) {
    let space = stems.space;
    let l_dur = note.header.sub_type;
    let top = ddist_to_render(staff.staff_top);
    let line = |i: i8| top + i as f32 * self::space(staff);
    let middle = staff.staff_lines / 2;
    let y = match l_dur {
        _ if stems.shared => (stems.near + stems.far) / 2.0,
        // It hangs from a line, and OG has it a space below that.
        WHOLE_L_DUR | WHOLEMR_L_DUR => line(middle - 1) + space,
        HALF_L_DUR => line(middle),
        _ => top + ddist_to_render(staff.staff_height) / 2.0,
    };
    if l_dur < WHOLEMR_L_DUR {
        draw_multibar_rest(l_dur.saturating_neg(), x, y, top, space, renderer);
        return;
    }
    // Those outside the staff have a line of their own.
    let yd = if stems.shared {
        -1
    } else {
        staff.staff_height / 2
    };
    let note = ANote { yd, ..note.clone() };
    let height = staff.staff_height;
    draw_rest(&note, x, y, l_dur, space, space / 2.0, height, renderer);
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

/// The frets of what a sync has on a staff, at a size where 1 is that of notes that aren't grace
/// notes. Those tied to others before aren't played again: they are in parentheses if rhythm is
/// shown, and left out if not.
pub(super) fn draw_frets(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    (staff, tuning): (&Context, &Tuning),
    (notes, size): (&[&ANote], f32),
    renderer: &mut dyn MusicRenderer,
) {
    let space = space(staff);
    let height = 0.8 * space * size;
    let head_width = 1.125 * music_size(ctx) / 4.0 * size;
    let font = TextFont::new("Helvetica", height / NUMERAL);
    let asked: Vec<_> = notes.iter().map(|n| Asked::of(score, n)).collect();
    let places = tuning.places(&asked);
    for ((note, asked), place) in notes.iter().zip(&asked).zip(places) {
        let again = note.tied_l;
        let is_nothing = note.head_shape == HeadShape::NothingVis as u8;
        if again && tuning.rhythm == Rhythm::Hidden || !note.header.visible || is_nothing {
            continue;
        }
        let (string, text) = fret_text(score, (note, asked), place, tuning);
        // The same head as on notation
        let muted = note.head_shape == HeadShape::XShape as u8;
        let middle = d2r_sum3(staff.measure_left, obj.header.xd, note.xd) + head_width / 2.0;
        let y = d2r_sum(staff.staff_top, 0) + tuning.row(string) as f32 * space;
        let width = match muted {
            true => head_width,
            false => text_width(&text, &font),
        };
        let middle = middle + aside(&text, &font);
        // A gap in the line
        renderer.set_color(Color::rgb(1.0, 1.0, 1.0));
        let (up, down) = (y - height / 2.0, y + height / 2.0);
        renderer.line_horizontal_thick(middle, up, middle, down, width + 0.3 * space);
        renderer.set_color(voice_color(score, &ctx.view, note.voice));
        if muted {
            let head = MusicGlyph::smufl(notehead_glyph(note.head_shape, note.header.sub_type));
            renderer.music_char(middle - width / 2.0, y, head, 100.0 * size);
        } else {
            renderer.text_string(middle - width / 2.0, down, &text, &font);
        }
        let top = top_of(score, obj, ctx, staff, note);
        let mods = score.modnrs.get(&note.first_mod);
        for m in mods.into_iter().flatten().filter(|m| m.visible) {
            let space = music_size(ctx) / 4.0;
            // As far to the side as on notation
            let x = middle + (m.xstd as f32 - XSTD_OFFSET as f32) * space / 8.0;
            let mut at = At {
                left: x - width / 2.0,
                right: x + width / 2.0,
                y,
                top: top - space,
                space,
            };
            // As on notation, a wavy line goes on from a trill.
            let trill = trill_of(score, note).filter(|_| m.mod_code == MOD_WAVY);
            if let Some((y, _)) = trill.and_then(|i| mark_place(score, obj, ctx, note, i)) {
                at.left += 2.0 * space;
                at.top = y + space / 2.0;
            }
            draw_ornament(m, &at, renderer);
        }
    }
    renderer.set_color(Color::BLACK);
}

/// The top of the staff, or of a note's stem above it. Its marks go over that.
pub(crate) fn top_of(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    staff: &Context,
    note: &ANote,
) -> f32 {
    let stems = Stems::of(score, ctx, note.header.staffn, note.voice);
    match stems.filter(|s| s.above && !(s.signs && goes_on(score, obj, note))) {
        Some(stems) => stems.far,
        None => ddist_to_render(staff.staff_top),
    }
}

/// OG's marks, such as accents and fermatas, which are at some distance from the staff here and not
/// from the note
pub(super) fn draw_marks(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    notes: &[&ANote],
    renderer: &mut dyn MusicRenderer,
) {
    let space = music_size(ctx) / 4.0;
    for note in notes.iter().filter(|n| n.header.visible) {
        let mods = score.modnrs.get(&note.first_mod);
        for (i, m) in mods.into_iter().flatten().enumerate() {
            let Some((y, above)) = mark_place(score, obj, ctx, note, i) else {
                continue;
            };
            let Some((glyph, right, down, size)) = get_modnr_info(m.mod_code, above, note.small)
            else {
                continue;
            };
            let Some(staff) = ctx.get(note.header.staffn) else {
                continue;
            };
            let x = d2r_sum3(staff.measure_left, obj.header.xd, note.xd);
            let across = (m.xstd as f32 - XSTD_OFFSET as f32 + right as f32) * space / 8.0;
            let fit = crate::music_font::fit(glyph);
            let size = size * fit.size;
            let y = y + down as f32 * space / 8.0 + fit.down * space * size / 100.0;
            renderer.set_color(voice_color(score, &ctx.view, note.voice));
            if draw_mordent(m, (x + across, y), space, size, renderer) {
                continue;
            }
            renderer.music_char(x + across, y, MusicGlyph::smufl(glyph), size);
            let y = y - fit.down * space * size / 100.0;
            draw_trill_accidental(m, x + across, y, space, 100.0, renderer);
        }
    }
    renderer.set_color(Color::BLACK);
}

/// Which of a note's marks is a trill
fn trill_of(score: &InterpretedScore, note: &ANote) -> Option<usize> {
    let mods = score.modnrs.get(&note.first_mod)?;
    mods.iter()
        .position(|m| m.visible && m.mod_code == MOD_TRILL)
}

/// Where a note's mark is, by its number, and whether that is above the staff. `None` if it isn't
/// drawn: staves without rhythm go with one of notation, which has the marks, frets show harmonics,
/// and the slashes of a tremolo are on the stem.
pub(crate) fn mark_place(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    note: &ANote,
    index: usize,
) -> Option<(f32, bool)> {
    let staffn = note.header.staffn;
    let tuning = ctx.tuning(staffn)?;
    let staff = ctx.get(staffn)?;
    if tuning.follows || tuning.rhythm == Rhythm::Hidden {
        return None;
    }
    let is_mark = |m: &AModNr| {
        let is_known = get_modnr_info(m.mod_code, true, false).is_some();
        m.visible && m.mod_code != MOD_CIRCLE && is_known
    };
    let stems = Stems::of(score, ctx, staffn, note.voice);
    let above = !stems.is_some_and(|s| s.shared && !s.above);
    // Those of a chord are one over another, after a wavy line.
    let mut before = 0;
    let notes = score.notes.get(&obj.header.first_sub_obj)?.iter();
    let of_voice = notes.filter(|n| n.voice == note.voice && n.header.staffn == staffn);
    let mods = |n: &ANote| score.modnrs.get(&n.first_mod).into_iter().flatten();
    let all: Vec<_> = of_voice.collect();
    let is_wavy = |n: &&ANote| {
        let mut wavy = mods(n).filter(|m| m.visible && m.mod_code == MOD_WAVY);
        wavy.next().is_some() && trill_of(score, n).is_none()
    };
    if above && all.iter().any(is_wavy) {
        before += 1;
    }
    for n in all {
        if n.first_mod == note.first_mod {
            let mut mine = mods(n);
            before += mine.by_ref().take(index).filter(|m| is_mark(m)).count();
            let is_shown = mods(n).nth(index).is_some_and(is_mark);
            let space = music_size(ctx) / 4.0;
            let away = (1.3 + 1.2 * before as f32) * space;
            let y = match (above, stems) {
                (false, Some(stems)) => stems.far + away,
                _ => top_of(score, obj, ctx, staff, note) - away,
            };
            return is_shown.then_some((y, above));
        }
        before += mods(n).filter(|m| is_mark(m)).count();
    }
    None
}

/// The string that a note is on, and what is written there. What can't be played goes on the
/// string that it is nearest to.
fn fret_text(
    score: &InterpretedScore,
    (note, asked): (&ANote, &Asked),
    place: Option<Place>,
    tuning: &Tuning,
) -> (u8, String) {
    let (string, text) = match place {
        Some(p) => (p.string, tuning.label(p, &asked.changes)),
        None => (tuning.nearest(asked), "?".into()),
    };
    let mods = score.modnrs.get(&note.first_mod);
    let harmonic = |m: &AModNr| m.mod_code == MOD_CIRCLE && m.visible;
    let text = match mods.is_some_and(|mods| mods.iter().any(harmonic)) {
        true => format!("<{text}>"),
        false => text,
    };
    // Both where it is stopped and where it is touched
    let artificial = |m: &AModNr| (is_artificial(m.mod_code) && m.visible).then(|| touched(m.data));
    let artificial = mods.and_then(|mods| mods.iter().find_map(artificial));
    let text = match (artificial, place) {
        (Some(up), Some(p)) => format!("{text}<{}>", p.fret + up),
        _ => text,
    };
    let is_ghost = |m: &AModNr| m.mod_code == MOD_GHOST && m.visible;
    let is_ghost = mods.is_some_and(|mods| mods.iter().any(is_ghost));
    // Tied to one before it
    let text = if note.tied_l || is_ghost {
        format!("({text})")
    } else {
        text
    };
    (string, text)
}

/// How far to the right what is written goes, so that the fret of an artificial harmonic is where
/// others are, and what comes after it is beside it
fn aside(text: &str, font: &TextFont) -> f32 {
    let after = text.find('<').filter(|at| *at > 0).map(|at| &text[at..]);
    after.map_or(0.0, |t| text_width(t.trim_end_matches(')'), font) / 2.0)
}

/// Where the fret of a note is on tablature: its left and right edge, top and bottom
pub(crate) fn fret_box(
    score: &InterpretedScore,
    (obj, note, notes): (&InterpretedObject, &ANote, &[ANote]),
    (staff, tuning): (&Context, &Tuning),
) -> [f32; 4] {
    let place = tuning.place_of(score, note, notes);
    let space = space(staff);
    let asked = Asked::of(score, note);
    let (string, text) = fret_text(score, (note, &asked), place, tuning);
    let font = TextFont::new("Helvetica", 0.8 * space / NUMERAL);
    let head = 1.125 * space / LINES_APART;
    let middle = d2r_sum3(staff.measure_left, obj.header.xd, note.xd) + head / 2.0;
    let y = d2r_sum(staff.staff_top, 0) + tuning.row(string) as f32 * space;
    let middle = middle + aside(&text, &font);
    let half = text_width(&text, &font).max(head) / 2.0;
    [
        middle - half,
        middle + half,
        y - space / 2.0,
        y + space / 2.0,
    ]
}
