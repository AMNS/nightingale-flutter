//! The commands for tablature and for ornaments, which OG has none of.

use super::{Done, EditError, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::copedent::Copedent;
use crate::edit::form::{Answers, Form};
use crate::edit::place::{self, NoteClick};
use crate::edit::select::Selected;
use crate::edit::{marks, tab, NoteRef};
use crate::follow;
use crate::ngl::interpret::InterpretedScore;
use crate::ornaments::*;
use crate::tablature::{
    is_tab, note_name, tab_staves, tuning_at, tuning_on, Place, Rhythm, Tuning, TUNINGS,
};

pub mod code {
    pub const MAKE: i32 = 2701;
    pub const UNMAKE: i32 = 2702;
    pub const ADD: i32 = 2703;
    pub const SEPARATE: i32 = 2704;
    pub const FRET: i32 = 2706;
    pub const PEDALS: i32 = 2707;
    pub const ORNAMENT: i32 = 2709;
    pub const HAMMER: i32 = 2710;
    pub const PULL: i32 = 2711;
    pub const HARMONIC: i32 = 2712;
    pub const MUTED: i32 = 2713;
}

const RHYTHMS: [Rhythm; 3] = [Rhythm::Hidden, Rhythm::Below, Rhythm::Above];
/// Choices for bends, in quarter tones from 1 on
const BENDS: i8 = 8;
/// Those of the dialog, after "None"
const ORNAMENTS: [(u8, &str); 6] = [
    (MOD_FALL, "Fall"),
    (MOD_DOIT, "Doit"),
    (MOD_SCOOP, "Scoop"),
    (MOD_PLOP, "Plop"),
    (MOD_BEND, "Bend"),
    (MOD_WAVY, "Wavy line"),
];

impl Editor {
    #[cfg(test)]
    pub(crate) fn what_is_selected(&self) -> &[Selected] {
        &self.selected
    }

    /// Which of these commands can be done now
    pub(super) fn tab_commands(&self) -> [(i32, bool); 11] {
        let notes = !self.pitched().is_empty();
        let frets = !self.on_tab().is_empty();
        [
            (code::MAKE, true),
            (code::UNMAKE, is_tab(self.score(), self.tab_staff())),
            (code::ADD, !is_tab(self.score(), self.first_staff())),
            (code::SEPARATE, self.follower().is_some()),
            (code::FRET, frets),
            (code::PEDALS, self.pedals().is_some()),
            (code::ORNAMENT, notes),
            (code::HAMMER, frets),
            (code::PULL, frets),
            (code::HARMONIC, frets),
            (code::MUTED, frets),
        ]
    }

    /// The first staff that something is selected on. That is tablature if it was clicked on,
    /// though its notes are those of another.
    fn tab_staff(&self) -> i8 {
        let staffn = self.first_staff();
        let tab = self
            .clicked_tab
            .then(|| follow::tab_for(self.score(), staffn));
        tab.flatten().unwrap_or(staffn)
    }

    /// The first staff, if it is tablature that follows another
    fn follower(&self) -> Option<i8> {
        let staffn = self.tab_staff();
        let all = follow::followers(self.score());
        all.iter().any(|f| f.1 == staffn).then_some(staffn)
    }

    /// Give tablature that follows a staff notes of its own.
    pub(super) fn separate_tab(&mut self) -> Result<Done, PasteProblem> {
        let Some(staffn) = self.follower() else {
            return Ok(Done::default());
        };
        let mut new = self.score().clone();
        follow::separate(&mut new, staffn);
        self.replace_all(new)
    }

    /// The notes that are selected, without rests and grace notes
    fn pitched(&self) -> Vec<NoteRef> {
        let is_note = |at: &NoteRef| crate::edit::note_at(self.score(), *at).is_ok_and(|n| !n.rest);
        self.selected_notes().into_iter().filter(is_note).collect()
    }

    /// Those that are on tablature, or on a staff that it follows
    fn on_tab(&self) -> Vec<NoteRef> {
        let tabs = tab_staves(self.score());
        if tabs.is_empty() {
            return Vec::new();
        }
        let staffn =
            |at: &NoteRef| crate::edit::note_at(self.score(), *at).map(|n| n.header.staffn);
        let mut notes = self.pitched();
        notes.retain(|at| staffn(at).is_ok_and(|s| follow::tab_for(self.score(), s).is_some()));
        notes
    }

    // ── Staves ──────────────────────────────────────────────────

    /// What Make Staff Tablature and Add Tablature Below ask. If a staff is tablature already,
    /// they start with what it has.
    pub(super) fn tab_form(&self, code: i32) -> Form {
        let staffn = match code {
            code::ADD => self.first_staff(),
            _ => self.tab_staff(),
        };
        let old = tuning_on(self.score(), staffn);
        let tuning = old.unwrap_or_else(|| preset(0).unwrap_or_default());
        self.form_of(code, &AskedTuning::of(staffn, &tuning))
    }

    /// The form after the answer at `changed` is another one: a preset has strings and pedals,
    /// and other strings are another instrument.
    pub(super) fn changed_tab_form(&self, code: i32, answers: Answers, changed: usize) -> Form {
        self.form_of(code, &AskedTuning::read(answers, Some(changed)))
    }

    fn form_of(&self, code: i32, asked: &AskedTuning) -> Form {
        let staves = crate::draw::helpers::count_staves(self.score()) as i32;
        let (title, ok, staff) = match code {
            code::ADD => ("Add Tablature Below", "Add", "Below staff"),
            _ if is_tab(self.score(), asked.staffn) => ("Tuning", "OK", "Staff"),
            _ => ("Make Staff Tablature", "Make", "Staff"),
        };
        let names = TUNINGS.iter().map(|t| t.0).chain(["Other"]);
        let rhythm = RHYTHMS.iter().position(|r| *r == asked.rhythm).unwrap_or(0);
        let mut form = Form::new(title)
            .number(staff, asked.staffn as i32, 1, staves)
            .menu(
                "Instrument",
                names.map(String::from).collect(),
                asked.instrument,
            )
            .refreshes()
            .text("Strings, from the lowest", &asked.strings)
            .refreshes()
            .grid("Pedals and levers", asked.pedals.table(&asked.rows()));
        if !asked.pedals.names.is_empty() {
            form = form.note("+ and - are up and down a semitone, ++ and -- are two.");
        }
        form.number("Capo at fret", asked.capo as i32, 0, 23)
            .radio("Rhythm", &["not shown", "below", "above"], rhythm)
            .ok(ok)
    }

    pub(super) fn make_tab(&mut self, asked: Answers) -> Result<Done, PasteProblem> {
        let (staffn, tuning) = AskedTuning::read(asked, None).tuning()?;
        let new = tab::make_tab(self.score(), staffn, &tuning).map_err(|e| self.alert_of(e))?;
        self.replace_all(new)
    }

    pub(super) fn unmake_tab(&mut self) -> Result<Done, PasteProblem> {
        let new = tab::make_notation(self.score(), self.tab_staff());
        self.replace_all(new.map_err(|e| self.alert_of(e))?)
    }

    fn replace_all(&mut self, new: InterpretedScore) -> Result<Done, PasteProblem> {
        self.replace(new, 0)?;
        self.selected.clear();
        Ok(Done {
            page: Some(0),
            ..Done::default()
        })
    }

    /// A new part below that of a staff, which shows the notes of that
    pub(super) fn add_tab(&mut self, asked: Answers) -> Result<Done, PasteProblem> {
        let (staffn, tuning) = AskedTuning::read(asked, None).tuning()?;
        let new = tab::add_tab(self.score(), staffn, &tuning);
        self.replace_all(new.map_err(PasteProblem::Alert)?)
    }

    // ── Notes ───────────────────────────────────────────────────

    /// Do something to notes, all or none, and leave them selected.
    fn change_notes(
        &mut self,
        notes: &[NoteRef],
        change: impl Fn(&mut InterpretedScore, NoteRef) -> Result<(), EditError>,
    ) -> Result<Done, PasteProblem> {
        if notes.is_empty() {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            for at in notes {
                change(score, *at)?;
            }
            Ok(String::new())
        })
    }

    pub(super) fn fret_form(&self) -> Option<Form> {
        let first = *self.on_tab().first()?;
        let (string, fret, down) = tab::played(self.score(), first)?;
        let (_, tuning) = self.tuning_of(first)?;
        let mut form = Form::new("Fret and String")
            .number("String", string as i32, 1, tuning.strings() as i32)
            .number("Fret", fret.unwrap_or(0) as i32, 0, 24);
        for (i, name) in free_changes(&tuning) {
            form = form.check(&format!("{name} is down for these"), down.contains(&i));
        }
        Some(form)
    }

    /// The staff of a note, and its tuning there
    fn tuning_of(&self, at: NoteRef) -> Option<(i8, Tuning)> {
        let note = crate::edit::note_at(self.score(), at).ok()?;
        let staffn = follow::tab_for(self.score(), note.header.staffn)?;
        Some((staffn, tuning_at(self.score(), staffn, at.sync, true)?))
    }

    /// The first note that is selected, if it is on a staff with pedals or levers: its sync,
    /// staff and tuning
    fn pedals(&self) -> Option<(Link, i8, Tuning)> {
        let first = *self.on_tab().first()?;
        let (staffn, tuning) = self.tuning_of(first)?;
        // They can't move at grace notes.
        let is_grace = crate::edit::grace::is_grace(self.score(), first.sync);
        (!tuning.changes.is_empty() && !is_grace).then_some((first.sync, staffn, tuning))
    }

    pub(super) fn pedals_form(&self) -> Option<Form> {
        let (_, _, tuning) = self.pedals()?;
        let mut form = Form::new("Pedals and Levers").note(
            "From the first selected note on, each stays as it is here until it moves again. \
             Notes keep their pitches, and get other frets.",
        );
        for (i, change) in (1..).zip(&tuning.changes) {
            form = form.check(
                &format!("{} is down", change.name),
                tuning.held().contains(&i),
            );
        }
        Some(form)
    }

    pub(super) fn set_pedals(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some((sync, staffn, tuning)) = self.pedals() else {
            return Ok(Done::default());
        };
        let all = 1..=tuning.changes.len() as u8;
        let down: Vec<u8> = all.filter(|_| asked.is_on()).collect();
        self.change_selected(|score| {
            tab::hold(score, sync, staffn, &down)?;
            Ok(String::new())
        })
    }

    /// For the first of the notes that are selected; for others, only the pedals
    pub(super) fn set_fret(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let notes = self.on_tab();
        let Some(&first) = notes.first() else {
            return Ok(Done::default());
        };
        let place = Place {
            string: asked.number() as u8,
            fret: asked.number() as u8,
        };
        let tuning = self.tuning_of(first).map(|t| t.1);
        let free = tuning.iter().flat_map(free_changes).map(|c| c.0 as i8);
        let down: Vec<i8> = free.filter(|_| asked.is_on()).collect();
        self.change_notes(&notes, |score, at| {
            // What isn't changed stays at its fret, so that it goes up and down with the pedals.
            let (string, fret, _) = tab::played(score, at).ok_or(EditError::NoFret)?;
            tab::set_changes(score, at, &down)?;
            let same = fret.map(|fret| Place { string, fret });
            let place = if at == first { Some(place) } else { same };
            tab::set_place(score, at, place.ok_or(EditError::NoFret)?)
        })
    }

    /// Move notes to the next string up or down, as they sound. The menu no longer offers this:
    /// dragging does it.
    #[cfg(test)]
    pub(crate) fn move_strings(&mut self, higher: bool) -> Result<Done, PasteProblem> {
        let mut notes = self.on_tab();
        let string = |at: &NoteRef| tab::played(self.score(), *at).map_or(0, |p| p.0);
        // Those of a chord make room for each other.
        notes.sort_by_key(|at| (at.sync, string(at)));
        if !higher {
            notes.reverse();
        }
        self.change_notes(&notes, |score, at| {
            let (string, ..) = tab::played(score, at).ok_or(EditError::NoFret)?;
            let to = if higher {
                string.checked_sub(1)
            } else {
                Some(string + 1)
            };
            tab::move_to_string(score, at, to.ok_or(EditError::NoFret)?)
        })
    }

    /// Whether all that is selected is notes of tablature, so that digits are for their frets
    pub fn takes_frets(&self) -> bool {
        // Elsewhere digits choose tools, also if tablature shows the note too.
        let notes = self.on_tab().len();
        self.mode() == 0 && self.clicked_tab && notes > 0 && notes == self.selected.len()
    }

    /// A digit was typed: notes of tablature that are selected go to that fret. `soon` after
    /// another it is the second digit. Returns `None` if the key is for something else.
    pub fn type_fret(&mut self, digit: u8, soon: bool) -> Option<Result<Done, PasteProblem>> {
        if !self.takes_frets() {
            return None;
        }
        let notes = self.on_tab();
        self.doing("Set Fret");
        let before = self.typed_fret.take().filter(|t| soon && t.0 == notes);
        let both = before.map(|t| 10 * t.1 + digit).filter(|fret| *fret <= 24);
        let fret = both.unwrap_or(digit);
        let done = self.change_notes(&notes, |score, at| {
            let (string, ..) = tab::played(score, at).ok_or(EditError::NoFret)?;
            tab::set_place(score, at, Place { string, fret })
        });
        if done.is_ok() {
            self.typed_fret = Some((notes, fret));
        }
        Some(done)
    }

    /// Enter a note on the string that was clicked on, if it is on tablature.
    pub(super) fn click_string(
        &mut self,
        click: &NoteClick,
    ) -> Option<Result<Option<usize>, String>> {
        let op = place::note_entry(self.score(), click)?;
        let staffn = place::clicked_staff(self.score(), click.down)?;
        if click.rest || !is_tab(self.score(), staffn) {
            return None;
        }
        let entered = self.session.change(|score| tab::enter(score, op));
        Some(entered.map_err(|e| self.alert(e)).map(|new| {
            self.selected = new.into_iter().map(Selected::Note).collect();
            self.changed(click.down.page);
            Some(click.down.page)
        }))
    }

    /// Drag a note to another string, if it is on tablature. `half_ln` is where to.
    pub(super) fn drag_string(
        &mut self,
        note: NoteRef,
        half_ln: i16,
        page: usize,
    ) -> Result<Option<usize>, String> {
        let string = (half_ln / 2 + 1) as u8;
        self.selected = vec![Selected::Note(note)];
        let moved = self
            .session
            .change(|score| tab::move_to_string(score, note, string));
        moved.map_err(|e| self.alert(e))?;
        self.changed(page);
        Ok(Some(page))
    }

    // ── Hammer-ons and pull-offs ────────────────────────────────

    /// Mark the selected notes on tablature as hammered on or pulled off, or unmark them if they
    /// all are already. A note is one or the other.
    pub(super) fn set_tab_mark(&mut self, code: u8, group: &[u8]) -> Result<Done, PasteProblem> {
        let notes = self.on_tab();
        let marked = |score: &InterpretedScore, at: NoteRef| {
            let first = crate::edit::note_at(score, at).map_or(0, |n| n.first_mod);
            score
                .modnrs
                .get(&first)
                .is_some_and(|mods| mods.iter().any(|m| m.mod_code == code))
        };
        let all = notes.iter().all(|at| marked(self.score(), *at));
        let marks = group;
        self.change_notes(&notes, |score, at| {
            let first = crate::edit::note_at(score, at)?.first_mod;
            let mods = score.modnrs.get(&first).into_iter().flatten().enumerate();
            let old: Vec<usize> = mods
                .filter(|(_, m)| marks.contains(&m.mod_code))
                .map(|(i, _)| i)
                .collect();
            for i in old.into_iter().rev() {
                marks::remove_modifier(score, at, i)?;
            }
            if !all {
                marks::add_with_data(score, at, code, 0)?;
            }
            Ok(())
        })
    }

    // ── Ornaments ───────────────────────────────────────────────

    pub(super) fn ornament_form(&self) -> Option<Form> {
        let first = *self.pitched().first()?;
        let first = crate::edit::note_at(self.score(), first).ok()?.first_mod;
        let mods = self.score().modnrs.get(&first).into_iter().flatten();
        let ours = |code: u8| ORNAMENTS.iter().position(|o| o.0 == code);
        let now = mods.filter_map(|m| Some((ours(m.mod_code)?, m))).next();
        let data = |of: &[u8], usual: i8| match now {
            Some((_, m)) if of.contains(&m.mod_code) && m.data > 0 => m.data,
            _ => usual,
        };
        let names = ["None"].into_iter().chain(ORNAMENTS.map(|o| o.1));
        let lengths = ["Short", "Medium", "Long"].map(String::from).to_vec();
        let bends = (1..=BENDS).map(bend_label).collect();
        Some(
            Form::new("Ornament")
                .menu(
                    "Ornament",
                    names.map(String::from).collect(),
                    now.map_or(1, |n| n.0 + 1),
                )
                .menu(
                    "Length of a fall or doit",
                    lengths,
                    data(&[MOD_FALL, MOD_DOIT], 0).clamp(0, 2) as usize,
                )
                .menu(
                    "Bend up by, in whole steps",
                    bends,
                    data(&[MOD_BEND], 4).clamp(1, BENDS) as usize - 1,
                )
                .number(
                    "Length of a wavy line",
                    data(&[MOD_WAVY], USUAL_WAVY) as i32,
                    1,
                    i8::MAX as i32,
                )
                .after("half-spaces"),
        )
    }

    pub(super) fn set_ornament(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let choice = asked.choice().checked_sub(1);
        let (length, bend, wavy) = (asked.choice(), asked.choice(), asked.number());
        let new = choice.and_then(|i| ORNAMENTS.get(i)).map(|o| {
            let data = match o.0 {
                MOD_FALL | MOD_DOIT => length as i8,
                MOD_BEND => bend as i8 + 1,
                MOD_WAVY => wavy as i8,
                _ => 0,
            };
            (o.0, data)
        });
        let notes = self.pitched();
        self.change_notes(&notes, |score, at| {
            let first = crate::edit::note_at(score, at)?.first_mod;
            let mods = score.modnrs.get(&first).into_iter().flatten().enumerate();
            let ours = mods.filter(|(_, m)| ORNAMENTS.iter().any(|o| o.0 == m.mod_code));
            let ours: Vec<usize> = ours.map(|(i, _)| i).collect();
            for i in ours.into_iter().rev() {
                marks::remove_modifier(score, at, i)?;
            }
            match new {
                Some((code, data)) => marks::add_with_data(score, at, code, data),
                None => Ok(()),
            }
        })
    }
}

