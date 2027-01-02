//! Drawing the ornaments that OG doesn't have. See `ornaments`.

use crate::obj_types::AModNr;
use crate::ornaments::*;
use crate::render::text_width::text_width;
use crate::render::types::{MusicGlyph, TextFont};
use crate::render::MusicRenderer;

/// SMuFL's `brassScoop`, `brassDoitShort`, `brassFallLipShort`, `brassPlop` and `wiggleTrill`.
/// Those between are longer.
const SCOOP: u32 = 0xE5D0;
const DOIT: u32 = 0xE5D4;
const FALL: u32 = 0xE5D7;
const PLOP: u32 = 0xE5E0;
const WAVE: u32 = 0xEAA4;
/// How wide in Bravura, in spaces
const SCOOP_WIDTH: f32 = 1.28;
const PLOP_WIDTH: f32 = 1.17;
const WAVE_WIDTH: f32 = 0.95;
/// Between a note and what is beside it, in spaces
const GAP: f32 = 0.2;
/// Half the width of a bend's arrow
const ARROW: f32 = 0.3;

/// A notehead or fret
pub(crate) struct At {
    pub left: f32,
    pub right: f32,
    pub y: f32,
    /// Above it, where a bend or wavy line can go
    pub top: f32,
    pub space: f32,
}

/// How far one of these goes to the left, up, to the right and down from its origin in Bravura,
/// where 1 is the size of the font. `None` for others.
pub(crate) fn extent(glyph: MusicGlyph) -> Option<[f32; 4]> {
    let MusicGlyph::Smufl(code) = glyph else {
        return None;
    };
    // The longer, the wider
    let width = |least: u32| [0.32, 0.49, 1.15][(code - least) as usize];
    Some(match code {
        SCOOP => [0.0, 0.02, 0.32, 0.38],
        PLOP => [0.0, 0.38, 0.3, 0.02],
        DOIT..=0xE5D6 => [0.0, 0.36, width(DOIT), 0.04],
        FALL..=0xE5D9 => [0.0, 0.05, width(FALL), 0.35],
        WAVE => [0.04, 0.21, 0.27, -0.09],
        _ => return None,
    })
}

/// Whether it is to the left of the note, beyond its accidental
pub(crate) fn is_before(code: u8) -> bool {
    matches!(code, MOD_SCOOP | MOD_PLOP)
}

/// In spaces, how far one of these that is beside a note goes to the left of it, and to the right of where
/// its head ends
pub(crate) fn beside(m: &AModNr) -> Option<(f32, f32)> {
    let wide = |glyph: u32| extent(MusicGlyph::Smufl(glyph)).map_or(0.0, |e| 4.0 * e[2]);
    let further = m.data.clamp(0, 2) as u32;
    Some(match m.mod_code {
        MOD_FALL => (0.0, GAP + wide(FALL + further)),
        MOD_DOIT => (0.0, GAP + wide(DOIT + further)),
        MOD_SCOOP => (GAP + SCOOP_WIDTH, 0.0),
        MOD_PLOP => (GAP + PLOP_WIDTH, 0.0),
        code if is_bend(code) => {
            let (x1, x2) = bend_ends(code);
            (0.0, x2.unwrap_or(x1) + ARROW)
        }
        _ => return None,
    })
}

/// Draw a mordent that isn't as long as the sign for it, which would be at `x`, or say that it is
/// something else. It is put together from parts that SMuFL has for that.
pub(crate) fn draw_mordent(
    m: &AModNr,
    (x, y): (f32, f32),
    space: f32,
    percent: f32,
    renderer: &mut dyn MusicRenderer,
) -> bool {
    /// One wave, the last one, and a line through all, with how wide they are in Bravura
    const PART: (u32, f32) = (0xE59D, 1.05);
    const END: (u32, f32) = (0xE59E, 1.43);
    const LINE: u32 = 0xE59F;
    /// How far waves go on to the left of their place
    const BEFORE: f32 = 0.21;
    let waves = mordent_waves(m.mod_code, m.data);
    let usual = mordent_waves(m.mod_code, 0);
    let Some((waves, usual)) = waves.zip(usual).filter(|w| w.0 != w.1) else {
        return false;
    };
    let space = space * percent / 100.0;
    // The middle stays where it is.
    let mut at = x + (BEFORE - (waves - usual) as f32 * PART.1 / 2.0) * space;
    let middle = at + ((waves - 1) as f32 * PART.1 + END.1) / 2.0 * space;
    let mut glyph = |x: f32, code: u32| {
        renderer.music_char(x, y, MusicGlyph::smufl(code), percent);
    };
    for _ in 1..waves {
        glyph(at, PART.0);
        at += PART.1 * space;
    }
    glyph(at, END.0);
    if m.mod_code == MOD_MORDENT {
        glyph(middle, LINE);
    }
    true
}

