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

/// What is wrong in a cell of a chart, which is at a row and column from 0
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub row: usize,
    pub column: usize,
    pub text: String,
}

/// The strings and changes that a chart says, or the first thing that is wrong with it. Empty rows and columns
/// are left out.
pub fn read(chart: &str) -> Result<Tuning, String> {
    let (strings, changes, problems) = examine(chart);
    match problems.into_iter().next() {
        Some(problem) => Err(problem.text),
        None => Tuning::new(strings, changes),
    }
}

/// All that is wrong with a chart. What isn't about one cell is at row 0 and column 0, where there is none.
pub fn problems(chart: &str) -> Vec<Problem> {
    let (strings, changes, mut problems) = examine(chart);
    if let (true, Err(text)) = (problems.is_empty(), Tuning::new(strings, changes)) {
        let (row, column) = (0, 0);
        problems.push(Problem { row, column, text });
    }
    problems
}

fn examine(chart: &str) -> (Vec<u8>, Vec<Change>, Vec<Problem>) {
    let mut rows = chart.split('\n').map(|line| {
        let cells = line.split('\t').map(str::trim);
        cells.collect::<Vec<_>>()
    });
    let names = rows.next().unwrap_or_default();
    let rows = (1..).zip(rows);
    let rows = rows.filter(|(_, cells)| cells.iter().any(|c| !c.is_empty()));
    let mut problems = Vec::new();
    let mut wrong = |row, column, text| problems.push(Problem { row, column, text });
    let mut strings = Vec::new();
    let mut alters = vec![Vec::new(); names.len()];
    let mut is_used = vec![false; names.len()];
    for (string, (row, cells)) in (1u8..).zip(rows) {
        let open = note_named(cells[0]).and_then(|n| u8::try_from(n.0).ok());
        let Some(open) = open.filter(|o| *o <= 127) else {
            let text =
                format!("String {string} needs a note with its octave, like F#4. C4 is middle C.");
            wrong(row, 0, text);
            continue;
        };
        strings.push(open);
        for (column, text) in cells.iter().enumerate().skip(1) {
            let Some(used) = is_used.get_mut(column).filter(|_| !text.is_empty()) else {
                continue;
            };
            *used = true;
            match shift(text, open) {
                Some(0) => {}
                Some(by) => alters[column].push((string, by)),
                None => {
                    let name = names[column];
                    let text = format!(
                        "\"{text}\" at string {string} of \"{name}\" is no change. ++ or +2 is up two \
                         semitones, - is down one, and C# is to the nearest C#."
                    );
                    wrong(row, column, text);
                }
            }
        }
    }
    strings.reverse();
    let mut changes = Vec::new();
    let mut seen = Vec::new();
    for (column, (name, alters)) in names.into_iter().zip(alters).enumerate().skip(1) {
        // One that does nothing isn't there.
        if !is_used[column] {
            continue;
        }
        if !is_name(name) {
            let text = match name {
                "" => "Each pedal and lever needs a name, such as A or LKL.".into(),
                _ => format!(
                    "\"{name}\" can't be the name of a pedal or lever. It can't have spaces, commas, \
                     equals signs or unusual characters."
                ),
            };
            wrong(0, column, text);
        } else if seen.contains(&name) {
            let text = format!("There are two pedals or levers called \"{name}\".");
            wrong(0, column, text);
        } else if !alters.is_empty() {
            changes.push(Change::new(name, alters));
        }
        seen.push(name);
    }
    (strings, changes, problems)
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

/// What a cell says after a change by some semitones, for a string as it is written. `None` if either makes no
/// sense, or it can't go there.
pub fn step(string: &str, text: &str, by: i8) -> Option<String> {
    let open = u8::try_from(note_named(string)?.0).ok()?;
    let new = shift(text, open)? as i32 + by as i32;
    let is_there = new.abs() <= FARTHEST && (0..=127).contains(&(open as i32 + new));
    is_there.then(|| match new {
        0 => String::new(),
        new => cell(open, new as i8),
    })
}

/// The same for an open string
pub fn step_string(string: &str, by: i8) -> Option<String> {
    let new = note_named(string)?.0 + by as i16;
    u8::try_from(new).ok().filter(|n| *n <= 127).map(note_name)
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

    #[test]
    fn cells_go_up_and_down() {
        let up = |text| step("B3", text, 1);
        assert_eq!(up("").as_deref(), Some("+C"));
        assert_eq!(up("+C").as_deref(), Some("++C#"));
        assert_eq!(up("2").as_deref(), Some("+3D"));
        assert_eq!(up("-").as_deref(), Some(""));
        assert_eq!(step("B3", "", -1).as_deref(), Some("-A#"));
        assert_eq!((up("x"), up("+24"), step("B", "", 1)), (None, None, None));
        assert_eq!(step_string("Bb2", 1).as_deref(), Some("B2"));
        assert_eq!(step_string("C4", -1).as_deref(), Some("B3"));
        assert_eq!((step_string("x", 1), step_string("G9", 1)), (None, None));
        // What comes out can be read again.
        for by in -12..=12 {
            let text = step("E4", "", by).unwrap();
            assert_eq!(shift(&text, 64), Some(by), "{text}");
        }
    }

    /// Each cell that is wrong is found, and no others.
    #[test]
    fn problems_are_where_they_are() {
        let all = |chart| -> Vec<(usize, usize)> {
            let all = problems(chart).into_iter();
            all.map(|p| (p.row, p.column)).collect()
        };
        assert_eq!(all("\tA\tB\nE4\t+\t-\nB3\t\t"), []);
        assert_eq!(
            all("\tA\tA\nE4\tx\t-\n\t\t\nB\t+\t\nG3\t\t+C"),
            [(1, 1), (3, 0), (4, 2), (0, 2)]
        );
        // Farther than a string can go
        assert_eq!(all("\tA\nE4\t+30"), [(1, 1)]);
        assert_eq!(all("\t\nE4\t+"), [(0, 1)]);
        // No strings
        assert_eq!(all("\tA\n\t"), [(0, 0)]);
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
