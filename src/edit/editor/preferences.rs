//! Preferences, MIDI Dynamics Preferences, MIDI Modifier Effects and Page Setup.

use super::settings::alert;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::Rect;
use crate::doc_types::DocumentHeader;
use crate::edit::beaming::beam_rests;
use crate::edit::form::{Answers, Form};
use crate::edit::master::{Dangling, Master, STAFF_SIZES};
use crate::edit::record;
use crate::edit::reformat::{self, Reformat};
use crate::edit::settings::{change_headers, read_headers};
use crate::edit::EditError;
use crate::midi::export::dynamic_to_velocity;
use crate::midi::performance;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::prefs::{self, Engraving, LineWidths, Recording, Velocities};
use crate::respace::{space_table, SPACE_TABLES};
use std::collections::HashMap;

pub mod code {
    pub const SCREEN_LAYOUT: i32 = 218;
    pub const PAGE_SETUP: i32 = 219;
    pub const PREFERENCES: i32 = 225;
    pub const MIDI: i32 = 815;
    pub const THRU: i32 = 817;
    pub const DYNAMICS: i32 = 818;
    pub const MODIFIERS: i32 = 819;
}

/// Sizes of paper, in points
const PAPERS: [(&str, i16, i16); 7] = [
    ("US Letter", 612, 792),
    ("US Legal", 612, 1008),
    ("Tabloid", 792, 1224),
    ("A4", 595, 842),
    ("A3", 842, 1191),
    ("B4", 709, 1001),
    ("Concert, 9 x 12 in.", 648, 864),
];

const MODIFIERS: [&str; 6] = [
    "Staccato",
    "Wedge",
    "Accent",
    "Heavy accent",
    "Heavy accent and staccato",
    "Tenuto",
];

/// Whether paper is about this large: some files have a point less.
fn is_like(paper: Rect, w: i16, h: i16) -> bool {
    let (pw, ph) = (paper.right - paper.left, paper.bottom - paper.top);
    (pw - w).abs() <= 1 && (ph - h).abs() <= 1
}

/// `SetVelFromContext`: give all notes the velocities of the dynamic marks before them.
fn set_velocities(score: &mut InterpretedScore) {
    /// `FIRSTHAIRPIN_DYNAM`
    const HAIRPINS: i8 = 22;
    let mut now: HashMap<i8, u8> = HashMap::new();
    let usual = dynamic_to_velocity(0);
    let list: Vec<_> = score.walk().map(|o| o.index).collect();
    for link in list {
        let Some(o) = score.get(link) else { continue };
        let key = o.header.first_sub_obj;
        match &o.data {
            ObjData::Dynamic(d) if d.dynamic_type < HAIRPINS => {
                let velocity = dynamic_to_velocity(d.dynamic_type);
                for s in score.dynamics.get(&key).into_iter().flatten() {
                    now.insert(s.header.staffn, velocity);
                }
            }
            ObjData::Sync(_) => {
                let notes = score.notes.get_mut(&key).into_iter().flatten();
                for n in notes.filter(|n| !n.rest) {
                    n.on_velocity = now.get(&n.header.staffn).copied().unwrap_or(usual);
                }
            }
            _ => {}
        }
    }
}

impl Editor {
    pub(super) fn preferences_form(&self) -> Form {
        let p = prefs::get();
        let sizes = STAFF_SIZES.iter().enumerate();
        let sizes = sizes.map(|(i, pts)| format!("{i} ({pts} points)"));
        let inches = (p.first_page_margin as f64 / 72.0 * 100.0).round() / 100.0;
        let (w, g) = (p.line_widths, p.engraving);
        let fonts = crate::music_font::choices();
        let font = fonts.iter().position(|f| *f == p.music_font).unwrap_or(0);
        let tables = SPACE_TABLES.iter().map(|t| t.1.to_string());
        Form::new("Preferences")
            .ok("Save & OK")
            .note("New scores")
            .decimal("Extra top margin on first page", inches, 0.0, 5.0)
            .after("in.")
            .number("Default time signature", p.time_signature[0], 1, 99)
            .number("over", p.time_signature[1], 1, 64)
            .menu(
                "Default staff size",
                sizes.collect(),
                p.staff_size.clamp(0, 8) as usize,
            )
            .check("On Save, make a backup copy", p.backup)
            .note("Line widths (% of the space between staff lines)")
            .number("Staff lines", w.staff, 0, 100)
            .number("Ledger lines", w.ledger, 0, 100)
            .number("Stems", w.stem, 0, 100)
            .number("Barlines", w.barline, 0, 100)
            .number("Slurs/ties", w.slur, 0, 100)
            .note("Stem lengths (quarter-spaces)")
            .number("Normal", g.stem, 1, 99)
            .number("Grace note", g.stem_grace, 1, 99)
            .number("2 voices on same staff", g.stem_two_voices, 1, 99)
            .number("2 voices, outside staff", g.stem_outside, 1, 99)
            .note("Other engraving")
            .number("Rel. beam slope", g.beam_slope, 0, 100)
            .after("%")
            .number("Space after barline", g.space_after_bar, 0, 99)
            .number(
                "Hor. offset so accidentals avoid overlap",
                g.accidental_offset,
                0,
                31,
            )
            .note("Sizes of numbers (% of the music font's size)")
            .number("Tuplets", g.tuplet_numbers, 1, 127)
            .number("Colon between them", g.tuplet_colon, 1, 127)
            .number("Octave signs", g.octave_numbers, 1, 127)
            .note("Drawing")
            .menu("Music font", fonts, font)
            .note("This score")
            .check(
                "Create beams with contemporary-style rests",
                beam_rests(self.score()),
            )
            .menu("Use spacing table", tables.collect(), self.space_table())
    }

