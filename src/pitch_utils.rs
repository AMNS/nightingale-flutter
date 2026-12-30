//! Pitch utilities — port of PitchUtils.cp.
//!
//! Shared pitch-to-staff-position conversion used by both the Notelist and
//! NGL pipelines.
//!
//! Reference: Nightingale/src/Utilities/PitchUtils.cp

use crate::basic_types::Ddist;

// ===========================================================================
// Accidental codes (from NObjTypes.h)
// ===========================================================================

pub const AC_DBLFLAT: u8 = 1;
pub const AC_FLAT: u8 = 2;
pub const AC_NATURAL: u8 = 3;
pub const AC_SHARP: u8 = 4;
pub const AC_DBLSHARP: u8 = 5;

// ===========================================================================
// Pitch conversion
// ===========================================================================

/// A note as "C4", "Bb2" or "F#5": its MIDI number, letter and accidental
pub fn note_named(text: &str) -> Option<(i16, u8, u8)> {
    let mut chars = text.trim().chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let step = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let (accidental, by) = match chars.clone().next()? {
        '#' | '\u{266f}' => (b'#', 1),
        'b' | '\u{266d}' => (b'b', -1),
        _ => (b' ', 0),
    };
    if by != 0 {
        chars.next();
    }
    let octave: i16 = chars.as_str().trim().parse().ok()?;
    let number = (octave + 1) * 12 + step + by;
    (0..=127)
        .contains(&number)
        .then_some((number, letter as u8, accidental))
}

/// Marker for invalid table entries.
const XX: i8 = -99;

/// NLMIDI2HalfLn — brute-force pitch-to-staff-position conversion.
///
/// Given a MIDI note number, effective accidental code, and the half-line
/// position of middle C for the current clef, returns the half-line number
/// relative to the top staff line (0 = top line, positive = downward).
///
/// This is a direct port of NLMIDI2HalfLn from NotelistOpen.cp (line 579).
///
/// Returns `None` if the combination is invalid (e.g., C-natural can't be Db).
pub fn nl_midi_to_half_ln(note_num: u8, e_acc: u8, mid_c_half_ln: i16) -> Option<i16> {
    // Brute-force lookup table: [accidental_index][pitch_class] → half-line offset
    // Index: eAcc - AC_DBLFLAT (so 0=dblflat, 1=flat, 2=natural, 3=sharp, 4=dblsharp)
    //
    // Reference: NotelistOpen.cp lines 583-597
    #[rustfmt::skip]
    static HL_TABLE: [[i8; 12]; 5] = [
        // AC_DBLFLAT:   Dbb C#  Ebb Fbb E   Gbb Gb  Abb Ab  Bbb Cbb B
        [  1,  XX,  2,   3,  XX,  4,  XX,  5,  XX,  6,   7, XX ],
        // AC_FLAT:      C   Db  D   Eb  Fb  F   Gb  G   Ab  A   Bb  Cb
        [ XX,   1, XX,   2,   3, XX,   4, XX,   5, XX,   6,  7 ],
        // AC_NATURAL:   C   C#  D   D#  E   F   F#  G   G#  A   A#  B
        [  0,  XX,  1,  XX,   2,  3,  XX,  4,  XX,  5,  XX,  6 ],
        // AC_SHARP:     B#  C#  D   D#  E   E#  F#  G   G#  A   A#  B
        [ -1,   0, XX,   1,  XX,  2,   3, XX,   4, XX,   5, XX ],
        // AC_DBLSHARP:  C   Bx  Cx  D#  Dx  F   Ex  Fx  G#  Gx  A#  Ax
        [ XX,  -1,  0,  XX,   1, XX,   2,  3,  XX,  4,  XX,  5 ],
    ];

    if !(AC_DBLFLAT..=AC_DBLSHARP).contains(&e_acc) {
        return None;
    }

    let pitch_class = (note_num % 12) as usize;
    let acc_idx = (e_acc - AC_DBLFLAT) as usize;
    let half_steps = HL_TABLE[acc_idx][pitch_class];

    if half_steps == XX {
        return None;
    }

    let octave = (note_num as i16 / 12) - 5;
    let half_lines = octave * 7 + half_steps as i16;

    Some(-half_lines + mid_c_half_ln)
}

/// `qd2halfLn` (defs.h): quarter-lines to half-lines.
pub fn qd2half_ln(qd: i8) -> i16 {
    qd as i16 / 2
}

/// `noteOffset` (vars.h): half-lines an octave sign adds, by `octSignType - 1`.
pub const NOTE_OFFSET: [i16; 6] = [7, 14, 21, -7, -14, -21];

