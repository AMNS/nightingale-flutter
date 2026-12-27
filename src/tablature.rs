//! Tablature: staves whose lines are strings, with the frets of notes on them.
//!
//! OG has none. Notes on such a staff are notes like others, and also say what string they are
//! on. Their frets aren't kept, but found from what they sound like, so the two can't disagree.
//! OG can still open the files:
//!
//! - The tuning is the text of a GRAPHIC of the type for chord frames, on the staff:
//!   `TAB E2 A2 D3 G3 B3 E4 capo 2`, from the lowest string on, as in chord frames. Strings can
//!   be in any order, such as a banjo's. It says what they sound like, not how they are written.
//! - The string of a note is in the four bits of ANOTE that OG doesn't use any more:
//!   `rspIgnore`, `playAsCue` and `micropitch`. So there can be 15, counting from the highest
//!   as players do, and 0 is for any.
//!
//! What more unusual instruments need has its place here. The pedals and levers of a steel
//! guitar change what `Tuning::open` gives, and are more words after the strings. A lute's
//! letters are another `label`. Its lowest courses go below the lines, where strings
//! already are if the staff has fewer lines than there are strings.

use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, GraphicType};
use std::fmt;

/// As many as four bits can say
pub const MOST_STRINGS: usize = 15;
/// As many as guitars have, without a capo
const HIGHEST_FRET: i16 = 24;
const WORD: &str = "TAB";
const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tuning {
    /// MIDI numbers of the open strings without a capo, from the lowest string on
    strings: Vec<u8>,
    capo: u8,
}

/// Where a note is played
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// From 1, the highest
    pub string: u8,
    /// Counting from the capo
    pub fret: u8,
}

impl Tuning {
    /// Read a text like `TAB E2 A2 D3 G3 B3 E4`, or say what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut words = text.split_whitespace();
        if words.next() != Some(WORD) {
            return Err(format!("A tuning starts with {WORD}."));
        }
        let mut tuning = Self {
            strings: Vec::new(),
            capo: 0,
        };
        while let Some(word) = words.next() {
            if word == "capo" {
                let fret = words.next().and_then(|w| w.parse().ok());
                let fret = fret.filter(|f| (0..HIGHEST_FRET).contains(&(*f as i16)));
                tuning.capo = fret.ok_or(format!(
                    "A capo is at a fret from 0 to {}.",
                    HIGHEST_FRET - 1
                ))?;
            } else {
                let string = midi_number(word);
                tuning.strings.push(string.ok_or(format!(
                    "\"{word}\" is no string. They are like E2 or F#3, and C4 is middle C."
                ))?);
            }
        }
        match tuning.strings.len() {
            1..=MOST_STRINGS => Ok(tuning),
            _ => Err(format!("There can be from 1 to {MOST_STRINGS} strings.")),
        }
    }

    pub fn strings(&self) -> usize {
        self.strings.len()
    }

    /// What a string sounds like with no finger on it. The highest is 1.
    fn open(&self, string: u8) -> Option<i16> {
        let from_lowest = self.strings.len().checked_sub(string as usize)?;
        let open = self.strings.get(from_lowest)?;
        Some(*open as i16 + self.capo as i16)
    }

    /// The string with the nearest pitch
    pub fn nearest(&self, pitch: u8) -> u8 {
        let off = |s: &u8| self.open(*s).map(|o| (o - pitch as i16).abs());
        (1..=self.strings() as u8).min_by_key(off).unwrap_or(1)
    }

    /// The fret where a string sounds like this, if it has one
    pub fn fret(&self, string: u8, pitch: u8) -> Option<u8> {
        let fret = pitch as i16 - self.open(string)?;
        let frets = 0..=HIGHEST_FRET - self.capo as i16;
        frets.contains(&fret).then_some(fret as u8)
    }

    /// Where to play notes that sound together: their pitches, and their strings if they have
    /// any (0 if not). Others get strings that are free, so that as many as possible can be
    /// played, at frets that are as low as possible. High ones count by their squares, so that
    /// the hand needn't reach far. `None` for those that can't be.
    pub fn places(&self, notes: &[(u8, u8)]) -> Vec<Option<Place>> {
        /// More than all frets of a chord can be
        const UNPLAYED: u32 = 10_000;
        let on = |string, pitch| {
            Some(Place {
                string,
                fret: self.fret(string, pitch)?,
            })
        };
        let bit = |p: &Option<Place>| p.map_or(0, |p| 1usize << (p.string - 1));
        let mut places: Vec<Option<Place>> = Vec::new();
        let mut taken = 0;
        for &(pitch, string) in notes {
            let place = Some(string).filter(|s| *s > 0).and_then(|s| on(s, pitch));
            let place = place.filter(|p| taken & bit(&Some(*p)) == 0);
            taken |= bit(&place);
            places.push(place);
        }

        // For each set of strings that may be taken by now, the best way to get there
        let free: Vec<usize> = (0..notes.len()).filter(|i| places[*i].is_none()).collect();
        let mut ways = std::collections::BTreeMap::from([(taken, (0, Vec::new()))]);
        for &i in &free {
            let mut next = std::collections::BTreeMap::new();
            for (taken, (cost, way)) in ways {
                let strings = (1..=self.strings() as u8).filter_map(|s| on(s, notes[i].0));
                for place in strings.map(Some).chain([None]) {
                    let bit = bit(&place);
                    if taken & bit != 0 {
                        continue;
                    }
                    let cost: u32 = cost + place.map_or(UNPLAYED, |p| (p.fret as u32).pow(2));
                    let best = next.entry(taken | bit).or_insert((u32::MAX, Vec::new()));
                    if cost < best.0 {
                        let mut way: Vec<Option<Place>> = way.clone();
                        way.push(place);
                        *best = (cost, way);
                    }
                }
            }
            ways = next;
        }
        let best = ways.into_values().min_by_key(|w| w.0);
        for (i, place) in free.into_iter().zip(best.map_or(Vec::new(), |b| b.1)) {
            places[i] = place;
        }
        places
    }
}