/// Where answers that others depend on are in the form
const INSTRUMENT: usize = 1;
const STRINGS: usize = 2;

/// The tuning of a preset, or `None` for "Other"
fn preset(which: usize) -> Option<Tuning> {
    Tuning::parse(TUNINGS.get(which)?.1).ok()
}

fn parse_strings(text: &str) -> Result<Tuning, String> {
    Tuning::parse(&format!("TAB {}", text.trim().trim_start_matches("TAB ")))
}

/// What the dialog for a tuning has in its fields
struct AskedTuning {
    staffn: i8,
    /// In `TUNINGS`, or after them if it is another
    instrument: usize,
    strings: String,
    pedals: Copedent,
    capo: u8,
    rhythm: Rhythm,
}

impl AskedTuning {
    fn of(staffn: i8, tuning: &Tuning) -> Self {
        let strings = tuning.open_text();
        Self {
            staffn,
            instrument: instrument_of(&strings),
            strings,
            pedals: Copedent::of(tuning),
            capo: tuning.capo(),
            rhythm: tuning.rhythm,
        }
    }

    /// The answers, if the one at `changed` is new. A preset has strings and pedals, and with
    /// other strings it is another instrument. Pedals can be changed without that.
    fn read(mut asked: Answers, changed: Option<usize>) -> Self {
        let staffn = asked.number() as i8;
        let mut instrument = asked.choice().min(TUNINGS.len());
        let mut strings = asked.text().to_string();
        let preset = preset(instrument).filter(|_| changed != Some(STRINGS));
        if let Some(preset) = &preset {
            strings = preset.open_text();
        }
        let open = parse_strings(&strings);
        if preset.is_none() {
            let text = open.as_ref().map_or(String::new(), |t| t.open_text());
            instrument = instrument_of(&text);
        }
        // While strings are typed, the pedals of those that aren't there yet stay.
        let mut pedals = Copedent::read(asked.text(), open.ok().map(|t| t.strings()));
        match (changed, &preset) {
            (Some(INSTRUMENT), Some(preset)) => pedals = Copedent::of(preset),
            (Some(_), _) => pedals.name_new(),
            _ => {}
        }
        Self {
            staffn,
            instrument,
            strings,
            pedals,
            capo: asked.number() as u8,
            rhythm: RHYTHMS[asked.choice().min(2)],
        }
    }

