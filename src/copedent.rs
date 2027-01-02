//! A copedent: the strings of a steel guitar, and what its pedals and levers do to them, as the usual
//! chart, with a row for each string and a column for each pedal. <https://en.wikipedia.org/wiki/Copedent>
//!
//! It is another way to see and edit a `Tuning`, which keeps what it says. A lever that stops halfway has
//! a column for that too, such as `RKR/2` beside `RKR`.

use crate::pitch_utils::note_named;
use crate::tablature::{is_name, note_name, Change, Tuning};

/// The most that a string can go up or down, in semitones
const FARTHEST: i32 = 24;

/// The chart as `Kind::Copedent` has it: lines with tabs between their cells. The first has the names of
/// the pedals. Each of the others begins with an open string, from the highest, which is the 1st.
pub fn chart(tuning: &Tuning) -> String {
    let names = tuning.changes.iter().map(|c| c.name.clone());
    let mut lines = vec![names.fold(String::new(), |line, name| line + "\t" + &name)];
    for (string, open) in (1..).zip(tuning.open_strings().iter().rev()) {
        let mut line = note_name(*open);
        for change in &tuning.changes {
            let by = change.alters().iter().find(|a| a.0 == string);
            line += "\t";
            line += &by.map_or(String::new(), |a| cell(*open, a.1));
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// The strings and changes that a chart says, or what is wrong with it. Empty rows and columns are left out.
pub fn read(chart: &str) -> Result<Tuning, String> {
    let mut lines = chart.split('\n').map(|line| {
        let cells = line.split('\t').map(str::trim);
        cells.collect::<Vec<_>>()
    });
    let names = lines.next().unwrap_or_default();
    let rows = lines.filter(|row| row.iter().any(|c| !c.is_empty()));
    let mut strings = Vec::new();
    let mut alters = vec![Vec::new(); names.len()];
    for (string, row) in (1u8..).zip(rows) {
        let open = note_named(row[0]).and_then(|n| u8::try_from(n.0).ok());
        let open = open.filter(|o| *o <= 127).ok_or(format!(
            "String {string} needs a note with its octave, like F#4. C4 is middle C."
        ))?;
        for (column, text) in row.iter().enumerate().skip(1) {
            let name = names.get(column).copied().unwrap_or_default();
            let by = shift(text, open).ok_or(format!(
                "\"{text}\" at string {string} of \"{name}\" is no change. ++ or +2 is up two \
                 semitones, - is down one, and C# is to the nearest C#."
            ))?;
            if let Some(all) = alters.get_mut(column).filter(|_| by != 0) {
                all.push((string, by));
            }
        }
        strings.push(open);
    }
    strings.reverse();
    let mut changes: Vec<Change> = Vec::new();
    for (name, alters) in names.into_iter().zip(alters).skip(1) {
        // One that does nothing isn't there.
        if alters.is_empty() {
            continue;
        }
        if !is_name(name) {
            return Err(match name {
                "" => "Each pedal and lever needs a name, such as A or LKL.".into(),
                _ => format!(
                    "\"{name}\" can't be the name of a pedal or lever. It can't have spaces, commas, \
                     equals signs or unusual characters."
                ),
            });
        }
        if changes.iter().any(|c| c.name == name) {
            return Err(format!("There are two pedals or levers called \"{name}\"."));
        }
        changes.push(Change::new(name, alters));
    }
    Tuning::new(strings, changes)
}

/// What a cell says: how far up or down, and what the string is then, such as `++C#`
fn cell(open: u8, by: i8) -> String {
    // Signs for one and two semitones, as is usual, and numbers for more
    let sign = match by {
        1 | 2 => "+".repeat(by as usize),
        -2 | -1 => "-".repeat(-by as usize),
        _ => format!("{by:+}"),
    };
    let to = (open as i16 + by as i16).clamp(0, 127) as u8;
    let name = note_name(to);
    // A number before it would look like one with the octave.
    let class = name.trim_end_matches(|c: char| c == '-' || c.is_ascii_digit());
    sign + class
}

/// How many semitones up a cell says, for a string with this pitch: 0 if it is empty
fn shift(cell: &str, open: u8) -> Option<i8> {
    // Some systems make one dash of two hyphens.
    let cell = cell.replace('—', "--").replace(['–', '−'], "-");
    let at = cell.find(|c: char| c.is_ascii_alphabetic());
    let (amount, note) = cell.split_at(at.unwrap_or(cell.len()));
    let (amount, note) = (amount.trim(), note.trim());
    let only = |sign| !amount.is_empty() && amount.chars().all(|c| c == sign);
    let len = amount.len() as i32;
    let by = match () {
        _ if amount.is_empty() => None,
        _ if only('+') => Some(len),
        _ if only('-') => Some(-len),
        _ => Some(amount.parse::<i32>().ok()?),
    };
    let to = match note {
        "" => None,
        // In any octave
        note => Some(note_named(&format!("{note}4"))?.0 as i32),
    };
    let by = match (by, to) {
        (None, None) => 0,
        (Some(by), None) => by,
        (None, Some(to)) => (to - open as i32 + 5).rem_euclid(12) - 5,
        // They have to agree.
        (Some(by), Some(to)) => Some(by).filter(|by| (open as i32 + by - to) % 12 == 0)?,
    };
    let is_there = (0..=127).contains(&(open as i32 + by));
    (by.abs() <= FARTHEST && is_there).then_some(by as i8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablature::TUNINGS;

    fn preset(name: &str) -> Tuning {
        let found = TUNINGS.iter().find(|t| t.0 == name).unwrap();
        Tuning::parse(found.1).unwrap()
    }

    /// As in the charts of Nashville E9: string 1 is F#4, and pedal A raises both Bs, which are
    /// the 5th and 10th.
    #[test]
    fn e9_is_as_in_its_charts() {
        let expected = [
            "\tA\tB\tC\tE\tF",
            "F#4\t\t\t\t\t",
            "D#4\t\t\t\t\t",
            "G#4\t\t+A\t\t\t",
            "E4\t\t\t++F#\t-D#\t+F",
            "B3\t++C#\t\t++C#\t\t",
            "G#3\t\t+A\t\t\t",
            "F#3\t\t\t\t\t",
            "E3\t\t\t\t-D#\t+F",
            "D3\t\t\t\t\t",
            "B2\t++C#\t\t\t\t",
        ];
        let chart = chart(&preset("Pedal steel guitar, E9"));
        assert_eq!(chart.split('\n').collect::<Vec<_>>(), expected);
    }

    /// Geoff Chirgwin's Derby, as he wrote it down: three pedals, and five levers of which one stops halfway
    #[test]
    fn a_lever_can_stop_halfway() {
        let written = "\tLKL\tLKV\tLKR\tA\tB\tC\tRKL\tRKR/2\tRKR
F#4\t\t\t\t\t\t\t++G#\t\t
D#4\t\t\t\t\t\t\t+E\t-D\t--C#
G#4\t\t\t\t\t+A\t\t\t\t
E4\t+F\t\t-Eb\t\t\t++F#\t\t\t
B3\t\t-Bb\t\t++C#\t\t++C#\t\t\t
G#3\t\t\t\t\t+A\t\t\t—F#\t--F#
F#3\t\t\t\t\t\t\t++G#\t\t
E3\t+F\t\t-Eb\t\t\t\t\t\t
D3\t\t\t\t\t\t\t\t-C#\t-C#
B2\t\t-Bb\t\t++C#\t\t\t\t\t";
        let own = preset("Pedal steel guitar, E9, 5 levers");
        assert_eq!(read(written).unwrap(), own);
    }

    #[test]
    fn all_tunings_come_back() {
        for (name, text) in TUNINGS {
            let tuning = Tuning::parse(text).unwrap();
            let again = read(&chart(&tuning)).unwrap();
            assert_eq!(again.open_strings(), tuning.open_strings(), "{name}");
            assert_eq!(again.changes, tuning.changes, "{name}");
        }
    }

    #[test]
    fn a_change_can_be_written_in_many_ways() {
        const B3: u8 = 59;
        for (text, by) in [
            ("", 0),
            ("++", 2),
            ("+2", 2),
            ("2", 2),
            ("C#", 2),
            ("db", 2),
            ("++C#", 2),
            ("+2 C#", 2),
            ("-", -1),
            ("−1", -1),
            ("—", -2),
            ("A", -2),
            ("+3", 3),
            ("F", 6),
            ("E", 5),
            ("F#", -5),
            ("-12B", -12),
        ] {
            assert_eq!(shift(text, B3), Some(by), "{text}");
        }
        for text in ["+-", "x", "+C#", "H", "+25", "++C#4x"] {
            assert_eq!(shift(text, B3), None, "{text}");
        }
        assert_eq!(shift("-3", 2), None, "below all notes");
    }

    /// What is empty is left out, and what is wrong is said.
    #[test]
    fn charts_say_what_is_wrong() {
        let short = read("\tA\t\tB\nE4\t+\t\t\n\t\t\t\nB3\t\t\t").unwrap();
        assert_eq!(short.to_string(), "TAB B3 E4 A=1+1");
        for (chart, part) in [
            ("\tA\nE\t+", "String 1 needs a note"),
            ("\tA\nE4\t+\nx\t", "String 2 needs a note"),
            ("\tA\nE4\tH", "\"H\" at string 1 of \"A\""),
            ("\t\nE4\t+", "needs a name"),
            ("\tA B\nE4\t+", "can't be the name"),
            ("\tR½\nE4\t+", "can't be the name"),
            ("\tA\tA\nE4\t+\t-", "two pedals"),
            ("", "from 1 to"),
        ] {
            let why = read(chart).unwrap_err();
            assert!(why.contains(part), "{chart:?}: {why}");
        }
    }
}
