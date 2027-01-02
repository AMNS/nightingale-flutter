//! Ornaments that OG doesn't have, on notation and tablature alike: falls, doits, scoops, plops,
//! bends and wavy lines. They are modifiers of notes with codes that OG doesn't know, so it says
//! that these are illegal when it draws them, and its playback skips them. Others are signs above
//! or below notes, as OG's are: snap pizzicato, inverted turns, breaths, caesuras and the fingers of a
//! right hand.

/// Down from the note, and up from it. `data` is how far: 0 to 2.
/// OG's: from one slash on a stem to six
pub const MOD_TREMOLO1: u8 = 24;
pub const MOD_TREMOLO6: u8 = 29;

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
/// How a string is played. Palm mute and let ring are for all notes that have them in a row.
pub const MOD_PALM_MUTE: u8 = 83;
pub const MOD_LET_RING: u8 = 84;
/// A tie to nothing: the note sounds on.
pub const MOD_LAISSEZ_VIBRER: u8 = 85;
/// A right hand that taps, slaps or pops the string
pub const MOD_TAP: u8 = 86;
pub const MOD_SLAP: u8 = 87;
pub const MOD_POP: u8 = 88;
/// Hardly played: in parentheses
pub const MOD_GHOST: u8 = 89;
/// Artificial harmonics, by how they are done: by touching the string with the plucking hand, with
/// the pick, by tapping it, or as on a harp. `data` is how many frets above the note that is, or 0 for
/// an octave.
pub const MOD_ARTIFICIAL: u8 = 90;
pub const MOD_PINCH: u8 = 91;
pub const MOD_TAPPED: u8 = 92;
pub const MOD_HARP: u8 = 93;
/// The vibrato bar goes down, or down and up again. `data` is how far, in quarter tones, and less
/// than 0 if it goes the other way.
pub const MOD_BAR_DIVE: u8 = 94;
pub const MOD_BAR_DIP: u8 = 95;
/// Signs of guitar music, above notes: a wah pedal, and a tap on the body of the guitar
pub const MOD_WAH_OPEN: u8 = 99;
pub const MOD_WAH_CLOSED: u8 = 100;
pub const MOD_GOLPE: u8 = 101;

/// What such a sign is called, there and in SMuFL, with its character there, which only Bravura
/// has, and its width in eighth-spaces
#[derive(Debug, Clone, Copy)]
pub(crate) struct GuitarSign {
    pub code: u8,
    pub name: &'static str,
    pub smufl: &'static str,
    pub glyph: u32,
    pub width: i16,
}

const fn sign(
    code: u8,
    name: &'static str,
    smufl: &'static str,
    glyph: u32,
    width: i16,
) -> GuitarSign {
    GuitarSign {
        code,
        name,
        smufl,
        glyph,
        width,
    }
}

/// They have no tool, but are choices for a modifier that is there.
pub(crate) const GUITAR_SIGNS: [GuitarSign; 3] = [
    sign(MOD_WAH_OPEN, "Wah open", "guitarOpenPedal", 0xE83D, 9),
    sign(MOD_WAH_CLOSED, "Wah closed", "guitarClosePedal", 0xE83F, 9),
    sign(MOD_GOLPE, "Golpe", "guitarGolpe", 0xE842, 9),
];

pub(crate) fn guitar_sign(code: u8) -> Option<&'static GuitarSign> {
    GUITAR_SIGNS.iter().find(|s| s.code == code)
}

/// Those that have no tool, but are choices for one that is there
pub(crate) const OTHER_TECHNIQUES: [(u8, &str); 5] = [
    (MOD_POP, "Pop"),
    (MOD_PINCH, "Pinch harmonic"),
    (MOD_TAPPED, "Tapped harmonic"),
    (MOD_HARP, "Harp harmonic"),
    (MOD_BAR_DIP, "Vibrato bar dip"),
];

/// What we call that in MusicXML
pub(crate) const LET_RING: &str = "let-ring";

/// Whether `draw_technique` draws it
pub(crate) fn is_technique(code: u8) -> bool {
    (MOD_PALM_MUTE..=MOD_BAR_DIP).contains(&code)
}

pub(crate) fn is_span(code: u8) -> bool {
    matches!(code, MOD_PALM_MUTE | MOD_LET_RING)
}

pub(crate) fn is_artificial(code: u8) -> bool {
    (MOD_ARTIFICIAL..=MOD_HARP).contains(&code)
}

pub(crate) fn is_bar(code: u8) -> bool {
    matches!(code, MOD_BAR_DIVE | MOD_BAR_DIP)
}

/// How many frets above its note an artificial harmonic is touched
pub(crate) fn touched(data: i8) -> u8 {
    if data > 0 {
        data as u8
    } else {
        12
    }
}

