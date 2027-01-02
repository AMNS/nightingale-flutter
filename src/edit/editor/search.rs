//! Search for Notes/Rests (OG FilesSearch/SearchScore.cp and SearchScoreDlog.cp).

use super::commands::code;
use super::{Clipboard, Done, Editor, PasteProblem};
use crate::basic_types::{Link, NILINK};
use crate::duration::simple_l_dur;
use crate::edit::form::{Answers, Form};
use crate::edit::master::measure_number;
use crate::edit::notes::part_and_voice;
use crate::edit::place::notes_of;
use crate::edit::select::Selected;
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::PartInfo;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// How many files to list
const MOST_FILES: usize = 20;

/// `MAX_PATLEN`
const LONGEST: usize = 35;
/// How many matches Find All lists
const MOST_MATCHES: usize = 200;

/// `TYPE_PITCHMIDI_REL`, `TYPE_PITCHMIDI_ABS` and `TYPE_PITCHMIDI_ABS_TROCT`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pitches {
    Relative,
    Absolute,
    AnyOctave,
}

/// `TYPE_DURATION_CONTOUR`, `TYPE_DURATION_REL` and `TYPE_DURATION_ABS`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Durations {
    Contour,
    Relative,
    Absolute,
}

/// Which notes of a chord can match
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chords {
    All,
    Outer,
    Top,
}

/// `SEARCHPARAMS`, with what OG begins with
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Asked {
    pitch: bool,
    pitches: Pitches,
    tolerance: i32,
    keep_contour: bool,
    max_transpose: i32,
    duration: bool,
    durations: Durations,
    chords: Chords,
    rests: bool,
    /// Notes that are tied count as one, as long as all of them
    tied_as_one: bool,
}

impl Default for Asked {
    fn default() -> Self {
        Self {
            pitch: true,
            pitches: Pitches::Relative,
            tolerance: 0,
            keep_contour: true,
            max_transpose: 127,
            duration: true,
            durations: Durations::Relative,
            chords: Chords::Outer,
            rests: true,
            tied_as_one: true,
        }
    }
}

/// A note or rest to look for, or that might be it
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    at: NoteRef,
    rest: bool,
    tied_l: bool,
    num: i32,
    duration: i32,
}

/// What a voice has at one time, from the lowest to the highest
type Chord = Vec<Look>;

/// What to look for
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pattern {
    notes: Vec<Look>,
    asked: Asked,
}

/// `TiedLDurOrCode`: the duration of a note with all it is tied to, or if it has none, its code.
fn duration(score: &InterpretedScore, at: NoteRef, with_tied: bool) -> i32 {
    let Some(mut n) = notes_of(score, at.sync).get(at.index) else {
        return 0;
    };
    if n.header.sub_type <= 0 {
        return n.header.sub_type as i32;
    }
    let mut total = simple_l_dur(n.header.sub_type, n.ndots);
    let mut cur = at.sync;
    while with_tied && n.tied_r {
        cur = score.get(cur).map_or(NILINK, |o| o.header.right);
        let Some(obj) = score.get(cur) else { break };
        if !matches!(obj.data, ObjData::Sync(_)) {
            continue;
        }
        let mut own = notes_of(score, cur).iter().filter(|m| m.voice == n.voice);
        if own.clone().next().is_none() {
            continue;
        }
        let Some(next) = own.find(|m| m.tied_l && m.note_num == n.note_num) else {
            break;
        };
        total += simple_l_dur(next.header.sub_type, next.ndots);
        n = next;
    }
    total
}

/// What each voice has, in order. Of notes tied to the ones before only if those count by
/// themselves, and rests only if they count at all.
fn lines(
    score: &InterpretedScore,
    asked: &Asked,
    only: Option<&HashSet<NoteRef>>,
) -> BTreeMap<i8, Vec<Chord>> {
    let mut all: BTreeMap<i8, Vec<Chord>> = BTreeMap::new();
    for o in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
        let mut here: BTreeMap<i8, Chord> = BTreeMap::new();
        for (index, n) in score.get_notes(o.header.first_sub_obj).iter().enumerate() {
            let at = NoteRef {
                sync: o.index,
                index,
            };
            let left_out = n.rest && !asked.rests || n.tied_l && asked.tied_as_one;
            if left_out || only.is_some_and(|only| !only.contains(&at)) {
                continue;
            }
            here.entry(n.voice).or_default().push(Look {
                at,
                rest: n.rest,
                tied_l: n.tied_l,
                num: n.note_num as i32,
                duration: duration(score, at, asked.tied_as_one),
            });
        }
        for (voice, mut chord) in here {
            chord.sort_by_key(|n| n.num);
            all.entry(voice).or_default().push(chord);
        }
    }
    all
}

