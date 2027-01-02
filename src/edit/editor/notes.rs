//! Commands for notes that ask something first: Set Whole/Multibar Rests, Transpose Key,
//! Multivoice Notation, Fancy Tuplet; and Realign.

use super::{Done, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::edit::clarify::{self, Clarified};
use crate::edit::cue;
use crate::edit::fill;
use crate::edit::form::{Answers, Form};
use crate::edit::multivoice::{self, Notation};
use crate::edit::place;
use crate::edit::select::Selected;
use crate::edit::transpose_key::{self, Also};
use crate::edit::tuplets::{self, Fancy};
use crate::edit::{barlines, note_at, MarkRef, NoteRef};
use crate::ngl::interpret::ObjData;
use crate::obj_types::ANote;
use crate::repeat_measures;
use crate::time_stamps::measure_of;
use std::collections::BTreeSet;

/// OG's menu of intervals: names, steps and semitones
const INTERVALS: [(&str, i16, i16); 18] = [
    ("Perf Unison", 0, 0),
    ("Aug Unison", 0, 1),
    ("dim 2nd", 1, 0),
    ("min 2nd", 1, 1),
    ("Maj 2nd", 1, 2),
    ("Aug 2nd", 1, 3),
    ("min 3rd", 2, 3),
    ("Maj 3rd", 2, 4),
    ("dim 4th", 3, 4),
    ("Perf 4th", 3, 5),
    ("Aug 4th", 3, 6),
    ("dim 5th", 4, 6),
    ("Perf 5th", 4, 7),
    ("Aug 5th", 4, 8),
    ("min 6th", 5, 8),
    ("Maj 6th", 5, 9),
    ("min 7th", 6, 10),
    ("Maj 7th", 6, 11),
];

/// Its menu of octaves, from 4 up to 4 down. The ones without octaves are in the middle.
fn octaves() -> Vec<String> {
    let some = |way: &str, n: i32| match n {
        0 => way.to_string(),
        1 => format!("{way} 1 Octave"),
        _ => format!("{way} {n} Octaves"),
    };
    let up = (0..=4).rev().map(|n| some("Up", n));
    up.chain((0..=4).map(|n| some("Down", n))).collect()
}

impl Editor {
    pub(super) fn has_long_rest(&self) -> bool {
        let notes = self.selected_notes();
        let mut notes = notes.iter().filter_map(|&n| note_at(self.score(), n).ok());
        notes.any(multivoice::can_last_measures)
    }

    pub(super) fn has_measure_rest(&self) -> bool {
        let notes = self.selected_notes();
        let mut notes = notes.iter().filter_map(|&n| note_at(self.score(), n).ok());
        notes.any(repeat_measures::can_be)
    }

    /// The measure and staff of the insertion point, if nothing is on that staff there
    pub(super) fn empty_place(&self) -> Option<(Link, i8)> {
        let caret = self.caret.filter(|_| self.selected.is_empty())?;
        let score = self.score();
        // Right before a barline, it is in the measure that this ends.
        let before = score.get(caret.before)?.header.left;
        let measure = measure_of(score, before)?;
        let end = crate::edit::end_meas_search(score, measure);
        let mut inside = crate::edit::reformat::range(score, measure, end).into_iter();
        let on_staff = |n: &ANote| n.header.staffn == caret.staffn;
        let any = inside.any(|l| place::notes_of(score, l).iter().any(on_staff));
        (!any).then_some((measure, caret.staffn))
    }

    /// Have the whole-measure rests that are selected say to play the measure before again, or not. In an empty
    /// measure such a sign can be put on the staff of the insertion point.
    pub(super) fn toggle_repeat_measures(&mut self) -> Result<Done, PasteProblem> {
        if let Some((measure, staffn)) = self.empty_place() {
            let mut score = self.score().clone();
            let page = place::page_of(&score, measure);
            fill::fill_staff(&mut score, measure, staffn).map_err(|e| self.alert_of(e))?;
            let end = crate::edit::end_meas_search(&score, measure);
            let syncs = crate::edit::reformat::range(&score, measure, end).into_iter();
            let rests = syncs.flat_map(|sync| {
                let notes = place::notes_of(&score, sync)
                    .iter()
                    .enumerate();
                let ours =
                    notes.filter(|(_, n)| n.header.staffn == staffn && repeat_measures::can_be(n));
                ours.map(|(index, _)| NoteRef { sync, index })
                    .collect::<Vec<_>>()
            });
            let rests: Vec<NoteRef> = rests.collect();
            repeat_measures::toggle(&mut score, &rests);
            self.replace(score, page)?;
            self.selected = rests.into_iter().map(Selected::Note).collect();
            return Ok(Done {
                page: Some(page),
                note: String::new(),
            });
        }
        let notes = self.selected_notes();
        self.change_selected(|score| {
            repeat_measures::toggle(score, &notes);
            Ok(String::new())
        })
    }

    /// Make the selected notes small with all that goes with them, or normal if they are all small.
    pub(super) fn toggle_cue_size(&mut self) -> Result<Done, PasteProblem> {
        let notes = self.selected_notes();
        let small = !cue::are_small(self.score(), &notes);
        self.change_selected(|score| {
            cue::set_size(score, &notes, small);
            Ok(String::new())
        })
    }

    /// `SetMBRestDialog`
    pub(super) fn multibar_form(&self) -> Form {
        Form::new("Set Whole/Multibar Rests")
            .number("Set to", 4, 1, 127)
            .after("measures")
    }

    /// `NMSetMBRest`
    pub(super) fn set_multibar_rests(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let measures = asked.number();
        if !(1..=127).contains(&measures) {
            return Err(PasteProblem::Alert(
                "Number of measures rest must be 1 to 127.".into(),
            ));
        }
        let notes = self.selected_notes();
        self.change_selected(|score| {
            multivoice::set_multibar_rests(score, &notes, measures as i8);
            let mut syncs: Vec<Link> = notes.iter().map(|n| n.sync).collect();
            syncs.dedup();
            for &sync in &syncs {
                if let Some(measure) = measure_of(score, sync) {
                    crate::time_stamps::fix_time_stamps(score, measure);
                }
            }
            barlines::number_measures(score, None);
            super::commands::respace(score, &syncs);
            Ok(String::new())
        })
    }

    /// `ClarifyRhythm`: divide the selected notes, chords and rests that hide the beat.
    pub(super) fn clarify_rhythm(&mut self) -> Result<Done, PasteProblem> {
        let voices = self.selected_syncs(false);
        let mut score = self.score().clone();
        let mut notes = Vec::new();
        let mut any = false;
        let mut chosen: Vec<(Link, i8)> = Vec::new();
        let mut tell = |text: &str| {
            if !notes.iter().any(|n| n == text) {
                notes.push(text.to_string());
            }
        };
        for (voice, syncs) in voices {
            for sync in syncs {
                let mut new = vec![sync];
                let did = clarify::clarify(&mut score, sync, voice, &mut new);
                match did.map_err(|e| PasteProblem::Alert(self.alert(e)))? {
                    Clarified::BadDuration => tell(
                        "Nightingale can't clarify unknown duration notes or multibar rests; they \
                         were left alone.",
                    ),
                    Clarified::InTuplet => tell(
                        "Nightingale can't clarify notes/rests in tuplets; they were left alone.",
                    ),
                    Clarified::TooManyPieces => tell(
                        "Can't clarify rhythm of a note/rest/chord: it needed too many pieces.",
                    ),
                    Clarified::Pieces(n) => any |= n > 1,
                }
                chosen.extend(new.into_iter().map(|s| (s, voice)));
            }
        }
        let note = notes.join("\n\n");
        if !any {
            return Ok(Done { page: None, note });
        }
        let mut syncs: Vec<Link> = chosen.iter().map(|c| c.0).collect();
        syncs.dedup();
        let mut done = self.change_selected(|old| {
            for &sync in &syncs {
                if let Some(measure) = measure_of(&score, sync) {
                    crate::time_stamps::fix_time_stamps(&mut score, measure);
                }
            }
            super::commands::respace(&mut score, &syncs);
            *old = score;
            Ok(note)
        })?;
        done.page = done.page.or(Some(0));
        let score = self.score();
        let mut selected = Vec::new();
        for (sync, voice) in chosen {
            let key = score.get(sync).map_or(0, |o| o.header.first_sub_obj);
            for (index, n) in score.get_notes(key).iter().enumerate() {
                if n.voice == voice {
                    selected.push(Selected::Note(NoteRef { sync, index }));
                }
            }
        }
        self.selected = selected;
        Ok(done)
    }

    /// `SMRealign`
    pub(super) fn realign(&mut self) -> Result<Done, PasteProblem> {
        let mut done = BTreeSet::new();
        let selected = self.selected.clone();
        self.change_selected(|score| {
            for s in selected {
                let index = match s {
                    Selected::Note(n) => Some(n.index),
                    Selected::Mark(MarkRef::Dynamic(_)) => Some(0),
                    Selected::Sign(_) => None,
                    Selected::Mark(_) => continue,
                };
                let staffn = match s {
                    Selected::Sign(sign) => sign.staves.0,
                    _ => 0,
                };
                if done.insert(s.link()) {
                    multivoice::realign(score, s.link(), staffn, index);
                }
            }
            Ok(String::new())
        })
    }

    /// `SetTranspKeyStaves`: the staves with a clef or signature selected at the start of the
    /// score, if nothing else is.
    fn staves_to_transpose(&self) -> Vec<i8> {
        let score = self.score();
        let before = score
            .walk()
            .take_while(|o| !matches!(o.data, ObjData::Measure(_)));
        let opening: BTreeSet<Link> = before.map(|o| o.index).collect();
        let mut staves = BTreeSet::new();
        for s in &self.selected {
            match s {
                Selected::Sign(sign) if opening.contains(&sign.link) => {
                    staves.extend(sign.staves.0..=sign.staves.1);
                }
                _ => return Vec::new(),
            }
        }
        staves.into_iter().collect()
    }

    /// `TransKeyDialog`. Without anything to transpose, the command says what to select.
    pub(super) fn transpose_key_form(&self) -> Option<Form> {
        let staves = self.staves_to_transpose();
        if staves.is_empty() {
            return None;
        }
        let names = INTERVALS.map(|i| i.0.to_string()).to_vec();
        Some(
            Form::new("Transpose Key")
                .note(format!(
                    "In the specified {} staves for the ENTIRE score:",
                    staves.len()
                ))
                .menu("", octaves(), 4)
                .menu("+", names, 0)
                .note("Transpose key signatures and:")
                .check("Chord symbols", true)
                .check("Chord-slash notes", false)
                .check("All other notes", true),
        )
    }

    pub(super) fn transpose_key(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let staves = self.staves_to_transpose();
        let (octave, interval) = (asked.choice().min(9), asked.choice());
        let also = Also {
            chord_symbols: asked.is_on(),
            slashes: asked.is_on(),
            notes: asked.is_on(),
        };
        let (_, steps, semitones) = INTERVALS[interval.min(INTERVALS.len() - 1)];
        let (sign, octaves) = match octave {
            up @ 0..=4 => (1, 4 - up as i16),
            down => (-1, down as i16 - 5),
        };
        if staves.is_empty() || (octaves, steps, semitones) == (0, 0, 0) {
            return Ok(Done::default());
        }
        let (octaves, steps, semitones) = (sign * octaves, sign * steps, sign * semitones);
        self.change_selected(|score| {
            let did =
                transpose_key::transpose_key(score, &staves, octaves, steps, semitones, also)?;
            let mut notes = Vec::new();
            if did.impossible_keys > 0 {
                notes.push(format!(
                    "Transposing {} key signature(s) led to impossible keys; they were left \
                     unchanged.",
                    did.impossible_keys
                ));
            }
            for (n, what) in [
                (did.simplified.notes, "note"),
                (did.simplified.chord_symbols, "chord symbol"),
            ] {
                if n > 0 {
                    notes.push(format!(
                        "Transposing {n} {what}(s) led to at least triple sharps or flats; they \
                         were simplified."
                    ));
                }
            }
            Ok(notes.join("\n\n"))
        })
    }

    /// `MultivoiceDialog`
    pub(super) fn multivoice_form(&self) -> Form {
        Form::new("Multivoice Notation")
            .radio(
                "Show Selection as",
                &[
                    "Upper voice\tU",
                    "Lower voice\tL",
                    "Cross-staff voice\tC",
                    "Standard: remove multivoice notation\t1",
                ],
                0,
            )
            .check("ONLY in measures with 2 or more voices", false)
            .check(
                "Assume above choice from now on for the voice(s) selected",
                false,
            )
    }

    pub(super) fn set_multivoice(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let notation = match asked.choice() {
            0 => Notation::Upper,
            1 => Notation::Lower,
            2 => Notation::CrossStaff,
            _ => Notation::Single,
        };
        let (only_multi, from_now_on) = (asked.is_on(), asked.is_on());
        let notes = self.selected_notes();
        self.change_selected(|score| {
            multivoice::set_notation(score, &notes, notation, only_multi, from_now_on);
            Ok(String::new())
        })
    }

    /// `FTupletCheck`: what a tuplet of the notes selected would be, if it would be the same in
    /// each voice. Here it can also be around whole tuplets or inside one.
    pub(super) fn fancy_tuplet(&self) -> Option<Fancy> {
        let voices = self.selected_syncs(false);
        if voices.is_empty() {
            return None;
        }
        let score = self.score();
        let mut measures: Vec<_> = voices
            .values()
            .flatten()
            .map(|&s| measure_of(score, s))
            .collect();
        measures.dedup();
        if measures.len() != 1 {
            return None;
        }
        let mut all = voices
            .iter()
            .map(|(&voice, syncs)| tuplets::usual(score, syncs, voice));
        let first = all.next()??;
        all.all(|f| f.is_some_and(|f| f.num == first.num))
            .then_some(first)
    }

    /// `TupletDialog`
    pub(super) fn fancy_form(&self) -> Option<Form> {
        let usual = self.fancy_tuplet()?;
        Some(
            Form::new("Fancy Tuplet")
                .number("", usual.num as i32, 1, 255)
                .after("in the time of")
                .number("", usual.denom as i32, 1, 255)
                .radio("", &["Show both", "Show left only", "Show neither"], 1)
                .check("Show bracket", usual.bracket),
        )
    }

    pub(super) fn make_fancy(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some(usual) = self.fancy_tuplet() else {
            return Ok(Done::default());
        };
        let alert = |text: String| Err(PasteProblem::Alert(text));
        let (num, denom) = (asked.number(), asked.number());
        if ![num, denom].iter().all(|n| (1..=255).contains(n)) {
            return alert("Numbers must be between 1 and 255.".into());
        }
        // In OG, choosing another unit is what doubles or halves it.
        let (mut small, large) = (num.min(usual.num as i32), num.max(usual.num as i32));
        while small < large {
            small *= 2;
        }
        if small != large {
            return alert(format!(
                "These notes can be {}, or that doubled or halved, in the time of another number.",
                usual.num
            ));
        }
        let shown = asked.choice();
        let fancy = Fancy {
            num: num as u8,
            denom: denom as u8,
            num_vis: shown < 2,
            denom_vis: shown == 0,
            bracket: asked.is_on(),
        };
        let voices = self.selected_syncs(false);
        let mut done = self.change_selected(|score| {
            for (voice, syncs) in voices {
                tuplets::make_as(score, &syncs, voice, Some(fancy))?;
            }
            Ok(String::new())
        })?;
        // The syncs can be others now.
        self.selected.clear();
        done.note.clear();
        Ok(done)
    }
}
