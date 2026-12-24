//! Search for Notes/Rests (OG FilesSearch/SearchScore.cp). OG looks for what is in a window for
//! the pattern; here it is what is selected, or else what was last copied.

use super::{Clipboard, Done, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::edit::form::{Answers, Form};
use crate::edit::select::Selected;
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::{BTreeMap, HashSet};

/// What to compare
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pitches {
    Ignore,
    Same,
    /// The same intervals, from any note
    Transposed,
}

/// What to look for: for each note, chord or rest of one voice its highest note, if it isn't a
/// rest, its duration and its dots.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pattern {
    notes: Vec<Look>,
    pitches: Pitches,
    durations: bool,
}

/// The highest pitch, unless it is a rest, with the duration and dots
type Look = (Option<u8>, i8, u8);
/// What a voice has, in order, with the notes themselves
type Line = Vec<(Look, Vec<NoteRef>)>;

fn lines(score: &InterpretedScore, only: Option<&HashSet<NoteRef>>) -> BTreeMap<i8, Line> {
    let mut all: BTreeMap<i8, Line> = BTreeMap::new();
    for o in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
        let mut here: BTreeMap<i8, (Look, Vec<NoteRef>)> = BTreeMap::new();
        for (index, n) in score.get_notes(o.header.first_sub_obj).iter().enumerate() {
            let at = NoteRef {
                sync: o.index,
                index,
            };
            if only.is_some_and(|only| !only.contains(&at)) {
                continue;
            }
            // What is tied to it goes on sounding.
            let num = (!n.rest).then_some(n.note_num);
            let entry = here
                .entry(n.voice)
                .or_insert(((num, n.header.sub_type, n.ndots), Vec::new()));
            entry.0 .0 = entry.0 .0.max(num);
            entry.1.push(at);
        }
        for (voice, what) in here {
            all.entry(voice).or_default().push(what);
        }
    }
    all
}

fn matches(line: &[(Look, Vec<NoteRef>)], pattern: &Pattern) -> bool {
    let first = line[0].0 .0.zip(pattern.notes[0].0);
    let up = first.map_or(0, |(a, b)| a as i16 - b as i16);
    line.iter().zip(&pattern.notes).all(|((here, _), wanted)| {
        let pitch = match (pattern.pitches, here.0, wanted.0) {
            (_, None, None) => true,
            (_, None, _) | (_, _, None) => false,
            (Pitches::Ignore, ..) => true,
            (Pitches::Same, a, b) => a == b,
            (Pitches::Transposed, Some(a), Some(b)) => a as i16 - b as i16 == up,
        };
        pitch && (!pattern.durations || (here.1, here.2) == (wanted.1, wanted.2))
    })
}

impl Editor {
    /// The notes to look for: those selected, or on the clipboard, of the first voice.
    fn pattern(&self) -> Vec<Look> {
        let chosen: HashSet<NoteRef> = self.selected_notes().into_iter().collect();
        let found = match (&self.clip, chosen.is_empty()) {
            (_, false) => lines(self.score(), Some(&chosen)),
            (Some(Clipboard::Music(clip)), true) => lines(&clip.score, None),
            _ => BTreeMap::new(),
        };
        let first = found.into_values().next().unwrap_or_default();
        first.into_iter().map(|n| n.0).collect()
    }

    pub(super) fn can_search(&self) -> bool {
        !self.selected_notes().is_empty() || matches!(self.clip, Some(Clipboard::Music(_)))
    }

    pub(super) fn can_search_again(&self) -> bool {
        self.pattern.is_some()
    }

    pub(super) fn search_form(&self) -> Option<Form> {
        let n = self.pattern().len();
        (n > 0).then(|| {
            let what = match self.selected_notes().is_empty() {
                true => "copied last",
                false => "selected",
            };
            Form::new("Search for Notes/Rests")
                .note(format!(
                    "Search for the {n} note(s), chord(s) and rest(s) {what}, in any voice."
                ))
                .radio(
                    "Pitch",
                    &["Ignore", "The same", "The same, or transposed"],
                    1,
                )
                .check("Match durations", true)
                .ok("Search")
        })
    }

    pub(super) fn search(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let pitches = match asked.choice() {
            0 => Pitches::Ignore,
            1 => Pitches::Same,
            _ => Pitches::Transposed,
        };
        let durations = asked.is_on();
        self.pattern = Some(Pattern {
            notes: self.pattern(),
            pitches,
            durations,
        });
        self.search_again()
    }

    /// Select the next place after what is selected, or after the insertion point.
    pub(super) fn search_again(&mut self) -> Result<Done, PasteProblem> {
        let Some(pattern) = self.pattern.clone().filter(|p| !p.notes.is_empty()) else {
            return Ok(Done::default());
        };
        let score = self.score();
        let order: std::collections::HashMap<Link, usize> = score
            .walk()
            .enumerate()
            .map(|(i, o)| (o.index, i))
            .collect();
        let place = |l: Link| order.get(&l).copied().unwrap_or(0);
        let start = self.start().map_or(0, place);
        let voice = self.selected_voice();
        let mut found: Vec<(usize, i8, Vec<NoteRef>)> = Vec::new();
        for (v, line) in lines(score, None) {
            for part in line.windows(pattern.notes.len()) {
                if matches(part, &pattern) {
                    let notes = part.iter().flat_map(|n| n.1.clone()).collect();
                    found.push((place(part[0].1[0].sync), v, notes));
                }
            }
        }
        found.sort_by_key(|f| (f.0, f.1));
        let now = (
            start,
            if self.selected.is_empty() {
                None
            } else {
                voice
            },
        );
        let next = found.into_iter().find(|f| match now {
            (at, Some(voice)) => (f.0, f.1) > (at, voice),
            (at, None) => f.0 >= at,
        });
        let Some((_, _, notes)) = next else {
            return Ok(Done {
                page: None,
                note: "Not found from here to the end of the score.".into(),
            });
        };
        self.selected = notes.into_iter().map(Selected::Note).collect();
        Ok(self.redraw())
    }
}
