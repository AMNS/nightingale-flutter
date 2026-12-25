//! Music font metrics — port of MusicFont.cp.
//!
//! Font-specific metrics for the current music font (Bravura/SMuFL).
//! These values are used by both layout (notelist/to_score, ngl) and
//! drawing code to compute stem positions, notehead widths, etc.
//!
//! Reference: Nightingale/src/CFilesBoth/MusicFont.cp

use crate::basic_types::Ddist;
use crate::defs::EIGHTH_L_DUR;
use crate::draw::draw_utils::REST_Y_OFFSET;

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
        0xE520 | 0xE52A => 0.36, // p, ppp
        0xE52B => 0.33,          // pp
        0xE522 | 0xE52F => 0.55, // f, ff
        0xE530 | 0xE531 => 0.62, // fff, ffff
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

/// How high Sonata's numerals are, compared with Bravura's
const TIME_NUMERALS: f32 = 0.85;
const SMALL_NUMERALS: f32 = 0.81;

/// Sonata's widths of the numerals of time signatures, from 0 on, in spaces
const DIGITS: [f32; 10] = [1.44, 1.0, 1.36, 1.3, 1.32, 1.2, 1.34, 1.36, 1.31, 1.34];
/// The same for the small ones that `MCH_idigits` lists, of tuplets and octave signs
const SMALL_DIGITS: [f32; 10] = [0.93, 0.79, 1.0, 0.98, 0.99, 0.92, 0.82, 0.93, 1.05, 0.86];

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
        let text = include_str!("../tests/og_reference/sonata_boxes.txt");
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
            (0xE56C, b'M'),
            (0xE56D, b'm'),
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
