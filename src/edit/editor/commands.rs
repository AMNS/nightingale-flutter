//! Menu commands that beam and flip notes, and that move measures and systems.

use super::drag::code::OPEN_SYMBOL;
use super::format::code as format;
use super::master::code as master;
use super::preferences::code as preferences;
use super::tab::code as tab;
use super::take::code as take;
use super::windows::{self, Window};
use super::{truncated_note, Caret, Done, EditError, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::draw::line_look::LineLook;
use crate::edit::beaming::{self, CantBeam};
use crate::edit::durations::{self, SetDuration};
use crate::edit::form::{Answers, Form};
use crate::edit::pitches::{self, Change};
use crate::edit::reformat::{self, CantReformat, Way};
use crate::edit::select::Selected;
use crate::edit::systems::Overflow;
use crate::edit::{jumps, marks, ottavas, place, slurs, spans, texts, MarkRef, NoteRef};
use crate::midi::performance;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{GraphicType, PartInfo};
use crate::ornaments::is_ours;
use crate::time_stamps::measure_of;
use crate::tremolo_pairs;
use crate::ui::move_meas_sys::{move_meas_sys_state, MoveFacts, MoveMeasSysState};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// The modifier that rests can have too.
const MOD_FERMATA: u8 = 10;

/// Codes of the menu commands here: 100 times the menu's number, plus the place in it, as in
/// Nightingale 6.0.
pub mod code {
    pub const GO_TO: i32 = 701;
    pub const PASTE: i32 = 305;
    pub const PASTE_MERGE: i32 = 306;
    pub const DOUBLE: i32 = 309;
    pub const CLEAR_SYSTEM: i32 = 311;
    pub const COPY_SYSTEM: i32 = 312;
    pub const CLEAR_PAGES: i32 = 313;
    pub const COPY_PAGES: i32 = 314;
    pub const EXTEND_SELECTION: i32 = 317;
    pub const ADD_SYSTEM: i32 = 510;
    pub const ADD_PAGE: i32 = 511;
    pub const FILL_EMPTY: i32 = 607;
    pub const MOVE_MEASURES_UP: i32 = 521;
    pub const MOVE_MEASURES_DOWN: i32 = 522;
    pub const MOVE_SYSTEM_UP: i32 = 523;
    pub const MOVE_SYSTEM_DOWN: i32 = 524;
    pub const SET_DURATION: i32 = 601;
    pub const REMOVE_GAPS: i32 = 602;
    pub const TRANSPOSE: i32 = 609;
    pub const TRANSPOSE_DIATONIC: i32 = 610;
    pub const RESPELL: i32 = 612;
    pub const DELETE_REDUNDANT: i32 = 613;
    pub const ADD_REDUNDANT: i32 = 614;
    pub const CHECK_RANGE: i32 = 615;
    pub const ADD_MODIFIERS: i32 = 617;
    pub const REMOVE_MODIFIERS: i32 = 618;
    pub const FLIP_DIRECTION: i32 = 621;
    pub const BEAM_BY_BEAT: i32 = 1101;
    pub const BREAK_BEAM: i32 = 1103;
    pub const FLIP_FRACTIONAL_BEAM: i32 = 1104;
    pub const FEATHER_BEAM: i32 = 1130;
    pub const TREMOLO_BETWEEN: i32 = 1131;
    pub const STEMLETS: i32 = 1132;
    pub const LINE_AFTER_TEXT: i32 = 632;
    pub const JUMP: i32 = 633;
    pub const LOOK_AT: i32 = 708;
    pub const ALL_VOICES: i32 = 709;
    pub const DURATION_PROBLEMS: i32 = 710;
    pub const SYNC_LINES: i32 = 711;
    pub const INVISIBLES: i32 = 712;
    pub const SYSTEM_BOXES: i32 = 713;
    pub const COLOR_VOICES: i32 = 714;
    pub const GRAPH_MODE: i32 = 715;
    pub const CAUTIONARY: i32 = 326;
    pub const PLAY_DURATION: i32 = 806;
    pub const RESPACE: i32 = 515;
    pub const SCORE_INFO: i32 = 224;
    pub const LEFT_END: i32 = 505;
    pub const TEXT_STYLES: i32 = 506;
    pub const MEASURE_NUMBERS: i32 = 507;
    pub const PAGE_NUMBERS: i32 = 508;
    pub const PART_MIDI: i32 = 821;
    /// The second dialog of Define Text Styles
    pub const TEXT_STYLE: i32 = 10506;
    pub const AUTO_RESPACE: i32 = 519;
    pub const CLARIFY_RHYTHM: i32 = 604;
    pub const REALIGN: i32 = 518;
    pub const MULTIBAR_RESTS: i32 = 606;
    pub const END_WITH_MUSIC: i32 = 530;
    pub const REPEAT_MEASURE: i32 = 630;
    pub const CUE_SIZE: i32 = 631;
    pub const TRANSPOSE_KEY: i32 = 611;
    pub const MULTIVOICE: i32 = 620;
    pub const FANCY_TUPLET: i32 = 1107;
    pub const EXTRACT: i32 = 210;
    pub const COMBINE: i32 = 503;
    pub const QUICK_CHANGE: i32 = 319;
    pub const GET_INFO: i32 = 320;
    pub const MODIFIER_INFO: i32 = 321;
    pub const SEARCH: i32 = 323;
    pub const FLOW_IN: i32 = 513;
    pub const SEARCH_AGAIN: i32 = 324;
    pub const SEARCH_FILES: i32 = 226;
    /// The second dialog of QuickChange
    pub const QUICK_VALUE: i32 = 10319;
    /// The list of what Find All found
    pub const FOUND: i32 = 10323;
    pub const CLIPBOARD: i32 = 719;
    pub const SEARCH_PATTERN: i32 = 721;
    pub const OCTAVE_SIGN: i32 = 1109;
    pub const TRANSPOSED_SCORE: i32 = 822;
    /// The dialog of the MIDI patch change tool
    pub const PATCH: i32 = 10002;
    /// A question after the slur tool
    pub const CARRY_TIE: i32 = 10003;
}

impl Editor {
    /// `FixMenus`: which of the commands that `command` knows can be done now.
    pub fn commands(&self) -> Vec<i32> {
        match self.mode() {
            1 => return self.master_commands(),
            2 => {
                let mut all = self.format_commands();
                all.push(code::GO_TO);
                return all;
            }
            3 => return vec![code::CLIPBOARD, code::SEARCH_PATTERN],
            _ => {}
        }
        let can = self.can_move();
        let beamed = self.has_beamed();
        let notes = self.has_notes();
        let chord_symbols = !self.selected_chord_symbols().is_empty();
        let all = [
            (master::MASTER_PAGE, true),
            (format::PAGE_FORMAT, true),
            (preferences::SCREEN_LAYOUT, true),
            (preferences::PAGE_SETUP, true),
            (preferences::PREFERENCES, true),
            (preferences::DYNAMICS, true),
            (preferences::THRU, true),
            (take::RECORD_INSERT, true),
            (take::RECORD_MERGE, true),
            (take::TRANSCRIBE, notes),
            (take::METRONOME, true),
            (preferences::MODIFIERS, true),
            (code::PASTE_MERGE, self.can_merge()),
            (code::DOUBLE, !self.selected.is_empty()),
            (
                code::CLEAR_SYSTEM,
                self.has_place() && !self.is_before_first(),
            ),
            (code::COPY_SYSTEM, self.has_place()),
            (
                code::CLEAR_PAGES,
                self.has_place() && !self.is_before_first(),
            ),
            (code::COPY_PAGES, self.has_place()),
            (code::EXTEND_SELECTION, !self.selected.is_empty()),
            (code::ADD_SYSTEM, true),
            (code::ADD_PAGE, true),
            (code::FILL_EMPTY, true),
            (code::MOVE_MEASURES_UP, can.move_meas_up),
            (code::MOVE_MEASURES_DOWN, can.move_meas_down),
            (code::MOVE_SYSTEM_UP, can.move_system_up),
            (code::MOVE_SYSTEM_DOWN, can.move_system_down),
            (code::SET_DURATION, notes),
            (code::REMOVE_GAPS, notes),
            (code::TRANSPOSE, notes || chord_symbols),
            (code::TRANSPOSE_DIATONIC, notes || chord_symbols),
            (code::RESPELL, notes || chord_symbols),
            (code::DELETE_REDUNDANT, notes),
            (code::ADD_REDUNDANT, notes),
            // OG wants a note to be selected for this too, and then checks the whole score.
            (code::CHECK_RANGE, notes),
            (code::ADD_MODIFIERS, notes),
            (code::REMOVE_MODIFIERS, notes),
            (
                code::FLIP_DIRECTION,
                notes || !self.selected_slurs().is_empty(),
            ),
            (code::GO_TO, true),
            (code::LOOK_AT, !self.score().part_infos.is_empty()),
            (code::ALL_VOICES, self.look.is_some()),
            (code::DURATION_PROBLEMS, true),
            (code::SYNC_LINES, true),
            (code::INVISIBLES, true),
            (code::SYSTEM_BOXES, true),
            (code::COLOR_VOICES, true),
            (code::GRAPH_MODE, true),
            (code::CAUTIONARY, true),
            (code::PLAY_DURATION, notes),
            (code::SCORE_INFO, true),
            (code::LEFT_END, true),
            (code::TEXT_STYLES, true),
            (code::MEASURE_NUMBERS, true),
            (code::PAGE_NUMBERS, true),
            (code::PART_MIDI, true),
            (code::AUTO_RESPACE, true),
            (code::CLARIFY_RHYTHM, notes),
            (code::REALIGN, !self.selected.is_empty()),
            (code::MULTIBAR_RESTS, self.has_long_rest()),
            (
                code::REPEAT_MEASURE,
                self.has_measure_rest() || self.empty_place().is_some(),
            ),
            (code::CUE_SIZE, notes),
            (code::JUMP, notes),
            (code::LINE_AFTER_TEXT, self.text_and_note().is_some()),
            (code::END_WITH_MUSIC, true),
            (code::TRANSPOSE_KEY, self.is_before_first()),
            (code::MULTIVOICE, notes),
            (code::FANCY_TUPLET, self.fancy_tuplet().is_some()),
            (code::EXTRACT, self.can_extract()),
            (code::COMBINE, self.can_extract()),
            (code::QUICK_CHANGE, self.can_quick_change()),
            (code::GET_INFO, self.has_info()),
            (code::MODIFIER_INFO, self.has_modifier()),
            (code::SEARCH, true),
            (code::SEARCH_FILES, true),
            (code::CLIPBOARD, true),
            (code::SEARCH_PATTERN, true),
            (preferences::MIDI, true),
            (code::FLOW_IN, true),
            (code::SEARCH_AGAIN, self.can_search_again()),
            (code::TRANSPOSED_SCORE, true),
            (code::BEAM_BY_BEAT, notes),
            (code::BREAK_BEAM, beamed),
            (code::FLIP_FRACTIONAL_BEAM, beamed),
            (code::FEATHER_BEAM, beamed),
            (code::STEMLETS, beamed),
            (code::TREMOLO_BETWEEN, self.two_for_tremolo().is_some()),
            (
                code::OCTAVE_SIGN,
                self.has_octave_signs() || notes && !self.places_for_octave_sign().is_empty(),
            ),
        ];
        let is_score = self.window().is_none();
        let all = all.into_iter().chain(self.tab_commands());
        all.filter(|c| c.1 && (is_score || !windows::is_for_scores(c.0)))
            .map(|c| c.0)
            .collect()
    }

    /// What a menu command asks for before it does anything, if it does.
    pub fn form(&self, code: i32) -> Option<Form> {
        match code {
            master::MASTER_PAGE | 901..=999 => self.master_form(code),
            preferences::SCREEN_LAYOUT => Some(self.screen_layout_form()),
            preferences::PAGE_SETUP => self.page_setup_form(),
            preferences::PREFERENCES => Some(self.preferences_form()),
            preferences::DYNAMICS => Some(self.dynamics_form()),
            preferences::THRU => Some(self.thru_form()),
            take::RECORD_INSERT | take::RECORD_MERGE => self.record_form(code),
            take::TRANSCRIBE => self.can_transcribe().then(|| self.transcribe_form()),
            take::MERGE_TRANSCRIBE => Some(self.transcribe_form()),
            take::METRONOME => Some(self.metronome_form()),
            OPEN_SYMBOL => self.symbol_form(),
            tab::MAKE | tab::ADD | tab::TUNING | tab::COPEDENT => Some(self.tab_form(code)),
            tab::FRET => self.fret_form(),
            tab::PEDALS => self.pedals_form(),
            tab::HARP => self.harp_form(),
            code::PATCH => Some(self.patch_form()),
            preferences::MODIFIERS => Some(self.modifiers_form()),
            code::DOUBLE => self.double_form(),
            code::GRAPH_MODE => self.graph_form(),
            code::PLAY_DURATION => Some(
                // `config.legatoPct`
                Form::new("Set Play Duration")
                    .number("Set play durations to", self.legato, 1, 500)
                    .after("%"),
            ),
            code::RESPACE => self.before_first_form(),
            code::ADD_SYSTEM => self.add_system_form(),
            code::FILL_EMPTY => self.fill_form(),
            code::GO_TO => Some(self.go_to_form()),
            code::LOOK_AT => self.look_form(),
            code::TREMOLO_BETWEEN => self.tremolo_form(),
            code::JUMP => {
                Some(Form::new("Segno, Coda, D.C., D.S.").menu("Insert", jumps::names(), 0))
            }
            code::EXTRACT => Some(self.extract_form()),
            code::COMBINE => self.combine_form(),
            code::QUICK_CHANGE => self.quick_form(),
            code::GET_INFO => self.info_form(),
            code::MODIFIER_INFO => self.modifier_form(),
            code::SEARCH => self.search_form(),
            code::SEARCH_FILES => self.files_form(),
            code::FOUND => self.found_form(),
            preferences::MIDI => Some(self.midi_form()),
            code::FLOW_IN => Some(self.flow_form()),
            code::QUICK_VALUE => self.quick_value_form(),
            code::MULTIBAR_RESTS => Some(self.multibar_form()),
            code::TRANSPOSE_KEY => self.transpose_key_form(),
            code::MULTIVOICE => Some(self.multivoice_form()),
            code::FANCY_TUPLET => self.fancy_form(),
            code::SCORE_INFO => Some(self.score_info()),
            code::LEFT_END => Some(self.left_end_form()),
            code::TEXT_STYLES => Some(self.text_styles_form()),
            code::TEXT_STYLE => self.text_style_form(),
            code::MEASURE_NUMBERS => Some(self.measure_numbers_form()),
            code::PAGE_NUMBERS => Some(self.page_numbers_form()),
            code::PART_MIDI => self.part_midi_form(),
            _ => None,
        }
    }

    /// The form of a command after the answer at `changed` has become another one, if others
    /// depend on it. The answers are those of the form as it was.
    pub fn changed_form(&self, code: i32, answers: &[String], changed: usize) -> Option<Form> {
        match code {
            tab::MAKE | tab::ADD | tab::TUNING | tab::COPEDENT => {
                Some(self.changed_tab_form(code, Answers::new(answers), changed))
            }
            OPEN_SYMBOL => self.changed_symbol_form(Answers::new(answers), changed),
            _ => None,
        }
    }

    /// Do a menu command with the answers to its form.
    pub fn submit(&mut self, code: i32, answers: &[String]) -> Result<Done, PasteProblem> {
        self.doing_command(code);
        let mut asked = Answers::new(answers);
        match code {
            master::MASTER_PAGE | 901..=999 => self.master_submit(code, asked),
            preferences::SCREEN_LAYOUT => self.set_screen_layout(asked),
            preferences::PAGE_SETUP => self.set_page(asked),
            preferences::PREFERENCES => self.set_preferences(asked),
            preferences::DYNAMICS => self.set_dynamics(asked),
            preferences::THRU => self.set_thru(asked),
            take::RECORD_INSERT => self.prepare_take(false, asked, self.play_percent),
            take::RECORD_MERGE => self.prepare_take(true, asked, self.play_percent),
            take::TRANSCRIBE => self.transcribe(asked),
            take::MERGE_TRANSCRIBE => self.merge_take(asked),
            take::METRONOME => self.set_metronome(asked),
            OPEN_SYMBOL => self.set_symbol(asked),
            tab::MAKE | tab::ADD | tab::TUNING => self.set_tab(code, asked),
            tab::COPEDENT => self.set_copedent(asked),
            tab::FRET => self.set_fret(asked),
            tab::PEDALS => self.set_pedals(asked),
            tab::HARP => self.set_harp(asked),
            code::PATCH => self.set_patch(asked.number()),
            preferences::MODIFIERS => self.set_modifiers(asked),
            code::ADD_SYSTEM => self.add_system(Some(match asked.choice() {
                0 => Overflow::Page,
                _ => Overflow::Score,
            })),
            code::DOUBLE => self.double(asked),
            code::GRAPH_MODE => Ok(self.set_graph(Some(asked))),
            code::PLAY_DURATION => self.set_play_duration(asked.number()),
            code::RESPACE => self.set_before_first(asked.number()),
            code::FILL_EMPTY => self.fill_empty(asked),
            code::GO_TO => self.go_to(asked),
            code::LOOK_AT => self.look_at(asked),
            code::TREMOLO_BETWEEN => self.set_tremolo(asked),
            code::JUMP => self.insert_jump(asked),
            code::EXTRACT => self.extract_parts(asked),
            code::COMBINE => self.combine_parts(asked),
            code::QUICK_CHANGE => self.choose_quick(asked),
            code::GET_INFO => self.set_info(asked),
            code::MODIFIER_INFO => self.set_modifier(asked),
            code::SEARCH => self.search(asked),
            code::SEARCH_FILES => self.search_files(asked),
            code::FOUND => Ok(self.go_to_found(asked)),
            preferences::MIDI => self.set_midi(asked),
            code::FLOW_IN => self.flow_in(asked),
            code::QUICK_VALUE => self.quick_change(asked),
            code::MULTIBAR_RESTS => self.set_multibar_rests(asked),
            code::TRANSPOSE_KEY => self.transpose_key(asked),
            code::MULTIVOICE => self.set_multivoice(asked),
            code::FANCY_TUPLET => self.make_fancy(asked),
            code::SCORE_INFO => self.set_comment(asked),
            code::LEFT_END => self.set_left_end(asked),
            code::TEXT_STYLES => {
                self.style = asked.choice();
                self.next = Some(code::TEXT_STYLE);
                Ok(Done::default())
            }
            code::TEXT_STYLE => self.set_text_style(asked),
            code::MEASURE_NUMBERS => self.set_measure_numbers(asked),
            code::PAGE_NUMBERS => self.set_page_numbers(asked),
            code::PART_MIDI => self.set_part_midi(asked),
            _ => Ok(Done::default()),
        }
    }

    /// Do a menu command. `anyway` is the answer to its question, if it has one.
    pub fn command(&mut self, code: i32, anyway: bool) -> Result<Done, PasteProblem> {
        self.doing_command(code);
        match code {
            master::MASTER_PAGE | 901..=999 => self.master_command(code, anyway),
            preferences::PAGE_SETUP => Err(PasteProblem::Alert(self.alert(EditError::OldHeader))),
            format::PAGE_FORMAT => self.toggle_format(),
            format::HIDE => self.hide_staves(anyway),
            format::SHOW => self.show_staves(anyway),
            take::RECORD_INSERT => Err(self.why_not_record(false)),
            take::RECORD_MERGE => Err(self.why_not_record(true)),
            take::TRANSCRIBE => Err(self.why_not_transcribe()),
            code::PASTE_MERGE => self.paste_merge(anyway),
            code::CARRY_TIE => self.carry_tie(anyway),
            code::CLEAR_SYSTEM => self.clear_system(),
            code::COPY_SYSTEM => {
                self.copy_system();
                Ok(Done::default())
            }
            code::CLEAR_PAGES => self.clear_pages(),
            code::COPY_PAGES => {
                self.copy_pages();
                Ok(Done::default())
            }
            code::EXTEND_SELECTION => {
                self.extend_selection();
                Ok(Done::default())
            }
            code::ADD_SYSTEM => self.add_system(None),
            code::ADD_PAGE => self.add_page(),
            code::REALIGN => self.realign(),
            code::SEARCH_AGAIN => self.search_again(),
            code::SEARCH | code::SEARCH_FILES => Err(PasteProblem::Alert(
                "The Search Pattern is the front window: you can't search it for itself!".into(),
            )),
            code::CLIPBOARD => self.show_window(Window::Clipboard),
            code::SEARCH_PATTERN => self.show_window(Window::SearchPattern),
            code::AUTO_RESPACE => {
                self.auto_respace ^= true;
                self.keep_settings();
                Ok(Done::default())
            }
            code::CLARIFY_RHYTHM => self.clarify_rhythm(),
            tab::HIGHER | tab::LOWER => self.move_strings(code == tab::HIGHER),
            code::TRANSPOSE_KEY => Err(PasteProblem::Alert(
                "To use Transpose Key, select initial clefs, key signatures, and/or time \
                 signatures in the first system (and nothing else). Every staff that has any of \
                 these items selected will be transposed."
                    .into(),
            )),
            code::ALL_VOICES
            | code::DURATION_PROBLEMS
            | code::SYNC_LINES
            | code::INVISIBLES
            | code::SYSTEM_BOXES
            | code::COLOR_VOICES => Ok(self.toggle_view(code)),
            code::GRAPH_MODE => Ok(self.set_graph(None)),
            code::CAUTIONARY => self.add_cautionary(),
            code::MOVE_MEASURES_UP => self.move_measures(Way::Up),
            code::MOVE_MEASURES_DOWN => self.move_measures(Way::Down),
            code::MOVE_SYSTEM_UP => self.move_system(Way::Up),
            code::MOVE_SYSTEM_DOWN => self.move_system(Way::Down),
            code::REMOVE_GAPS => self.remove_gaps(),
            code::RESPELL => self.change_pitches(Change::Respell, false),
            code::CHECK_RANGE => {
                self.check_range();
                Ok(Done::default())
            }
            tab::UNMAKE => self.unmake_tab(),
            tab::UNLINK => self.unlink_tab(),
            code::REMOVE_MODIFIERS => self.remove_modifiers(),
            code::FLIP_DIRECTION => self.flip_direction(),
            code::TRANSPOSED_SCORE => self.toggle_transposed(),
            code::BEAM_BY_BEAT => self.beam_by_beat(anyway),
            code::BREAK_BEAM => self.break_beams(),
            code::FLIP_FRACTIONAL_BEAM => self.flip_fractional_beams(),
            code::FEATHER_BEAM => self.feather_beams(),
            code::STEMLETS => self.toggle_stemlets(),
            code::REPEAT_MEASURE => self.toggle_repeat_measures(),
            code::CUE_SIZE => self.toggle_cue_size(),
            code::LINE_AFTER_TEXT => self.add_line_after_text(),
            code::END_WITH_MUSIC => self.toggle_short(),
            code::OCTAVE_SIGN => self.remove_octave_signs(),
            _ => Ok(Done::default()),
        }
    }

    /// The commands for something that is on now.
    pub fn checked(&self) -> Vec<i32> {
        let transposed = performance::is_transposed(self.score());
        let mut on = self.shown_specially();
        match self.mode() {
            1 => on.push(master::MASTER_PAGE),
            2 => on.push(format::PAGE_FORMAT),
            _ => {}
        }
        on.extend(self.window().map(|w| match w {
            Window::Clipboard => code::CLIPBOARD,
            Window::SearchPattern => code::SEARCH_PATTERN,
        }));
        on.extend(self.auto_respace.then_some(code::AUTO_RESPACE));
        on.extend(transposed.then_some(code::TRANSPOSED_SCORE));
        on
    }

    /// `PLTransposedScore`. The first time there is a transposing part, it says what this does.
    fn toggle_transposed(&mut self) -> Result<Done, PasteProblem> {
        static WARNED: AtomicBool = AtomicBool::new(false);
        let transposing = self
            .score()
            .part_infos
            .iter()
            .skip(1)
            .any(|p| p.transpose != 0);
        let warn = transposing && !WARNED.swap(true, Ordering::Relaxed);
        self.change_selected(|score| {
            let transposed = performance::is_transposed(score);
            performance::set_transposed(score, !transposed);
            Ok(match warn {
                true => {
                    "\u{201c}Transposed Score\u{201d} affects only Playing and Recording; it does \
                         NOT change the notation of existing notes for your transposing \
                         instrument(s)."
                        .into()
                }
                false => String::new(),
            })
        })
    }

    fn selected_chord_symbols(&self) -> Vec<Link> {
        let texts = self.selected.iter().filter_map(|s| match s {
            Selected::Mark(MarkRef::Text(link)) => Some(*link),
            _ => None,
        });
        let is_chord = |l: &Link| match self.score().get(*l).map(|o| &o.data) {
            Some(ObjData::Graphic(g)) => g.graphic_type == GraphicType::GrChordSym as i8,
            _ => false,
        };
        texts.filter(is_chord).collect()
    }

    fn insert_jump(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let which = asked.choice();
        let Some(note) = self.selected_notes().last().copied() else {
            return Ok(Done::default());
        };
        self.change_selected(|score| {
            jumps::insert(score, note.sync, which)?;
            Ok(String::new())
        })
    }

    /// The only text that is selected, and the last selected note, if a line can go from one to
    /// the other
    fn text_and_note(&self) -> Option<(Link, Link)> {
        let mut texts = self.selected.iter().filter_map(|s| match s {
            Selected::Mark(MarkRef::Text(link)) => Some(*link),
            _ => None,
        });
        let text = texts.next().filter(|_| texts.next().is_none())?;
        let score = self.score();
        let notes = self.selected_notes();
        let is_it = |l: &Link| notes.iter().any(|n| n.sync == *l);
        let last = score.walk().map(|o| o.index).filter(is_it).last()?;
        texts::can_go_on(score, text, last).then_some((text, last))
    }

    fn add_line_after_text(&mut self) -> Result<Done, PasteProblem> {
        let Some((text, last)) = self.text_and_note() else {
            return Ok(Done::default());
        };
        self.change_selected(|score| {
            texts::line_after(score, text, last, LineLook::Dashed);
            Ok(String::new())
        })
    }

    /// `Transpose`, `DTranspose` or `Respell` for what is selected. With `slashes`, also for
    /// chord slashes.
    pub fn change_pitches(&mut self, change: Change, slashes: bool) -> Result<Done, PasteProblem> {
        self.doing(match change {
            Change::Respell => "Respell",
            Change::Diatonic { .. } => "Transpose Diatonic",
            _ => "Transpose",
        });
        let notes = self.selected_notes();
        let chords = self.selected_chord_symbols();
        let nothing = match change {
            Change::Chromatic {
                octaves,
                steps,
                semitones,
            } => (octaves, steps, semitones) == (0, 0, 0),
            Change::Diatonic { octaves, steps } => (octaves, steps) == (0, 0),
            Change::Respell | Change::Place { .. } => false,
        };
        if nothing || notes.is_empty() && chords.is_empty() {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            let odd = pitches::change_pitches(score, &notes, &chords, change, slashes)?;
            let note = |n: usize, what: &str| {
                format!(
                    "Transposing {n} {what}(s) led to at least triple sharps or flats; they were \
                     simplified."
                )
            };
            let mut all = Vec::new();
            if odd.notes > 0 {
                all.push(note(odd.notes, "note"));
            }
            if odd.chord_symbols > 0 {
                all.push(note(odd.chord_symbols, "chord symbol"));
            }
            Ok(all.join("\n\n"))
        })
    }

    /// `DelRedundantAccs`, for the selected notes.
    pub fn delete_redundant(&mut self, only_soft: bool) -> Result<Done, PasteProblem> {
        self.doing("Delete Redundant Accidentals");
        self.change_accidentals(|score, notes| pitches::delete_redundant(score, notes, only_soft))
    }

    /// `AddRedundantAccs`, for the selected notes.
    pub fn add_redundant(&mut self, naturals: bool) -> Result<Done, PasteProblem> {
        self.doing("Add Redundant Accidentals");
        self.change_accidentals(|score, notes| pitches::add_redundant(score, notes, naturals))
    }

    fn change_accidentals(
        &mut self,
        change: impl FnOnce(&mut InterpretedScore, &[NoteRef]) -> bool,
    ) -> Result<Done, PasteProblem> {
        let notes = self.selected_notes();
        let mut score = self.score().clone();
        if !change(&mut score, &notes) {
            return Ok(Done::default());
        }
        self.change_selected(|old| {
            *old = score;
            Ok(String::new())
        })
    }

    /// `CheckRange`: select the notes that are out of the range of their instruments, and
    /// nothing else.
    pub fn check_range(&mut self) {
        let found = pitches::out_of_range(self.score());
        self.selected = found.into_iter().map(Selected::Note).collect();
        if self.selected.is_empty() {
            let tail = self.score().walk().last().map(|o| o.index);
            self.caret = tail.map(|before| Caret { before, staffn: 1 });
        }
    }

    /// The syncs, and grace syncs if wanted, with selected notes, by voice and in order.
    pub(super) fn selected_syncs(&self, graces: bool) -> BTreeMap<i8, Vec<Link>> {
        let score = self.score();
        let mut found = BTreeMap::<i8, Vec<Link>>::new();
        let chosen: std::collections::HashSet<(Link, usize)> = self
            .selected
            .iter()
            .filter_map(|s| match s {
                Selected::Note(n) => Some((n.sync, n.index)),
                _ => None,
            })
            .collect();
        for obj in score.walk() {
            let notes = match obj.data {
                ObjData::Sync(_) => score.notes.get(&obj.header.first_sub_obj),
                ObjData::GrSync(_) if graces => score.grnotes.get(&obj.header.first_sub_obj),
                _ => None,
            };
            for (i, note) in notes.into_iter().flatten().enumerate() {
                if chosen.contains(&(obj.index, i)) {
                    let syncs = found.entry(note.voice).or_default();
                    if syncs.last() != Some(&obj.index) {
                        syncs.push(obj.index);
                    }
                }
            }
        }
        found
    }

    /// Change a copy of the score and take it over, with the same notes selected.
    pub(super) fn change_selected(
        &mut self,
        change: impl FnOnce(&mut InterpretedScore) -> Result<String, EditError>,
    ) -> Result<Done, PasteProblem> {
        let page = self.selection().first().map_or(0, |r| r.page);
        let mut score = self.score().clone();
        let note = change(&mut score).map_err(|e| PasteProblem::Alert(self.alert(e)))?;
        let selected = self.selected.clone();
        self.replace(score, page)?;
        self.selected = selected;
        Ok(Done {
            page: Some(page),
            note,
        })
    }

    /// `DoAutoBeam`: beam the selected notes by the meter. If any is beamed already, that is
    /// a question unless `anyway`.
    pub fn beam_by_beat(&mut self, anyway: bool) -> Result<Done, PasteProblem> {
        let voices = self.selected_syncs(false);
        if voices.is_empty() {
            return Ok(Done::default());
        }
        if self.has_beamed() && !anyway {
            return Err(PasteProblem::Ask(
                "Some beamed notes are selected. Nightingale will have to unbeam the selection \
                 before it can Beam by Beat."
                    .into(),
            ));
        }
        self.change_selected(|score| {
            for (voice, syncs) in voices {
                beaming::beam_by_beat(score, &syncs, voice)?;
            }
            Ok(String::new())
        })
    }

    /// `NMAddModifiers`: attach a modifier to each selected note; to the one with the stem, if
    /// that is selected, for a chord. Rests can only have fermatas.
    pub fn add_modifiers(&mut self, code: u8) -> Result<Done, PasteProblem> {
        self.doing("Add Modifiers");
        let score = self.score();
        let selected: std::collections::HashSet<(Link, usize)> = self
            .selected_notes()
            .iter()
            .map(|n| (n.sync, n.index))
            .collect();
        let mut notes = self.selected_notes();
        notes.retain(|at| {
            let Ok(note) = crate::edit::note_at(score, *at) else {
                return false;
            };
            if note.rest && code != MOD_FERMATA {
                return false;
            }
            let key = score.get(at.sync).map_or(0, |o| o.header.first_sub_obj);
            let main = marks::main_note(score, key, note.voice);
            main.is_none_or(|m| m == at.index || !selected.contains(&(at.sync, m)))
        });
        if notes.is_empty() {
            return Ok(Done::default());
        }
        if is_ours(code) {
            return self.toggle_ornament(notes, code);
        }
        self.change_selected(|score| {
            for at in notes {
                marks::add_modifier(score, at, code, None)?;
            }
            Ok(String::new())
        })
    }

    fn toggle_ornament(&mut self, notes: Vec<NoteRef>, code: u8) -> Result<Done, PasteProblem> {
        self.change_selected(|score| {
            marks::toggle(score, &notes, code, None)?;
            Ok(String::new())
        })
    }

    /// Have the selected notes be muted, or not any more if they all are.
    pub fn mute_notes(&mut self) -> Result<Done, PasteProblem> {
        self.doing("Mute");
        let score = self.score();
        let mut notes = self.selected_notes();
        notes.retain(|at| crate::edit::note_at(score, *at).is_ok_and(|n| !n.rest));
        if notes.is_empty() {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            marks::toggle_muted(score, &notes)?;
            Ok(String::new())
        })
    }

    /// `NMStripModifiers`: take all modifiers off the selected notes.
    pub fn remove_modifiers(&mut self) -> Result<Done, PasteProblem> {
        let notes = self.selected_notes();
        let any = notes
            .iter()
            .any(|&at| crate::edit::note_at(self.score(), at).is_ok_and(|n| n.first_mod != 0));
        if !any {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            for at in notes {
                while marks::remove_modifier(score, at, 0).is_ok() {}
            }
            Ok(String::new())
        })
    }

    /// `NMSetDuration`: set or change the durations of the selected notes and rests, and all of
    /// chords with any selected. If any is beamed, that is a question unless `anyway`.
    pub fn set_duration(&mut self, how: &SetDuration, anyway: bool) -> Result<Done, PasteProblem> {
        self.doing("Set Duration");
        let voices = durations::by_voice(self.score(), &self.selected_notes());
        if voices.is_empty() || how.written.is_none() && how.played.is_none() {
            return Ok(Done::default());
        }
        if how.written.is_some() && self.has_beamed() && !anyway {
            return Err(PasteProblem::Ask(
                "Some beamed notes are selected. Nightingale will have to unbeam the selection \
                 before it can Set notated durations."
                    .into(),
            ));
        }
        let mut notes = Vec::new();
        let done = self.change_selected(|score| {
            let after = durations::set(score, voices, how)?;
            notes = durations::notes_of(score, &after);
            Ok(String::new())
        })?;
        self.selected = notes.into_iter().map(Selected::Note).collect();
        Ok(done)
    }

    /// `PLSetPlayDuration`
    fn set_play_duration(&mut self, percent: i32) -> Result<Done, PasteProblem> {
        self.legato = percent.clamp(1, 500);
        let how = SetDuration {
            written: None,
            compact: false,
            played: Some(self.legato),
        };
        self.set_duration(&how, false)
    }

    /// `DoCompactVoices`: remove the gaps from the voices with anything selected, in all
    /// measures from the first to the last with any.
    pub fn remove_gaps(&mut self) -> Result<Done, PasteProblem> {
        let voices = durations::by_voice(self.score(), &self.selected_notes());
        let last = self.selected_range().map(|r| r.1);
        let mut score = self.score().clone();
        if !durations::remove_gaps(&mut score, &voices) {
            return Ok(Done::default());
        }
        let done = self.change_selected(|old| {
            *old = score;
            Ok(String::new())
        })?;
        // The insertion point goes to the end of the last measure.
        self.selected.clear();
        let score = self.score();
        let measure = last.and_then(|l| measure_of(score, l));
        let measure = measure.filter(|&m| score.walk().any(|o| o.index == m));
        let end = measure.map(|m| crate::time_stamps::end_meas_search(score, m));
        self.caret = end.map(|before| Caret { before, staffn: 1 });
        Ok(done)
    }

    fn selected_slurs(&self) -> Vec<(Link, usize)> {
        let slurs = self.selected.iter().filter_map(|s| match s {
            Selected::Mark(MarkRef::Slur(link, index)) => Some((*link, *index)),
            _ => None,
        });
        slurs.collect()
    }

    /// The staves with selected notes, and the syncs of those, in order.
    fn selected_by_staff(&self) -> BTreeMap<i8, Vec<Link>> {
        let mut found = BTreeMap::<i8, Vec<Link>>::new();
        let mut notes = std::collections::HashMap::<Link, Vec<usize>>::new();
        for n in self.selected_notes() {
            notes.entry(n.sync).or_default().push(n.index);
        }
        for obj in self.score().walk() {
            for &index in notes.get(&obj.index).into_iter().flatten() {
                let note = ottavas::notes_at(self.score(), obj.index).get(index);
                let Some(note) = note.filter(|n| !n.rest) else {
                    continue;
                };
                let syncs = found.entry(note.header.staffn).or_default();
                if syncs.last() != Some(&obj.index) {
                    syncs.push(obj.index);
                }
            }
        }
        found
    }

    /// Whether any selected note is in an octave sign, so that the command removes them.
    pub fn has_octave_signs(&self) -> bool {
        self.selected_notes().iter().any(|n| {
            let notes = ottavas::notes_at(self.score(), n.sync);
            notes.get(n.index).is_some_and(|n| n.in_ottava)
        })
    }

    fn places_for_octave_sign(&self) -> Vec<(i8, Vec<Vec<Link>>)> {
        let staves = self.selected_by_staff().into_iter();
        let places = staves.filter_map(|(staffn, syncs)| {
            Some((staffn, ottavas::can_cover(self.score(), &syncs, staffn)?))
        });
        places.collect()
    }

    /// `GetOttavaAlta`: whether a new octave sign is probably to go above, since the selected
    /// notes are high on the staff.
    pub fn octave_sign_above(&self) -> bool {
        let staves = self.selected_by_staff();
        if staves.len() != 1 {
            return true;
        }
        let heights = self.selected_notes().into_iter().filter_map(|n| {
            let notes = ottavas::notes_at(self.score(), n.sync);
            notes.get(n.index).filter(|n| !n.rest).map(|n| n.yd as i32)
        });
        heights.sum::<i32>() <= 0
    }

    /// `DoOttava`: put an octave sign of one of the six kinds, from 1, over the selected notes
    /// of each staff.
    pub fn add_octave_sign(&mut self, kind: u8) -> Result<Done, PasteProblem> {
        self.doing("Create Octave Sign");
        let places = self.places_for_octave_sign();
        if places.is_empty() || self.has_octave_signs() {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            for (staffn, runs) in places {
                for syncs in runs {
                    ottavas::create(score, &syncs, staffn, kind)?;
                    respace(score, &syncs);
                }
            }
            Ok(String::new())
        })
    }

    /// `DoRemoveOttava`: take the selected notes out of octave signs.
    pub fn remove_octave_signs(&mut self) -> Result<Done, PasteProblem> {
        let staves = self.selected_by_staff();
        self.change_selected(|score| {
            for (staffn, syncs) in staves {
                if ottavas::take_out(score, &syncs, staffn)? {
                    respace(score, &syncs);
                }
            }
            Ok(String::new())
        })
    }

    /// `FlipSelDirection`: turn the stems and beams of the selected notes, and the selected
    /// slurs, the other way.
    pub fn flip_direction(&mut self) -> Result<Done, PasteProblem> {
        let voices = self.selected_syncs(true);
        let slurs = self.selected_slurs();
        if voices.is_empty() && slurs.is_empty() {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            for (slur, index) in slurs {
                slurs::flip(score, slur, index);
            }
            for (voice, syncs) in voices {
                beaming::flip_stems(score, &syncs, voice)?;
            }
            Ok(String::new())
        })
    }

    /// `DoBreakBeam`: break the secondary beams before each selected note.
    pub fn break_beams(&mut self) -> Result<Done, PasteProblem> {
        self.for_each_beamed(beaming::break_beam_before)
    }

    /// `DoFlipFractionalBeam`.
    pub fn flip_fractional_beams(&mut self) -> Result<Done, PasteProblem> {
        self.for_each_beamed(beaming::flip_fractional)
    }

    /// Feather the beams of the selected notes for an accelerando, then for a ritardando, then
    /// not at all.
    pub fn feather_beams(&mut self) -> Result<Done, PasteProblem> {
        let all = self.selected_syncs(false);
        self.change_selected(|score| {
            for (voice, syncs) in all {
                beaming::feather(score, &syncs, voice);
            }
            Ok(String::new())
        })
    }

    fn toggle_stemlets(&mut self) -> Result<Done, PasteProblem> {
        let all = self.selected_syncs(false);
        self.change_selected(|score| {
            for (voice, syncs) in all {
                beaming::toggle_stemlets(score, &syncs, voice);
            }
            Ok(String::new())
        })
    }

    /// The two notes or chords that are selected, if they are all there is, and can have a tremolo between them
    fn two_for_tremolo(&self) -> Option<([Link; 2], i8)> {
        let all = self.selected_syncs(false);
        let (voice, syncs) = all.first_key_value().filter(|_| all.len() == 1)?;
        let can = tremolo_pairs::is_possible(self.score(), syncs, *voice);
        can.then(|| ([syncs[0], syncs[1]], *voice))
    }

    fn tremolo_form(&self) -> Option<Form> {
        let (syncs, voice) = self.two_for_tremolo()?;
        let now = tremolo_pairs::pair_of(self.score(), syncs[0], voice);
        let strokes = now
            .filter(|p| p.first == syncs[0])
            .map_or(3, |p| p.strokes as i32);
        let most = tremolo_pairs::MOST_STROKES as i32;
        Some(
            Form::new("Tremolo Between Notes")
                .number("Strokes", strokes, 0, most)
                .after("0 is none")
                .note("Each note looks twice as long, as long as the tremolo."),
        )
    }

    fn set_tremolo(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some((syncs, voice)) = self.two_for_tremolo() else {
            return Ok(Done::default());
        };
        let strokes = asked.number().clamp(0, tremolo_pairs::MOST_STROKES as i32) as u8;
        self.change_selected(|score| {
            tremolo_pairs::set(score, syncs, voice, strokes);
            Ok(String::new())
        })
    }

    /// Do something to the beam of each selected note. Where OG asks whether to go on after
    /// each that it can't do, this goes on, and says which at the end.
    fn for_each_beamed(
        &mut self,
        act: impl Fn(&mut InterpretedScore, Link, i8) -> Result<bool, CantBeam>,
    ) -> Result<Done, PasteProblem> {
        let mut score = self.score().clone();
        let mut any = false;
        let mut notes: Vec<String> = Vec::new();
        for (voice, syncs) in self.selected_syncs(false) {
            for sync in syncs {
                match act(&mut score, sync, voice) {
                    Ok(done) => any |= done,
                    Err(why) => {
                        let note = self.cant_beam(sync, voice, why);
                        if !notes.contains(&note) {
                            notes.push(note);
                        }
                    }
                }
            }
        }
        let note = notes.join("\n\n");
        if !any {
            return Ok(Done { page: None, note });
        }
        self.change_selected(|old| {
            *old = score;
            Ok(note)
        })
    }

    fn cant_beam(&self, sync: Link, voice: i8, why: CantBeam) -> String {
        let score = self.score();
        let staffn = spans::main_note(score, sync, voice).map_or(1, |n| n.header.staffn);
        let mut parts = score.part_infos.iter();
        let part = parts.find(|p| (p.first_staff..=p.last_staff).contains(&staffn));
        let part = part.map_or_else(String::new, |p| {
            let name = PartInfo::name_str(p);
            let name = if name.len() > 14 {
                PartInfo::short_name_str(p)
            } else {
                name
            };
            format!(" of {name}")
        });
        let voice = crate::edit::notes::user_voice(score, voice);
        match why {
            CantBeam::Break => format!(
                "Can't break beam before note/chord in voice {voice}{part}: that would either \
                 break the primary beam or create a fractional beam."
            ),
            CantBeam::Flip => format!(
                "Can't flip fractional beam on note/chord in voice {voice}{part}: it would point \
                 outside of its group."
            ),
        }
    }

    /// The measures and system that `move_measures` and `move_system` are about, and which of
    /// them can be done: `FixMoveMeasSys`.
    fn to_move(&self) -> Option<((Link, Link, Link), MoveMeasSysState)> {
        let score = self.score();
        let (first, last) = self.selected_range()?;
        // A barline belongs to the measure it ends.
        let start = if self.selected.is_empty() {
            first
        } else {
            score.get(first)?.header.left
        };
        let system = reformat::system_of(score, first)?;
        let (from, to) = (measure_of(score, start), measure_of(score, last));
        let ObjData::System(s) = &score.get(system)?.data else {
            return None;
        };
        let ObjData::Page(page) = &score.get(s.page_l)?.data else {
            return None;
        };
        let page_of = |system: Link| match score.get(system).map(|o| &o.data) {
            Some(ObjData::System(s)) => Some(s.page_l),
            _ => None,
        };
        let in_system = reformat::measures_in(score, system);
        let to = to.filter(|m| in_system.contains(m));
        let facts = MoveFacts {
            master_view: false,
            same_system: reformat::system_of(score, last) == Some(system),
            sys_found: true,
            start_bar_linked: from.is_some() && s.l_system != 0,
            before_first: from.is_none(),
            first_meas_in_sys: from.is_some() && in_system.first() == from.as_ref(),
            sys_after_start: true,
            meas_after_sel_start: in_system.len() > 1,
            end_bar_found: to.is_some(),
            meas_sys_end: to.is_some_and(|to| {
                let after = in_system.iter().skip_while(|&&m| m != to).skip(1);
                let after: Vec<Link> = after.copied().collect();
                after.is_empty() || (after.len() == 1 && reformat::is_empty(score, after[0]))
            }),
            first_sys_in_page: page_of(s.l_system) != Some(s.page_l),
            page_has_prev: page.l_page != 0,
            last_sys_in_page: page_of(s.r_system) != Some(s.page_l),
            page_has_next: page.r_page != 0,
        };
        let from = from.filter(|m| in_system.contains(m));
        let first_in = in_system.first().copied()?;
        let links = (from.unwrap_or(first_in), to.unwrap_or(first_in), system);
        Some((links, move_meas_sys_state(&facts)))
    }

    /// Which of the commands to move measures and systems can be done.
    pub fn can_move(&self) -> MoveMeasSysState {
        self.to_move().map_or(
            MoveMeasSysState {
                move_meas_up: false,
                move_meas_down: false,
                move_system_up: false,
                move_system_down: false,
            },
            |m| m.1,
        )
    }

    /// `MoveBarsUp` and `MoveBarsDown`.
    pub fn move_measures(&mut self, way: Way) -> Result<Done, PasteProblem> {
        let Some(((first, mut last, system), can)) = self.to_move() else {
            return Ok(Done::default());
        };
        if !(if way == Way::Up {
            can.move_meas_up
        } else {
            can.move_meas_down
        }) {
            return Ok(Done::default());
        }
        let all = reformat::measures_in(self.score(), system);
        if way == Way::Up && all.last() == Some(&last) {
            // What is after the last barline stays.
            last = all[all.len() - 2];
        }
        let mut page = place::page_of(self.score(), system);
        if let (Way::Up, Some(ObjData::System(s))) =
            (way, self.score().get(system).map(|o| &o.data))
        {
            page = place::page_of(self.score(), s.l_system);
        }
        let mut score = self.score().clone();
        let cut = reformat::move_measures(&mut score, first, last, way);
        let cut = cut.map_err(|e| PasteProblem::Alert(self.alert(EditError::CantReformat(e))))?;
        self.replace(score, page)?;
        // CleanupMoveBars leaves the insertion point at the end.
        self.selected.clear();
        let tail = self.score().walk().last().map(|o| o.index);
        self.caret = tail.map(|before| Caret { before, staffn: 1 });
        Ok(Done {
            page: Some(page),
            note: truncated_note(&cut),
        })
    }

    /// `MoveSystemUp` and `MoveSystemDown`.
    pub fn move_system(&mut self, way: Way) -> Result<Done, PasteProblem> {
        let Some(((_, _, system), can)) = self.to_move() else {
            return Ok(Done::default());
        };
        if !(if way == Way::Up {
            can.move_system_up
        } else {
            can.move_system_down
        }) {
            return Ok(Done::default());
        }
        let page = place::page_of(self.score(), system);
        let (selected, caret) = (self.selected.clone(), self.caret);
        let mut score = self.score().clone();
        let moved = reformat::move_system(&mut score, system, way);
        moved.map_err(|e: CantReformat| {
            PasteProblem::Alert(self.alert(EditError::CantReformat(e)))
        })?;
        let page = page.saturating_sub((way == Way::Up) as usize);
        self.replace(score, page)?;
        (self.selected, self.caret) = (selected, caret);
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }
}