/// Draw one, or say that it is something else.
pub(crate) fn draw_ornament(m: &AModNr, at: &At, renderer: &mut dyn MusicRenderer) -> bool {
    let gap = GAP * at.space;
    let further = m.data.clamp(0, 2) as u32;
    let mut glyph = |x: f32, y: f32, code: u32| {
        renderer.music_char(x, y, MusicGlyph::smufl(code), 100.0);
    };
    match m.mod_code {
        MOD_FALL => glyph(at.right + gap, at.y, FALL + further),
        MOD_DOIT => glyph(at.right + gap, at.y, DOIT + further),
        MOD_SCOOP => glyph(at.left - gap - SCOOP_WIDTH * at.space, at.y, SCOOP),
        MOD_PLOP => glyph(at.left - gap - PLOP_WIDTH * at.space, at.y, PLOP),
        MOD_WAVY => {
            let waves = (wavy_length(m.data) / WAVE_WIDTH).round().max(1.0) as i32;
            for i in 0..waves {
                glyph(at.left + i as f32 * WAVE_WIDTH * at.space, at.top, WAVE);
            }
        }
        code if is_bend(code) => draw_bend(code, m.data, at, renderer),
        _ => return false,
    }
    true
}

/// How far to the right of a note the arrow of a bend is, and that back down if there is one, in spaces
fn bend_ends(code: u8) -> (f32, Option<f32>) {
    let up = match code {
        MOD_PREBEND | MOD_PREBEND_RELEASE => 0.5,
        _ => GAP + 1.2,
    };
    let is_released = matches!(code, MOD_BEND_RELEASE | MOD_PREBEND_RELEASE);
    (up, is_released.then_some(up + 1.2))
}

/// An arrow that curves up, or goes straight up if the note is bent before it is played; how far
/// it goes; and an arrow back down if it is let go
fn draw_bend(code: u8, quarter_tones: i8, at: &At, renderer: &mut dyn MusicRenderer) {
    const STEPS: i32 = 10;
    let space = at.space;
    let width = 0.12 * space;
    let before = matches!(code, MOD_PREBEND | MOD_PREBEND_RELEASE);
    let (up, down) = bend_ends(code);
    let x1 = at.right + up * space;
    let x0 = if before { x1 } else { at.right + GAP * space };
    let (y0, y1) = (at.y, at.top.min(at.y - 2.0 * space));
    // A quarter of an ellipse
    let point = |i: i32| {
        let turn = std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32;
        (x0 + (x1 - x0) * turn.sin(), y1 + (y0 - y1) * turn.cos())
    };
    if before {
        renderer.line(x0, y0, x1, y1, width);
    } else {
        for i in 0..STEPS {
            let (from, to) = (point(i), point(i + 1));
            renderer.line(from.0, from.1, to.0, to.1, width);
        }
    }
    let mut head = |x: f32, y: f32, down: f32| {
        for side in [-ARROW, ARROW] {
            renderer.line(x, y, x + side * space, y + down * space, width);
        }
    };
    head(x1, y1, 0.5);
    if let Some(down) = down {
        let x2 = at.right + down * space;
        head(x2, y0, -0.5);
        let point = |i: i32| {
            let turn = std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32;
            (x1 + (x2 - x1) * turn.sin(), y0 + (y1 - y0) * turn.cos())
        };
        for i in 0..STEPS {
            let (from, to) = (point(i), point(i + 1));
            renderer.line(from.0, from.1, to.0, to.1, width);
        }
    }
    let font = TextFont::new("Helvetica", 1.4 * space);
    let text = bend_label(quarter_tones);
    let x = x1 - text_width(&text, &font) / 2.0;
    renderer.text_string(x, y1 - 0.4 * space, &text, &font);
}
