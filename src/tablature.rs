//! Tablature: staves whose lines are strings, with the frets of notes on them.
//!
//! OG has none. Notes on such a staff are notes like others, and also say what string they are
//! on. Their frets aren't kept, but found from what they sound like, so the two can't disagree.
//! OG can still open the files:
//!
//! - The tuning is the text of a GRAPHIC of the type for chord frames, on the staff:
//!   `TAB E2 A2 D3 G3 B3 E4 capo 2`, from the lowest string on, as in chord frames. Strings can
//!   be in any order, such as a banjo's. It says what they sound like, not how they are written.
//!   `rhythm below` or `rhythm above` after them has stems, beams, dots and rests drawn too.
//! - The string of a note is in the four bits of ANOTE that OG doesn't use any more:
//!   `rspIgnore`, `playAsCue` and `micropitch`. It counts from the highest as players do, and 0 is
//!   for any.
//!
//! What few instruments have is in modifiers of notes, with codes that OG doesn't know. It says so
//! when it draws them, so ordinary files should have none:
//!
//! - `MOD_STRING`: strings after the 15th.
//! - `MOD_CHANGE`: a pedal or lever that is down for one note, such as a pedal steel guitar has. What they do
//!   is in the tuning, after the strings: `A=5+2,10+2` raises the 5th and 10th by two semitones.
//!
//! Pedals and levers that stay down for a while are the text of another such GRAPHIC, at the sync
//! where they move: `A down, E up`. Until each moves again, the staff has another tuning
//! (`Holds`), so that one pedal alters all the strings that it does. A fret has the letters of
//! those that alter its string.
//!
//! A lute is tablature with letters for frets, as in French lute tablature: the word `letters`
//! after the strings. `a` is the open course, then `b`, `c`… for the frets, skipping `j`, `v` and
//! `w`. The highest course is on the top line, as the strings are on a guitar.

use crate::basic_types::Link;
use crate::midi::performance::sounding_key;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, GraphicType};
use std::collections::HashMap;
use std::fmt;

/// As many as four bits can say. Others are in a modifier.
pub(crate) const STRINGS_IN_BITS: u8 = 15;
/// As many as a modifier can say. A text has room for fewer.
pub const MOST_STRINGS: usize = i8::MAX as usize;
/// Codes of modifiers whose `data` is a string, and the number of a change of the tuning from 1 on
pub const MOD_STRING: u8 = 64;
pub const MOD_CHANGE: u8 = 65;
/// What a lute's frets are called, from the open course: no `j`, `v` or `w`
const LUTE_LETTERS: &str = "abcdefghiklmnopqrstuxyz";
/// As many as guitars have, without a capo
const HIGHEST_FRET: i16 = 24;
const WORD: &str = "TAB";

/// What the dialog has to choose from
pub const TUNINGS: [(&str, &str); 15] = [
    ("Guitar", "TAB E2 A2 D3 G3 B3 E4"),
    ("Guitar, drop D", "TAB D2 A2 D3 G3 B3 E4"),
    ("Guitar, DADGAD", "TAB D2 A2 D3 G3 A3 D4"),
    ("Guitar, open G", "TAB D2 G2 D3 G3 B3 D4"),
    ("Guitar, half step down", "TAB D#2 G#2 C#3 F#3 A#3 D#4"),
    ("Guitar, 7 strings", "TAB B1 E2 A2 D3 G3 B3 E4"),
    ("Bass", "TAB E1 A1 D2 G2"),
    ("Bass, 5 strings", "TAB B0 E1 A1 D2 G2"),
    ("Ukulele", "TAB G4 C4 E4 A4"),
    ("Banjo", "TAB G4 D3 G3 B3 D4"),
    ("Mandolin", "TAB G3 D4 A4 E5"),
    ("Renaissance lute", "TAB G2 C3 F3 A3 D4 G4"),
    ("Lute, letters", "TAB G2 C3 F3 A3 D4 G4 letters"),
    (
        "Pedal steel guitar, E9",
        "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 A=5+2,10+2 B=3+1,6+1 C=4+2,5+2 E=4-1,8-1 F=4+1,8+1",
    ),
    (
        "Pedal steel guitar, C6",
        "TAB C2 F2 A2 C3 E3 G3 A3 C4 E4 G4",
    ),
];
const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// A pitch's name as a tuning writes it, such as `F#3`
pub fn note_name(midi: u8) -> String {
    format!("{}{}", NAMES[midi as usize % 12], midi as i16 / 12 - 1)
}

