//! Music font metrics — port of MusicFont.cp.
//!
//! Font-specific metrics for the current music font (Bravura/SMuFL).
//! These values are used by both layout (notelist/to_score, ngl) and
//! drawing code to compute stem positions, notehead widths, etc.
//!
//! Reference: Nightingale/src/CFilesBoth/MusicFont.cp

use crate::basic_types::Ddist;
use crate::defs::EIGHTH_L_DUR;
use crate::draw::draw_utils::{sonata_char_to_smufl, REST_Y_OFFSET};
use crate::files;
use crate::prefs;
use crate::render::types::MusicGlyph;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// MusFontStemSpaceWidthDDIST — stem-space width (distance from left edge of
/// notehead to where the stem attaches on the right side for stems-up).
///
/// Port of MusFontStemSpaceWidthDDIST from MusicFont.cp.
/// For Bravura, we use the notehead width from metadata (1.18 staff spaces),
/// which maps to stemSpaceWidth = 118 (percent of interline space).
/// Sonata's stemSpaceWidth was typically ~80.
///
/// Formula: (stemSpaceWidth * lnSpace) / 100
pub fn stem_space_width_ddist(ln_space: Ddist) -> Ddist {
    // Bravura noteheadBlack bbox NE.x = 1.18 spaces → 118% of lnSpace
    // This is the distance from the left edge of the notehead to the right edge
    // where an upstem attaches.
    (118 * ln_space as i32 / 100) as Ddist
}

/// Stem space width for Bravura font, as a percentage of interline space.
pub const STEM_SPACE_WIDTH_PCT: i32 = 118;

/// What makes a character of Bravura as big as the one that OG draws, and puts it in the same
/// place. OG's positions are for Sonata, and so for Briard, whose characters have the same
/// measurements. `MCOf` in OG's resources says this for the other fonts that OG knows.
///
/// Nothing here is by eye: `corrections_follow_from_the_fonts` works each number out again
/// from the measurements of both fonts. A font like Sonata needs none of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// How much larger to draw it
    pub size: f32,
    /// How far to move it down and to the right, in spaces of a staff that it has the size for
    pub down: f32,
    pub right: f32,
}

/// See [`Fit`]. `code` is SMuFL's.
pub fn fit(code: u32) -> Fit {
    let right = match code {
        // Tails of dynamics go to the left of where SMuFL's start.
        0xE520 | 0xE52A => 0.36,                   // p, ppp
        0xE52B => 0.33,                            // pp
        0xE522 | 0xE52F | 0xE534 | 0xE535 => 0.55, // f, ff, fp, fz
        0xE530 | 0xE531 => 0.62,                   // fff, ffff
        _ => 0.0,
    };
    let (size, down) = match code {
        // The numerals of time signatures and of tuplets: as high as Sonata's, on average
        0xE080..=0xE089 => (TIME_NUMERALS, 0.0),
        0xE880..=0xE889 => (SMALL_NUMERALS, 0.0),
        // Rests, from an eighth to a 128th. OG's restYOffset, a "coarse correction to font",
        // is for Sonata. SMuFL's rests belong on the middle line, so it is taken back.
        0xE4E6..=0xE4EA => {
            let half_spaces = REST_Y_OFFSET[(code - 0xE4E6) as usize + EIGHTH_L_DUR as usize];
            (1.0, -half_spaces as f32 / 2.0)
        }
        // OG's outermost flag is at the end of the stem, and the others are inside of it
        // (DrawNote). SMuFL's flags of 32nds and shorter go past the end by this much.
        0xE244 => (1.0, 0.6),
        0xE245 => (1.0, -0.69),
        0xE246 => (1.0, 1.39),
        0xE247 => (1.0, -1.5),
        0xE248 => (1.0, 2.13),
        0xE249 => (1.0, -2.32),
        // Modifiers. OG has the same offsets for those below a note as for those above it, as
        // all of Sonata's stand on the line, or are around it. SMuFL's for below hang from it.
        0xE4A1 => (1.0, -1.01), // accent below
        0xE4AC => (1.0, -0.33), // heavy accent
        0xE4AD => (1.0, -1.34),
        0xE4A2 => (1.0, 0.17), // staccato
        0xE4A3 => (1.0, -0.17),
        0xE4A8 => (1.0, 0.26), // wedge
        0xE4A9 => (1.0, -0.9),
        0xE4A4 => (1.0, 0.1), // tenuto
        0xE4A5 => (1.0, -0.1),
        0xE4AF => (1.0, -1.74), // heavy accent and staccato
        0xE567 => (1.0, 0.44),  // turn
        0xE612 => (1.0, 0.16),  // upbow
        0xE633 => (1.0, 0.55),  // plus
        0xE614 => (0.61, 0.4),  // circle
        _ => (1.0, 0.0),
    };
    Fit { size, down, right }
}

