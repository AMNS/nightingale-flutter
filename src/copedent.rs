//! A copedent: what the pedals and levers of a steel guitar do to its strings, as the usual chart
//! of them, with a column for each and a row for each string. <https://en.wikipedia.org/wiki/Copedent>

use crate::tablature::{note_name, Tuning};

/// The chart as `Kind::Table` has it. Its rows are the strings with their pitches, from the
/// highest, which is the 1st, as on the staff.
pub fn chart(tuning: &Tuning) -> String {
    let names = tuning.changes.iter().map(|c| c.name.clone());
    let mut lines = vec![names.fold(String::new(), |line, name| line + "\t" + &name)];
    for (string, open) in (1..).zip(tuning.open_strings().iter().rev()) {
        let mut line = format!("{string}  {}", note_name(*open));
        for change in &tuning.changes {
            let by = change.alters().iter().find(|a| a.0 == string);
            line += "\t";
            line += &by.map_or(String::new(), |a| shift_name(a.1));
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// Signs for one and two semitones, as is usual, and numbers for more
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

    /// As in the charts of Nashville E9: string 1 is F#4, and pedal A raises both Bs, which are
    /// the 5th and 10th.
    #[test]
    fn e9_is_as_in_its_charts() {
        let e9 = TUNINGS.iter().find(|t| t.0.contains("E9")).unwrap();
        let expected = [
            "\tA\tB\tC\tE\tF",
            "1  F#4\t\t\t\t\t",
            "2  D#4\t\t\t\t\t",
            "3  G#4\t\t+\t\t\t",
            "4  E4\t\t\t++\t-\t+",
            "5  B3\t++\t\t++\t\t",
            "6  G#3\t\t+\t\t\t",
            "7  F#3\t\t\t\t\t",
            "8  E3\t\t\t\t-\t+",
            "9  D3\t\t\t\t\t",
            "10  B2\t++\t\t\t\t",
        ];
        let chart = chart(&Tuning::parse(e9.1).unwrap());
        assert_eq!(chart.split('\n').collect::<Vec<_>>(), expected);
        assert_eq!([1, -2, 3, -4].map(shift_name), ["+", "--", "+3", "-4"]);
    }
}