    /// What is beside each row: the string and its pitch, from the highest
    fn rows(&self) -> Vec<String> {
        let open = parse_strings(&self.strings).unwrap_or_default();
        let all = (1..).zip(open.open_strings().iter().rev());
        all.map(|(i, midi)| format!("{i}  {}", note_name(*midi)))
            .collect()
    }

    fn tuning(&self) -> Result<(i8, Tuning), PasteProblem> {
        let mut tuning = parse_strings(&self.strings).map_err(PasteProblem::Alert)?;
        let pedals = self.pedals.changes().map_err(PasteProblem::Alert)?;
        tuning.changes.extend(pedals);
        tuning.set_capo(self.capo);
        tuning.rhythm = self.rhythm;
        Ok((self.staffn, tuning))
    }
}

/// Which of the presets has these open strings, or the place after them
fn instrument_of(strings: &str) -> usize {
    let is_it = |i: &usize| preset(*i).is_some_and(|t| t.open_text() == strings);
    (0..TUNINGS.len()).find(is_it).unwrap_or(TUNINGS.len())
}

/// The pedals and levers that aren't held down, by number and name. Notes can have them.
fn free_changes(tuning: &Tuning) -> Vec<(u8, String)> {
    let all = (1..).zip(tuning.changes.iter().map(|c| c.name.clone()));
    all.filter(|(i, _)| !tuning.held().contains(i)).collect()
}
