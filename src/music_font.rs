//! Music font metrics — port of MusicFont.cp.
//!
//! Font-specific metrics for the current music font (Bravura/SMuFL).
//! These values are used by both layout (notelist/to_score, ngl) and
//! drawing code to compute stem positions, notehead widths, etc.
//!
//! Reference: Nightingale/src/CFilesBoth/MusicFont.cp

use crate::basic_types::Ddist;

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
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// How much larger to draw it
    pub size: f32,
    /// How far to move it down, in spaces
    pub down: f32,
}

/// See [`Fit`]. `code` is SMuFL's.
pub fn fit(code: u32) -> Fit {
    let (size, down) = match code {
        // The numerals of time signatures are 1.74 spaces high in Sonata, here 2,
        0xE080..=0xE089 => (0.87, 0.0),
        // and those of tuplets 1.25, here 1.53.
        0xE880..=0xE889 => (0.82, 0.0),
        // Rests, from an eighth to a 128th: SMuFL's belong on the middle line.
        0xE4E6 => (1.0, 0.5),
        0xE4E7 | 0xE4E8 => (1.0, -0.5),
        0xE4E9 | 0xE4EA => (1.0, -1.5),
        // Flags end where the stem does. SMuFL lets those of 32nds and shorter go further.
        0xE244 => (1.0, 0.6),
        0xE245 => (1.0, -0.69),
        0xE246 => (1.0, 1.39),
        0xE247 => (1.0, -1.5),
        0xE248 => (1.0, 2.13),
        0xE249 => (1.0, -2.32),
        _ => (1.0, 0.0),
    };
    Fit { size, down }
}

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