/// Sonata's characters as OG has them in its resources, which are Briard's too: widths and boxes
const SONATA_BOXES: &str = include_str!("sonata_boxes.txt");

/// How wide a character of Sonata's kind of font is, for a font of one point: `CharWidth`
pub fn char_width(ch: u8) -> f32 {
    static WIDTHS: OnceLock<[f32; 256]> = OnceLock::new();
    let widths = WIDTHS.get_or_init(|| {
        let mut widths = [0.0; 256];
        for line in SONATA_BOXES.lines().filter(|l| !l.starts_with('#')) {
            let mut n = line.split(' ').map(|n| n.parse::<f32>().unwrap_or(0.0));
            if let (Some(ch), Some(width)) = (n.next(), n.next()) {
                widths[ch as usize & 0xFF] = width / 1000.0;
            }
        }
        widths
    });
    widths[ch as usize]
}

/// The two kinds of music font. What is drawn is asked for by SMuFL's codes, in the places
/// where such a font has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Bravura, Leland and other new ones, with the characters where SMuFL says
    Smufl,
    /// Sonata, Briard and others that OG could use, with characters of the Mac's keyboard
    Sonata,
}

/// Which kind of music font this is, if it is one
pub fn kind_of(font: &[u8]) -> Option<Kind> {
    let face = ttf_parser::Face::parse(font, 0).ok()?;
    if face.glyph_index('\u{E050}').is_some() {
        return Some(Kind::Smufl);
    }
    // A clef, a notehead and a flat are in fonts for text too, as characters, but what isn't
    // music is hardly ever as low and high as a treble clef.
    let clef = face.glyph_bounding_box(mac_glyph(&face, b'&')?)?;
    let em = face.units_per_em() as i32;
    (clef.height() as i32 > em * 5 / 4 && clef.y_min < 0).then_some(Kind::Sonata)
}

/// The glyph for a character of the Mac's, if there is something to see in it
pub fn mac_glyph(face: &ttf_parser::Face, ch: u8) -> Option<ttf_parser::GlyphId> {
    use ttf_parser::PlatformId::Macintosh;
    let subtables = face.tables().cmap.into_iter().flat_map(|c| c.subtables);
    let mac = { subtables }.find(|t| t.platform_id == Macintosh);
    let glyph = match mac {
        Some(table) => table.glyph_index(ch as u32),
        None => crate::ngl::reader::mac_roman_to_string(&[ch])
            .chars()
            .next()
            .and_then(|c| face.glyph_index(c))
            // Windows' fonts for symbols
            .or_else(|| face.glyph_index(char::from_u32(0xF000 + ch as u32)?)),
    };
    glyph.filter(|g| g.0 != 0 && face.glyph_bounding_box(*g).is_some())
}

/// The music fonts to choose from: those that come with the app, and then the user's own
pub fn choices() -> Vec<String> {
    let mut names = OURS.map(String::from).to_vec();
    names.extend(own_fonts().into_iter().map(|(name, _)| name));
    names
}

/// In the app, as `Briard.ttf` and `Bravura.otf`
const OURS: [&str; 2] = ["Briard", "Bravura"];

fn own_fonts() -> Vec<(String, PathBuf)> {
    let folder = prefs::fonts_folder().into_iter();
    let files = folder.flat_map(|f| files::in_folder(&f));
    let mut fonts: Vec<_> = files
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_string();
            let kind = kind_of(&files::read(&path).ok()?);
            (kind.is_some() && !OURS.contains(&name.as_str())).then_some((name, path))
        })
        .collect();
    fonts.sort();
    fonts
}