/// Respace the measures that something has changed in.
pub(super) fn respace(score: &mut InterpretedScore, syncs: &[Link]) {
    for measure in ottavas::measures_of(score, syncs) {
        crate::respace::respace_measure(score, measure);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str) -> Editor {
        let path = format!("{}/tests/fixtures/{name}.ngl", env!("CARGO_MANIFEST_DIR"));
        Editor::open(&std::fs::read(path).unwrap()).unwrap()
    }

    fn systems(score: &InterpretedScore) -> Vec<Link> {
        let all = score.walk();
        all.filter(|o| matches!(o.data, ObjData::System(_)))
            .map(|o| o.index)
            .collect()
    }

    /// Select the first note of each sync in a measure.
    fn select_measure(editor: &mut Editor, measure: Link) {
        let end = crate::time_stamps::end_meas_search(editor.score(), measure);
        let inside = reformat::range(editor.score(), measure, end).into_iter();
        let is_sync = |l: &Link| {
            matches!(
                editor.score().get(*l).map(|o| &o.data),
                Some(ObjData::Sync(_))
            )
        };
        let syncs: Vec<Link> = inside.filter(is_sync).collect();
        let notes = syncs.into_iter().map(|sync| NoteRef { sync, index: 0 });
        editor.selected = notes.map(Selected::Note).collect();
        assert!(!editor.selected.is_empty());
    }

    #[test]
    fn codes_are_those_of_the_menus() {
        let bar = crate::ui::menu_bar::bar();
        let text = |code: i32| {
            let mut all = bar.iter().flat_map(|m| &m.items);
            all.find(|i| i.code == code).map(|i| i.text.as_str())
        };
        for (code, name) in [
            (code::MOVE_MEASURES_UP, "Move Measures Up"),
            (code::MOVE_MEASURES_DOWN, "Move Measures Down"),
            (code::MOVE_SYSTEM_UP, "Move System Up"),
            (code::MOVE_SYSTEM_DOWN, "Move System Down"),
            (code::SET_DURATION, "Set Duration…"),
            (code::REMOVE_GAPS, "Remove Rhythmic Gaps/Resynchronize"),
            (code::TRANSPOSE, "Transpose Chromatic…"),
            (code::TRANSPOSE_DIATONIC, "Transpose Diatonic…"),
            (code::RESPELL, "Enharmonic Respell"),
            (code::DELETE_REDUNDANT, "Delete Redundant Accidentals"),
            (code::ADD_REDUNDANT, "Add Redundant Accidentals…"),
            (code::CHECK_RANGE, "Check Range"),
            (code::ADD_MODIFIERS, "Add Modifiers…"),
            (code::REMOVE_MODIFIERS, "Remove Modifiers"),
            (code::FLIP_DIRECTION, "Flip Direction"),
            (code::BEAM_BY_BEAT, "Beam by Beat"),
            (code::BREAK_BEAM, "Break Beam Before"),
            (code::FLIP_FRACTIONAL_BEAM, "Flip Fractional Beam"),
            (code::FEATHER_BEAM, "Feather Beam"),
            (code::STEMLETS, "Stemlets on Rests"),
            (code::REPEAT_MEASURE, "Repeat-Measure Sign"),
            (code::CUE_SIZE, "Cue Size"),
            (code::JUMP, "Segno, Coda, D.C., D.S.…"),
            (code::LINE_AFTER_TEXT, "Line from Text to Note"),
            (code::END_WITH_MUSIC, "End Staves with the Music"),
            (code::TREMOLO_BETWEEN, "Tremolo Between Notes…"),
            (code::OCTAVE_SIGN, "Create Octave Sign…"),
        ] {
            assert_eq!(text(code), Some(name));
        }
    }

    #[test]
    fn measures_move_as_the_selection_says() {
        let mut editor = open("wedding_12_swiss_ann");
        let all = systems(editor.score());
        let count =
            |e: &Editor, i: usize| reformat::measures_in(e.score(), systems(e.score())[i]).len();
        let measures = reformat::measures_in(editor.score(), all[1]);
        let (first, second) = (count(&editor, 0), count(&editor, 1));

        // In the middle of a system, neither
        select_measure(&mut editor, measures[1]);
        let can = editor.can_move();
        assert!(!can.move_meas_up && !can.move_meas_down, "{can:?}");
        assert_eq!(editor.move_measures(Way::Up).unwrap().page, None);

        select_measure(&mut editor, measures[0]);
        assert!(editor.can_move().move_meas_up);
        editor.move_measures(Way::Up).unwrap();
        assert_eq!(
            (count(&editor, 0), count(&editor, 1)),
            (first + 1, second - 1)
        );
        assert!(editor.selected.is_empty() && editor.caret.is_some());

        let now = reformat::measures_in(editor.score(), systems(editor.score())[0]);
        let last = *now
            .iter()
            .rfind(|&&m| !reformat::is_empty(editor.score(), m))
            .unwrap();
        select_measure(&mut editor, last);
        let can = editor.can_move();
        assert!(
            can.move_meas_down && !can.move_meas_up && !can.move_system_up,
            "{can:?}"
        );
        editor.move_measures(Way::Down).unwrap();
        assert_eq!((count(&editor, 0), count(&editor, 1)), (first, second));
        editor.undo();
        editor.undo();
        assert_eq!(systems(editor.score()), all);
    }

    #[test]
    fn a_whole_system_cannot_go_down_measure_by_measure() {
        let mut editor = open("wedding_12_swiss_ann");
        let system = systems(editor.score())[1];
        let measures = reformat::measures_in(editor.score(), system);
        select_measure(&mut editor, measures[0]);
        let first = editor.selected.clone();
        let last = *measures
            .iter()
            .rfind(|&&m| !reformat::is_empty(editor.score(), m))
            .unwrap();
        select_measure(&mut editor, last);
        editor.selected.extend(first);
        let Err(PasteProblem::Alert(alert)) = editor.move_measures(Way::Down) else {
            panic!("moved");
        };
        assert!(alert.contains("all of the measures"), "{alert}");
        // Up, what comes after the last barline stays.
        editor.move_measures(Way::Up).unwrap();
    }

    #[test]
    fn commands_are_offered_when_they_do_something() {
        let mut editor = open("wedding_12_swiss_ann");
        // Those for the whole score, and the View menu's
        let always = |c: i32| {
            let whole = [
                code::TRANSPOSED_SCORE,
                code::FILL_EMPTY,
                code::PART_MIDI,
                code::TRANSPOSE_KEY,
                tab::MAKE,
                tab::ADD,
                tab::COPEDENT,
            ];
            whole.contains(&c) || matches!(c / 100, 7 | 8)
        };
        let on_selection = |&c: &i32| c >= 600 && !always(c);
        assert!(!editor.commands().iter().any(on_selection));
        for system in systems(editor.score()) {
            let measures = reformat::measures_in(editor.score(), system);
            for i in [0, 1, measures.len() - 2] {
                select_measure(&mut editor, measures[i]);
                for code in editor.commands() {
                    if !matches!(code, 521..=524 | code::FLIP_DIRECTION | code::BEAM_BY_BEAT) {
                        continue;
                    }
                    let before = editor.selected.clone();
                    let result = editor.command(code, true);
                    let done = matches!(&result, Ok(d) if d.page.is_some());
                    let cant =
                        matches!(&result, Err(PasteProblem::Alert(a)) if a.contains("can't"));
                    assert!(done || cant, "{code}: {result:?}");
                    if done {
                        editor.undo();
                    }
                    editor.selected = before;
                }
            }
        }
    }

    #[test]
    fn transposing_takes_the_chord_symbols_along() {
        let mut editor = open("04_eating_humble_pie");
        let had = editor.score().clone();
        editor.select_all();
        assert!(editor.commands().contains(&code::TRANSPOSE));
        let octave_up = Change::Chromatic {
            octaves: 1,
            steps: 1,
            semitones: 2,
        };
        assert_eq!(
            editor.change_pitches(octave_up, true).unwrap().page,
            Some(0)
        );
        let chords = |score: &InterpretedScore| {
            let all = score.walk().filter_map(|o| match &o.data {
                ObjData::Graphic(g) if g.graphic_type == GraphicType::GrChordSym as i8 => {
                    score.graphic_strings.get(&o.header.first_sub_obj).cloned()
                }
                _ => None,
            });
            all.collect::<Vec<String>>()
        };
        let (before, after) = (chords(&had), chords(editor.score()));
        assert_eq!(before.len(), after.len());
        println!("{:?} {:?}", &before[..6], &after[..6]);
        assert!(before.iter().zip(&after).all(|(a, b)| a != b));
        let far = Change::Chromatic {
            octaves: 4,
            steps: 0,
            semitones: 0,
        };
        let Err(PasteProblem::Alert(alert)) = editor.change_pitches(far, true) else {
            panic!("too high");
        };
        assert!(alert.contains("above 127"), "{alert}");
        editor.undo();
        assert_eq!(chords(editor.score()), before);
    }

    #[test]
    fn octave_signs_and_modifiers_go_on_what_is_selected() {
        let mut editor = open("04_eating_humble_pie");
        let system = systems(editor.score())[0];
        let measure = reformat::measures_in(editor.score(), system)[1];
        // All notes of one staff
        let end = crate::time_stamps::end_meas_search(editor.score(), measure);
        let mut notes = Vec::new();
        for sync in reformat::range(editor.score(), measure, end) {
            let here = ottavas::notes_at(editor.score(), sync).iter().enumerate();
            let ours = here.filter(|(_, n)| n.header.staffn == 1 && !n.rest);
            notes.extend(ours.map(|(index, _)| NoteRef { sync, index }));
        }
        editor.selected = notes.iter().map(|&n| Selected::Note(n)).collect();
        assert!(editor.commands().contains(&code::OCTAVE_SIGN));
        assert!(!editor.has_octave_signs());
        editor.add_octave_sign(1).unwrap();
        assert!(editor.has_octave_signs());
        editor.command(code::OCTAVE_SIGN, false).unwrap();
        assert!(!editor.has_octave_signs());

        let mods = |e: &Editor| e.score().modnrs.values().map(Vec::len).sum::<usize>();
        let before = mods(&editor);
        editor.add_modifiers(14).unwrap();
        // One for each chord
        let chords: std::collections::HashSet<Link> = notes.iter().map(|n| n.sync).collect();
        assert_eq!(mods(&editor), before + chords.len());
        editor.command(code::REMOVE_MODIFIERS, false).unwrap();
        assert_eq!(mods(&editor), before);
        assert_eq!(editor.remove_modifiers().unwrap().page, None);
    }

    #[test]
    fn durations_are_set_and_stay_selected() {
        use crate::edit::durations::NewDuration;
        let mut editor = open("04_eating_humble_pie");
        let system = systems(editor.score())[0];
        let measure = reformat::measures_in(editor.score(), system)[1];
        select_measure(&mut editor, measure);
        let how = SetDuration {
            written: Some(NewDuration::To(4, 1)),
            compact: true,
            played: Some(95),
        };
        assert!(matches!(
            editor.set_duration(&how, false),
            Err(PasteProblem::Ask(_))
        ));
        editor.set_duration(&how, true).unwrap();
        let notes = editor.selected_notes();
        assert!(!notes.is_empty());
        for at in notes {
            let n = crate::edit::note_at(editor.score(), at).unwrap();
            assert_eq!((n.header.sub_type, n.ndots, n.beamed), (4, 1, false));
            assert_eq!(n.play_dur, 684);
        }
        editor.command(code::REMOVE_GAPS, false).unwrap();
        assert!(editor.can_undo());
    }

    #[test]
    fn beaming_by_beat_asks_before_it_unbeams() {
        let mut editor = open("04_eating_humble_pie");
        editor.select_all();
        assert!(matches!(
            editor.beam_by_beat(false),
            Err(PasteProblem::Ask(_))
        ));
        assert!(!editor.can_undo());
        let selected = editor.selected.len();
        assert_eq!(editor.beam_by_beat(true).unwrap().page, Some(0));
        assert_eq!(editor.selected.len(), selected);
        assert_eq!(editor.flip_direction().unwrap().page, Some(0));
        let done = editor.break_beams().unwrap();
        assert!(done
            .note
            .contains("Can't break beam before note/chord in voice 1"));
    }
}
