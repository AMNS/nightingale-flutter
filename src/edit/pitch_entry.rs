//! Staff position to note pitch, for note entry.
//!
//! Inverts the forward mapping in `midi::export::yqpit_to_midi_note`, so a note
//! entered at a staff position plays the pitch shown there.

use crate::pitch_utils::clef_middle_c_half_ln;

/// `yqpit` for a note at `half_ln` (half-lines from the top of the staff, as
/// `pitch_utils` counts them) in a clef of type `clef_type`.
///
/// `yqpit` is in quarter-lines relative to middle C (see `yqpit_to_midi_note`),
/// and one half-line is two quarter-lines. A note higher on the staff has a
/// smaller `half_ln`, so the difference is taken from the middle C position.
pub fn yqpit_for_staff_position(clef_type: u8, half_ln: i16) -> i8 {
    let mid_c = clef_middle_c_half_ln(clef_type);
    (2 * (mid_c - half_ln)) as i8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::export::yqpit_to_midi_note;

    #[test]
    fn treble_staff_lines_round_trip_to_known_pitches() {
        // Treble clef: top line F5 (77), bottom line E4 (64).
        let top = yqpit_for_staff_position(3, 0);
        let bottom = yqpit_for_staff_position(3, 8);
        assert_eq!(yqpit_to_midi_note(top, 0), Some(77));
        assert_eq!(yqpit_to_midi_note(bottom, 0), Some(64));
    }

    #[test]
    fn bass_staff_lines_round_trip_to_known_pitches() {
        // Bass clef: top line A3 (57), bottom line G2 (43).
        assert_eq!(
            yqpit_to_midi_note(yqpit_for_staff_position(10, 0), 0),
            Some(57)
        );
        assert_eq!(
            yqpit_to_midi_note(yqpit_for_staff_position(10, 8), 0),
            Some(43)
        );
    }

    #[test]
    fn middle_c_is_on_the_treble_ledger_line_below() {
        // Middle C (60) sits two half-lines below the bottom line of the treble staff.
        let y = yqpit_for_staff_position(3, 10);
        assert_eq!(yqpit_to_midi_note(y, 0), Some(60));
    }
}