/// The fonts to draw with, for the renderers: the one that is chosen in Preferences, and for what
/// one of Sonata's kind doesn't have, Bravura. `folder` is where the app's own are.
pub fn chosen(folder: &Path) -> Vec<Vec<u8>> {
    let read = |path: &Path| files::read(path).ok();
    let name = prefs::with(|p| p.music_font.clone());
    let bravura = read(&folder.join("Bravura.otf"));
    let briard = || read(&folder.join("Briard.ttf"));
    let font = match name.as_str() {
        "Bravura" => None,
        "Briard" => briard(),
        _ => {
            let own = own_fonts().into_iter().find(|f| f.0 == name);
            own.and_then(|f| read(&f.1)).or_else(briard)
        }
    };
    match font {
        Some(font) if kind_of(&font) == Some(Kind::Smufl) => vec![font],
        font => { [font, bravura] }.into_iter().flatten().collect(),
    }
}

/// One character to draw: where, and how large in points
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub kind: Kind,
    /// The Mac's character or SMuFL's code
    pub code: u32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// What to draw for a symbol: characters of the font of Sonata's kind if `in_sonata` says it has
/// them, or else that of the SMuFL font.
pub fn marks(
    glyph: MusicGlyph,
    x: f32,
    y: f32,
    size: f32,
    in_sonata: impl Fn(u8) -> bool,
) -> Vec<Mark> {
    let mark = |kind, code, x, y, size| Mark {
        kind,
        code,
        x,
        y,
        size,
    };
    let space = size / 4.0;
    match glyph {
        MusicGlyph::Smufl(code) => {
            let chars = as_sonata(code);
            if chars.is_empty() || !chars.iter().all(|c| in_sonata(c.0)) {
                return vec![mark(Kind::Smufl, code, x, y, size)];
            }
            let fit = fit(code);
            let (x, y) = (x - fit.right * space, y - fit.down * space);
            let all = chars.into_iter().map(|(ch, right, down)| {
                let (x, y) = (x + right * space, y + down * space);
                mark(Kind::Sonata, ch as u32, x, y, size / fit.size)
            });
            all.collect()
        }
        MusicGlyph::Sonata(ch) if in_sonata(ch) => vec![mark(Kind::Sonata, ch as u32, x, y, size)],
        MusicGlyph::Sonata(ch) => {
            let Some(code) = sonata_char_to_smufl(ch) else {
                return Vec::new();
            };
            let fit = fit(code);
            let own = as_sonata(code).into_iter().find(|c| c.0 == ch);
            let (_, right, down) = own.unwrap_or_default();
            let (x, y) = (
                x + (fit.right - right) * space,
                y + (fit.down - down) * space,
            );
            vec![mark(Kind::Smufl, code, x, y, size * fit.size)]
        }
    }
}

/// The characters that make a SMuFL symbol in Sonata's kind of font, and how far to the right and
/// down they go from where SMuFL has it, in spaces. Empty if there are none.
pub(crate) fn as_sonata(code: u32) -> Vec<(u8, f32, f32)> {
    let one = |ch, right, down| vec![(ch, right, down)];
    let at = |ch| one(ch, 0.0, 0.0);
    /// Flags have their characters where the notehead is: from a stem up its width to the left, and
    /// a stem of an octave away.
    const FLAG: f32 = -1.125;
    const OCTAVE: f32 = 3.5;
    match code {
        // Clefs are at the bottom line; the 8s are LCGet8Pos's.
        0xE050 => one(b'&', 0.0, 1.0),
        0xE053 => vec![(b'&', 0.0, 1.0), (0xA5, 0.875, -4.0)],
        0xE052 => vec![(b'&', 0.0, 1.0), (0xA5, 0.5, 3.75)],
        0xE064 => vec![(b'?', 0.0, 3.0), (0xA5, 0.0, 3.25)],
        0xE05C => one(b'B', 0.0, 2.0),
        0xE062 => one(b'?', 0.0, 3.0),
        0xE069 => one(b'/', 0.0, 1.0),
        0xE0A0 => one(0xDD, 0.0, 1.0),
        0xE0A7..=0xE0A9 => at(0xC0),
        0xE0D2 | 0xE0D3 => at(0xE1),
        0xE26A => one(b'(', 0.0, 0.9),
        0xE26B => one(b')', 0.0, 0.9),
        0xE240 => one(b'j', FLAG, OCTAVE),
        0xE241 => one(b'J', 0.0, -OCTAVE),
        0xE242 => one(b'k', FLAG, OCTAVE),
        0xE243 => one(b'K', 0.0, -OCTAVE),
        // From 32nds on: a flag for each, FlagLeading apart
        0xE244..=0xE249 => {
            let (flags, up) = (3 + (code - 0xE244) / 2, code.is_multiple_of(2));
            let flag = |i: u32| match up {
                true => (0xFB, FLAG, 0.75 * i as f32),
                false => (0xF0, 0.0, -0.75 * i as f32),
            };
            (0..flags).map(flag).collect()
        }
        0xE4E3 => one(0xB7, 0.0, 1.0),
        // Segno and coda, which are in texts only
        0xE047 => one(b'%', 0.0, -1.48),
        0xE048 => one(0xDE, 0.0, -1.48),
        // As those above the note
        0xE4A1 => at(b'>'),
        0xE4A2 | 0xE4A3 => at(b'.'),
        0xE4A5 => at(b'-'),
        // MCH_idigits
        0xE880..=0xE889 => {
            let digits = [0xBC, 0xC1, 0xAA, 0xA3, 0xA2, 0xB0, 0xA4, 0xA6, 0xA5, 0xBB];
            at(digits[(code - 0xE880) as usize])
        }
        0xE080..=0xE089 => at(b'0' + (code - 0xE080) as u8),
        0xE534 => at(0xB6), // fp
        0xE535 => at(b'Z'), // fz
        0xE539 => at(0xEB), // sfz
        _ => {
            let ch = (0x20..=0xFF).find(|c| sonata_char_to_smufl(*c) == Some(code));
            ch.map_or(Vec::new(), at)
        }
    }
}

