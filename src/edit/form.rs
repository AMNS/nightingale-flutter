//! Dialogs that ask for something, as data: the user interface shows them all in one way.

/// What a dialog shows, and asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub title: String,
    pub fields: Vec<Field>,
    /// The text of the OK button.
    pub ok: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub label: String,
    /// What goes after it, such as a unit.
    pub after: String,
    pub kind: Kind,
    /// What is there to begin with. For a check box, "1" is on; for a choice, its place in
    /// the list.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Text to read.
    Note,
    Number {
        min: i32,
        max: i32,
    },
    /// A number that need not be whole.
    Decimal {
        min: f64,
        max: f64,
    },
    Text,
    /// Text that can have several lines
    Lines,
    Check,
    /// One of a few, all shown. After a tab is the key that chooses it, with the Command key.
    Radio(Vec<String>),
    /// One of many, in a menu.
    Menu(Vec<String>),
    /// Cells in rows and columns, such as the strings of a tuning and what each pedal does to
    /// them. The value is the rows, each with its cells after tabs.
    Grid {
        columns: Vec<String>,
        rows: Vec<String>,
    },
}

impl Form {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            fields: Vec::new(),
            ok: "OK".into(),
        }
    }

    pub fn ok(mut self, text: &str) -> Self {
        self.ok = text.into();
        self
    }

    fn with(mut self, label: &str, kind: Kind, value: String) -> Self {
        self.fields.push(Field {
            label: label.into(),
            after: String::new(),
            kind,
            value,
        });
        self
    }

    pub fn note(self, text: impl AsRef<str>) -> Self {
        self.with(text.as_ref(), Kind::Note, String::new())
    }

    pub fn number(self, label: &str, value: i32, min: i32, max: i32) -> Self {
        self.with(label, Kind::Number { min, max }, value.to_string())
    }

    pub fn decimal(self, label: &str, value: f64, min: f64, max: f64) -> Self {
        self.with(label, Kind::Decimal { min, max }, value.to_string())
    }

    pub fn text(self, label: &str, value: &str) -> Self {
        self.with(label, Kind::Text, value.into())
    }

    pub fn lines(self, label: &str, value: &str) -> Self {
        self.with(label, Kind::Lines, value.into())
    }

    pub fn check(self, label: &str, on: bool) -> Self {
        self.with(label, Kind::Check, (on as u8).to_string())
    }

    pub fn radio(self, label: &str, options: &[&str], chosen: usize) -> Self {
        let options = options.iter().map(|o| o.to_string()).collect();
        self.with(label, Kind::Radio(options), chosen.to_string())
    }

    pub fn menu(self, label: &str, options: Vec<String>, chosen: usize) -> Self {
        self.with(label, Kind::Menu(options), chosen.to_string())
    }

    /// A grid of text cells. `cells` has a row for each of `rows`, and a cell for each column.
    pub fn grid(
        self,
        label: &str,
        columns: &[String],
        rows: &[String],
        cells: &[Vec<String>],
    ) -> Self {
        let value = cells
            .iter()
            .map(|row| row.join("\t"))
            .collect::<Vec<_>>()
            .join("\n");
        let kind = Kind::Grid {
            columns: columns.to_vec(),
            rows: rows.to_vec(),
        };
        self.with(label, kind, value)
    }

    /// Put something after the last field.
    pub fn after(mut self, text: &str) -> Self {
        if let Some(field) = self.fields.last_mut() {
            field.after = text.into();
        }
        self
    }

    /// The answers if nothing is changed.
    pub fn answers(&self) -> Vec<String> {
        let asked = self.fields.iter().filter(|f| f.kind != Kind::Note);
        asked.map(|f| f.value.clone()).collect()
    }
}

/// The answers, one for each field that is not a `Note`, in order.
#[derive(Clone)]
pub struct Answers<'a> {
    values: std::slice::Iter<'a, String>,
}

impl<'a> Answers<'a> {
    pub fn new(values: &'a [String]) -> Self {
        Self {
            values: values.iter(),
        }
    }

    pub fn text(&mut self) -> &'a str {
        self.values.next().map_or("", |s| s.as_str())
    }

    pub fn number(&mut self) -> i32 {
        self.text().trim().parse().unwrap_or(0)
    }

    pub fn decimal(&mut self) -> f64 {
        self.text().trim().parse().unwrap_or(0.0)
    }

    pub fn is_on(&mut self) -> bool {
        self.text() == "1"
    }

    pub fn choice(&mut self) -> usize {
        self.text().parse().unwrap_or(0)
    }

    /// The cells of a grid with `rows` rows, each row padded or cut to `columns` cells.
    pub fn grid(&mut self, rows: usize, columns: usize) -> Vec<Vec<String>> {
        let mut lines = self.text().split('\n');
        (0..rows)
            .map(|_| {
                let mut cells: Vec<String> = lines
                    .next()
                    .unwrap_or("")
                    .split('\t')
                    .map(|c| c.trim().to_string())
                    .collect();
                cells.resize(columns, String::new());
                cells
            })
            .collect()
    }
}

#[cfg(test)]
mod grid_form_tests {
    use super::*;

    #[test]
    fn a_grid_answer_comes_back_as_rows_of_cells() {
        let columns = vec!["A".to_string(), "B".to_string()];
        let rows = vec!["E2".to_string(), "A2".to_string()];
        let cells = vec![
            vec!["+".to_string(), "".to_string()],
            vec!["".to_string(), "--".to_string()],
        ];
        let form = Form::new("Tuning").grid("Pedals", &columns, &rows, &cells);
        let answers = form.answers();
        let mut asked = Answers::new(&answers);
        assert_eq!(asked.grid(2, 2), cells);
    }

    #[test]
    fn short_rows_are_padded() {
        let values = vec!["x".to_string()];
        let mut asked = Answers::new(&values);
        assert_eq!(
            asked.grid(2, 2),
            vec![
                vec!["x".to_string(), String::new()],
                vec![String::new(), String::new()]
            ]
        );
    }
}