impl fmt::Display for Tuning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{WORD}")?;
        for s in &self.strings {
            write!(f, " {}{}", NAMES[*s as usize % 12], *s as i16 / 12 - 1)?;
        }
        match self.capo {
            0 => Ok(()),
            fret => write!(f, " capo {fret}"),
        }
    }
}

/// `C4` is 60.
fn midi_number(name: &str) -> Option<u8> {
    let step = name.chars().next()?;
    let step = NAMES.iter().position(|n| *n == step.to_string())? as i32;
    let rest = &name[1..];
    let (alter, octave) = match rest.strip_prefix('#') {
        Some(octave) => (1, octave),
        None => match rest.strip_prefix('b') {
            Some(octave) => (-1, octave),
            None => (0, rest),
        },
    };
    let octave: i32 = octave.parse().ok().filter(|o| (-1..=9).contains(o))?;
    let number = 12 * (octave + 1) + step + alter;
    u8::try_from(number).ok().filter(|n| *n < 128)
}

/// What is written for a fret
pub fn label(fret: u8) -> String {
    fret.to_string()
}

impl ANote {
    /// Its string on a staff of tablature, or 0 if that doesn't matter
    pub fn string(&self) -> u8 {
        (self.rsp_ignore & 1) << 3 | (self.play_as_cue as u8) << 2 | self.micropitch & 3
    }

    pub fn set_string(&mut self, string: u8) {
        debug_assert!(string as usize <= MOST_STRINGS);
        self.rsp_ignore = string >> 3 & 1;
        self.play_as_cue = string & 4 != 0;
        self.micropitch = string & 3;
    }
}

/// The tuning that a GRAPHIC has, and its staff
pub(crate) fn tuning_of(score: &InterpretedScore, obj: &InterpretedObject) -> Option<(i8, Tuning)> {
    let ObjData::Graphic(g) = &obj.data else {
        return None;
    };
    if g.graphic_type != GraphicType::GrChordFrame as i8 {
        return None;
    }
    let text = score.graphic_strings.get(&obj.header.first_sub_obj)?;
    Some((g.ext_header.staffn, Tuning::parse(text).ok()?))
}