/// `Pitch2MIDI`: MIDI note number of a position in half-lines ABOVE middle C.
///
/// `yqpit` counts quarter-lines BELOW middle C, so a note's position here is
/// `-qd2half_ln(yqpit)`. `acc` is an accidental code, 0 for none.
pub fn pitch_to_midi(half_lines: i16, acc: u8) -> i16 {
    const HALF_LINE_TO_SEMI: [i16; 7] = [0, 2, 4, 5, 7, 9, 11];
    let mut half_steps = HALF_LINE_TO_SEMI[half_lines.rem_euclid(7) as usize];
    if acc != 0 {
        half_steps += acc as i16 - AC_NATURAL as i16;
    }
    60 + 12 * half_lines.div_euclid(7) + half_steps
}

/// ClefMiddleCHalfLn — get half-line position of middle C for a given clef.
///
/// Direct port from PitchUtils.cp (line 118).
/// Returns the staff half-line number where middle C sits.
/// Top line of staff = 0, each half-line step goes down by 1.
///
/// Clef type codes (from NObjTypes.h):
///   1=TREBLE8, 2=FRVIOLIN(unused), 3=TREBLE, 4=SOPRANO, 5=MZSOPRANO,
///   6=ALTO, 7=TRTENOR, 8=TENOR, 9=BARITONE, 10=BASS, 11=BASS8B, 12=PERC
pub fn clef_middle_c_half_ln(clef_type: u8) -> i16 {
    match clef_type {
        1 => 17,  // TREBLE8_CLEF
        3 => 10,  // TREBLE_CLEF
        4 => 8,   // SOPRANO_CLEF
        5 => 6,   // MZSOPRANO_CLEF
        6 => 4,   // ALTO_CLEF
        7 => 3,   // TRTENOR_CLEF
        8 => 2,   // TENOR_CLEF
        9 => 0,   // BARITONE_CLEF
        10 => -2, // BASS_CLEF
        11 => -9, // BASS8B_CLEF
        12 => 10, // PERC_CLEF (same as treble)
        _ => 10,  // Default to treble
    }
}

/// Half-line position to DDIST Y offset from staff top.
///
/// Each half-line = half the inter-line distance.
/// In a standard 5-line staff with staff_height, inter-line = staff_height / 4.
/// Half-line 0 = top line, half-line 8 = bottom line.
pub fn half_ln_to_yd(half_ln: i16, staff_height: Ddist) -> Ddist {
    // Inter-line distance in DDIST
    let d_interline = staff_height / 4; // For 5-line staff
                                        // Each half-line = half of d_interline
    let d_half_line = d_interline / 2;
    half_ln * d_half_line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_to_midi_known_pitches() {
        // Half-lines above middle C: C4, D4, B4, C5, B3, C3, F2.
        let midi = [0, 1, 6, 7, -1, -7, -11].map(|h| pitch_to_midi(h, 0));
        assert_eq!(midi, [60, 62, 71, 72, 59, 48, 41]);
        assert_eq!(pitch_to_midi(3, AC_NATURAL + 1), 66, "F sharp");
        assert_eq!(pitch_to_midi(-1, AC_NATURAL - 1), 58, "B flat");
    }

    #[test]
    fn test_clef_middle_c_half_ln_values() {
        assert_eq!(clef_middle_c_half_ln(3), 10); // treble
        assert_eq!(clef_middle_c_half_ln(10), -2); // bass
        assert_eq!(clef_middle_c_half_ln(6), 4); // alto
        assert_eq!(clef_middle_c_half_ln(8), 2); // tenor
    }

    #[test]
    fn test_nl_midi_to_half_ln_middle_c_treble() {
        // Middle C (MIDI 60) natural in treble clef → half-line 10
        let result = nl_midi_to_half_ln(60, AC_NATURAL, 10);
        assert_eq!(result, Some(10));
    }

    #[test]
    fn test_nl_midi_to_half_ln_e4_treble() {
        // E4 (MIDI 64) natural in treble clef → half-line 8
        let result = nl_midi_to_half_ln(64, AC_NATURAL, 10);
        assert_eq!(result, Some(8));
    }

    #[test]
    fn test_nl_midi_to_half_ln_bass_clef() {
        // Middle C (MIDI 60) natural in bass clef → half-line -2
        let result = nl_midi_to_half_ln(60, AC_NATURAL, -2);
        assert_eq!(result, Some(-2));
    }

    #[test]
    fn test_nl_midi_to_half_ln_invalid() {
        // C natural can't be Db → None
        assert!(nl_midi_to_half_ln(60, AC_FLAT, 10).is_none());
    }

    #[test]
    fn test_half_ln_to_yd() {
        // staff_height = 64 DDIST (standard), interline = 16, half-line = 8
        assert_eq!(half_ln_to_yd(0, 64), 0);
        assert_eq!(half_ln_to_yd(8, 64), 64); // bottom line of 5-line staff
        assert_eq!(half_ln_to_yd(4, 64), 32); // middle of staff
    }
}