    /// `doc->spaceTable`, by its place in the menu
    fn space_table(&self) -> usize {
        let now = read_headers(self.score()).map_or(0, |(_, h)| h.space_table);
        let table = SPACE_TABLES.iter().position(|t| t.0 == now);
        table.unwrap_or(0)
    }

    pub(super) fn set_preferences(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let margin = (asked.decimal() * 72.0).round() as i32;
        let time = [asked.number(), asked.number()];
        if !(1..=99).contains(&time[0]) {
            return Err(alert("Time signature numerator must be from 1 to 99."));
        }
        if ![1, 2, 4, 8, 16, 32, 64].contains(&time[1]) {
            return Err(alert(
                "Time signature denominator must be 1, 2, 4, 8, 16, 32, or 64.",
            ));
        }
        let staff_size = asked.choice() as i32;
        let backup = asked.is_on();
        let mut width = || asked.number().clamp(0, 100);
        let line_widths = LineWidths {
            staff: width(),
            ledger: width(),
            stem: width(),
            barline: width(),
            slur: width(),
        };
        let engraving = Engraving {
            stem: asked.number(),
            stem_grace: asked.number(),
            stem_two_voices: asked.number(),
            stem_outside: asked.number(),
            beam_slope: asked.number().max(0),
            space_after_bar: asked.number().max(0),
            accidental_offset: asked.number().clamp(0, 31),
            tuplet_numbers: asked.number().clamp(1, 127),
            tuplet_colon: asked.number().clamp(1, 127),
            octave_numbers: asked.number().clamp(1, 127),
        };
        let stems = [
            engraving.stem,
            engraving.stem_grace,
            engraving.stem_two_voices,
            engraving.stem_outside,
        ];
        if stems.iter().any(|&s| s < 1) {
            return Err(alert("All stem lengths must be at least 1."));
        }
        let fonts = crate::music_font::choices();
        let music_font = fonts.get(asked.choice()).unwrap_or(&fonts[0]).clone();
        let new = prefs::Preferences {
            music_font,
            first_page_margin: margin.clamp(0, 360),
            time_signature: time,
            staff_size,
            backup,
            line_widths,
            engraving,
            ..prefs::get()
        };
        prefs::set(new).map_err(alert)?;
        let (rests, table) = (asked.is_on(), asked.choice());
        if (rests, table) != (beam_rests(self.score()), self.space_table()) {
            let number = SPACE_TABLES.get(table).map_or(0, |t| t.0);
            self.change_selected(|score| {
                change_headers(score, |_, h| {
                    h.beam_rests = rests as u8;
                    if number != h.space_table {
                        h.space_table = number;
                        h.space_map = space_table(number);
                    }
                })?;
                Ok(String::new())
            })?;
        }
        Ok(Done::first_page())
    }