/// Where stems are, and whether rhythm is shown at all. What it is, the notes say as on other
/// staves: durations, dots, beams and tuplets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rhythm {
    /// For a staff beside one of notation, which has it
    #[default]
    Hidden,
    Below,
    Above,
}

/// A pedal or lever, and what it does to strings, in semitones
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub name: String,
    alters: Vec<(u8, i8)>,
}

impl Change {
    /// Each string that it changes, from 1 on, and by how many semitones
    pub fn alters(&self) -> &[(u8, i8)] {
        &self.alters
    }
}

/// A note that needs a place
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub pitch: u8,
    /// 0 for any
    pub string: u8,
    /// The changes that are down, from 1 on
    pub changes: Vec<u8>,
}

impl Asked {
    pub fn of(score: &InterpretedScore, note: &ANote) -> Self {
        let data = |code| {
            let mods = score.modnrs.get(&note.first_mod);
            let mods = mods
                .into_iter()
                .flatten()
                .filter(move |m| m.mod_code == code);
            mods.filter_map(|m| u8::try_from(m.data).ok())
        };
        Self {
            pitch: sounding_key(score, note),
            string: match note.string_bits() {
                0 => data(MOD_STRING).next().unwrap_or(0),
                string => string,
            },
            changes: data(MOD_CHANGE).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tuning {
    /// MIDI numbers of the open strings without a capo, from the lowest string on
    strings: Vec<u8>,
    capo: u8,
    pub changes: Vec<Change>,
    pub rhythm: Rhythm,
    /// Whether the staff shows the notes of one above it. See `follow`.
    pub follows: bool,
    /// Whether frets are letters, as on a lute, with the highest string at the bottom
    pub letters: bool,
    /// The changes that are held down now, counting from 1. This is not in the text: it is
    /// another tuning for a while, for all strings that they alter.
    held: Vec<u8>,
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
            changes: Vec::new(),
            rhythm: Rhythm::Hidden,
            follows: false,
            letters: false,
            held: Vec::new(),
        };
        while let Some(word) = words.next() {
            if word == "capo" {
                let fret = words.next().and_then(|w| w.parse().ok());
                let fret = fret.filter(|f| (0..HIGHEST_FRET).contains(&(*f as i16)));
                tuning.capo = fret.ok_or(format!(
                    "A capo is at a fret from 0 to {}.",
                    HIGHEST_FRET - 1
                ))?;
            } else if word == "follows" {
                tuning.follows = true;
            } else if word == "letters" {
                tuning.letters = true;
            } else if word == "rhythm" {
                tuning.rhythm = match words.next() {
                    Some("below") => Rhythm::Below,
                    Some("above") => Rhythm::Above,
                    _ => return Err("Rhythm is \"below\" or \"above\".".into()),
                };
            } else if let Some((name, alters)) = word.split_once('=') {
                let alters: Option<Vec<_>> = alters.split(',').map(alter).collect();
                let is_name = !name.is_empty() && name.chars().all(char::is_alphabetic);
                let alters = alters.filter(|_| is_name).ok_or(format!(
                    "\"{word}\" is no pedal or lever. They are like A=5+2,10+2, which raises the \
                     5th and 10th strings by two semitones."
                ))?;
                let name = name.to_string();
                tuning.changes.push(Change { name, alters });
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

    /// MIDI numbers of the open strings, from the lowest
    pub fn open_strings(&self) -> &[u8] {
        &self.strings
    }

    pub fn capo(&self) -> u8 {
        self.capo
    }

    pub fn set_capo(&mut self, fret: u8) {
        self.capo = fret.min(HIGHEST_FRET as u8 - 1);
    }

    /// The same without what isn't about the instrument: capo and rhythm
    pub fn of_strings(&self) -> Self {
        Self {
            capo: 0,
            rhythm: Rhythm::Hidden,
            follows: false,
            letters: false,
            ..self.clone()
        }
    }

    pub fn held(&self) -> &[u8] {
        &self.held
    }

    /// Let pedals and levers go down or up. Those that the tuning hasn't got do nothing.
    fn hold(&mut self, moves: &[(String, bool)]) {
        for (name, down) in moves {
            let Some(i) = self.changes.iter().position(|c| c.name == *name) else {
                continue;
            };
            let which = i as u8 + 1;
            self.held.retain(|h| *h != which);
            if *down {
                self.held.push(which);
                self.held.sort_unstable();
            }
        }
    }

    pub fn strings(&self) -> usize {
        self.strings.len()
    }

    /// What a string sounds like with no finger on it. The highest is 1.
    fn open(&self, string: u8, changes: &[u8]) -> Option<i16> {
        let from_lowest = self.strings.len().checked_sub(string as usize)?;
        let open = self.strings.get(from_lowest)?;
        let changes = self.down(string, changes);
        let altered: i16 = changes.map(|(_, by)| by as i16).sum();
        Some(*open as i16 + self.capo as i16 + altered)
    }

    /// Those of the changes that do something to a string, and what: a note's own, and those
    /// that are held
    fn down<'a>(&'a self, string: u8, changes: &'a [u8]) -> impl Iterator<Item = (&'a str, i8)> {
        let own = changes.iter().filter(|c| !self.held.contains(c));
        let all = (self.held.iter())
            .chain(own)
            .filter_map(|i| self.changes.get((*i as usize).checked_sub(1)?));
        all.filter_map(move |c| {
            let (_, by) = c.alters.iter().find(|a| a.0 == string)?;
            Some((c.name.as_str(), *by))
        })
    }

    /// What is written for a note at a place: its fret, and the pedals for it
    pub fn label(&self, place: Place, changes: &[u8]) -> String {
        let names = self.down(place.string, changes).map(|c| c.0);
        let fret = match self.letters {
            true => LUTE_LETTERS
                .chars()
                .nth(place.fret as usize)
                .map_or("?".to_string(), |c| c.to_string()),
            false => place.fret.to_string(),
        };
        format!("{fret}{}", names.collect::<String>())
    }

    /// Which line of the staff a string is on, from the top: 0 for the first line
    pub fn row(&self, string: u8) -> u8 {
        string - 1
    }

    /// Where a note of a sync is played, if it can be
    pub fn place_of(
        &self,
        score: &InterpretedScore,
        note: &ANote,
        notes: &[ANote],
    ) -> Option<Place> {
        let here = |n: &&ANote| n.header.staffn == note.header.staffn && !n.rest;
        let all: Vec<_> = notes.iter().filter(here).collect();
        let asked: Vec<_> = all.iter().map(|n| Asked::of(score, n)).collect();
        let at = all.iter().position(|n| std::ptr::eq(*n, note));
        at.and_then(|i| self.places(&asked)[i])
    }

    /// The string that a note of a sync is shown on
    pub fn string_of(&self, score: &InterpretedScore, note: &ANote, notes: &[ANote]) -> u8 {
        let place = self.place_of(score, note, notes);
        place.map_or_else(|| self.nearest(&Asked::of(score, note)), |p| p.string)
    }

    /// The string with the nearest pitch
    pub fn nearest(&self, note: &Asked) -> u8 {
        let off = |s: &u8| {
            self.open(*s, &note.changes)
                .map(|o| (o - note.pitch as i16).abs())
        };
        (1..=self.strings() as u8).min_by_key(off).unwrap_or(1)
    }

    /// What a string sounds like at a fret, if that can be
    pub fn pitch(&self, place: Place, changes: &[u8]) -> Option<u8> {
        let pitch = self.open(place.string, changes)? + place.fret as i16;
        let pitch = u8::try_from(pitch).ok().filter(|p| *p < 128)?;
        self.fret(place.string, pitch, changes).map(|_| pitch)
    }

    /// The fret where a string sounds like this, if it has one
    pub fn fret(&self, string: u8, pitch: u8, changes: &[u8]) -> Option<u8> {
        let fret = pitch as i16 - self.open(string, changes)?;
        let frets = 0..=HIGHEST_FRET - self.capo as i16;
        frets.contains(&fret).then_some(fret as u8)
    }

    /// Where to play notes that sound together. Those that ask for a string get it if it is free
    /// and has them. Others get strings that are left, so that as many as possible can be
    /// played, at frets that are as low as possible. High ones count by their squares, so that
    /// the hand needn't reach far. `None` for those that can't be played.
    pub fn places(&self, notes: &[Asked]) -> Vec<Option<Place>> {
        /// More than all frets of a chord can be, and more than that
        const UNPLAYED: i64 = 1_000_000;
        const IMPOSSIBLE: i64 = 1_000_000_000;
        let on = |string, note: &Asked| {
            let fret = self.fret(string, note.pitch, &note.changes)?;
            Some(Place { string, fret })
        };
        let mut places: Vec<Option<Place>> = Vec::new();
        for note in notes {
            let is_free = |p: &Place| places.iter().flatten().all(|o| o.string != p.string);
            let place = on(note.string, note).filter(is_free);
            places.push(place);
        }
        let taken: Vec<u8> = places.iter().flatten().map(|p| p.string).collect();
        let free: Vec<u8> = (1..=self.strings() as u8)
            .filter(|s| !taken.contains(s))
            .collect();
        let left: Vec<usize> = (0..notes.len()).filter(|i| places[*i].is_none()).collect();
        // Each note can also have a string that isn't there.
        let cost = |i: usize, j: usize| match free.get(j) {
            Some(&string) => match on(string, &notes[left[i]]) {
                Some(place) => (place.fret as i64).pow(2),
                None => IMPOSSIBLE,
            },
            None => UNPLAYED,
        };
        let best = assign(left.len(), free.len() + left.len(), cost);
        for (i, j) in left.iter().zip(best) {
            places[*i] = free.get(j).and_then(|s| on(*s, &notes[*i]));
        }
        places
    }
}

/// The cheapest way to give each row a column of its own, of which there are at least as many:
/// the Hungarian algorithm, with a row after the other
fn assign(rows: usize, columns: usize, cost: impl Fn(usize, usize) -> i64) -> Vec<usize> {
    // Rows and columns count from 1 here. Column 0 is where each new row starts.
    let (mut of_row, mut of_column) = (vec![0; rows + 1], vec![0; columns + 1]);
    let mut row_of = vec![0; columns + 1];
    for row in 1..=rows {
        row_of[0] = row;
        let mut at = 0;
        let mut least = vec![i64::MAX; columns + 1];
        let mut before = vec![0; columns + 1];
        let mut seen = vec![false; columns + 1];
        while row_of[at] != 0 {
            seen[at] = true;
            let (mut step, mut next) = (i64::MAX, 0);
            for j in (1..=columns).filter(|j| !seen[*j]) {
                let i = row_of[at];
                let reduced = cost(i - 1, j - 1) - of_row[i] - of_column[j];
                if reduced < least[j] {
                    (least[j], before[j]) = (reduced, at);
                }
                if least[j] < step {
                    (step, next) = (least[j], j);
                }
            }
            for j in 0..=columns {
                if seen[j] {
                    of_row[row_of[j]] += step;
                    of_column[j] -= step;
                } else if j > 0 {
                    least[j] -= step;
                }
            }
            at = next;
        }
        while at != 0 {
            row_of[at] = row_of[before[at]];
            at = before[at];
        }
    }
    let column = |row| row_of.iter().skip(1).position(|r| *r == row);
    (1..=rows).filter_map(column).collect()
}

impl fmt::Display for Tuning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{WORD}")?;
        for s in &self.strings {
            write!(f, " {}{}", NAMES[*s as usize % 12], *s as i16 / 12 - 1)?;
        }
        for c in &self.changes {
            let alters = c
                .alters
                .iter()
                .map(|(string, by)| format!("{string}{by:+}"));
            write!(f, " {}={}", c.name, alters.collect::<Vec<_>>().join(","))?;
        }
        if self.capo > 0 {
            write!(f, " capo {}", self.capo)?;
        }
        match self.rhythm {
            Rhythm::Hidden => {}
            Rhythm::Below => write!(f, " rhythm below")?,
            Rhythm::Above => write!(f, " rhythm above")?,
        }
        if self.letters {
            write!(f, " letters")?;
        }
        if self.follows {
            write!(f, " follows")?;
        }
        Ok(())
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

/// `5+2`: a string and how much it goes up
fn alter(text: &str) -> Option<(u8, i8)> {
    let (string, by) = text.split_at(text.find(['+', '-'])?);
    let string = string.parse().ok().filter(|s| *s > 0)?;
    Some((string, by.parse().ok().filter(|b| (-24..=24).contains(b))?))
}

/// A tuning as a grid, as in a copedent: the open pitch of each string, and a column of cells for
/// each pedal or lever, one row for each string.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub open: Vec<String>,
    pub names: Vec<String>,
    pub cells: Vec<Vec<String>>,
}

/// The spare pedal and lever names that a grid has after those of the tuning
const SPARE_NAMES: &str = "ABCDEF";

impl Tuning {
    /// This tuning as a grid, with spare columns for more pedals and levers
    pub fn grid(&self) -> Grid {
        let open = self.strings.iter().map(|s| note_name(*s)).collect();
        let mut names: Vec<String> = self.changes.iter().map(|c| c.name.clone()).collect();
        for letter in SPARE_NAMES.chars() {
            if names.len() >= SPARE_NAMES.len() / 2 {
                break;
            }
            let name = letter.to_string();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let cells = (0..self.strings.len())
            .map(|row| {
                names
                    .iter()
                    .map(|name| {
                        let change = self.changes.iter().find(|c| &c.name == name);
                        let by = change
                            .and_then(|c| c.alters().iter().find(|a| a.0 as usize == row + 1));
                        by.map_or(String::new(), |(_, by)| shorthand(*by))
                    })
                    .collect()
            })
            .collect();
        Grid { open, names, cells }
    }
}

/// A change in semitones as a grid cell: `+` for one, `++` for two, and so on for the drops
fn shorthand(by: i8) -> String {
    match by {
        1 => "+".into(),
        2 => "++".into(),
        -1 => "-".into(),
        -2 => "--".into(),
        _ => format!("{by:+}"),
    }
}

/// The tuning that a grid says, with `capo` and `rhythm` as the tuning text has them
pub fn tuning_from_grid(grid: &Grid, capo: u8, rhythm: Rhythm) -> Result<Tuning, String> {
    let text = grid_text(&grid.open, &grid.names, &grid.cells)?;
    let mut tuning = Tuning::parse(&text)?;
    tuning.set_capo(capo);
    tuning.rhythm = rhythm;
    Ok(tuning)
}

/// What a grid cell does to a string, as semitones: `+` and `-` are one, `++` and `--` two, and a
/// number like `+3` is itself. A blank cell does nothing.
pub fn shift_of(cell: &str) -> Result<Option<i8>, String> {
    let cell = cell.trim();
    let bad = || format!("\"{cell}\" is no change. Use + or - (or ++, --), or a number like +3.");
    if cell.is_empty() {
        return Ok(None);
    }
    let sign = if cell.starts_with('-') { -1 } else { 1 };
    let body = cell.trim_start_matches(['+', '-']);
    let by: i8 = if body.is_empty() {
        // Only `+`s or `-`s: the number of them.
        let signs = cell.len();
        if !cell
            .chars()
            .all(|c| c == cell.chars().next().unwrap_or('+'))
        {
            return Err(bad());
        }
        signs as i8
    } else {
        body.parse().map_err(|_| bad())?
    };
    let by = sign * by;
    if (-24..=24).contains(&by) && by != 0 {
        Ok(Some(by))
    } else {
        Err(bad())
    }
}

/// The tuning text for a grid: `strings` are the open strings from the lowest, and `columns` the
/// pedal or lever names, each with its cells by string. `cells[row][column]`, as in a copedent.
pub fn grid_text(
    strings: &[String],
    columns: &[String],
    cells: &[Vec<String>],
) -> Result<String, String> {
    let mut text = WORD.to_string();
    for string in strings {
        text += " ";
        text += string.trim();
    }
    for (c, name) in columns.iter().enumerate() {
        let name = name.trim();
        if name.is_empty() || !name.chars().all(char::is_alphabetic) {
            return Err(format!(
                "\"{name}\" is no pedal or lever name. Use letters, like A or LKL."
            ));
        }
        if columns[..c].iter().any(|other| other.trim() == name) {
            return Err(format!("\"{name}\" is named twice."));
        }
        let mut entries = Vec::new();
        for (row, cell) in cells.iter().enumerate() {
            let cell = cell.get(c).map_or("", String::as_str);
            if let Some(by) = shift_of(cell)? {
                entries.push(format!("{}{:+}", row + 1, by));
            }
        }
        if !entries.is_empty() {
            text += &format!(" {name}={}", entries.join(","));
        }
    }
    Ok(text)
}

impl ANote {
    /// The string that its bits say. `Asked` has what it is altogether.
    fn string_bits(&self) -> u8 {
        (self.rsp_ignore & 1) << 3 | (self.play_as_cue as u8) << 2 | self.micropitch & 3
    }

    pub(crate) fn set_string_bits(&mut self, string: u8) {
        debug_assert!(string <= STRINGS_IN_BITS);
        self.rsp_ignore = string >> 3 & 1;
        self.play_as_cue = string & 4 != 0;
        self.micropitch = string & 3;
    }
}

/// The tuning that a GRAPHIC has, and its staff
pub(crate) fn tuning_of(score: &InterpretedScore, obj: &InterpretedObject) -> Option<(i8, Tuning)> {
    let (staffn, text) = staff_text(score, obj)?;
    Some((staffn, Tuning::parse(text).ok()?))
}

/// The staff and text of a GRAPHIC of the type that says things about tablature
pub(crate) fn staff_text<'a>(
    score: &'a InterpretedScore,
    obj: &InterpretedObject,
) -> Option<(i8, &'a str)> {
    let ObjData::Graphic(g) = &obj.data else {
        return None;
    };
    if g.graphic_type != GraphicType::GrChordFrame as i8 {
        return None;
    }
    let text = score.graphic_strings.get(&obj.header.first_sub_obj)?;
    Some((g.ext_header.staffn, text))
}

pub fn is_tab(score: &InterpretedScore, staffn: i8) -> bool {
    tab_staves(score).iter().any(|t| t.0 == staffn)
}

/// The tuning of a staff, without what pedals do to it
pub fn tuning_on(score: &InterpretedScore, staffn: i8) -> Option<Tuning> {
    let all = tab_staves(score).into_iter();
    all.filter(|t| t.0 == staffn).map(|t| t.1).next()
}

/// The tuning of a staff at an object, with the pedals that are held down there. If not
/// `with_it`, it is as it was just before.
pub fn tuning_at(
    score: &InterpretedScore,
    staffn: i8,
    link: Link,
    with_it: bool,
) -> Option<Tuning> {
    let mut tabs = [(staffn, tuning_on(score, staffn)?)];
    let holds = Holds::of(score, &tabs);
    if !holds.0.is_empty() {
        for obj in score.walk() {
            if obj.index == link && !with_it {
                break;
            }
            holds.reach(obj.index, &mut tabs);
            if obj.index == link {
                break;
            }
        }
    }
    let [(_, tuning)] = tabs;
    Some(tuning)
}

/// Where pedals and levers go down and up, by the objects where they do
#[derive(Debug, Clone, Default)]
pub struct Holds(HashMap<Link, Vec<(i8, Moves)>>);

/// Names of pedals and levers, and whether they go down
pub type Moves = Vec<(String, bool)>;

impl Holds {
    pub fn of(score: &InterpretedScore, tabs: &[(i8, Tuning)]) -> Self {
        let mut all = HashMap::<_, Vec<_>>::new();
        if tabs.iter().any(|t| !t.1.changes.is_empty()) {
            for (first, staffn, moves) in score.walk().filter_map(|o| moves_of(score, o)) {
                all.entry(first).or_default().push((staffn, moves));
            }
        }
        Self(all)
    }

    /// Going through the score, let tunings be as they are from an object on.
    pub fn reach(&self, link: Link, tabs: &mut [(i8, Tuning)]) {
        for (staffn, moves) in self.0.get(&link).into_iter().flatten() {
            for (_, tuning) in tabs.iter_mut().filter(|t| t.0 == *staffn) {
                tuning.hold(moves);
            }
        }
    }
}

/// What a GRAPHIC like `A down, E up` says that pedals and levers do from an object on: that
/// object, the staff, and the moves
pub(crate) fn moves_of(
    score: &InterpretedScore,
    obj: &InterpretedObject,
) -> Option<(Link, i8, Moves)> {
    let (staffn, text) = staff_text(score, obj)?;
    let ObjData::Graphic(g) = &obj.data else {
        return None;
    };
    Some((g.first_obj, staffn, parse_moves(text)?))
}

fn parse_moves(text: &str) -> Option<Moves> {
    let one = |text: &str| {
        let (name, way) = text.trim().split_once(' ')?;
        let down = match way {
            "down" => true,
            "up" => false,
            _ => return None,
        };
        Some((name.to_string(), down))
    };
    text.split(',').map(one).collect()
}

pub fn moves_text(moves: &[(String, bool)]) -> String {
    let one = |(name, down): &(String, bool)| {
        let way = if *down { "down" } else { "up" };
        format!("{name} {way}")
    };
    moves.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// The staves of tablature, with their tunings
pub fn tab_staves(score: &InterpretedScore) -> Vec<(i8, Tuning)> {
    // Most scores have none, and this is asked for often.
    if !score.graphic_strings.values().any(|t| t.starts_with(WORD)) {
        return Vec::new();
    }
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
        let notes = notes.iter().map(|&(pitch, string)| Asked {
            pitch,
            string,
            ..Default::default()
        });
        let all = tuning.places(&notes.collect::<Vec<_>>()).into_iter();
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
            "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 A=5+2,10+2 B=3+1,6+1 LKL=4-1,8-1 capo 1",
            "TAB E1 A1 D2 G2 rhythm below",
            "TAB E1 A1 D2 G2 capo 1 rhythm above",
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
            "TAB E2 rhythm",
            "TAB E2 A",
            "TAB E2 =1+2",
            "TAB E2 A=",
            "TAB E2 A=1",
            "TAB E2 A=0+1",
            "TAB E2 A=1+25",
            "TAB E2 A1=1+2",
            "TAB E2 rhythm E2",
        ] {
            assert!(Tuning::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn frets() {
        let guitar = tuning(GUITAR);
        assert_eq!(guitar.fret(1, 64, &[]), Some(0));
        assert_eq!(guitar.fret(6, 40, &[]), Some(0));
        assert_eq!(guitar.fret(6, 64, &[]), Some(24));
        assert_eq!(guitar.fret(6, 65, &[]), None);
        assert_eq!(guitar.fret(6, 39, &[]), None);
        assert_eq!(guitar.fret(0, 64, &[]), None);
        assert_eq!(guitar.fret(7, 64, &[]), None);
        // Counting from the capo
        let capo = tuning(&format!("{GUITAR} capo 2"));
        assert_eq!(capo.fret(1, 64, &[]), None);
        assert_eq!(capo.fret(1, 67, &[]), Some(1));
        assert_eq!(capo.fret(1, 88, &[]), Some(22));
        assert_eq!(capo.fret(1, 89, &[]), None);
    }

    #[test]
    fn the_choices_are_tunings() {
        for (name, text) in TUNINGS {
            assert_eq!(tuning(text).to_string(), text, "{name}");
        }
    }

    /// Any number of strings, and the best way is the best of all.
    #[test]
    fn many_strings() {
        let koto: Vec<_> = (0..40)
            .map(|i| NAMES[i * 7 % 12].to_string() + ["2", "3", "4"][i % 3])
            .collect();
        let koto = tuning(&format!("TAB {}", koto.join(" ")));
        assert_eq!(koto.strings(), 40);
        let chord: Vec<_> = (0..40).map(|i| (50 + i % 20, 0)).collect();
        let all = places(&koto, &chord);
        let mut strings: Vec<_> = all.iter().flatten().map(|p| p.0).collect();
        let played = strings.len();
        strings.sort_unstable();
        strings.dedup();
        assert_eq!(strings.len(), played);
        assert!(played > 30, "{played}");

        // All ways for chords of three on four strings
        let bass = tuning("TAB E1 A1 D2 G2");
        for (a, b, c) in (28..60)
            .step_by(3)
            .flat_map(|a| (28..60).step_by(5).map(move |b| (a, b, 45)))
        {
            let notes = [a, b, c].map(|p| (p, 0));
            let cost = |frets: [Option<u8>; 3]| -> u32 {
                frets
                    .iter()
                    .map(|f| f.map_or(1_000_000, |f| (f as u32).pow(2)))
                    .sum()
            };
            let got = places(&bass, &notes);
            let got = cost([0, 1, 2].map(|i| got[i].map(|p| p.1)));
            let mut least = u32::MAX;
            for ways in 0..125u32 {
                let s = [ways % 5, ways / 5 % 5, ways / 25].map(|s| s as u8);
                let clash = |i: usize, j: usize| s[i] > 0 && s[i] == s[j];
                if !(clash(0, 1) || clash(0, 2) || clash(1, 2)) {
                    least = least.min(cost([0, 1, 2].map(|i| bass.fret(s[i], notes[i].0, &[]))));
                }
            }
            assert_eq!(got, least, "{a} {b} {c}");
        }
    }

    #[test]
    fn pedals() {
        let steel = tuning("TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 A=5+2,10+2 B=3+1,6+1 E=4-1,8-1");
        // B3 on the 5th string is C#4 with pedal A, and other strings stay.
        assert_eq!(steel.fret(5, 61, &[1]), Some(0));
        assert_eq!(steel.fret(5, 59, &[1]), None);
        assert_eq!(steel.fret(4, 67, &[1]), Some(3));
        assert_eq!(steel.fret(4, 66, &[3]), Some(3));
        assert_eq!(steel.label(Place { string: 5, fret: 3 }, &[1, 2]), "3A");
        assert_eq!(steel.label(Place { string: 6, fret: 3 }, &[1, 2]), "3B");
        assert_eq!(steel.label(Place { string: 4, fret: 3 }, &[1, 2]), "3");
        // Those that the tuning doesn't have
        assert_eq!(steel.fret(5, 59, &[0, 9]), Some(0));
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

#[cfg(test)]
mod lute_tests {
    use super::*;

    #[test]
    fn a_lute_has_letters_and_its_highest_course_on_top() {
        let text = "TAB G2 C3 F3 A3 D4 G4 letters";
        let lute = Tuning::parse(text).unwrap();
        assert!(lute.letters);
        assert_eq!(lute.to_string(), text);
        let place = |string, fret| Place { string, fret };
        // The open highest course is `a`, and the frets go on through the letters, which skip j
        assert_eq!(lute.label(place(1, 0), &[]), "a");
        assert_eq!(lute.label(place(1, 2), &[]), "c");
        assert_eq!(lute.label(place(1, 9), &[]), "k");
        assert_eq!(lute.label(place(6, 0), &[]), "a");
        // Its highest course is on the top line, as in French lute tablature
        assert_eq!(lute.row(1), 0);
        assert_eq!(lute.row(6), 5);
        // A guitar has numbers, on the same lines
        let guitar = Tuning::parse("TAB G2 C3 F3 A3 D4 G4").unwrap();
        assert_eq!(guitar.row(1), 0);
        assert_eq!(guitar.label(place(1, 2), &[]), "2");
        // Notation about the instrument is what is kept
        assert!(!lute.of_strings().letters);
    }
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    #[test]
    fn a_tuning_round_trips_through_its_grid() {
        let tuning = Tuning::parse("TAB E2 A2 D3 A=1+2,3+1 B=2-2").unwrap();
        let grid = tuning.grid();
        assert_eq!(grid.open, ["E2", "A2", "D3"]);
        assert_eq!(grid.names[..2], ["A".to_string(), "B".to_string()]);
        assert_eq!(grid.cells[0][0], "++");
        assert_eq!(grid.cells[2][0], "+");
        assert_eq!(grid.cells[2][1], "");
        assert_eq!(grid.cells[1][1], "--");
        let again = tuning_from_grid(&grid, 0, Rhythm::Hidden).unwrap();
        assert_eq!(again.to_string(), tuning.to_string());
    }

    #[test]
    fn a_plain_tuning_has_spare_columns() {
        let grid = Tuning::parse("TAB E2").unwrap().grid();
        assert_eq!(grid.names, ["A", "B", "C"]);
        assert_eq!(grid.cells, vec![vec![String::new(); 3]]);
    }

    #[test]
    fn capo_and_rhythm_come_with_the_grid() {
        let grid = Tuning::parse("TAB E2 A2").unwrap().grid();
        let tuning = tuning_from_grid(&grid, 2, Rhythm::Below).unwrap();
        assert_eq!(tuning.capo(), 2);
        assert_eq!(tuning.rhythm, Rhythm::Below);
    }

    fn cells(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn shorthand_cells_mean_semitones() {
        assert_eq!(shift_of("").unwrap(), None);
        assert_eq!(shift_of("+").unwrap(), Some(1));
        assert_eq!(shift_of("++").unwrap(), Some(2));
        assert_eq!(shift_of("-").unwrap(), Some(-1));
        assert_eq!(shift_of("--").unwrap(), Some(-2));
        assert_eq!(shift_of("+3").unwrap(), Some(3));
        assert_eq!(shift_of(" -1 ").unwrap(), Some(-1));
        assert!(shift_of("+-").is_err());
        assert!(shift_of("x").is_err());
        assert!(shift_of("+0").is_err());
    }

    #[test]
    fn a_grid_becomes_a_tuning_text_that_parses() {
        let strings = names(&["E2", "A2", "C#3"]);
        let columns = names(&["A", "B"]);
        let grid = cells(&[&["+", ""], &["", "--"], &["+2", ""]]);
        let text = grid_text(&strings, &columns, &grid).unwrap();
        assert_eq!(text, "TAB E2 A2 C#3 A=1+1,3+2 B=2-2");
        let tuning = Tuning::parse(&text).unwrap();
        assert_eq!(tuning.changes.len(), 2);
    }

    #[test]
    fn a_blank_grid_is_the_plain_tuning() {
        let text = grid_text(&names(&["E2"]), &names(&["A"]), &cells(&[&[""]])).unwrap();
        assert_eq!(text, "TAB E2");
    }

    #[test]
    fn names_must_be_letters_and_unique() {
        let strings = names(&["E2"]);
        let row = cells(&[&["+", "+"]]);
        assert!(grid_text(&strings, &names(&["LKL1"]), &row).is_err());
        assert!(grid_text(&strings, &names(&[""]), &row).is_err());
        assert!(grid_text(&strings, &names(&["A", "A"]), &row).is_err());
    }
}