/// `NRMatch`: whether a note is the pattern's `i`th, after those that matched before it.
fn is_it(note: &Look, before: &[Look], pattern: &Pattern) -> bool {
    let (asked, i) = (&pattern.asked, before.len());
    let wanted = &pattern.notes[i];
    if (note.rest, note.tied_l) != (wanted.rest, wanted.tied_l) {
        return false;
    }
    let up = note.num - wanted.num;
    let last = |all: &[Look]| all.iter().rev().find(|n| !n.rest).map(|n| n.num);
    if asked.pitch && !note.rest {
        let near = match asked.pitches {
            Pitches::Absolute => up.abs() <= asked.tolerance,
            Pitches::AnyOctave => (up % 12).abs() <= asked.tolerance,
            // Of what comes first, anything goes.
            Pitches::Relative => match (last(before), last(&pattern.notes[..i])) {
                (Some(here), Some(there)) => {
                    let (here, there) = (note.num - here, wanted.num - there);
                    up.abs() <= asked.max_transpose
                        && (!asked.keep_contour || here.signum() == there.signum())
                        && (here - there).abs() <= asked.tolerance
                }
                _ => true,
            },
        };
        if !near {
            return false;
        }
    }
    if !asked.duration {
        return true;
    }
    match (asked.durations, before.last()) {
        (Durations::Absolute, _) => note.duration == wanted.duration,
        (_, None) => true,
        (how, Some(prev)) => {
            let ratio = |a: i32, b: i32| a as f64 / b as f64;
            let here = ratio(note.duration, prev.duration);
            let there = ratio(wanted.duration, pattern.notes[i - 1].duration);
            match how {
                Durations::Contour => here.partial_cmp(&1.0) == there.partial_cmp(&1.0),
                _ => (here - there).abs() < 0.001,
            }
        }
    }
}

/// All that `is_it` needs to know of the notes before: how many there are, the last pitch and the last duration
type Way = (usize, Option<i32>, Option<i32>);

fn way(before: &[Look]) -> Way {
    let pitch = before.iter().rev().find(|n| !n.rest).map(|n| n.num);
    (before.len(), pitch, before.last().map(|n| n.duration))
}