    /// MIDI Preferences. Some are the score's, and others the same for all.
    pub(super) fn midi_form(&self) -> Form {
        let now = performance::settings(self.score());
        let recording = prefs::with(|p| p.recording);
        let (within, flats) = record::settings(self.score());
        let blacks = ["Sharps", "Flats"];
        Form::new("MIDI Preferences")
            .note("Recording")
            .number("Ignore notes shorter than", recording.shortest, 1, 999)
            .after("milliseconds")
            .number("and below velocity", recording.softest, 1, 127)
            .number("Chord notes within", within, 1, 999)
            .after("milliseconds")
            .radio(
                "If no key signature, black keys use:",
                &blacks,
                flats as usize,
            )
            .check("Delete redundant accidentals", recording.delete_redundant)
            .note("Playback")
            .number("Master velocity", now.velocity, -127, 127)
            .check("Ignore Parts' settings: their balance", !now.poly_timbral)
            .check("Feedback on note Insert and Drag", now.feedback)
            .check(
                "Use modifier effects while playing",
                prefs::with(|p| p.use_modifiers),
            )
            .check(
                "Play hairpins, rit., fermatas, trills and so on",
                prefs::with(|p| p.expression),
            )
            .check("Play repeats and endings", prefs::with(|p| p.play_repeats))
            .check(
                "Save MIDI files as they are played",
                prefs::with(|p| p.midi_as_played),
            )
    }

