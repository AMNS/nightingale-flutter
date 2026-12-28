//! A copedent: what the pedals and levers of a steel guitar do to its strings, as the usual chart
//! of them, with a column for each and a row for each string. <https://en.wikipedia.org/wiki/Copedent>
//!
//! It is only another way to see and edit the changes of a `Tuning`, which keeps them.

use crate::tablature::{is_name, Change, Tuning};

/// The most that a string can go up or down, in semitones
const FARTHEST: i8 = 24;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Copedent {
    pub names: Vec<String>,
    /// By strings, from the highest, which is the 1st, as on the staff; then by `names`
    pub cells: Vec<Vec<String>>,
}

impl Copedent {
    pub fn of(tuning: &Tuning) -> Self {
        let cell = |change: &Change, string: usize| {
            let by = change.alters().iter().find(|a| a.0 as usize == string);
            by.map_or(String::new(), |a| shift_name(a.1))
        };
        let row = |string| tuning.changes.iter().map(|c| cell(c, string)).collect();
        Self {
            names: tuning.changes.iter().map(|c| c.name.clone()).collect(),
            cells: (1..=tuning.strings()).map(row).collect(),
        }
    }

    /// A table as `Kind::Grid` has it. `labels` go before the rows.
    pub fn table(&self, labels: &[String]) -> String {
        let label = |i: usize| labels.get(i).map_or("", |l| l.as_str());
        let mut lines = vec![format!("\t{}", self.names.join("\t"))];
        if self.names.is_empty() {
            lines[0].clear();
        }
        for (i, row) in self.cells.iter().enumerate() {
            let cells = std::iter::once(label(i)).chain(row.iter().map(|c| c.as_str()));
            lines.push(cells.collect::<Vec<_>>().join("\t"));
        }
        lines.join("\n")
    }

    /// The opposite of `table`, for so many strings, or as many as it has. What is missing is
    /// empty.
    pub fn read(table: &str, strings: Option<usize>) -> Self {
        let cells = |line: &str| -> Vec<String> {
            line.split('\t').skip(1).map(|c| c.trim().into()).collect()
        };
        let mut lines = table.split('\n').map(cells);
        let names = lines.next().unwrap_or_default();
        let mut cells: Vec<_> = lines.collect();
        cells.resize(strings.unwrap_or(cells.len()), Vec::new());
        for row in &mut cells {
            row.resize(names.len(), String::new());
        }
        Self { names, cells }
    }

    /// Give pedals without a name the next letters that are free.
    pub fn name_new(&mut self) {
        for i in 0..self.names.len() {
            if self.names[i].is_empty() {
                let mut free = ('A'..='Z').map(String::from);
                let name = free.find(|l| !self.names.contains(l));
                self.names[i] = name.unwrap_or(format!("P{}", i + 1));
            }
        }
    }

    /// What it says, for a tuning, or what is wrong with it
    pub fn changes(&self) -> Result<Vec<Change>, String> {
        let mut all: Vec<Change> = Vec::new();
        for (column, name) in self.names.iter().enumerate() {
            let mut alters = Vec::new();
            for (string, row) in (1..).zip(&self.cells) {
                let by = shift(&row[column]).ok_or(format!(
                    "\"{}\" at string {string} of \"{name}\" is no change. + and - are up and \
                     down a semitone, ++ and -- are two, and there can be numbers, like +3.",
                    row[column]
                ))?;
                if by != 0 {
                    alters.push((string, by));
                }
            }
            if alters.is_empty() {
                // One that does nothing isn't there.
                continue;
            }
            if !is_name(name) {
                return Err(format!(
                    "\"{name}\" can't be the name of a pedal or lever. It needs one, without \
                     spaces, commas and equals signs."
                ));
            }
            if all.iter().any(|c| c.name == *name) {
                return Err(format!("There are two pedals or levers called \"{name}\"."));
            }
            all.push(Change::new(name, alters));
        }
        Ok(all)
    }
}

/// The semitones that a cell says: 0 if it is empty
fn shift(cell: &str) -> Option<i8> {
    let only = |sign| cell.chars().all(|c| c == sign);
    let by = if only('+') {
        i8::try_from(cell.len()).ok()?
    } else if only('-') {
        -i8::try_from(cell.len()).ok()?
    } else {
        cell.parse().ok()?
    };
    (-FARTHEST..=FARTHEST).contains(&by).then_some(by)
}

