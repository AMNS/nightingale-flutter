//! Menu commands for whole systems and pages, Extend Selection and Fill Empty Measures.

use super::commands::code;
use super::{truncated_note, Caret, Clipboard, Done, EditError, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::edit::form::{Answers, Form};
use crate::edit::select::Selected;
use crate::edit::systems::{self, CantEditSystem, Overflow};
use crate::edit::{
    clipboard, fill, merge, pitches, place, reformat, select, signs, spans, NoteRef,
};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::PartInfo;
use crate::time_stamps::measure_of;
use std::collections::HashSet;

impl Editor {
    /// `doc->selStartL`: the first object selected, or the one after the insertion point.
    pub(in crate::edit) fn start(&self) -> Option<Link> {
        match self.selected.is_empty() {
            true => self.caret.map(|c| c.before),
            false => self.selected_range().map(|r| r.0),
        }
    }

    pub(super) fn is_before_first(&self) -> bool {
        self.start()
            .is_some_and(|at| systems::is_before_first_bar(self.score(), at))
    }

    /// `EMAddCautionaryTimeSigs`
    pub(super) fn add_cautionary(&mut self) -> Result<Done, PasteProblem> {
        let mut score = self.score().clone();
        let result = signs::add_cautionary(&mut score);
        let (count, stopped) = result.map_err(|e| self.alert_of(e))?;
        let mut note = match stopped {
            Some(measure) => format!(
                "In measure {measure}, the time signature isn\u{2019}t identical on all staves. \
                 Nightingale is discontinuing the operation. "
            ),
            None => String::new(),
        };
        if count == 0 {
            note.push_str("No new cautionary time signatures needed.");
            return Ok(Done { page: None, note });
        }
        note.push_str(&format!("Added {count} cautionary time signature set(s)."));
        self.change_selected(|old| {
            *old = score;
            Ok(note)
        })
    }

    /// The one clef, key signature or time signature that is selected, if it is before the
    /// first barline of its system: Respace then asks for the width of the area there.
    fn before_first(&self) -> Option<(Link, Link)> {
        let link = self.selected.first()?.link();
        let one = self.selected.iter().all(|s| s.link() == link);
        let score = self.score();
        if !one || !systems::is_before_first_bar(score, link) {
            return None;
        }
        let is_measure = |d: &ObjData| matches!(d, ObjData::Measure(_));
        let system = reformat::system_of(score, link)?;
        Some((system, reformat::find_right(score, link, is_measure)?))
    }

    /// `BefMeasSpaceDialog`. As in OG, it is in sixteenths of a point.
    pub(super) fn before_first_form(&self) -> Option<Form> {
        let (_, bar) = self.before_first()?;
        let score = self.score();
        let context = crate::context::get_context_at(score, bar, 1);
        let space = context.staff_height as i32 / (context.staff_lines as i32 - 1).max(1);
        let now = score.get(bar)?.header.xd as i32;
        let widest = (context.staff_right - context.staff_left) as i32 / 2;
        Some(
            Form::new("Respace area before system\u{2019}s first measure")
                .number("to a width of", now, 3 * space / 2, widest.max(now))
                .after("sixteenths of a point"),
        )
    }

    /// `RespaceBefFirstMeas`
    pub(super) fn set_before_first(&mut self, width: i32) -> Result<Done, PasteProblem> {
        let Some((system, bar)) = self.before_first() else {
            return Ok(Done::default());
        };
        self.change_selected(|score| {
            if let Some(o) = score.get_mut(bar) {
                o.header.xd = width.clamp(0, i16::MAX as i32) as i16;
            }
            reformat::fix_measure_widths(score, system);
            Ok(String::new())
        })
    }

    pub(super) fn alert_of(&self, error: EditError) -> PasteProblem {
        PasteProblem::Alert(self.alert(error))
    }

    /// Take over a score with other systems, with the insertion point before something.
    fn with_caret(
        &mut self,
        score: InterpretedScore,
        page: usize,
        before: Link,
    ) -> Result<Done, PasteProblem> {
        let staffn = self.caret.map_or(1, |c| c.staffn);
        self.replace(score, page)?;
        self.selected.clear();
        self.caret = Some(Caret { before, staffn });
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }

    /// What Add System asks if the page has no room: `SysOverflowDialog`.
    pub(super) fn add_system_form(&self) -> Option<Form> {
        let tried = systems::add_system(&mut self.score().clone(), self.start(), None);
        let full = matches!(
            tried,
            Err(EditError::CantEditSystem(CantEditSystem::NoRoom))
        );
        full.then(|| {
            Form::new("Add System")
                .note(
                    "This page doesn\u{2019}t have room for another system. You can add one \
                     anyway and:",
                )
                .radio(
                    "",
                    &[
                        "Reformat the rest of the current page",
                        "Reformat the rest of the score",
                    ],
                    0,
                )
                .note(
                    "Note: If the page has hidden staves, you may get better results with Add \
                     Page After/Add Page Before, or with Move System Down/Move System Up.",
                )
                .ok("Add and Reformat")
        })
    }

    pub(super) fn add_system(&mut self, overflow: Option<Overflow>) -> Result<Done, PasteProblem> {
        let mut score = self.score().clone();
        let added = systems::add_system(&mut score, self.start(), overflow);
        let added = added.map_err(|e| self.alert_of(e))?;
        let page = place::page_of(&score, added.system);
        let mut done = self.with_caret(score, page, added.after)?;
        done.note = truncated_note(&added.truncated);
        Ok(done)
    }

    pub(super) fn add_page(&mut self) -> Result<Done, PasteProblem> {
        let mut score = self.score().clone();
        let added = systems::add_page(&mut score, self.start());
        let added = added.map_err(|e| self.alert_of(e))?;
        let page = place::page_of(&score, added.system);
        let mut done = self.with_caret(score, page, added.after)?;
        done.note = truncated_note(&added.truncated);
        Ok(done)
    }

    pub(super) fn clear_system(&mut self) -> Result<Done, PasteProblem> {
        let system = self
            .start()
            .and_then(|at| systems::system_to_edit(self.score(), at));
        let Some(system) = system else {
            return Ok(Done::default());
        };
        let page = place::page_of(self.score(), system);
        let mut score = self.score().clone();
        let after = systems::clear_system(&mut score, system).map_err(|e| self.alert_of(e))?;
        self.with_caret(score, page, after)
    }

    /// The pages with anything selected, or the one with the insertion point.
    fn selected_pages(&self) -> Option<(Link, Link)> {
        let at = self.start()?;
        systems::pages_to_edit(self.score(), at, self.selected_range()?.1)
    }

    pub(super) fn clear_pages(&mut self) -> Result<Done, PasteProblem> {
        let Some((first, last)) = self.selected_pages() else {
            return Ok(Done::default());
        };
        let page = place::page_of(self.score(), first);
        let mut score = self.score().clone();
        systems::clear_pages(&mut score, first, last).map_err(|e| self.alert_of(e))?;
        let tail = score.walk().last().map_or(0, |o| o.index);
        self.with_caret(score, page.saturating_sub(1), tail)
    }

    pub(super) fn copy_system(&mut self) {
        let system = self
            .start()
            .and_then(|at| systems::system_to_edit(self.score(), at));
        if let Some(system) = system {
            let block = systems::copy_system(self.score(), system);
            self.clip = Some(Clipboard::Systems(Box::new(block)));
        }
    }

    pub(super) fn copy_pages(&mut self) {
        if let Some((first, last)) = self.selected_pages() {
            let block = systems::copy_pages(self.score(), first, last);
            self.clip = Some(Clipboard::Systems(Box::new(block)));
        }
    }

    pub(super) fn paste_systems(
        &mut self,
        block: &systems::Block,
    ) -> Result<Option<usize>, PasteProblem> {
        let Some(at) = self.start() else {
            return Err(self.alert_of(EditError::NoInsertionPoint));
        };
        let mut score = self.score().clone();
        let after = systems::paste(&mut score, block, at).map_err(|e| self.alert_of(e))?;
        let left = score.get(after).map_or(0, |o| o.header.left);
        let page = place::page_of(&score, left);
        self.with_caret(score, page, after)?;
        Ok(Some(page))
    }

    /// What Copy, Clear, Paste and Add are called now: `FixEditMenu` and `FixScoreMenu`.
    pub fn names(&self) -> Vec<(i32, String)> {
        let score = self.score();
        let count = self.selected_pages().map_or(1, |(first, last)| {
            place::page_of(score, last) + 1 - place::page_of(score, first)
        });
        let pages = |what: &str, count: usize| match count {
            1 => format!("{what} Page"),
            n => format!("{what} {n} Pages"),
        };
        let paste = match &self.clip {
            Some(Clipboard::Systems(b)) if b.pages => pages("Paste", b.count),
            Some(Clipboard::Systems(_)) => "Paste System".into(),
            _ => "Paste Insert".into(),
        };
        // Only the first of a page can have another before it.
        let where_to = match self.is_before_first() {
            true => "Before",
            false => "After",
        };
        let mut all = self.master_names();
        all.extend(self.undo_names());
        all.extend([
            (code::PASTE, paste),
            (code::CLEAR_PAGES, pages("Clear", count)),
            (code::COPY_PAGES, pages("Copy", count)),
            (code::ADD_SYSTEM, format!("Add System {where_to}")),
            (code::ADD_PAGE, format!("Add Page {where_to}")),
        ]);
        all
    }

    /// `ExtendSelection`: select everything between what is selected, on the same staves.
    pub(super) fn extend_selection(&mut self) {
        let all = select::items(self.score(), None);
        self.selected = select::extend(self.score(), &all, &self.selected);
    }

    pub(super) fn can_merge(&self) -> bool {
        matches!(self.clip, Some(Clipboard::Music(_)))
            && self.selected.is_empty()
            && self.caret.is_some()
    }

    /// `DoMerge`. At the end of the score, it is the same as Paste Insert.
    pub(super) fn paste_merge(&mut self, pin: bool) -> Result<Done, PasteProblem> {
        let (Some(Clipboard::Music(clip)), Some(caret)) = (&self.clip, self.caret) else {
            return Ok(Done::default());
        };
        let tail = self.score().walk().last().map(|o| o.index);
        if tail == Some(caret.before) {
            let page = self.paste(pin)?;
            return Ok(Done {
                page,
                note: String::new(),
            });
        }
        let mut score = self.score().clone();
        let merged = merge::merge(&mut score, clip, caret.before, caret.staffn, pin);
        let new = merged.map_err(|e| match e {
            EditError::StavesDontFit { .. } => self.paste_problem(e),
            e => self.alert_of(e),
        })?;
        self.take_merged(score, new)
    }

    fn take_merged(
        &mut self,
        score: InterpretedScore,
        new: Vec<NoteRef>,
    ) -> Result<Done, PasteProblem> {
        let page = new.first().map_or(0, |n| place::page_of(&score, n.sync));
        self.replace(score, page)?;
        self.selected = new.into_iter().map(Selected::Note).collect();
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }

    /// The staff of the first thing selected: `GetSelStaff`.
    pub(super) fn first_staff(&self) -> i8 {
        let items = select::items(self.score(), None);
        let mut items = items.iter().filter(|i| i.staffn > 0);
        let first = items.find(|i| self.selected.contains(&i.what));
        first
            .map(|i| i.staffn)
            .or(self.caret.map(|c| c.staffn))
            .unwrap_or(1)
    }

    /// The names of the parts, from the first on.
    pub(super) fn part_names(&self) -> Vec<String> {
        let parts = self.score().part_infos.iter().skip(1);
        parts.map(|p| part_name(&p.name)).collect()
    }

    /// A part's name, or its short one if that is too long for a dialog
    pub(super) fn short_part_name(&self, part: usize) -> String {
        let info = self.score().part_infos.get(part);
        info.map_or_else(String::new, |p| match part_name(&p.name) {
            name if name.chars().count() > 14 => part_name(&p.short_name),
            name => name,
        })
    }

    /// `DoubleDialog`
    pub(super) fn double_form(&self) -> Option<Form> {
        let score = self.score();
        let parts = &score.part_infos;
        let from = self.first_staff();
        let part = |staffn: i8| {
            let has = |p: &PartInfo| (p.first_staff..=p.last_staff).contains(&staffn);
            parts.iter().position(has)
        };
        let source = part(from)?;
        let staves = crate::draw::helpers::count_staves(score) as i8;
        let into = if from < staves { from + 1 } else { 1 };
        let target = part(into)?;
        let names = self.part_names();
        let staff = |part: usize, staffn: i8| (staffn - parts[part].first_staff + 1) as i32;
        Some(
            Form::new("Double Selection: duplicate material\u{2026}")
                .note(format!(
                    "from {} staff {}",
                    names.get(source - 1).cloned().unwrap_or_default(),
                    staff(source, from)
                ))
                .menu("into", names, target - 1)
                .number("staff", staff(target, into), i32::MIN, i32::MAX),
        )
    }

    /// Copy all music of a staff into another that is empty: `Double` for the whole of it, so that
    /// nothing goes on outside of what is copied.
    pub(crate) fn double_staff(&mut self, from: i8, into: i8) -> Result<(), EditError> {
        let all = select::items(self.score(), None).into_iter();
        let chosen = all.filter(|i| i.staffn == from && !matches!(i.what, Selected::Sign(_)));
        let chosen: Vec<Selected> = chosen.map(|i| i.what).collect();
        if chosen.is_empty() {
            return Ok(());
        }
        let clip = clipboard::copy(self.score(), &chosen)?;
        self.session.change(|score| {
            let new = merge::double(score, &clip, into - from)?;
            pitches::delete_redundant(score, &new, true);
            Ok(())
        })
    }

    /// `Double`
    pub(super) fn double(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let cant = |why: &str| {
            Err(PasteProblem::Alert(format!(
                "Nightingale can\u{2019}t Double here: {why}."
            )))
        };
        let score = self.score();
        let from = self.first_staff();
        let (part, staff) = (asked.choice() + 1, asked.number());
        let Some(part) = score.part_infos.get(part) else {
            return Ok(Done::default());
        };
        let count = (part.last_staff - part.first_staff + 1) as i32;
        if staff < 1 {
            return Err(PasteProblem::Alert(
                "Choose a different staff in the destination part: the staff number can't be zero \
                 or negative."
                    .into(),
            ));
        }
        if staff > count {
            return Err(PasteProblem::Alert(match count {
                1 => "Choose a different staff in the destination part: that part contains only \
                      one staff."
                    .into(),
                n => format!(
                    "Choose a different staff in the destination part: that part contains only \
                     {n} staves."
                ),
            }));
        }
        let into = part.first_staff + staff as i8 - 1;

        // Everything from the first to the last selected on this staff
        let all = select::items(score, None);
        let range = select::extend(score, &all, &self.selected);
        let range: HashSet<Selected> = range.into_iter().collect();
        let links: HashSet<Link> = {
            let chosen = all.iter().filter(|i| range.contains(&i.what));
            chosen.map(|i| i.link).collect()
        };
        let mut order = score.walk().map(|o| o.index);
        let first = order.find(|l| links.contains(l)).unwrap_or(0);
        let last = order.filter(|l| links.contains(l)).last().unwrap_or(first);
        let inside: HashSet<Link> = {
            let from_first = score.walk().map(|o| o.index).skip_while(|&l| l != first);
            let mut inside = HashSet::new();
            for link in from_first {
                inside.insert(link);
                if link == last {
                    break;
                }
            }
            inside
        };
        let here = |staffn: i8| {
            let on = all.iter().filter(move |i| i.staffn == staffn);
            on.filter(|i| inside.contains(&i.link))
        };
        let is_sign = |i: &&select::Item| {
            matches!(
                score.get(i.link).map(|o| &o.data),
                Some(ObjData::Clef(_) | ObjData::KeySig(_))
            )
        };
        let is_own = |i: &&select::Item| match i.what {
            Selected::Sign(_) => is_sign(i),
            _ => true,
        };
        if here(from).any(|i| is_sign(&i)) {
            return cant("this range in the original staff contains clefs or key signatures");
        }
        if from == into || here(into).any(|i| is_own(&i)) {
            return cant("this range in the destination staff isn't empty");
        }
        let across = |o: &crate::ngl::interpret::InterpretedObject| {
            let staffn = match &o.data {
                ObjData::BeamSet(b) => b.ext_header.staffn,
                ObjData::Tuplet(t) => t.ext_header.staffn,
                ObjData::Ottava(t) => t.ext_header.staffn,
                _ => return false,
            };
            let syncs = spans::members(score, o.index);
            let within = syncs.iter().filter(|s| inside.contains(s)).count();
            staffn == from && within > 0 && within < syncs.len()
        };
        if score.walk().any(across) {
            return Err(PasteProblem::Alert(
                "Nightingale can\u{2019}t Double here: one or more beams, octave signs, or tuplets \
                 extends into or out of the range."
                    .into(),
            ));
        }
        let slur_across = |o: &crate::ngl::interpret::InterpretedObject| match &o.data {
            ObjData::Slur(s) if s.ext_header.staffn == from => {
                inside.contains(&s.first_sync_l) != inside.contains(&s.last_sync_l)
            }
            _ => false,
        };
        if score.walk().any(slur_across) {
            return cant("slurs and/or ties extend into or out of the range");
        }

        let chosen: Vec<Selected> = here(from)
            .filter(|i| !matches!(i.what, Selected::Sign(_)))
            .map(|i| i.what)
            .collect();
        let clip = clipboard::copy(score, &chosen).map_err(|e| self.alert_of(e))?;
        let mut new_score = score.clone();
        let new =
            merge::double(&mut new_score, &clip, into - from).map_err(|e| self.alert_of(e))?;
        pitches::delete_redundant(&mut new_score, &new, true);
        self.take_merged(new_score, new)
    }

    /// `NMFillEmptyMeas`: the measures with anything selected, to begin with.
    pub(super) fn fill_form(&self) -> Option<Form> {
        let score = self.score();
        let (first, last) = self.selected_range()?;
        let all = fill::measures(score);
        let number = |link| {
            let measure = measure_of(score, link);
            let found = all.iter().find(|m| Some(m.0) == measure).or(all.first());
            found.map_or(1, |m| m.1 as i32)
        };
        let (from, to) = (number(first), number(last));
        Some(
            Form::new("Fill Empty Measures with whole-measure rests")
                .number("in measures", from, 0, 9999)
                .number("through", to, 0, 9999),
        )
    }

    pub(super) fn fill_empty(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let all = fill::measures(self.score());
        let mut find = |last: bool, problem: &str| {
            let number = asked.number();
            let mut found = all.iter().filter(|m| m.1 as i32 == number);
            let found = if last {
                found.next_back()
            } else {
                found.next()
            };
            found
                .map(|m| m.0)
                .ok_or(PasteProblem::Alert(problem.into()))
        };
        let from = find(false, "Start measure is not in the score.")?;
        let to = find(true, "End measure is not in the score.")?;
        let page = place::page_of(self.score(), from);
        let mut score = self.score().clone();
        let filled = fill::fill_empty(&mut score, from, to).map_err(|e| self.alert_of(e))?;
        // OG doesn't say how many.
        let mut note = match filled.count {
            0 => "There were no empty measures to fill.".to_string(),
            1 => "Added 1 whole-measure rest.".into(),
            n => format!("Added {n} whole-measure rests."),
        };
        if filled.other_staff {
            note += " Nightingale left one or more empty measures unfilled because the default \
                     voice was on another staff.";
        }
        if filled.count == 0 {
            return Ok(Done { page: None, note });
        }
        let selected = std::mem::take(&mut self.selected);
        self.replace(score, page)?;
        // Notes keep their places: rests go after those in a chord.
        self.selected = selected;
        Ok(Done {
            page: Some(page),
            note,
        })
    }

    /// Whether what Clear System and Clear Pages are for can be told.
    pub(super) fn has_place(&self) -> bool {
        self.start()
            .is_some_and(|at| reformat::system_of(self.score(), at).is_some())
    }
}

/// A name in a part, which ends with a zero.
pub(super) fn part_name(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    crate::ngl::reader::mac_roman_to_string(&bytes[..end])
}