/// How high Sonata's numerals are, compared with Bravura's
const TIME_NUMERALS: f32 = 0.85;
const SMALL_NUMERALS: f32 = 0.81;

/// Sonata's widths of the numerals of time signatures, from 0 on, in spaces
const DIGITS: [f32; 10] = [1.44, 1.0, 1.36, 1.3, 1.32, 1.2, 1.34, 1.36, 1.31, 1.34];
/// The same for the small ones that `MCH_idigits` lists, of tuplets and octave signs
const SMALL_DIGITS: [f32; 10] = [0.93, 0.79, 1.0, 0.98, 0.99, 0.92, 0.82, 0.93, 1.05, 0.86];

/// Half of a curly brace: a character of Sonata's kind of font that is stretched upright only
pub struct BraceHalf {
    pub code: u8,
    /// Its baseline, and how many points high an em is
    pub y: f32,
    pub height: f32,
}

/// The two halves of a brace, if the font has them: `BR` in OG's PostScript (PS_Stdio.cp,
/// TEXT 130 and 131). They meet in the middle, whatever their own heights are. How wide they
/// are goes by the size of the font.
pub fn brace_halves(font: &[u8], y_top: f32, y_bottom: f32) -> Option<[BraceHalf; 2]> {
    // MCH_braceup and MCH_bracedown
    const UP: u8 = 0xA7;
    const DOWN: u8 = 0xEA;
    let face = ttf_parser::Face::parse(font, 0).ok()?;
    let em = face.units_per_em() as f32;
    let ends = |ch| {
        let ink = face.glyph_bounding_box(mac_glyph(&face, ch)?)?;
        Some((ink.y_min as f32 / em, ink.y_max as f32 / em))
    };
    let (middle, half) = ((y_top + y_bottom) / 2.0, (y_bottom - y_top) / 2.0);
    let ((up_low, up_high), (down_low, down_high)) = (ends(UP)?, ends(DOWN)?);
    let up = half / (up_high - up_low);
    let down = half / (down_high - down_low);
    Some([
        BraceHalf {
            code: UP,
            y: middle + up_low * up,
            height: up,
        },
        BraceHalf {
            code: DOWN,
            y: middle + down_high * down,
            height: down,
        },
    ])
}