/// The staves of tablature, with their tunings
pub fn tab_staves(score: &InterpretedScore) -> Vec<(i8, Tuning)> {
    score.walk().filter_map(|o| tuning_of(score, o)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUITAR: &str = "TAB E2 A2 D3 G3 B3 E4";

    fn tuning(text: &str) -> Tuning {
        Tuning::parse(text).unwrap()
    }

    /// Strings and frets
    fn places(tuning: &Tuning, notes: &[(u8, u8)]) -> Vec<Option<(u8, u8)>> {
        let all = tuning.places(notes).into_iter();
        all.map(|p| p.map(|p| (p.string, p.fret))).collect()
    }

    #[test]
    fn texts_and_back() {
        for text in [
            GUITAR,
            "TAB E1 A1 D2 G2",
            "TAB E2 A2 D3 G3 B3 E4 capo 2",
            // A banjo's highest string is the last to the thumb.
            "TAB G4 D3 G3 B3 D4",
            // A pedal steel guitar in E9, whose strings aren't in order either
            "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4",
            "TAB C-1",
        ] {
            assert_eq!(tuning(text).to_string(), text);
        }
        assert_eq!(tuning("TAB Eb2 Cb4").strings, [39, 59]);
        for text in [
            "",
            "TAB",
            "tab E2",
            "E2 A2",
            "TAB H2",
            "TAB E",
            "TAB é2",
            "TAB Eé",
            "TAB G#9",
            "TAB Cb-1",
            "TAB E2 capo",
            "TAB E2 capo 24",
            "TAB C1 C1 C1 C1 C1 C1 C1 C1 C1 C1 C1 C1 C1 C1 C1 C1",
        ] {
            assert!(Tuning::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn frets() {
        let guitar = tuning(GUITAR);
        assert_eq!(guitar.fret(1, 64), Some(0));
        assert_eq!(guitar.fret(6, 40), Some(0));
        assert_eq!(guitar.fret(6, 64), Some(24));
        assert_eq!(guitar.fret(6, 65), None);
        assert_eq!(guitar.fret(6, 39), None);
        assert_eq!(guitar.fret(0, 64), None);
        assert_eq!(guitar.fret(7, 64), None);
        // Counting from the capo
        let capo = tuning(&format!("{GUITAR} capo 2"));
        assert_eq!(capo.fret(1, 64), None);
        assert_eq!(capo.fret(1, 67), Some(1));
        assert_eq!(capo.fret(1, 88), Some(22));
        assert_eq!(capo.fret(1, 89), None);
    }

    #[test]
    fn strings_for_chords() {
        let guitar = tuning(GUITAR);
        // As low as possible
        assert_eq!(places(&guitar, &[(60, 0)]), [Some((2, 1))]);
        // C major: x32010
        let c = [48, 52, 55, 60, 64].map(|p| (p, 0));
        let open = [(5, 3), (4, 2), (3, 0), (2, 1), (1, 0)].map(Some);
        assert_eq!(places(&guitar, &c), open);
        // E4 and F4 both want the first string.
        assert_eq!(
            places(&guitar, &[(64, 0), (65, 0)]),
            [Some((2, 5)), Some((1, 1))]
        );
        // Not 6 and 15
        assert_eq!(
            places(&guitar, &[(70, 0), (74, 0)]),
            [Some((2, 11)), Some((1, 10))]
        );
        // What a note says goes first, whichever comes first.
        assert_eq!(
            places(&guitar, &[(64, 0), (65, 1), (60, 3)]),
            [Some((2, 5)), Some((1, 1)), Some((3, 5))]
        );
        // A string that doesn't have the note, or that is taken, is for others to say.
        assert_eq!(places(&guitar, &[(40, 1)]), [Some((6, 0))]);
        assert_eq!(
            places(&guitar, &[(64, 1), (65, 1)]),
            [Some((1, 0)), Some((2, 6))]
        );
        // Too low, and two for one string
        assert_eq!(
            places(&guitar, &[(30, 0), (40, 0), (41, 0)]),
            [None, Some((6, 0)), None]
        );
        assert!(places(&guitar, &[]).is_empty());
    }
}
