//! The commands for tablature, which OG has none of.

use super::{Done, EditError, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::copedent;
use crate::edit::form::{Answers, Form};
use crate::edit::place::{self, NoteClick};
use crate::edit::select::Selected;
use crate::edit::{tab, texts, NoteRef};
use crate::follow;
use crate::harp::{self, HarpPedals};
use crate::ngl::interpret::InterpretedScore;
use crate::tablature::{is_tab, tab_staves, tuning_at, tuning_on, Place, Rhythm, Tuning, TUNINGS};

pub mod code {
    pub const MAKE: i32 = 2701;
    pub const UNMAKE: i32 = 2702;
    pub const ADD: i32 = 2703;
    pub const UNLINK: i32 = 2704;
    pub const TUNING: i32 = 2705;
    pub const FRET: i32 = 2706;
    pub const PEDALS: i32 = 2707;
    /// Not in the menu: the arrow keys with the Option key
    pub const HIGHER: i32 = 2708;
    pub const LOWER: i32 = 2709;
    pub const COPEDENT: i32 = 2710;
    pub const HARP: i32 = 2711;
}

const RHYTHMS: [Rhythm; 3] = [Rhythm::Hidden, Rhythm::Below, Rhythm::Above];

impl Editor {
    #[cfg(test)]
    pub(crate) fn what_is_selected(&self) -> &[Selected] {
        &self.selected
    }

    /// Which of these commands can be done now
    pub(super) fn tab_commands(&self) -> [(i32, bool); 11] {
        let is_made = is_tab(self.score(), self.tab_staff());
        let frets = !self.on_tab().is_empty();
        [
            (code::MAKE, !is_made),
            (code::UNMAKE, is_made),
            (code::TUNING, is_made),
            (code::ADD, !is_tab(self.score(), self.first_staff())),
            (code::UNLINK, self.follower().is_some()),
            (code::FRET, frets),
            (code::PEDALS, self.pedals().is_some()),
            (code::HIGHER, frets),
            (code::LOWER, frets),
            (code::COPEDENT, true),
            (code::HARP, self.harp_note().is_some()),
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
    pub(super) fn unlink_tab(&mut self) -> Result<Done, PasteProblem> {
        let Some(staffn) = self.follower() else {
            return Ok(Done::default());
        };
        let new = tab::unlink(self.score(), staffn);
        self.replace_all(new.map_err(|e| self.alert_of(e))?)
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

    /// The staff that these commands are about, and the tuning that it has
    fn staff_for(&self, code: i32) -> (i8, Option<Tuning>) {
        let staffn = match code {
            code::ADD => self.first_staff(),
            _ => self.tab_staff(),
        };
        (staffn, tuning_on(self.score(), staffn))
    }

    /// What Make Staff Tablature, Add Tablature Below and Tuning ask
    pub(super) fn tab_form(&self, code: i32) -> Form {
        let tuning = self.staff_for(code).1.unwrap_or_else(|| {
            let mut usual = preset(0).unwrap_or_default();
            // A staff that isn't below one of notation has to show rhythm itself.
            if code == code::MAKE {
                usual.rhythm = Rhythm::Below;
            }
            usual
        });
        self.form_of(code, &AskedTuning::of(&tuning))
    }

    /// The form after the answer at `changed` is another one: an instrument has strings, and
    /// strings are those of an instrument.
    pub(super) fn changed_tab_form(&self, code: i32, answers: Answers, changed: usize) -> Form {
        self.form_of(code, &AskedTuning::read(code, answers, Some(changed)))
    }

    fn form_of(&self, code: i32, asked: &AskedTuning) -> Form {
        let staffn = self.staff_for(code).0;
        let (title, ok) = match code {
            code::COPEDENT => ("Copedent Editor".into(), "Keep"),
            code::ADD => (format!("Add Tablature Below Staff {staffn}"), "Add"),
            code::MAKE => (format!("Make Staff {staffn} Tablature"), "Make"),
            _ => (format!("Tuning of Staff {staffn}"), "OK"),
        };
        let names = instruments().into_iter().map(|t| t.0);
        let rhythm = RHYTHMS.iter().position(|r| *r == asked.rhythm);
        let mut form = Form::new(title)
            .menu(
                "Instrument",
                names.chain(["Other".into()]).collect(),
                asked.instrument,
            )
            .refreshes()
            .copedent("Strings, pedals and levers", asked.chart.clone())
            .refreshes()
            .radio("Frets", &["numbers", "letters"], asked.letters as usize);
        if code != code::COPEDENT {
            form = form
                .number("Capo at fret", asked.capo as i32, 0, 23)
                .after("0 is none")
                .radio(
                    "Rhythm",
                    &["not shown", "below", "above"],
                    rhythm.unwrap_or(0),
                );
        }
        if code == code::TUNING {
            let keep = asked.keep_frets as usize;
            form = form.radio(
                "In another tuning, notes keep their",
                &["pitches", "frets"],
                keep,
            );
        }
        form =
            form.text("Keep it in the list as", &asked.name)
                .after(match asked.own().is_some() {
                    true => "No name takes it off the list",
                    false => "",
                });
        if let Some(size) = self.smaller_for(code) {
            form = form
                .note("The page has no room for another staff.")
                .check(&smaller_text(size), asked.smaller);
        }
        form.ok(ok)
    }

    /// The staff size that is needed to add tablature, if that isn't what there is
    fn smaller_for(&self, code: i32) -> Option<i16> {
        (code == code::ADD).then(|| tab::size_for_tab(self.score()))?
    }

    /// Make Staff Tablature, Add Tablature Below and Tuning
    pub(super) fn set_tab(&mut self, code: i32, asked: Answers) -> Result<Done, PasteProblem> {
        let staffn = self.staff_for(code).0;
        let asked = AskedTuning::read(code, asked, None);
        let tuning = asked.tuning().map_err(PasteProblem::Alert)?;
        asked.check_name().map_err(PasteProblem::Alert)?;
        let mut score = self.score();
        let smaller;
        if let Some(size) = self.smaller_for(code).filter(|_| asked.smaller) {
            smaller = tab::resize_staves(score, size).map_err(|e| self.alert_of(e))?;
            score = &smaller;
        }
        let new = match code {
            code::ADD => tab::add_tab(score, staffn, &tuning).map_err(PasteProblem::Alert),
            _ if asked.keep_frets => {
                tab::retune(score, staffn, &tuning).map_err(|e| self.alert_of(e))
            }
            _ => tab::make_tab(score, staffn, &tuning).map_err(|e| self.alert_of(e)),
        };
        let done = self.replace_all(new?)?;
        asked.keep(&tuning).map_err(PasteProblem::Alert)?;
        Ok(done)
    }

    /// Copedent Editor: a tuning for the list, and not for a staff
    pub(super) fn set_copedent(&mut self, asked: Answers) -> Result<Done, PasteProblem> {
        let asked = AskedTuning::read(code::COPEDENT, asked, None);
        if asked.name.is_empty() && asked.own().is_none() {
            return Err(PasteProblem::Alert("It needs a name to be kept.".into()));
        }
        let keep = || {
            asked.check_name()?;
            asked.keep(&asked.tuning()?)
        };
        keep().map_err(PasteProblem::Alert)?;
        Ok(Done::default())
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

    // ── Harps ───────────────────────────────────────────────────

    /// The sync and staff of the first note that is selected, for pedals from there on
    fn harp_note(&self) -> Option<(Link, i8)> {
        let all = self.selected_notes().into_iter();
        let mut all = all.filter(|n| !crate::edit::grace::is_grace(self.score(), n.sync));
        let first = all.next()?;
        let note = crate::edit::note_at(self.score(), first).ok()?;
        Some((first.sync, note.header.staffn))
    }

    /// The diagram that there is already at a sync, for the part of a staff
    fn harp_diagram(&self, sync: Link, staffn: i8) -> Option<(Link, HarpPedals)> {
        let part = crate::edit::clipboard::part_of(self.score(), staffn);
        self.score().walk().find_map(|o| {
            let (pedals, at, on) = harp::pedals_of(self.score(), o)?;
            let is_it = at == sync && crate::edit::clipboard::part_of(self.score(), on) == part;
            is_it.then_some((o.index, pedals))
        })
    }

    pub(super) fn harp_form(&self) -> Option<Form> {
        let (sync, staffn) = self.harp_note()?;
        let (needed, change) = HarpPedals::for_notes(self.score(), sync, staffn);
        let there = self.harp_diagram(sync, staffn);
        let mut form = harp_fields(&there.map_or(needed, |t| t.1));
        if there.is_none() {
            form = form.note("This is what the notes need from here to the next diagram.");
        }
        if !change.is_empty() {
            let letters: Vec<String> = change.iter().map(char::to_string).collect();
            let letters = letters.join(", ");
            form = form.note(format!(
                "Before then these have to change: {letters}. There can be another diagram at that note."
            ));
        }
        Some(form)
    }

    pub(super) fn set_harp(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some((sync, staffn)) = self.harp_note() else {
            return Ok(Done::default());
        };
        let pedals = harp_answers(&mut asked);
        let there = self.harp_diagram(sync, staffn).map(|t| t.0);
        self.change_selected(|score| {
            match there {
                Some(link) => texts::set_text(score, link, &pedals.to_string())?,
                None => harp::insert(score, sync, staffn, &pedals, None)?,
            }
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

    /// Move notes to the next string up or down, as they sound.
    pub(crate) fn move_strings(&mut self, higher: bool) -> Result<Done, PasteProblem> {
        self.doing("Change String");
        let mut notes = self.on_tab();
        let string = |at: &NoteRef| tab::played(self.score(), *at).map_or(0, |p| p.0);
        let staffn =
            |at: &NoteRef| crate::edit::note_at(self.score(), *at).map_or(0, |n| n.header.staffn);
        // Those of a chord make room for each other.
        notes.sort_by_key(|at| (at.sync, string(at)));
        // The same note in two voices moves once.
        notes.dedup_by_key(|at| (at.sync, string(at), staffn(at)));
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
}

/// Where these are in the answers
const INSTRUMENT: usize = 0;
const CHART: usize = 1;

/// What the dialog has to choose from, before "Other": the usual ones, and then the user's own
fn instruments() -> Vec<(String, Tuning)> {
    let usual = TUNINGS.iter().map(|t| (t.0.to_string(), t.1.to_string()));
    let own = crate::prefs::with(|p| p.tunings.clone());
    let all = usual.chain(own);
    all.filter_map(|(name, text)| Some((name, Tuning::parse(&text).ok()?)))
        .collect()
}

/// The tuning of an instrument, or `None` for "Other"
fn preset(which: usize) -> Option<Tuning> {
    Some(instruments().into_iter().nth(which)?.1)
}

/// Which of the instruments has the strings, pedals and levers of a chart, or the place after them
fn instrument_of(chart: &str) -> usize {
    let all = instruments();
    let Ok(new) = copedent::read(chart) else {
        return all.len();
    };
    let is_it = |t: &Tuning| t.open_strings() == new.open_strings() && t.changes == new.changes;
    all.iter().position(|t| is_it(&t.1)).unwrap_or(all.len())
}

/// What the dialog for a tuning has in its fields
struct AskedTuning {
    /// In `instruments`, or after them if it is another
    instrument: usize,
    /// See `copedent::chart`.
    chart: String,
    letters: bool,
    capo: u8,
    rhythm: Rhythm,
    /// Whether notes stay at their frets, and not at their pitches, in another tuning
    keep_frets: bool,
    /// What the user calls it, to have it among the instruments
    name: String,
    /// Whether all staves become smaller, if there is no room for another
    smaller: bool,
}

impl AskedTuning {
    fn of(tuning: &Tuning) -> Self {
        let chart = copedent::chart(tuning);
        let mut new = Self {
            instrument: instrument_of(&chart),
            chart,
            letters: tuning.letters,
            capo: tuning.capo(),
            rhythm: tuning.rhythm,
            keep_frets: false,
            name: String::new(),
            smaller: true,
        };
        new.name = new.own().unwrap_or_default();
        new
    }

    /// What the instrument is called, if it is one of the user's own
    fn own(&self) -> Option<String> {
        let own = instruments().into_iter().skip(TUNINGS.len());
        let at = self.instrument.checked_sub(TUNINGS.len())?;
        own.map(|t| t.0).nth(at)
    }

    /// The answers, if the one at `changed` is new
    fn read(code: i32, mut asked: Answers, changed: Option<usize>) -> Self {
        let is_for_staff = code != code::COPEDENT;
        let mut new = Self {
            instrument: asked.choice(),
            chart: asked.text().to_string(),
            letters: asked.choice() == 1,
            capo: if is_for_staff {
                asked.number() as u8
            } else {
                0
            },
            rhythm: match is_for_staff {
                true => RHYTHMS[asked.choice().min(2)],
                false => Rhythm::Hidden,
            },
            // Only one of these is asked, before the name or after it.
            keep_frets: code == code::TUNING && asked.choice() == 1,
            name: asked.text().trim().to_string(),
            smaller: code == code::ADD && asked.is_on(),
        };
        match changed {
            Some(INSTRUMENT) => {
                if let Some(preset) = preset(new.instrument) {
                    new.chart = copedent::chart(&preset);
                    new.letters = preset.letters;
                    // That of a lute is above, if it is shown.
                    if new.rhythm != Rhythm::Hidden && preset.rhythm != Rhythm::Hidden {
                        new.rhythm = preset.rhythm;
                    }
                }
                new.name = new.own().unwrap_or_default();
            }
            Some(CHART) => {
                let before = new.own();
                new.instrument = instrument_of(&new.chart);
                // One of the user's own that is being changed keeps its name.
                if new.own().is_some() || before.is_none() && new.instrument < TUNINGS.len() {
                    new.name = new.own().unwrap_or_default();
                }
            }
            _ => {}
        }
        new
    }

    fn tuning(&self) -> Result<Tuning, String> {
        let mut tuning = copedent::read(&self.chart)?;
        tuning.letters = self.letters;
        tuning.set_capo(self.capo);
        tuning.rhythm = self.rhythm;
        Ok(tuning)
    }

    fn check_name(&self) -> Result<(), String> {
        let is_usual = TUNINGS.iter().any(|t| t.0 == self.name) || self.name == "Other";
        match is_usual {
            true => Err(format!(
                "{} is in the list already. Choose another name.",
                self.name
            )),
            false => Ok(()),
        }
    }

    /// Put it among the instruments under its name, or take it off if it has none any more.
    fn keep(&self, tuning: &Tuning) -> Result<(), String> {
        let mut prefs = crate::prefs::get();
        let before = prefs.tunings.clone();
        if !self.name.is_empty() {
            // A capo is for a piece, and not for an instrument.
            let mut tuning = tuning.clone();
            tuning.set_capo(0);
            tuning.rhythm = match tuning.letters {
                // As the usual lutes have it
                true => Rhythm::Above,
                false => Rhythm::Hidden,
            };
            prefs.tunings.insert(self.name.clone(), tuning.to_string());
        } else if let Some(own) = self.own() {
            prefs.tunings.remove(&own);
        }
        match prefs.tunings == before {
            true => Ok(()),
            false => crate::prefs::set(prefs),
        }
    }
}

/// One choice for each pedal
pub(super) fn harp_fields(pedals: &HarpPedals) -> Form {
    let mut form = Form::new("Harp Pedals");
    for (pedal, alter) in harp::PEDALS.iter().zip(pedals.0) {
        let positions = ["flat", "natural", "sharp"].map(String::from).to_vec();
        form = form.menu(&pedal.to_string(), positions, (alter + 1) as usize);
    }
    form
}

pub(super) fn harp_answers(asked: &mut Answers) -> HarpPedals {
    HarpPedals([(); 7].map(|_| asked.choice().min(2) as i8 - 1))
}

fn smaller_text(size: i16) -> String {
    format!("Make all staves smaller, size {size}, so that it fits")
}

/// The pedals and levers that aren't held down, by number and name. Notes can have them.
fn free_changes(tuning: &Tuning) -> Vec<(u8, String)> {
    let all = (1..).zip(tuning.changes.iter().map(|c| c.name.clone()));
    all.filter(|(i, _)| !tuning.held().contains(i)).collect()
}