/// The numerals of `n` as SMuFL's codes, with their widths in spaces: `NumToSonataStr`
pub fn numerals(n: u32, small: bool) -> Vec<(u32, f32)> {
    let digits = n.to_string().into_bytes().into_iter().map(|b| b - b'0');
    digits
        .map(|d| match small {
            true => (0xE880 + d as u32, SMALL_DIGITS[d as usize]),
            false => (0xE080 + d as u32, DIGITS[d as usize]),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Every correction is what the measurements of the two fonts say, and what is not
    /// corrected doesn't need it.
    #[test]
    fn corrections_follow_from_the_fonts() {
        // Left, bottom, right and top edges of Sonata's characters, from OG's resources
        let text = SONATA_BOXES;
        let lines = text.lines().filter(|l| !l.starts_with('#'));
        let sonata: HashMap<u8, Vec<f32>> = lines
            .map(|l| {
                let n: Vec<f32> = l.split(' ').map(|n| n.parse().unwrap()).collect();
                (n[0] as u8, n[1..].iter().map(|n| n / 250.0).collect())
            })
            .collect();
        let font = std::fs::read("assets/fonts/Bravura.otf").unwrap();
        let font = ttf_parser::Face::parse(&font, 0).unwrap();
        let bravura = |code: u32| {
            let glyph = font.glyph_index(char::from_u32(code).unwrap()).unwrap();
            let b = font.glyph_bounding_box(glyph).unwrap();
            (b.y_min as f32 / 250.0, b.y_max as f32 / 250.0)
        };
        let left = |code: u32| {
            let glyph = font.glyph_index(char::from_u32(code).unwrap()).unwrap();
            font.glyph_bounding_box(glyph).unwrap().x_min as f32 / 250.0
        };

        // vars.h
        let small: [u8; 10] = [0xBC, 0xC1, 0xAA, 0xA3, 0xA2, 0xB0, 0xA4, 0xA6, 0xA5, 0xBB];
        let digits: Vec<u8> = (b'0'..=b'9').collect();
        for (chars, first, widths) in [
            (&digits[..], 0xE080, DIGITS),
            (&small[..], 0xE880, SMALL_DIGITS),
        ] {
            let theirs: f32 = chars.iter().map(|c| sonata[c][4] - sonata[c][2]).sum();
            let ours = (first..first + 10).map(bravura).map(|(b, t)| t - b);
            let size = theirs / ours.sum::<f32>();
            assert!((fit(first).size - size).abs() < 0.005, "{first:X}: {size}");
            for (c, wide) in chars.iter().zip(widths) {
                assert!((sonata[c][0] - wide).abs() < 0.006, "{c}: {wide}");
            }
        }

        // Rests: with OG's offset, Sonata's are as far from the middle line as Bravura's are
        // without it.
        for (i, c) in [228u8, 197, 168, 244, 229].into_iter().enumerate() {
            let code = 0xE4E6 + i as u32;
            let (bottom, top) = bravura(code);
            let ours = (bottom + top) / 2.0 - fit(code).down;
            let theirs = (sonata[&c][2] + sonata[&c][4]) / 2.0;
            assert!((ours - theirs).abs() < 0.15, "{code:X}: {ours} {theirs}");
        }

        // Modifiers have their middle where Sonata's have it, and start where they do.
        for (code, c) in [
            (0xE4A0, b'>'),
            (0xE4A1, b'>'),
            (0xE4AC, b'^'),
            (0xE4AD, b'v'),
            (0xE4A2, b'.'),
            (0xE4A3, b'.'),
            (0xE4A8, 0xAE),
            (0xE4A9, b'\''),
            (0xE4A4, b'-'),
            (0xE4A5, b'-'),
            (0xE4AE, 0xAC),
            (0xE4AF, 0xE8),
            (0xE4C0, b'U'),
            (0xE4C1, b'u'),
            (0xE566, b'`'),
            (0xE567, b'T'),
            (0xE56D, b'M'),
            (0xE56C, b'm'),
            (0xE56E, 0xB5),
            (0xE610, 0xB3),
            (0xE612, 0xB2),
            (0xE633, b'+'),
            (0xE614, b'o'),
        ] {
            let ((bottom, top), box_) = (bravura(code), &sonata[&c]);
            let Fit { size, down, right } = fit(code);
            let theirs = (box_[2] + box_[4]) / 2.0;
            let ours = ((bottom + top) / 2.0 - down) * size;
            assert!((ours - theirs).abs() < 0.08, "{code:X}: {ours} {theirs}");
            let start = (left(code) + right) * size - box_[1];
            assert!(start.abs() < 0.06, "{code:X}: {start}");
        }
        for (code, c) in [
            (0xE520, b'p'),
            (0xE522, b'f'),
            (0xE52A, 0xB8),
            (0xE52B, 0xB9),
            (0xE52C, b'P'),
            (0xE52D, b'F'),
            (0xE52F, 0xC4),
            (0xE530, 0xEC),
        ] {
            let start = left(code) + fit(code).right - sonata[&c][1];
            assert!(start.abs() < 0.1, "{code:X}: {start}");
        }

        // Flags end with the stem.
        for code in 0xE240..=0xE249u32 {
            let (bottom, top) = bravura(code);
            let past = if code % 2 == 0 { top } else { bottom };
            let past = past - fit(code).down;
            assert!(past.abs() < 0.06, "{code:X}: {past}");
        }
    }

    /// Every symbol that Briard has is where Bravura's is, and as large, whichever draws it.
    #[test]
    fn both_kinds_of_font_draw_in_the_same_places() {
        let (briard, bravura) = (
            std::fs::read("assets/fonts/Briard.ttf").unwrap(),
            std::fs::read("assets/fonts/Bravura.otf").unwrap(),
        );
        assert_eq!(kind_of(&briard), Some(Kind::Sonata));
        assert_eq!(kind_of(&bravura), Some(Kind::Smufl));
        let text = std::fs::read("assets/fonts/LiberationSerif-Regular.ttf").unwrap();
        assert_eq!(kind_of(&text), None);
        let briard = ttf_parser::Face::parse(&briard, 0).unwrap();
        let bravura = ttf_parser::Face::parse(&bravura, 0).unwrap();
        // The ink of some marks: left, bottom, right and top, in spaces
        let ink = |marks: Vec<Mark>| {
            let boxes = marks.into_iter().map(|m| {
                let (font, glyph) = match m.kind {
                    Kind::Sonata => (&briard, mac_glyph(&briard, m.code as u8)),
                    Kind::Smufl => {
                        let c = char::from_u32(m.code).unwrap();
                        (&bravura, bravura.glyph_index(c))
                    }
                };
                let b = font.glyph_bounding_box(glyph?)?;
                let em = font.units_per_em() as f32;
                let (x, y) = (
                    |v| m.x + v as f32 / em * m.size,
                    |v| -m.y + v as f32 / em * m.size,
                );
                Some([x(b.x_min), y(b.y_min), x(b.x_max), y(b.y_max)])
            });
            boxes
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .reduce(|a, b| {
                    let ([l, b1, r, t], [l2, b2, r2, t2]) = (a, b);
                    [l.min(l2), b1.min(b2), r.max(r2), t.max(t2)]
                })
        };
        let has = |ch| mac_glyph(&briard, ch).is_some();
        let (mut both, mut wrong) = (0, Vec::new());
        // Not asked for so: braces, brackets, arpeggios and the parts of flags. From 32nds on,
        // flags are made of parts, and what counts there is that they start at the stem's end.
        let other = |code| {
            let parts = [0xE000, 0xE003, 0xE004, 0xE250, 0xE251, 0xE560, 0xE63C];
            parts.contains(&code) || (0xE244..=0xE249).contains(&code)
        };
        for code in (0xE000..0xE700).filter(|c| !other(*c)) {
            let f = fit(code);
            // As the drawing code asks for it: with the correction for Bravura
            let glyph = MusicGlyph::Smufl(code);
            let theirs = marks(glyph, f.right, f.down, 4.0 * f.size, has);
            if theirs.first().is_none_or(|m| m.kind == Kind::Smufl) {
                continue;
            }
            let ours = marks(glyph, f.right, f.down, 4.0 * f.size, |_| false);
            let (Some(a), Some(b)) = (ink(theirs), ink(ours)) else {
                continue;
            };
            both += 1;
            let left = a[0] - b[0];
            let middle = (a[1] + a[3] - b[1] - b[3]) / 2.0;
            if left.abs() > 0.3 || middle.abs() > 0.25 {
                wrong.push(format!("{code:X}: {left:+.2} {middle:+.2}"));
            }
        }
        println!("{both}");
        assert!(wrong.is_empty() && both > 90, "{both} {}", wrong.join("\n"));
    }

    #[test]
    fn test_stem_space_width_ddist() {
        // lnSpace=16 → 118*16/100 = 18 DDIST
        assert_eq!(stem_space_width_ddist(16), 18);
    }

    #[test]
    fn test_stem_space_width_ddist_small() {
        // lnSpace=12 → 118*12/100 = 14 DDIST
        assert_eq!(stem_space_width_ddist(12), 14);
    }
}
