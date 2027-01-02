//! Drawing chord frames, with the fretboards that SMuFL has, and the pedals of a harp. See `chord_frame` and
//! `harp`.

use crate::chord_frame::ChordFrame;
use crate::harp::{HarpPedals, LEFT};
use crate::render::types::{MusicGlyph, TextFont};
use crate::render::MusicRenderer;

/// SMuFL's fretboards: of 3 strings, the same with a nut, of 4 strings, and so on
const FRETBOARD: u32 = 0xE850;
const FINGER: u32 = 0xE858;
const NOT_PLAYED: u32 = 0xE859;
const OPEN: u32 = 0xE85A;

// Bravura's measurements, where 1 is the size of the font, or the height of a staff. The
// origin is at the bottom left.
/// How thick strings and frets are, and from one to the next
const LINE: f32 = 0.024;
const STRING: f32 = 0.167;
const FRET: f32 = 0.25;
const HEIGHT: f32 = 1.024;
/// Half of the symbols for fingers and strings, which are around their origins
const RADIUS: f32 = 0.071;
const CROSS: f32 = 0.075;

/// Draw a frame `size` points high, but for what is above it, with its bottom left corner here.
/// `font` is for the number of the first fret.
pub fn draw_chord_frame(
    frame: &ChordFrame,
    (x, y): (f32, f32),
    (size, percent): (f32, f32),
    font: &TextFont,
    renderer: &mut dyn MusicRenderer,
) {
    let mut glyph = |code, right: f32, up: f32| {
        let glyph = MusicGlyph::smufl(code);
        renderer.music_char(x + right * size, y - up * size, glyph, percent);
    };
    let string_x = |i: usize| LINE / 2.0 + STRING * i as f32;
    let first = frame.first_fret();
    // Between the frets
    let finger_y = |fret: u8| LINE / 2.0 + FRET * (3.5 - (fret - first) as f32);
    let boards = 2 * (frame.strings.len() as u32 - 3);
    glyph(FRETBOARD + boards + (first == 1) as u32, 0.0, 0.0);
    for (i, string) in frame.strings.iter().enumerate() {
        let above = HEIGHT + LINE + CROSS;
        match string {
            None => glyph(NOT_PLAYED, string_x(i), above),
            Some(0) => glyph(OPEN, string_x(i), above),
            Some(fret) => glyph(FINGER, string_x(i), finger_y(*fret)),
        }
    }
    // Between the fingers that are its ends, and half as thick, to stay clear of the nut
    for &fret in &frame.barres {
        if let Some((from, to)) = frame.barre(fret) {
            let y = y - finger_y(fret) * size;
            let (from, to) = (x + string_x(from) * size, x + string_x(to) * size);
            renderer.line(from, y, to, y, RADIUS * size);
        }
    }
    if first > 1 {
        // Numerals are about 0.7 of a font's size, and as high here as the space of a fret.
        let height = (FRET - LINE) * size;
        let font = TextFont::new(font.name.clone(), height / 0.7);
        let right = string_x(frame.strings.len() - 1) + RADIUS + LINE;
        let up = finger_y(first) * size - height / 2.0;
        renderer.text_string(x + right * size, y - up, &format!("{first}fr"), &font);
    }
}

/// SMuFL's pedals of a harp: up for a flat, in the middle, and down for a sharp. Then what is between the feet.
const PEDAL: [u32; 3] = [0xE680, 0xE681, 0xE682];
const FEET: u32 = 0xE683;
/// How wide each of these is, and how high the last, where 1 is the size of the font
const PEDAL_WIDTH: f32 = 0.25;
const PEDAL_HEIGHT: f32 = 0.75;

/// Draw the pedals of a harp, with their bottom left corner here. The sizes are as for a frame.
pub fn draw_harp_pedals(
    pedals: &HarpPedals,
    (x, y): (f32, f32),
    (size, percent): (f32, f32),
    renderer: &mut dyn MusicRenderer,
) {
    let (left, right) = pedals.0.split_at(LEFT);
    let sign = |alter: &i8| PEDAL[(alter + 1).clamp(0, 2) as usize];
    let all = left.iter().map(sign).chain([FEET]);
    for (i, code) in all.chain(right.iter().map(sign)).enumerate() {
        let x = x + i as f32 * PEDAL_WIDTH * size;
        renderer.music_char(x, y, MusicGlyph::smufl(code), percent);
    }
}

/// How far one of these symbols goes to the left, up, to the right and down from its origin,
/// where 1 is the size of the font. `None` for others.
pub(crate) fn extent(glyph: MusicGlyph) -> Option<[f32; 4]> {
    match glyph {
        MusicGlyph::Smufl(code @ FRETBOARD..FINGER) => {
            let strings = 3 + (code - FRETBOARD) / 2;
            let width = STRING * (strings - 1) as f32 + LINE;
            Some([0.0, HEIGHT, width, 0.0])
        }
        MusicGlyph::Smufl(FINGER..=OPEN) => Some([CROSS; 4]),
        // As high as the line between the feet, for a click on any of them
        MusicGlyph::Smufl(0xE680..=FEET) => Some([0.0, PEDAL_HEIGHT, PEDAL_WIDTH, 0.0]),
        _ => None,
    }
}
