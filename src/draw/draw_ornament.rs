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

/// A notehead or fret
pub(super) struct At {
    pub left: f32,
    pub right: f32,
    pub y: f32,
    /// Above it, where a bend or wavy line can go
    pub top: f32,
    pub space: f32,
}

/// Draw one, or say that it is something else.
pub(super) fn draw_ornament(m: &AModNr, at: &At, renderer: &mut dyn MusicRenderer) -> bool {
    let gap = 0.2 * at.space;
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
        MOD_BEND => draw_bend(m.data, at, renderer),
        _ => return false,
    }
    true
}

/// An arrow that curves up, and how far the note goes
fn draw_bend(quarter_tones: i8, at: &At, renderer: &mut dyn MusicRenderer) {
    const STEPS: i32 = 10;
    let space = at.space;
    let width = 0.12 * space;
    let (x0, x1) = (at.right + 0.2 * space, at.right + 1.4 * space);
    let (y0, y1) = (at.y, at.top.min(at.y - 2.0 * space));
    // A quarter of an ellipse
    let point = |i: i32| {
        let turn = std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32;
        (x0 + (x1 - x0) * turn.sin(), y1 + (y0 - y1) * turn.cos())
    };
    for i in 0..STEPS {
        let (from, to) = (point(i), point(i + 1));
        renderer.line(from.0, from.1, to.0, to.1, width);
    }
    for side in [-0.3, 0.3] {
        renderer.line(x1, y1, x1 + side * space, y1 + 0.5 * space, width);
    }
    let font = TextFont::new("Helvetica", 1.4 * space);
    let text = bend_label(quarter_tones);
    let x = x1 - text_width(&text, &font) / 2.0;
    renderer.text_string(x, y1 - 0.4 * space, &text, &font);
}
