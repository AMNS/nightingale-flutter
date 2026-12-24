//! Search for Notes/Rests (OG FilesSearch/SearchScore.cp). OG looks for what is in a window for
//! the pattern; here it is what is selected, or else what was last copied.

use super::{Clipboard, Done, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::edit::form::{Answers, Form};
use crate::edit::master::measure_number;
use crate::edit::select::Selected;
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// How many files to list
const MOST_FILES: usize = 20;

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

fn order(score: &InterpretedScore) -> HashMap<Link, usize> {
    let all = score.walk().enumerate();
    all.map(|(i, o)| (o.index, i)).collect()
}

/// Everywhere the pattern is, in order: the place, the voice and the notes
fn places(score: &InterpretedScore, pattern: &Pattern) -> Vec<(usize, i8, Vec<NoteRef>)> {
    let order = order(score);
    let mut found = Vec::new();
    if pattern.notes.is_empty() {
        return found;
    }
    for (v, line) in lines(score, None) {
        for part in line.windows(pattern.notes.len()) {
            if matches(part, pattern) {
                let place = order.get(&part[0].1[0].sync).copied().unwrap_or(0);
                let notes = part.iter().flat_map(|n| n.1.clone()).collect();
                found.push((place, v, notes));
            }
        }
    }
    found.sort_by_key(|f: &(usize, i8, Vec<NoteRef>)| (f.0, f.1));
    found
}

/// The scores in a folder and those in it, in order. Not beyond a few folders deep, nor more
/// than anyone would wait for.
fn scores_in(folder: &Path) -> Vec<PathBuf> {
    const DEEP: usize = 6;
    const MOST: usize = 2000;
    let mut files = Vec::new();
    let mut folders = vec![(folder.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && !hidden && depth < DEEP {
                folders.push((path, depth + 1));
            } else if kind.is_file() && files.len() < MOST {
                let is_score = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ngl"));
                files.extend(is_score.then_some(path));
            }
        }
    }
    files.sort();
    files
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
        self.pattern = Some(self.asked_pattern(&mut asked));
        self.search_again()
    }

    fn asked_pattern(&self, asked: &mut Answers) -> Pattern {
        let pitches = match asked.choice() {
            0 => Pitches::Ignore,
            1 => Pitches::Same,
            _ => Pitches::Transposed,
        };
        Pattern {
            notes: self.pattern(),
            pitches,
            durations: asked.is_on(),
        }
    }

    /// Search in Files: the same, and in which folder
    pub(super) fn files_form(&self) -> Option<Form> {
        let folder = self.path.as_ref().and_then(|p| p.parent());
        let home = || std::env::var_os("HOME").map(std::path::PathBuf::from);
        let folder = folder.map(Path::to_owned).or_else(home);
        let folder = folder.map_or(String::new(), |f| f.to_string_lossy().into_owned());
        let form = self
            .search_form()?
            .text("In the scores in this folder", &folder);
        Some(form)
    }

    /// `SearchFilesMelody`: which scores of a folder, and of those in it, have the pattern,
    /// and where.
    pub(super) fn search_files(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let pattern = self.asked_pattern(&mut asked);
        let folder = Path::new(asked.text().trim());
        if !folder.is_dir() {
            return Err(PasteProblem::Alert(format!(
                "There is no folder \u{201c}{}\u{201d}.",
                folder.display()
            )));
        }
        let files = scores_in(folder);
        let mut found = Vec::new();
        let mut matches = 0;
        for file in &files {
            let Some(here) = std::fs::read(file).ok().and_then(|b| Editor::open(&b).ok()) else {
                continue;
            };
            let places = places(here.score(), &pattern);
            let Some(first) = places.first() else {
                continue;
            };
            matches += places.len();
            let name = file.strip_prefix(folder).unwrap_or(file).display();
            let measure = measure_number(here.score(), first.2[0].sync);
            found.push(format!(
                "{name}: {}, first in measure {measure}",
                places.len()
            ));
        }
        let more = found.len().saturating_sub(MOST_FILES);
        found.truncate(MOST_FILES);
        if more > 0 {
            found.push(format!("and {more} more"));
        }
        found.insert(
            0,
            format!("Matches: {matches}, in {} scores searched", files.len()),
        );
        self.pattern = Some(pattern);
        Ok(Done {
            page: None,
            note: found.join("\n"),
        })
    }

    /// Select the next place after what is selected, or after the insertion point.
    pub(super) fn search_again(&mut self) -> Result<Done, PasteProblem> {
        let Some(pattern) = self.pattern.clone().filter(|p| !p.notes.is_empty()) else {
            return Ok(Done::default());
        };
        let score = self.score();
        let order = order(score);
        let place = |l: Link| order.get(&l).copied().unwrap_or(0);
        let start = self.start().map_or(0, place);
        let voice = self.selected_voice();
        let found = places(score, &pattern);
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