/// The letters that are written for one
pub(crate) fn letters(code: u8) -> Option<&'static str> {
    Some(match code {
        MOD_TAP => "T",
        MOD_SLAP => "S",
        MOD_POP => "P",
        MOD_ARTIFICIAL => "A.H.",
        MOD_PINCH => "P.H.",
        MOD_TAPPED => "T.H.",
        MOD_HARP => "H.H.",
        _ => return None,
    })
}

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
    (MOD_FALL..=MOD_CAESURA).contains(&code) || is_technique(code) || guitar_sign(code).is_some()
}

/// Those that a note can't have together: they go the same way from it, or to it
pub(crate) fn excludes(code: u8, other: u8) -> bool {
    const PAIRS: [[u8; 2]; 7] = [
        [MOD_WAH_OPEN, MOD_WAH_CLOSED],
        [MOD_TAP, MOD_SLAP],
        [MOD_TAP, MOD_POP],
        [MOD_SLAP, MOD_POP],
        [MOD_FALL, MOD_DOIT],
        [MOD_SCOOP, MOD_PLOP],
        [MOD_BREATH, MOD_CAESURA],
    ];
    let both = |pair: &[u8; 2]| pair.contains(&code) && pair.contains(&other);
    let kinds: [fn(u8) -> bool; 3] = [is_bend, is_artificial, is_bar];
    let same_kind = kinds.iter().any(|is| is(code) && is(other));
    code == other || same_kind || PAIRS.iter().any(both)
}

/// The `data` of a new one: a bend goes up a whole step.
pub(crate) fn usual_data(code: u8) -> i8 {
    match code {
        code if is_bend(code) || is_bar(code) => 4,
        code if is_artificial(code) => 12,
        _ => 0,
    }
}

/// OG's modifier that is a circle: a harmonic, or an open string
pub const MOD_CIRCLE: u8 = 21;
/// The farthest that a bend can go up, in quarter tones, unless it came so from MusicXML
pub(crate) const BENDS: i8 = 12;

/// The usual length of a wavy line, in half-spaces
pub(crate) const USUAL_WAVY: i8 = 6;

/// Those that have no height of their own: they are beside the note, or above all else
pub fn is_beside_note(code: u8) -> bool {
    (MOD_FALL..=MOD_BEND).contains(&code) || is_bend(code) || is_technique(code)
}

pub(crate) fn wavy_length(data: i8) -> f32 {
    let length = if data > 0 { data } else { USUAL_WAVY };
    length as f32 / 2.0
}

/// OG's mordents: with a line through it, without, and long. The first is played downward.
pub(crate) const MOD_MORDENT: u8 = 17;
pub(crate) const MOD_INV_MORDENT: u8 = 18;
pub(crate) const MOD_LONG_INVMORDENT: u8 = 31;
/// The longest that is offered
pub(crate) const WAVES: i8 = 20;

/// How many waves a mordent has: what its `data` says, which OG doesn't use, or as many as the
/// sign for it has
pub(crate) fn mordent_waves(code: u8, data: i8) -> Option<i8> {
    let usual = match code {
        MOD_MORDENT | MOD_INV_MORDENT => 2,
        MOD_LONG_INVMORDENT => 3,
        _ => return None,
    };
    Some(if (2..=WAVES).contains(&data) {
        data
    } else {
        usual
    })
}

/// The deepest dive that is offered, in quarter tones: an octave
pub(crate) const DIVES: i8 = 24;

/// The farthest up: three whole steps
pub(crate) const PULLS: i8 = 12;