/// The opposite: signs for one and two semitones, as is usual, and numbers for more
fn shift_name(by: i8) -> String {
    match by {
        1 | 2 => "+".repeat(by as usize),
        -2 | -1 => "-".repeat(-by as usize),
        _ => format!("{by:+}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablature::TUNINGS;

    fn e9() -> Tuning {
        let e9 = TUNINGS.iter().find(|t| t.0.contains("E9")).unwrap();
        Tuning::parse(e9.1).unwrap()
    }

    /// As in the charts of Nashville E9: string 1 is F#4, and pedal A raises both Bs, which are
    /// the 5th and 10th.
    #[test]
    fn e9_is_as_in_its_charts() {
        let chart = Copedent::of(&e9());
        assert_eq!(chart.names, ["A", "B", "C", "E", "F"]);
        let column = |i: usize| -> Vec<&str> { chart.cells.iter().map(|r| &*r[i]).collect() };
        assert_eq!(column(0), ["", "", "", "", "++", "", "", "", "", "++"]);
        assert_eq!(column(1), ["", "", "+", "", "", "+", "", "", "", ""]);
        assert_eq!(column(2), ["", "", "", "++", "++", "", "", "", "", ""]);
        assert_eq!(column(3), ["", "", "", "-", "", "", "", "-", "", ""]);
        // The strings it is about are Bs, and G#s for pedal B.
        let open = e9().open_strings().to_vec();
        for (string, class) in [(5, 11), (10, 11), (3, 8), (6, 8), (4, 4), (8, 4)] {
            assert_eq!(open[open.len() - string] % 12, class, "string {string}");
        }
    }

    #[test]
    fn all_tunings_come_back() {
        for (name, text) in TUNINGS {
            let tuning = Tuning::parse(text).unwrap();
            let chart = Copedent::of(&tuning);
            let strings = chart.cells.len();
            let labels: Vec<String> = (1..=strings).map(|s| s.to_string()).collect();
            let table = chart.table(&labels);
            let again = Copedent::read(&table, Some(strings));
            assert_eq!(again, chart, "{name}");
            assert_eq!(Copedent::read(&table, None), chart, "{name}");
            assert_eq!(again.changes().unwrap(), tuning.changes, "{name}");
        }
    }

    #[test]
    fn cells_are_signs_or_numbers() {
        let all = [
            ("", 0),
            ("+", 1),
            ("++", 2),
            ("-", -1),
            ("---", -3),
            ("3", 3),
            ("+3", 3),
        ];
        for (cell, by) in all {
            assert_eq!(shift(cell), Some(by), "{cell}");
        }
        for wrong in ["x", "+-", "++3", "+-3", "+25", "1.5"] {
            assert_eq!(shift(wrong), None, "{wrong}");
        }
        assert_eq!([1, -2, 3, -4].map(shift_name), ["+", "--", "+3", "-4"]);
    }

    #[test]
    fn names_can_be_anything_that_the_text_can_say() {
        let one = |names: &str| Copedent::read(&format!("\t{names}\n1\t+\t+"), Some(1)).changes();
        let names = |all: Vec<Change>| all.into_iter().map(|c| c.name).collect::<Vec<_>>();
        assert_eq!(names(one("P1\tLKL").unwrap()), ["P1", "LKL"]);
        for wrong in ["A\tA", "A\t", "A\tB C", "A\tB=", "A\tB,"] {
            assert!(one(wrong).is_err(), "{wrong}");
        }
        // Nobody asks for the name of one that does nothing.
        assert_eq!(
            names(Copedent::read("\tA\t\n1\t+\t", None).changes().unwrap()),
            ["A"]
        );
    }

    #[test]
    fn new_pedals_have_free_letters() {
        let mut chart = Copedent::of(&e9());
        chart.names.extend([String::new(), String::new()]);
        chart.name_new();
        assert_eq!(chart.names, ["A", "B", "C", "E", "F", "D", "G"]);
        // More strings are more rows below.
        let more = Copedent::read(&Copedent::of(&e9()).table(&[]), Some(12));
        assert_eq!((more.cells.len(), &*more.cells[4][0]), (12, "++"));
        assert_eq!(more.changes().unwrap(), e9().changes);
    }
}