    pub(super) fn set_midi(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let recording = Recording {
            shortest: asked.number().clamp(1, 999),
            softest: asked.number().clamp(1, 127),
            ..prefs::with(|p| p.recording)
        };
        let within = asked.number().clamp(1, 999);
        let flats = asked.choice() == 1;
        let recording = Recording {
            delete_redundant: asked.is_on(),
            ..recording
        };
        let velocity = asked.number().clamp(-127, 127);
        let (ignore, feedback, use_modifiers) = (asked.is_on(), asked.is_on(), asked.is_on());
        let new = prefs::Preferences {
            use_modifiers,
            expression: asked.is_on(),
            play_repeats: asked.is_on(),
            midi_as_played: asked.is_on(),
            recording,
            ..prefs::get()
        };
        prefs::set(new).map_err(alert)?;
        let old = performance::settings(self.score());
        let new = performance::Settings {
            feedback,
            velocity,
            poly_timbral: !ignore,
            ..old
        };
        let same = record::settings(self.score()) == (within, flats);
        if new == old && same {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            if !same {
                change_headers(score, |_, h| {
                    h.deflam_time = within as i16;
                    h.record_flats = flats as u8;
                })?;
            }
            performance::set_settings(score, &new);
            Ok(String::new())
        })
    }

    /// `MIDIThruDialog`, but there is only one thing to hear it on.
    pub(super) fn thru_form(&self) -> Form {
        Form::new("MIDI Thru Preferences").check(
            "Play what comes from the MIDI keyboard when recording",
            prefs::with(|p| p.recording.thru),
        )
    }

    pub(super) fn set_thru(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let mut new = prefs::get();
        new.recording.thru = asked.is_on();
        prefs::set(new).map_err(alert)?;
        Ok(Done::default())
    }

    /// `MIDIDynamDialog`
    pub(super) fn dynamics_form(&self) -> Form {
        let v = prefs::with(|p| p.velocities.clone());
        let all = [
            ("ppp", v.ppp),
            ("pp", v.pp),
            ("p", v.p),
            ("mp", v.mp),
            ("mf", v.mf),
            ("f", v.f),
            ("ff", v.ff),
            ("fff", v.fff),
        ];
        let form = Form::new("MIDI Dynamics Preferences").note("Velocity of each dynamic");
        let form = all
            .iter()
            .fold(form, |form, (name, v)| form.number(name, *v as i32, 1, 127));
        form.check("Apply to this score", false)
    }

    pub(super) fn set_dynamics(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let mut next = || asked.number().clamp(1, 127) as u8;
        let velocities = Velocities {
            ppp: next(),
            pp: next(),
            p: next(),
            mp: next(),
            mf: next(),
            f: next(),
            ff: next(),
            fff: next(),
        };
        let apply = asked.is_on();
        let new = prefs::Preferences {
            velocities,
            ..prefs::get()
        };
        prefs::set(new).map_err(alert)?;
        if !apply {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            set_velocities(score);
            Ok(String::new())
        })
    }

    /// `MIDIModifierDialog`
    pub(super) fn modifiers_form(&self) -> Form {
        let m = prefs::with(|p| p.modifiers.clone());
        let all = [
            m.staccato,
            m.wedge,
            m.accent,
            m.heavy_accent,
            m.heavy_accent_staccato,
            m.tenuto,
        ];
        let form = Form::new("MIDI Modifier Effects");
        MODIFIERS.iter().zip(all).fold(form, |form, (name, e)| {
            form.note(name)
                .number("Velocity offset", e.velocity, -127, 127)
                .number("Duration change", e.duration, 1, 1000)
                .after("% of play duration")
        })
    }

    pub(super) fn set_modifiers(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let mut next = || prefs::Effect {
            velocity: asked.number().clamp(-127, 127),
            duration: asked.number().clamp(1, 1000),
        };
        let modifiers = prefs::Modifiers {
            staccato: next(),
            wedge: next(),
            accent: next(),
            heavy_accent: next(),
            heavy_accent_staccato: next(),
            tenuto: next(),
        };
        let new = prefs::Preferences {
            modifiers,
            ..prefs::get()
        };
        prefs::set(new).map_err(alert)?;
        Ok(Done::default())
    }

    fn screen_layout(&self) -> (i16, i16) {
        let raw = self.score().doc_header_raw.as_deref();
        let doc = raw.and_then(|h| DocumentHeader::from_n105_bytes(h).ok());
        doc.map_or((1, 1), |d| (d.num_rows, d.num_cols))
    }

    /// How many pages go side by side on the screen
    pub fn page_columns(&self) -> usize {
        let columns = self.screen_layout().1.max(1) as usize;
        columns.min(self.page_count())
    }

    /// `DoSheetSetup`. All pages are shown, so what counts is how many go across.
    pub(super) fn screen_layout_form(&self) -> Form {
        let (rows, columns) = self.screen_layout();
        let kind = match (rows, columns) {
            (_, 1) => 0,
            (1, _) => 1,
            _ => 2,
        };
        Form::new("Screen Page Layout")
            .radio("", &["Vertical", "Horizontal", "Custom"], kind)
            .number("Custom:", (columns as i32).clamp(1, 20), 1, 20)
            .after("across, then down")
    }

    pub(super) fn set_screen_layout(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        /// As many as in OG's files
        const MANY: i16 = 20;
        let kind = asked.choice();
        let across = asked.number().clamp(1, 20) as i16;
        let (rows, columns) = match kind {
            0 => (MANY, 1),
            1 => (1, self.page_count().max(MANY as usize) as i16),
            _ => (MANY, across),
        };
        self.session
            .change_quietly(|score| {
                change_headers(score, |doc, _| {
                    (doc.num_rows, doc.num_cols) = (rows, columns)
                })
            })
            .map_err(|e| alert(self.alert(e)))?;
        Ok(Done::first_page())
    }

    pub(super) fn page_setup_form(&self) -> Option<Form> {
        let paper = Master::of(self.score()).ok()?.paper;
        let wide = paper.right > paper.bottom;
        let (short, long) = match wide {
            true => (paper.bottom, paper.right),
            false => (paper.right, paper.bottom),
        };
        let upright = Rect {
            top: 0,
            left: 0,
            bottom: long,
            right: short,
        };
        let known = PAPERS.iter().position(|p| is_like(upright, p.1, p.2));
        let mut names: Vec<String> = PAPERS.iter().map(|p| p.0.to_string()).collect();
        if known.is_none() {
            let inches = |points: i16| (points as f64 / 72.0 * 100.0).round() / 100.0;
            names.push(format!(
                "As it is, {} x {} in.",
                inches(short),
                inches(long)
            ));
        }
        Some(
            Form::new("Page Setup")
                .menu("Paper", names, known.unwrap_or(PAPERS.len()))
                .radio("Orientation", &["Portrait", "Landscape"], wide as usize)
                .check("Reformat to fit the new page", true),
        )
    }

    pub(super) fn set_page(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let mut master = Master::of(self.score()).map_err(|e| alert(self.alert(e)))?;
        let old = master.paper;
        let (mut w, mut h) = match PAPERS.get(asked.choice()) {
            Some(p) => (p.1, p.2),
            None => (old.right.min(old.bottom), old.right.max(old.bottom)),
        };
        if asked.choice() == 1 {
            (w, h) = (h, w);
        }
        let reformat = asked.is_on();
        if is_like(old, w, h) {
            return Ok(Done::default());
        }
        master.set_paper(w, h);
        let mut score = master.apply();
        if reformat {
            let how = Reformat {
                systems: true,
                justify: true,
                ..Reformat::usual(&score)
            };
            let links: Vec<_> = score.walk().map(|o| o.index).collect();
            if let (Some(&first), Some(&last)) = (links.first(), links.last()) {
                reformat::reformat(&mut score, first, last, &how)
                    .map_err(|e| alert(self.alert(EditError::CantReformat(e))))?;
            }
        }
        self.selected.clear();
        self.replace(score, 0)?;
        let note = match master.dangling() {
            Dangling::Nothing => "",
            _ if reformat => "",
            _ => "Some of the music goes beyond the new margins. Use Reformat to fix that.",
        };
        Ok(Done {
            page: Some(0),
            note: note.into(),
        })
    }
}