/// What is written at the vibrato bar: how many whole steps, up or down
pub(crate) fn bar_label(quarter_tones: i8) -> String {
    let way = if quarter_tones < 0 { "+" } else { "-" };
    match bend_label(quarter_tones.saturating_abs()).as_str() {
        "full" => format!("{way}1"),
        label => format!("{way}{label}"),
    }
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

#[cfg(test)]
mod mordent_tests {
    use super::*;
    use crate::edit::editor::Editor;
    use crate::ngl::interpret::InterpretedScore;
    use crate::render::types::MusicGlyph;
    use crate::render::{CommandRenderer, RenderCommand};

    fn score(sign: &str) -> Editor {
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<time><beats>4</beats><beat-type>4</beat-type></time>
<clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice>
<type>whole</type><notations><ornaments>{sign}</ornaments></notations></note>
</measure></part></score-partwise>"#
        );
        Editor::open_musicxml(xml.as_bytes()).unwrap().0
    }

    fn glyphs(score: &InterpretedScore) -> Vec<u32> {
        let mut r = CommandRenderer::new();
        crate::draw::render_score(score, &mut r);
        let all = r.commands().iter().filter_map(|c| match c {
            RenderCommand::MusicChar {
                glyph: MusicGlyph::Smufl(code),
                ..
            } => Some(*code),
            _ => None,
        });
        all.filter(|g| (0xE56C..=0xE56E).contains(g) || (0xE59D..=0xE5A0).contains(g))
            .collect()
    }

    /// Signs beside a note have room there: what is before it or after it moves, and back when they go.
    #[test]
    fn signs_beside_notes_have_room() {
        use crate::edit::{marks, NoteRef};
        use crate::ngl::interpret::ObjData;
        let note = |alter: i8| {
            format!(
                "<note><pitch><step>G</step><alter>{alter}</alter><octave>4</octave></pitch><duration>1</duration>\
                 <voice>1</voice><type>32nd</type></note>"
            )
        };
        let notes: String = (0..16).map(|i| note((i == 6) as i8)).collect();
        let xml = format!(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
             <part id=\"P1\"><measure number=\"1\"><attributes><divisions>8</divisions><time><beats>2</beats>\
             <beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{notes}\
             </measure></part></score-partwise>"
        );
        let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        // One measure alone would be stretched to fill its system.
        let mut score = e.score().clone();
        let measures = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)));
        let measures: Vec<_> = measures.map(|o| o.index).collect();
        crate::respace::respace_to(&mut score, &measures[..1], 100);
        let score = &score;
        let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
        let syncs: Vec<_> = syncs.map(|o| o.index).collect();
        // How far it is from each note to the next, as a part of the whole
        let gaps = |score: &InterpretedScore| -> Vec<f32> {
            let xs: Vec<f32> = syncs
                .iter()
                .map(|s| score.get(*s).unwrap().header.xd as f32)
                .collect();
            xs.windows(2)
                .map(|x| (x[1] - x[0]) / (xs[2] - xs[1]))
                .collect()
        };
        let plain = gaps(score);
        for (code, at, gap) in [
            (MOD_FALL, 4, 4),
            (MOD_DOIT, 4, 4),
            (MOD_SCOOP, 4, 3),
            (MOD_PLOP, 4, 3),
            (MOD_BEND, 4, 4),
            (MOD_BEND_RELEASE, 4, 4),
            (MOD_PREBEND, 4, 4),
        ] {
            let mut score = score.clone();
            let note = [NoteRef {
                sync: syncs[at],
                index: 0,
            }];
            marks::toggle(&mut score, &note, code, None).unwrap();
            let new = gaps(&score);
            assert!(
                new[gap] > 1.2 * plain[gap],
                "{code}: {} {}",
                new[gap],
                plain[gap]
            );
            assert!((new[9] - plain[9]).abs() < 0.1, "{code}");
            marks::toggle(&mut score, &note, code, None).unwrap();
            let again = gaps(&score);
            assert!((again[gap] - plain[gap]).abs() < 0.1, "{code}");
        }
    }

    /// As long as `data` says, with the usual signs for the usual lengths
    #[test]
    fn mordents_have_any_length() {
        let (part, end, line) = (0xE59D, 0xE59E, 0xE59F);
        for (sign, code, usual, glyph) in [
            ("<mordent/>", MOD_MORDENT, 2, 0xE56D),
            ("<inverted-mordent/>", MOD_INV_MORDENT, 2, 0xE56C),
            (
                "<inverted-mordent long=\"yes\"/>",
                MOD_LONG_INVMORDENT,
                3,
                0xE56E,
            ),
        ] {
            let e = score(sign);
            assert_eq!(glyphs(e.score()), [glyph]);
            for data in [0, 1, -3, 21, usual] {
                assert_eq!(mordent_waves(code, data), Some(usual));
            }
            for waves in [2, 3, 5, WAVES] {
                let mut score = e.score().clone();
                let m = score.modnrs.values_mut().flatten().next().unwrap();
                assert_eq!(m.mod_code, code);
                m.data = waves;
                let mut wanted = vec![part; waves as usize - 1];
                wanted.push(end);
                wanted.extend((code == MOD_MORDENT).then_some(line));
                if waves == usual {
                    wanted = vec![glyph];
                }
                assert_eq!(glyphs(&score), wanted, "{sign}: {waves}");
                let first = score.walk().next().unwrap().index;
                let played = crate::midi::performance::perform(&score, first, None, None);
                let played = played.notes.len();
                assert_eq!(played, 2 * waves as usize - 1, "{sign}: {waves}");
            }
        }
        // A long one of the first kind comes back as that.
        let xml = score("<mordent long=\"yes\"/>").to_musicxml("");
        assert!(xml.contains("<mordent long=\"yes\"/>"), "{xml}");
    }
}