/// Find the notes of these chords that are the pattern, if they are it. `in_vain` has the ways that were tried:
/// with many chords there are far too many to go on from each of them again.
fn matches(
    line: &[Chord],
    before: &mut Vec<Look>,
    in_vain: &mut HashSet<Way>,
    pattern: &Pattern,
) -> bool {
    let Some(chord) = line.first() else {
        return true;
    };
    let way = way(before);
    if in_vain.contains(&way) {
        return false;
    }
    let among = match pattern.asked.chords {
        Chords::All => &chord[..],
        Chords::Top => &chord[chord.len() - 1..],
        Chords::Outer => &chord[..],
    };
    for (i, note) in among.iter().enumerate() {
        let inner = i > 0 && i < among.len() - 1;
        if inner && pattern.asked.chords == Chords::Outer || !is_it(note, before, pattern) {
            continue;
        }
        before.push(*note);
        if matches(&line[1..], before, in_vain, pattern) {
            return true;
        }
        before.pop();
    }
    in_vain.insert(way);
    false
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
    for (v, line) in lines(score, &pattern.asked, None) {
        for part in line.windows(pattern.notes.len()) {
            let mut notes = Vec::new();
            if matches(part, &mut notes, &mut HashSet::new(), pattern) {
                let place = order.get(&notes[0].at.sync).copied().unwrap_or(0);
                found.push((place, v, notes.iter().map(|n| n.at).collect()));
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

/// `SearchDialog`
fn dialog(form: Form, asked: &Asked) -> Form {
    form.check("Match pitch (via MIDI note number)", asked.pitch)
        .radio(
            "Pitch",
            &["relative", "absolute", "absolute, any octave"],
            asked.pitches as usize,
        )
        .number("Tolerance", asked.tolerance, 0, 127)
        .after("semitone(s)")
        .check(
            "always preserve contour (relative only)",
            asked.keep_contour,
        )
        .number(
            "Max. transposition (relative only)",
            asked.max_transpose,
            0,
            127,
        )
        .after("semitone(s)")
        .check("Match duration (notated, ignoring tuplets)", asked.duration)
        .radio(
            "Duration",
            &["preserve contour", "relative", "absolute"],
            asked.durations as usize,
        )
        .radio(
            "In chords, consider",
            &["all notes", "outer notes only", "top note only"],
            asked.chords as usize,
        )
        .radio("Rests", &["Ignore", "Match"], asked.rests as usize)
        .radio(
            "Tied notes",
            &["Extend first note", "Match"],
            !asked.tied_as_one as usize,
        )
}

fn answers(asked: &mut Answers) -> Asked {
    Asked {
        pitch: asked.is_on(),
        pitches: match asked.choice() {
            0 => Pitches::Relative,
            1 => Pitches::Absolute,
            _ => Pitches::AnyOctave,
        },
        tolerance: asked.number(),
        keep_contour: asked.is_on(),
        max_transpose: asked.number(),
        duration: asked.is_on(),
        durations: match asked.choice() {
            0 => Durations::Contour,
            1 => Durations::Relative,
            _ => Durations::Absolute,
        },
        chords: match asked.choice() {
            0 => Chords::All,
            1 => Chords::Outer,
            _ => Chords::Top,
        },
        rests: asked.choice() == 1,
        tied_as_one: asked.choice() == 0,
    }
}

const SHOW_IT: &str = "(To see and/or set it, use the Show Search Pattern command.)";

impl Editor {
    /// `N_SearchScore2Pattern`: the notes to look for. Those are what is in the first voice of
    /// the Search Pattern. If it is empty, they are what is selected, or was copied last.
    fn wanted(&self, asked: &Asked) -> (Vec<Look>, &'static str) {
        let chosen: HashSet<NoteRef> = self.selected_notes().into_iter().collect();
        let pattern = self.pattern_score.as_ref().map(|p| p.score());
        let pattern = pattern.and_then(|p| lines(p, asked, None).remove(&1));
        let (found, what) = match (pattern, &self.clip, chosen.is_empty()) {
            (Some(found), ..) => (Some(found), "in the Search Pattern"),
            (_, _, false) => {
                let mut all = lines(self.score(), asked, Some(&chosen));
                (all.pop_first().map(|f| f.1), "selected")
            }
            (_, Some(Clipboard::Music(clip)), _) => {
                let mut all = lines(&clip.score, asked, None);
                (all.pop_first().map(|f| f.1), "copied last")
            }
            _ => (None, ""),
        };
        let mut found = found.unwrap_or_default();
        found.truncate(LONGEST);
        let top = |chord: Chord| chord.last().copied();
        (found.into_iter().filter_map(top).collect(), what)
    }

    pub(super) fn can_search_again(&self) -> bool {
        self.pattern.is_some() && self.aside.is_none()
    }

    fn describe_search(&self) -> Form {
        let (wanted, what) = self.wanted(&self.last_search);
        let form = Form::new("Search for Notes/Rests");
        let form = match wanted.len() {
            0 => form.note("The Search Pattern is empty, and nothing is selected."),
            n => form.note(format!(
                "Search for the {n} note(s), chord(s) and/or rest(s) {what}, in any voice."
            )),
        };
        form.note("Note: To view and/or change it, use the Show Search Pattern command.")
    }

    pub(super) fn search_form(&self) -> Option<Form> {
        if self.aside.is_some() {
            return None;
        }
        let form = dialog(self.describe_search(), &self.last_search);
        Some(form.check("Find All", false).ok("Find"))
    }

    /// `SearchIsLegal`
    fn asked_pattern(&mut self, asked: &mut Answers) -> Result<Pattern, PasteProblem> {
        let asked = answers(asked);
        self.last_search = asked.clone();
        let alert = |text: String| Err(PasteProblem::Alert(text));
        let (notes, _) = self.wanted(&asked);
        match notes.len() {
            0 => {
                return alert(format!(
                    "There's nothing to search for: the Search Pattern score is empty. {SHOW_IT}"
                ))
            }
            1 => {
                return alert(format!(
                    "The Search Pattern score contains only one note/chord; the minimum is two. \
                     {SHOW_IT}"
                ))
            }
            _ => {}
        }
        if !asked.pitch && !asked.duration {
            return alert(
                "Can't search: neither pitch nor duration matching was specified.".into(),
            );
        }
        Ok(Pattern { notes, asked })
    }

    pub(super) fn search(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let pattern = self.asked_pattern(&mut asked)?;
        self.pattern = Some(pattern);
        if asked.is_on() {
            // `DoIRSearchScore`
            self.next = Some(code::FOUND);
            return Ok(Done::default());
        }
        self.search_again()
    }

    /// `ListMatches`: all that was found, to go to one of them
    pub(super) fn found_form(&self) -> Option<Form> {
        let score = self.score();
        let found = places(score, self.pattern.as_ref()?);
        let count = found.len();
        let form = Form::new(match count {
            1 => "Found 1 match".to_string(),
            n => format!("Found {n} matches"),
        });
        if count == 0 {
            return Some(form.note("The pattern was not found."));
        }
        let found = found.into_iter().take(MOST_MATCHES).map(|(_, v, notes)| {
            let measure = measure_number(score, notes[0].sync);
            let part = part_and_voice(score, v).and_then(|p| score.part_infos.get(p.0));
            let part = part.map_or(String::new(), |p| format!(" of {}", PartInfo::name_str(p)));
            let voice = crate::edit::notes::user_voice(score, v);
            format!("m. {measure}, voice {voice}{part}")
        });
        Some(form.menu("Go to", found.collect(), 0).ok("Go To"))
    }

    pub(super) fn go_to_found(&mut self, mut asked: Answers) -> Done {
        let found = self
            .pattern
            .as_ref()
            .map(|pattern| places(self.score(), pattern));
        let one = found.unwrap_or_default().into_iter().nth(asked.choice());
        match one {
            Some((_, _, notes)) => self.show_found(notes),
            None => Done::default(),
        }
    }

    /// `SelectSubobjA`
    fn show_found(&mut self, notes: Vec<NoteRef>) -> Done {
        self.selected = notes.into_iter().map(Selected::Note).collect();
        self.bring = self.selection().first().copied();
        self.redraw()
    }

    /// Search in Files: the same, and in which folder
    pub(super) fn files_form(&self) -> Option<Form> {
        // In a browser there is nothing to ask: `search_files` says why.
        if self.aside.is_some() || cfg!(target_family = "wasm") {
            return None;
        }
        let folder = self.path.as_ref().and_then(|p| p.parent());
        let home = || std::env::var_os("HOME").map(std::path::PathBuf::from);
        let folder = folder.map(Path::to_owned).or_else(home);
        let folder = folder.map_or(String::new(), |f| f.to_string_lossy().into_owned());
        let form = dialog(self.describe_search(), &self.last_search)
            .text("In the scores in this folder", &folder)
            .ok("Find All");
        Some(form)
    }

    /// `SearchFilesMelody`: which scores of a folder, and of those in it, have the pattern,
    /// and where.
    pub(super) fn search_files(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        if cfg!(target_family = "wasm") {
            return Err(PasteProblem::Alert(
                "A browser doesn't let a page look through your folders, so Search in Files is \
                 only in the Nightingale application. Here you can open a score and use Search."
                    .into(),
            ));
        }
        let pattern = self.asked_pattern(&mut asked)?;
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
                note: "The pattern was not found.".into(),
            });
        };
        Ok(self.show_found(notes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sixty chords in which each note would do, but for the last one: there are 2^59 ways to get there.
    #[test]
    fn many_chords_are_soon_searched() {
        let note = |num| Look {
            at: NoteRef { sync: 1, index: 0 },
            rest: false,
            tied_l: false,
            num,
            duration: 480,
        };
        let line: Vec<Chord> = (0..60).map(|_| vec![note(60), note(64)]).collect();
        let search = |last| {
            let mut notes = vec![note(62); 60];
            notes[59] = last;
            let asked = Asked {
                tolerance: 9,
                keep_contour: false,
                ..Asked::default()
            };
            let pattern = Pattern { notes, asked };
            let mut found = Vec::new();
            matches(&line, &mut found, &mut HashSet::new(), &pattern).then_some(found.len())
        };
        assert_eq!(search(note(62)), Some(60));
        assert_eq!(search(note(100)), None);
    }
}
