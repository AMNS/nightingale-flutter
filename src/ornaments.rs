//! Ornaments that OG doesn't have, on notation and tablature alike: falls, doits, scoops, plops,
//! bends and wavy lines. They are modifiers of notes with codes that OG doesn't know, so it says
//! that these are illegal when it draws them, and its playback skips them. Others are signs above
//! or below notes, as OG's are: snap pizzicato, inverted turns, breaths, caesuras and the fingers of a
//! right hand.

/// Down from the note, and up from it. `data` is how far: 0 to 2.
pub const MOD_FALL: u8 = 66;
pub const MOD_DOIT: u8 = 67;
/// To the note from below, and from above
pub const MOD_SCOOP: u8 = 68;
pub const MOD_PLOP: u8 = 69;
/// `data` is how far up it goes, in quarter tones: 4 for a whole step
pub const MOD_BEND: u8 = 70;
/// Vibrato, or what goes on after a trill. `data` is its length in half-spaces, or 0 for the
/// usual one.
pub const MOD_WAVY: u8 = 71;
/// Other bends, whose `data` is the same: up and back, up already when it is played, and that
/// and back
pub const MOD_BEND_RELEASE: u8 = 72;
pub const MOD_PREBEND: u8 = 73;
pub const MOD_PREBEND_RELEASE: u8 = 74;
/// A snap (Bartók) pizzicato, and a turn that starts from below
pub const MOD_SNAP: u8 = 75;
pub const MOD_INV_TURN: u8 = 76;
/// A breath and a caesura, after the note
pub const MOD_BREATH: u8 = 77;
pub const MOD_CAESURA: u8 = 78;
/// The fingers of a right hand that plucks: p, i, m and a
pub const MOD_PLUCK: u8 = 79;
pub(crate) const PLUCKS: [(&str, &str); 4] = [
    ("p", "Right hand: p (thumb)"),
    ("i", "Right hand: i (index)"),
    ("m", "Right hand: m (middle)"),
    ("a", "Right hand: a (ring)"),
];
/// OG's trill. Its `data`, which OG doesn't use, is the accidental of its other note, by OG's
/// codes: 2 for a flat, 3 for a natural and 4 for a sharp.
pub const MOD_TRILL: u8 = 11;

/// The finger of a right hand that a modifier is, by its place in `PLUCKS`
pub(crate) fn pluck(code: u8) -> Option<usize> {
    let finger = code.checked_sub(MOD_PLUCK)? as usize;
    (finger < PLUCKS.len()).then_some(finger)
}

/// The accidental of a trill
pub(crate) fn trill_accidental(code: u8, data: i8) -> Option<u8> {
    (code == MOD_TRILL && (2..=4).contains(&data)).then_some(data as u8)
}

/// Those that have no tool, but are choices for a bend that is there
pub(crate) const OTHER_BENDS: [(u8, &str); 3] = [
    (MOD_BEND_RELEASE, "Bend and release"),
    (MOD_PREBEND, "Prebend"),
    (MOD_PREBEND_RELEASE, "Prebend and release"),
];

pub(crate) fn is_bend(code: u8) -> bool {
    code == MOD_BEND || (MOD_BEND_RELEASE..=MOD_PREBEND_RELEASE).contains(&code)
}

/// Whether it is one of those here, which a note has once: the tools put them on and take them
/// off
pub fn is_ours(code: u8) -> bool {
    (MOD_FALL..=MOD_CAESURA).contains(&code)
}

/// Those that a note can't have together: they go the same way from it, or to it
pub(crate) fn excludes(code: u8, other: u8) -> bool {
    const PAIRS: [[u8; 2]; 3] = [
        [MOD_FALL, MOD_DOIT],
        [MOD_SCOOP, MOD_PLOP],
        [MOD_BREATH, MOD_CAESURA],
    ];
    let both = |pair: &[u8; 2]| pair.contains(&code) && pair.contains(&other);
    code == other || is_bend(code) && is_bend(other) || PAIRS.iter().any(both)
}

/// The `data` of a new one: a bend goes up a whole step.
pub(crate) fn usual_data(code: u8) -> i8 {
    match code {
        code if is_bend(code) => 4,
        _ => 0,
    }
}

/// OG's modifier that is a circle: a harmonic, or an open string
pub const MOD_CIRCLE: u8 = 21;
/// The farthest that a bend can go up, in quarter tones, unless it came so from MusicXML
pub(crate) const BENDS: i8 = 12;

/// The usual length of a wavy line, in half-spaces
pub(crate) const USUAL_WAVY: i8 = 6;

/// Those that are beside the note, wherever that is
pub fn is_beside_note(code: u8) -> bool {
    (MOD_FALL..=MOD_BEND).contains(&code) || is_bend(code)
}

pub(crate) fn wavy_length(data: i8) -> f32 {
    let length = if data > 0 { data } else { USUAL_WAVY };
    length as f32 / 2.0
}

/// What is written at a bend: `full` for a whole step, and otherwise how many
pub(crate) fn bend_label(quarter_tones: i8) -> String {
    let (whole, rest) = (quarter_tones / 4, quarter_tones % 4);
    let rest = ["", "¼", "½", "¾"][rest.unsigned_abs() as usize];
    match (whole, rest) {
        (1, "") => "full".into(),
        (0, rest) => rest.into(),
        (whole, rest) => format!("{whole}{rest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_of_bends() {
        let labels = [1, 2, 3, 4, 5, 6, 8, 11].map(bend_label);
        assert_eq!(labels, ["¼", "½", "¾", "full", "1¼", "1½", "2", "2¾"]);
    }
}
