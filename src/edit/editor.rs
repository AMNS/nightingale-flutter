//! An open score as the user works on it: tools, clicks, selection and undo.
//!
//! The front end passes mouse positions here and shows what comes back. As in OG,
//! an edit that cannot be done shows an alert and changes nothing.

pub mod attachments;
pub(crate) mod commands;
mod drag;
use crate::chord_frame::ChordFrame;
use crate::edit::form::Form;
use crate::edit::MarkRef;
use crate::notelist::{Notelist, NotelistRecord};
use crate::ornaments;
pub use drag::Pulled;
mod files;
mod format;
pub use files::{save_file, write_file};
mod info;
mod lyrics;
mod master;
pub use master::Picture;
pub use tab::forget_tuning;
mod notes;
mod preferences;
mod quick;
mod search;
mod settings;
mod status;
mod step;
mod systems;
pub(crate) mod tab;
mod take;
mod view;
mod windows;

#[cfg(test)]
mod edge_tests;

use crate::midi::kept::KeptRecording;
use crate::midi::recording::Recording;

use super::clip_text::{self, Copied};
use super::clipboard::{self, Clip};
use super::cross_system::Truncated;
use super::marks::MOD_FERMATA;
use super::master::Master;
use super::place::{self, NoteClick, PagePoint, PageRect};
use super::reformat::{self, CantReformat, Reformat};
use super::systems::CantEditSystem;

use super::select::{self, Selected};
use super::signs::SignPlace;
use super::texts::{NewEnding, NewTempo, NewText, TextPlace};
use super::{remove_all, EditError, EditOp, EditSession, NoteRef};
use crate::basic_types::{Link, NILINK};
use crate::draw::view::View;
use crate::midi::map::NoteMap;
use crate::midi::performance::{self, FeedbackNote, Performance};
use crate::midi::repeats::perform_repeats;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::ngl::{interpret_heap, NglFile};
use crate::obj_types::{BarlineType, DynamicType, PsMeasType};
use crate::prefs;
use crate::respace;
use crate::time_stamps::{time_sig_dur, MAX_SAFE_MEASDUR};
use crate::tremolo_pairs;
use crate::ui::tools::{Tool, ToolKind};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// `MAX_L_DUR`: code of the shortest duration, a 128th.
const MAX_L_DUR: i8 = 9;

/// `FIRSTHAIRPIN_DYNAM`: the diminuendo; the crescendo is next.
const HAIRPINS: i8 = DynamicType::DimDynam as i8;
/// `HAIRPIN_MINLEN`.
const HAIRPIN_MIN_LENGTH: f32 = 5.0;
/// `LINE_MINLEN` and `ENDING_MINLEN`.
const LINE_MIN_LENGTH: f32 = 2.0;
/// How far the tremolo tool has to be dragged to mean another note too
const TREMOLO_MIN_LENGTH: f32 = 6.0;
const DOTTED: i8 = PsMeasType::PsmDotted as i8;

/// `SLOP` (NewSlur.cp): a slur shorter than this goes to the next note.
const SLUR_SLOP: f32 = 2.0;
/// How far the mouse must move before `SymDragLoop` takes it as a drag.
const DRAG_SLOP: f32 = 2.0;

/// The mouse, from button down to button up. See [`NoteClick`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseDrag {
    pub down: PagePoint,
    pub pitch_y: f32,
    pub accident: u8,
    /// Where the button came up. Slurs and lines can go to the next page.
    pub up: PagePoint,
    /// Whether the Shift key was down when the button went down.
    pub extend: bool,
    /// Whether the Command key was.
    pub add: bool,
}

/// Why something was not pasted: the text of an alert, or a question.
#[derive(Debug, Clone, PartialEq)]
pub enum PasteProblem {
    Alert(String),
    Ask(String),
}

/// Something that was done, or not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Done {
    /// The first page that changed, if any.
    pub page: Option<usize>,
    /// What to tell the user about it, or empty.
    pub note: String,
}

/// Measures, those of each system together.
type BySystem = Vec<Vec<Link>>;

/// What the Reformat dialog says.
#[derive(Debug, Clone, PartialEq)]
pub struct ReformatRange {
    pub title: String,
    /// Whether the score's first system is among them, so the extra margin above it counts.
    pub has_first: bool,
    /// That margin now, in points.
    pub title_margin: i16,
}

/// What to play: `PL_PlayEntire`, `PL_PlayFromSelection` or `PL_PlaySelection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayWhat {
    Entire,
    FromSelection,
    Selection,
    /// From these notes on
    From(Link),
}

/// The insertion point: before an object, on a staff.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Caret {
    before: Link,
    staffn: i8,
}

/// What was cut or copied.
#[derive(Clone)]
enum Clipboard {
    Music(Box<Clip>),
    Systems(Box<super::systems::Block>),
}

pub struct Editor {
    session: EditSession,
    selected: Vec<Selected>,
    /// Where the insertion point is, when nothing is selected.
    caret: Option<Caret>,
    /// What was last cut or copied.
    clip: Option<Clipboard>,
    /// The score that music in it is from, as it was, and what was selected there
    clip_from: Option<Box<(InterpretedScore, Vec<Selected>)>>,
    /// Whether `new_clip_text` hasn't given it yet
    clip_is_new: bool,
    /// Page of each change that can be undone or redone, to redraw it.
    undo_pages: Vec<usize>,
    redo_pages: Vec<usize>,
    /// What each of them was, and what is being done now, for the Undo command
    undo_names: Vec<String>,
    redo_names: Vec<String>,
    /// The notes whose fret was typed last, and that
    typed_fret: Option<(Vec<NoteRef>, u8)>,
    /// Whether the last click was on a staff of tablature
    clicked_tab: bool,
    doing: String,
    /// What is to be brought into view
    bring: Option<PageRect>,
    /// Parts that are to be opened as scores
    extracted: Vec<(String, Editor)>,
    /// Length of `undo_pages` when last saved; `None` if that state is gone.
    saved_at: Option<usize>,
    pub by_position: bool,
    /// `doc->mutedPartNum`: the part that isn't played, counting from 1.
    pub muted: Option<usize>,
    /// `doc->midiMap`. The score has it too, but undoing could lose it there.
    note_map: Option<Arc<NoteMap>>,
    /// That is played along. Undo leaves it alone.
    recording: Option<KeptRecording>,
    /// What the View menu has on, but for the voice looked at
    view: View,
    look: Option<LookAt>,
    /// Whether measures are respaced when something in them changes
    auto_respace: bool,
    /// Which text style is being defined, by its place in the menu
    style: usize,
    /// The command that goes on after the last one, for what takes two dialogs
    next: Option<i32>,
    /// What QuickChange changed last
    quick: String,
    /// What was searched for last
    pattern: Option<search::Pattern>,
    path: Option<std::path::PathBuf>,
    /// The Master Page, while it is open
    master: Option<Master>,
    /// What is selected in Work on Page Format, while that is on
    format: Option<format::Format>,
    /// Step Record, while it is going on
    step: Option<step::Step>,
    /// Flow In Text, while it goes on
    flow: Option<lyrics::Flow>,
    words: lyrics::Words,
    /// Record Insert or Record Merge, while it is going on, and what the last one gave
    take: Option<take::Take>,
    recorded: Option<(take::Take, Vec<crate::midi::import::Note>)>,
    /// What is being dragged
    dragging: Option<drag::Dragging>,
    /// What has handles to shape it with
    shaping: Option<super::drag::Thing>,
    /// What was double-clicked last
    opened: Option<super::drag::Thing>,
    /// Where a patch change is to be entered
    patch_at: Option<(MouseDrag, bool)>,
    /// A tie to ask about: from where, to where, and on what page
    tie_at: Option<(NoteRef, Option<Link>, usize)>,
    /// The last patch entered and the last pan setting
    last_patch: [i32; 2],
    /// `playTempoPercent`: how fast to play while recording
    pub play_percent: i32,
    /// What Set Play Duration was last asked for
    legato: i32,
    /// The score, while the clipboard or search pattern is shown in its place
    aside: Option<(Box<Editor>, windows::Window)>,
    /// The search pattern, while it isn't shown
    pattern_score: Option<Box<Editor>>,
    /// What the search dialog was last asked for
    last_search: search::Asked,
}

/// `SetDefaultSelection`: the insertion point of a score that was just opened, at the start of
/// its first measure.
fn first_place(score: &InterpretedScore) -> Option<Caret> {
    let mut objects = score.walk();
    objects.find(|o| matches!(o.data, ObjData::Measure(_)))?;
    let before = objects.next()?.index;
    Some(Caret { before, staffn: 1 })
}

/// What was cut or copied, and what was searched for: the same for all scores.
#[derive(Default)]
pub struct Shared {
    clip: Option<Clipboard>,
    clip_from: Option<Box<(InterpretedScore, Vec<Selected>)>>,
    pattern_score: Option<Box<Editor>>,
    pattern: Option<search::Pattern>,
    last_search: search::Asked,
    words: lyrics::Words,
}

/// The voice looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LookAt {
    voice: i8,
    /// The part it is in, by its place in `part_infos`, and its number there
    part: usize,
    number: i8,
}

impl Done {
    /// Everything is drawn anew, from the first page on.
    fn first_page() -> Self {
        Self {
            page: Some(0),
            note: String::new(),
        }
    }
}

impl Editor {
    /// Open the contents of a Nightingale file.
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let file = NglFile::read_from_bytes(bytes).map_err(|e| e.to_string())?;
        let mut score = interpret_heap(&file).map_err(|e| e.to_string())?;
        // Scores that came from other programs had a brace there before 0.7.
        super::tab::bracket_tabs(&mut score);
        Ok(Self::of(score))
    }

    pub(crate) fn of(mut score: InterpretedScore) -> Self {
        let recording = score.recording.take();
        let recording = recording.map(|r| KeptRecording::new(&r, &score));
        let view = view::saved(&score);
        let auto_respace = respace::is_automatic(&score);
        Self {
            caret: first_place(&score),
            session: EditSession::new(score),
            selected: Vec::new(),
            clip: None,
            clip_from: None,
            clip_is_new: false,
            undo_pages: Vec::new(),
            redo_pages: Vec::new(),
            undo_names: Vec::new(),
            redo_names: Vec::new(),
            typed_fret: None,
            clicked_tab: false,
            doing: String::new(),
            bring: None,
            extracted: Vec::new(),
            saved_at: Some(0),
            by_position: false,
            muted: None,
            note_map: None,
            recording,
            view,
            look: None,
            auto_respace,
            style: 0,
            next: None,
            quick: String::new(),
            pattern: None,
            path: None,
            master: None,
            format: None,
            step: None,
            flow: None,
            words: Default::default(),
            take: None,
            recorded: None,
            dragging: None,
            shaping: None,
            opened: None,
            patch_at: None,
            tie_at: None,
            last_patch: [60, 64],
            play_percent: 100,
            legato: 95,
            aside: None,
            pattern_score: None,
            last_search: search::Asked::default(),
        }
    }

    /// Open the contents of a Notelist file, as a score that can be edited like any other.
    pub fn open_notelist(bytes: &[u8]) -> Result<Self, String> {
        let text = crate::ngl::reader::mac_roman_to_string(bytes);
        let notelist = crate::notelist::parser::parse_notelist(text.as_bytes());
        Self::from_notelist(&notelist.map_err(|e| e.to_string())?)
    }

    fn from_notelist(notelist: &Notelist) -> Result<Self, String> {
        let mut score = Self::open(&crate::notelist::editable::notelist_to_ngl(notelist)?)?;
        score.session.change_quietly(super::slurs::create_all);
        score.space_out();
        score.session.change_quietly(|s| {
            // DoAutoBeam. As with slurs, a note that can't be beamed stays as it is.
            let mut voices = std::collections::BTreeMap::<i8, Vec<Link>>::new();
            for o in s.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
                for n in s.notes.get(&o.header.first_sub_obj).into_iter().flatten() {
                    let syncs = voices.entry(n.voice).or_default();
                    if syncs.last() != Some(&o.index) {
                        syncs.push(o.index);
                    }
                }
            }
            for (voice, syncs) in voices {
                let _ = super::beaming::beam_by_beat(s, &syncs, voice);
            }
            super::tuplets::place_all(s);
        });
        score
            .session
            .change_quietly(|s| super::from_notelist::add_marks(s, notelist));
        // The file format of 5.8, which this goes through, has no room for them.
        let segments = notelist.records.iter().filter_map(|r| match r {
            NotelistRecord::Note {
                time,
                staff,
                note_num,
                segments,
                ..
            } if segments[0] != 0 => Some(((*time, *staff, *note_num), *segments)),
            _ => None,
        });
        let segments: HashMap<_, _> = segments.collect();
        if !segments.is_empty() {
            score
                .session
                .change_quietly(|s| super::notes::set_segments(s, &segments));
        }
        Ok(score)
    }

    /// `NewDocScore`: one part of two staves, and nothing on them.
    pub fn new_score() -> Result<Self, String> {
        let (time, size, margin) =
            prefs::with(|p| (p.time_signature, p.staff_size, p.first_page_margin));
        let [num, denom] = time;
        let text = format!(
            "%%Notelist-V2 file='Untitled' partstaves=2 0 startmeas=1\n\
             C stf=1 type=3\nC stf=2 type=10\nK stf=1 KS=0\nK stf=2 KS=0\n\
             T stf=1 num={num} denom={denom}\nT stf=2 num={num} denom={denom}\n"
        );
        let mut new = Self::open_notelist(text.as_bytes())?;
        if let Ok(mut m) = Master::of(new.score()) {
            let old = reformat::title_margin(new.score());
            if size != m.staff_size() as i32 || old != Some(margin as i16) {
                m.set_staff_size(size.clamp(0, 8) as i16, true);
                m.set_first_margin(margin);
                new.session = EditSession::new(m.apply());
            }
        }
        Ok(new)
    }

    /// The end of `NotelistToNight`: space the whole score, tighter if it has no short notes,
    /// and break it into full systems.
    fn space_out(&mut self) {
        let notes = self.score().notes.values().flatten();
        let shortest = notes.map(|n| n.header.sub_type).max().unwrap_or(0);
        let percent = match shortest {
            0 => 100,
            crate::defs::EIGHTH_L_DUR => 85,
            n if n < crate::defs::EIGHTH_L_DUR => 70,
            _ => 100,
        };
        self.select_all();
        // If one can't be done, it stays as it was.
        let _ = self.respace(percent, true);
        self.select_all();
        // The systems there are were only made to have some.
        let how = Reformat {
            anew: true,
            ..Reformat::usual(self.score())
        };
        let _ = self.reformat(&how, true);
        let mut score = self.score().clone();
        // IIJustifySystem: once to see how wide the spacing must be, and once more after spacing
        // it so, which keeps the first notes near their barlines
        let systems = score.walk().filter(|o| reformat::is_system(&o.data));
        let systems: Vec<Link> = systems.map(|o| o.index).collect();
        clipboard::keep_slurs_flat(&mut score, |score| {
            for system in systems {
                if respace::justify_system(score, system) != Ok(true) {
                    continue;
                }
                let measures = reformat::measures_in(score, system);
                let first = measures.first().and_then(|&m| score.get(m));
                let percent = match first.map(|o| &o.data) {
                    Some(ObjData::Measure(m)) => m.space_percent,
                    _ => continue,
                };
                respace::respace_to(score, &measures, percent);
                let _ = respace::justify_system(score, system);
            }
        });
        // Notelists say when things are, but the score has yet to be told.
        let measures = score.walk().filter(|o| reformat::is_measure(&o.data));
        let measures: Vec<Link> = measures.map(|o| o.index).collect();
        for m in measures {
            crate::time_stamps::fix_time_stamps(&mut score, m);
        }
        self.session = EditSession::new(score);
        self.start_anew();
    }

    /// As if the score had just been opened: nothing to undo, and nothing selected
    fn start_anew(&mut self) {
        let score = self.session.score().clone();
        self.session = EditSession::new(score);
        self.undo_pages.clear();
        self.undo_names.clear();
        self.selected.clear();
        self.caret = first_place(self.session.score());
        self.saved_at = Some(0);
    }

    pub fn score(&self) -> &InterpretedScore {
        let live = self.stepped_score().or(self.flowed_score());
        let live = live.or(self.dragged_score());
        live.unwrap_or(self.session.score())
    }

    /// The command to go on with after the one just done, if any.
    pub fn take_next(&mut self) -> Option<i32> {
        self.next.take()
    }

    pub fn can_undo(&self) -> bool {
        self.master.is_none() && self.session.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.master.is_none() && self.session.can_redo()
    }

    /// Whether there are changes since the score was opened or saved.
    pub fn is_changed(&self) -> bool {
        if let Some((score, _)) = &self.aside {
            return score.is_changed();
        }
        self.saved_at != Some(self.undo_pages.len())
            || self.master.as_ref().is_some_and(|m| m.is_changed())
            || self.step.as_ref().is_some_and(|s| s.any())
            || self.has_flowed()
    }

    /// How many pages the score has.
    pub fn page_count(&self) -> usize {
        if self.master.is_some() {
            return 1;
        }
        let pages = self.score().walk();
        pages
            .filter(|o| matches!(o.data, ObjData::Page(_)))
            .count()
            .max(1)
    }

    /// Where what is selected is.
    pub fn selection(&self) -> Vec<PageRect> {
        match self.mode() {
            1 => return self.master_selection(),
            2 => return self.format_selection(),
            3 => return Vec::new(),
            _ => {}
        }
        if self.selected.is_empty() {
            return Vec::new();
        }
        let selected: HashSet<Selected> = self.selected.iter().copied().collect();
        let all = select::items(self.score(), None).into_iter();
        let all = all.filter(|i| selected.contains(&i.what));
        let spans = self.selected.iter().filter_map(|s| match s {
            Selected::Mark(MarkRef::Span(link)) => super::drag::span_rect(self.score(), *link),
            _ => None,
        });
        all.map(|i| i.rect).chain(spans).collect()
    }

    /// What to show inverted while the arrow is dragged
    pub fn drag_rect(&self, down: PagePoint, up: PagePoint) -> Option<PageRect> {
        match self.mode() {
            1 => self.master_drag(down, up),
            2 => self.format_drag(down, up),
            3 => None,
            _ => select::wipe_rect(self.score(), down, up),
        }
    }

    /// `DoSelect`, for the arrow: a click selects what is there, and a drag sideways
    /// everything it passes over. With the Shift key, everything between that and what
    /// was selected is, too, and with the Command key, just both.
    fn select(&mut self, mouse: MouseDrag) {
        let score = self.score();
        let all = select::items(
            score,
            if mouse.extend {
                None
            } else {
                Some(mouse.down.page)
            },
        );
        let new = if (mouse.up.x - mouse.down.x).abs() >= select::WIPE_SLOP {
            select::wipe(score, &all, mouse.down, mouse.up)
        } else {
            let space = |s: &Selected| matches!(s, Selected::Mark(MarkRef::Space(_)));
            let slur = |s: &Selected| matches!(s, Selected::Mark(MarkRef::Slur(..)));
            let found = select::at_point(&all, mouse.down);
            let first = found.filter(|s| !space(s) && !slur(s));
            let first = first.or_else(|| super::drag::span_at(score, &all, mouse.down));
            first.or(found).into_iter().collect()
        };
        let new: Vec<Selected> = new.into_iter().filter(|s| self.is_looked_at(s)).collect();
        let is_span = |s: &Selected| matches!(s, Selected::Mark(MarkRef::Span(_)));
        if mouse.extend && !new.iter().any(is_span) {
            if !new.is_empty() {
                let both = [&self.selected[..], &new[..]].concat();
                self.selected = select::extend(score, &all, &both);
            }
        } else if mouse.add || mouse.extend {
            select::toggle(&mut self.selected, &new);
        } else {
            self.selected = new;
        }
        // FixEmptySelection
        if self.selected.is_empty() {
            if let Some((before, staffn)) = place::insertion_place(self.score(), mouse.down) {
                self.caret = Some(Caret { before, staffn });
            }
        }
    }

    /// `SelectAll`.
    pub fn select_all(&mut self) {
        if self.mode() != 0 {
            return;
        }
        let all = select::items(self.score(), None);
        let mut seen = HashSet::new();
        let all = all.iter().map(|i| i.what);
        let all = all.filter(|s| seen.insert(*s) && self.is_looked_at(s));
        self.selected = all.collect();
    }

    fn selected_notes(&self) -> Vec<NoteRef> {
        let notes = self.selected.iter().filter_map(|s| match s {
            Selected::Note(n) => Some(*n),
            _ => None,
        });
        notes.collect()
    }

    /// `DoTuple` and `DoUntuple`. As in OG's menu, this takes tuplets apart if any of the
    /// notes is in one, unless they can be a tuplet inside that, or around it.
    pub fn tuple_selection(&mut self) -> Result<Option<usize>, String> {
        self.doing(if self.would_untuple() {
            "Untuple"
        } else {
            "Tuple"
        });
        let notes = self.selected_notes();
        if notes.is_empty() {
            return Ok(None);
        }
        let op = if self.would_untuple() {
            EditOp::Untuple(notes)
        } else {
            EditOp::Tuple(notes)
        };
        let page = self.selection().first().map_or(0, |r| r.page);
        self.apply(op, page).map(Some)
    }

    /// `DoBeam` and `DoUnbeam`. As in OG's menu, this unbeams if any of the notes is
    /// beamed already.
    pub fn beam_selection(&mut self) -> Result<Option<usize>, String> {
        self.doing(if self.would_unbeam() {
            "Unbeam"
        } else {
            "Beam"
        });
        let notes = self.selected_notes();
        if notes.is_empty() {
            return Ok(None);
        }
        let op = if self.would_unbeam() {
            EditOp::Unbeam(notes)
        } else {
            EditOp::Beam(notes)
        };
        let page = self.selection().first().map_or(0, |r| r.page);
        let selected = self.selected.clone();
        self.apply(op, page)?;
        self.selected = selected;
        Ok(Some(page))
    }

    /// Use a tool. Returns the page that changed, if any, or the text of an alert.
    pub fn click(&mut self, tool: &Tool, mouse: MouseDrag) -> Result<Option<usize>, String> {
        self.doing(match tool.kind {
            ToolKind::AugmentationDot => "Add Dot",
            ToolKind::Drag => "Drag",
            _ => "Insert",
        });
        match self.mode() {
            1 => return Ok(self.master_click(mouse).then_some(0)),
            2 => return self.format_click(mouse),
            3 => return Ok(None),
            _ => {}
        }
        let page = mouse.down.page;
        let clicked = place::clicked_staff(self.score(), mouse.down);
        self.clicked_tab = clicked.is_some_and(|s| crate::tablature::is_tab(self.score(), s));
        let (l_dur, rest, grace) = match tool.kind {
            ToolKind::Arrow => {
                self.select(mouse);
                return Ok(None);
            }
            ToolKind::Clef(clef) => return self.add_clef(mouse.down, clef),
            ToolKind::Barline(kind) => return self.add_barline(mouse.down, kind, true),
            ToolKind::DottedBar => return self.add_barline(mouse.down, DOTTED, false),
            // The front end asks first, then calls the functions below.
            ToolKind::KeySignature | ToolKind::TimeSignature => return Ok(None),
            ToolKind::Dynamic(kind) if kind >= HAIRPINS => return self.add_hairpin(mouse, kind),
            ToolKind::Dynamic(kind) => return self.add_dynamic(mouse, kind),
            ToolKind::Modifier(code) => return self.add_modifier(mouse, code),
            ToolKind::Muted => return self.mute_note(mouse),
            // The front end asks how many slashes, then calls `add_tremolo`. This is OG's
            // first suggestion.
            ToolKind::Tremolo => return self.add_modifier(mouse, ornaments::MOD_TREMOLO1 + 1),
            ToolKind::Arpeggio(bracket) => return self.add_arpeggio(mouse, bracket),
            ToolKind::Line => return self.add_line(mouse),
            // The front end asks for the text first, then calls the functions below.
            ToolKind::Text | ToolKind::Rehearsal => return Ok(None),
            ToolKind::ChordSymbol | ToolKind::ChordFrame => return Ok(None),
            ToolKind::Tempo | ToolKind::Ending => return Ok(None),
            ToolKind::ChordSlash => return self.add_chord_slash(mouse),
            ToolKind::Pedal(down) => return self.add_pedal(mouse, down),
            ToolKind::Space => return self.add_space(mouse),
            // The front end asks which, or says all that it was dragged over.
            ToolKind::Patch | ToolKind::Pan | ToolKind::Threader => return Ok(None),
            ToolKind::AugmentationDot => return self.add_dot(mouse.down),
            ToolKind::Slur(letter) => return self.add_slur(mouse, letter),
            ToolKind::Drag => return self.drag(mouse),
            ToolKind::Note(l_dur) => (l_dur, false, false),
            ToolKind::Rest(l_dur) => (l_dur, true, false),
            ToolKind::Grace(l_dur) => (l_dur, false, true),
        };
        let click = NoteClick {
            down: mouse.down,
            pitch_y: mouse.pitch_y,
            accident: mouse.accident,
            l_dur,
            rest,
            grace,
            by_position: self.by_position,
            voice: self.look.map(|l| l.voice),
        };
        if let Some(done) = self.click_string(&click) {
            return done;
        }
        match place::note_entry(self.score(), &click) {
            Some(op) => {
                let done = self.apply(op, page)?;
                if !self.auto_respace {
                    self.put_at(mouse.down);
                }
                Ok(Some(done))
            }
            None => Ok(None),
        }
    }

    /// `AddChordSlash`: a quarter note on the middle line that looks like a slash, and is
    /// silent.
    fn add_chord_slash(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let click = NoteClick {
            down: mouse.down,
            pitch_y: mouse.down.y,
            accident: 0,
            l_dur: crate::defs::QTR_L_DUR,
            rest: false,
            grace: false,
            by_position: self.by_position,
            voice: self.look.map(|l| l.voice),
        };
        let Some(mut op) = place::note_entry(self.score(), &click) else {
            return Ok(None);
        };
        if let EditOp::InsertSync { note, .. } | EditOp::AddNoteToSync { note, .. } = &mut op {
            note.half_ln = 4;
            if let EditOp::AddNoteToSync { sync, note } = op {
                let there = place::notes_of(self.score(), sync);
                if there.iter().any(|n| n.voice == note.voice) {
                    let voice = super::notes::user_voice(self.score(), note.voice);
                    return Err(format!(
                        "Can't insert a chord slash in voice {voice} here; that voice already has \
                         a note, rest, or chord slash."
                    ));
                }
            }
        }
        let entered = self.session.change(|score| {
            let at = super::apply_to(score, op)?;
            let note = at.and_then(|at| clipboard::notes_mut(score, at.sync)?.get_mut(at.index));
            if let Some(n) = note {
                n.ystem = n.yd;
                n.head_shape = crate::obj_types::HeadShape::SlashShape as u8;
                n.on_velocity = 0;
            }
            Ok(at)
        });
        let entered = entered.map_err(|e| self.alert(e))?;
        self.selected = entered.into_iter().map(Selected::Note).collect();
        self.changed(mouse.down.page);
        Ok(Some(mouse.down.page))
    }

    /// `InsertSpace` and `NewSpace`
    fn add_space(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let score = self.score();
        let Some((top, bottom)) = select::wiped_staves(score, mouse.down, mouse.up) else {
            return Ok(None);
        };
        let left = PagePoint {
            x: mouse.down.x.min(mouse.up.x),
            ..mouse.down
        };
        let Some((before, _)) = place::insertion_place(score, left) else {
            return Ok(None);
        };
        let ctx = crate::context::get_context_at(score, before, top);
        let space = ctx.staff_height as f32 / 16.0 / (ctx.staff_lines as f32 - 1.0).max(1.0);
        let width = ((mouse.up.x - mouse.down.x).abs() / space * 8.0).round() as i16;
        if width == 0 {
            return Ok(None);
        }
        let entered = self
            .session
            .change(|score| super::signs::insert_space(score, before, (top, bottom), width));
        entered.map_err(|e| self.alert(e))?;
        self.changed(mouse.down.page);
        self.selected.clear();
        Ok(Some(mouse.down.page))
    }

    /// A pedal mark. Its text is what its controller is set to, and its look is that of
    /// rehearsal marks, but it is drawn in the music font.
    fn add_pedal(&mut self, mouse: MouseDrag, down: bool) -> Result<Option<usize>, String> {
        let text = self.pedal_mark(down)?;
        self.check_mark(mouse)?;
        self.add_text(mouse, text)
    }

    /// "Ped.", or its end
    fn pedal_mark(&self, down: bool) -> Result<NewText, String> {
        super::texts::pedal(self.score(), down).ok_or("This score has no text styles.".into())
    }

    /// Things that have to be attached to something in a system
    fn check_mark(&self, mouse: MouseDrag) -> Result<(), String> {
        let at = place::text_place(self.score(), mouse.down, mouse.pitch_y);
        let on = match at {
            TextPlace::Object { link, .. } => self.score().get(link).map(|o| &o.data),
            TextPlace::Page { .. } => None,
        };
        match on {
            None | Some(ObjData::GrSync(_)) => Err(
                "A Graphic within a system must be attached to a barline, note/rest, clef, key \
                 signature, time signature, or spacer."
                    .into(),
            ),
            _ => Ok(()),
        }
    }

    /// Get ready to enter a patch change or a pan setting here: its dialog is `take_next`.
    pub fn ask_patch(&mut self, mouse: MouseDrag, pan: bool) -> Result<Done, PasteProblem> {
        self.check_mark(mouse).map_err(PasteProblem::Alert)?;
        self.patch_at = Some((mouse, pan));
        self.next = Some(commands::code::PATCH);
        Ok(Done::default())
    }

    /// `PatchChangeDialog` or `PanSettingDialog`, with what was entered last
    pub(super) fn patch_form(&self) -> Form {
        let [patch, pan] = self.last_patch;
        match self.patch_at {
            Some((_, true)) => Form::new("MIDI Pan").number("Pan Setting", pan, 0, 127),
            _ => Form::new("MIDI Patch Change").number("Change to patch", patch, 1, 128),
        }
    }

    pub(super) fn set_patch(&mut self, number: i32) -> Result<Done, PasteProblem> {
        let Some((mouse, pan)) = self.patch_at else {
            return Ok(Done::default());
        };
        let (least, most) = if pan { (0, 127) } else { (1, 128) };
        let number = number.clamp(least, most);
        self.last_patch[pan as usize] = number;
        let text = self.patch_mark(pan, number).map_err(PasteProblem::Alert)?;
        let page = self.add_text(mouse, text).map_err(PasteProblem::Alert)?;
        Ok(Done {
            page,
            note: String::new(),
        })
    }

    /// A MIDI patch change, or a pan setting
    fn patch_mark(&self, pan: bool, number: i32) -> Result<NewText, String> {
        super::texts::patch(self.score(), pan, number)
            .ok_or("This score has no text styles.".into())
    }

    /// `threadCursor`: select everything a path passes over, and with `extend`, keep what was
    /// selected before.
    pub fn thread(&mut self, path: &[PagePoint], extend: bool, texts: bool) {
        let Some(first) = path.first().filter(|_| self.mode() == 0) else {
            return;
        };
        let mut items = select::items(self.score(), Some(first.page));
        items.retain(|i| self.is_looked_at(&i.what));
        if !extend {
            self.selected.clear();
        }
        select::thread(&items, path, texts, &mut self.selected);
    }

    /// Without Auto Respace, a new sync goes where the click was.
    fn put_at(&mut self, at: PagePoint) {
        let [Selected::Note(note)] = self.selected[..] else {
            return;
        };
        if place::notes_of(self.score(), note.sync).len() == 1 {
            self.session
                .change_quietly(|score| place::move_to(score, note.sync, at.x));
        }
    }

    /// `InsertSlur`. A click without dragging goes to the next note in the voice.
    fn add_slur(&mut self, mouse: MouseDrag, letter: Option<u8>) -> Result<Option<usize>, String> {
        let Some(note) = place::slur_start(self.score(), mouse.down) else {
            return Ok(None);
        };
        let is_click = (mouse.up.x - mouse.down.x).abs() < SLUR_SLOP;
        let to = if is_click && mouse.up.page == mouse.down.page {
            None
        } else {
            let end = place::slur_end(self.score(), mouse.up);
            Some(end.ok_or_else(|| self.alert(EditError::NoSlurEnd))?)
        };
        let voice = place::notes_of(self.score(), note.sync).get(note.index);
        let voice = voice.map_or(0, |n| n.voice);
        let last = to.or_else(|| super::slurs::next_in_voice(self.score(), note.sync, voice));
        let may_tie = letter.is_none();
        if may_tie
            && last.is_some_and(|l| super::slurs::ties_carry_accidentals(self.score(), note, l))
        {
            // `ACCIDENTAL_TIE_ALRT`
            self.tie_at = Some((note, to, mouse.down.page));
            self.next = Some(commands::code::CARRY_TIE);
            return Ok(None);
        }
        self.apply(EditOp::AddSlur { note, to, letter }, mouse.down.page)?;
        Ok(Some(mouse.down.page))
    }

    /// Ask whether to make a tie that changes the pitch of what it goes to, and make it.
    pub(super) fn carry_tie(&mut self, yes: bool) -> Result<Done, PasteProblem> {
        if !yes {
            return Err(PasteProblem::Ask(
                "Some of these notes can be tied under the \u{201c}accidentals on notes tied \
                 across barlines\u{201d} rule. If you insert ties, MIDI note numbers will be \
                 changed accordingly."
                    .into(),
            ));
        }
        let Some((note, to, page)) = self.tie_at.take() else {
            return Ok(Done::default());
        };
        let letter = None;
        let page = self.apply(EditOp::AddSlur { note, to, letter }, page);
        Ok(Done {
            page: Some(page.map_err(PasteProblem::Alert)?),
            ..Done::default()
        })
    }

    fn add_dynamic(&mut self, mouse: MouseDrag, kind: i8) -> Result<Option<usize>, String> {
        let place = place::dynamic_place(self.score(), mouse.down, mouse.pitch_y);
        let op = place.map(|p| EditOp::InsertDynamic {
            sync: p.sync,
            staffn: p.staffn,
            kind,
            x: p.x,
            half_ln: p.half_ln,
            end: None,
        });
        self.apply_if(op, mouse.down.page)
    }

    /// A drag that is too short does nothing. One to the left turns the hairpin around.
    fn add_hairpin(&mut self, mouse: MouseDrag, kind: i8) -> Result<Option<usize>, String> {
        if (mouse.up.x - mouse.down.x).abs() < HAIRPIN_MIN_LENGTH {
            return Ok(None);
        }
        let place = place::hairpin_place(self.score(), mouse.down, mouse.up);
        let op = place.map(|p| EditOp::InsertDynamic {
            sync: p.sync,
            staffn: p.staffn,
            kind: if p.backwards {
                2 * HAIRPINS + 1 - kind
            } else {
                kind
            },
            x: p.x,
            half_ln: p.half_ln,
            end: p.end,
        });
        self.apply_if(op, mouse.down.page)
    }

    /// `InsertMODNR`. `code` is from `ModCode`.
    fn add_modifier(&mut self, mouse: MouseDrag, code: u8) -> Result<Option<usize>, String> {
        let Some((note, staffn)) = place::modifiable(self.score(), mouse.down) else {
            let sign = place::sign_at_point(self.score(), mouse.down);
            let sign = sign.and_then(|s| self.score().get(s.link)).map(|o| &o.data);
            return match sign {
                Some(ObjData::Measure(_)) if code == MOD_FERMATA => Err(
                    "To attach a fermata to a barline, use the text tool, size Staff \
                     Height, font Sonata, and 'u' or 'U'."
                        .into(),
                ),
                Some(_) => Err(
                    "To attach a modifier to anything other than a note or rest, \
                                use the text tool, size Staff Height."
                        .into(),
                ),
                None => Ok(None),
            };
        };
        let moved = place::moved_to(self.score(), mouse.down, staffn, mouse.pitch_y);
        // On tablature a circle is part of the fret, so that it can't be deleted otherwise.
        let is_harmonic = code == ornaments::MOD_CIRCLE && self.clicked_tab;
        if ornaments::is_ours(code) || is_harmonic {
            if super::note_at(self.score(), note).is_ok_and(|n| n.rest) {
                return Ok(None);
            }
            let q_level = moved.map(|half_ln| 2 * half_ln);
            let page = mouse.down.page;
            return self.change_marks(page, |score| {
                super::marks::toggle(score, &[note], code, q_level)
            });
        }
        let op = EditOp::AddModifier {
            note,
            code,
            q_level: moved.map(|half_ln| 2 * half_ln),
        };
        self.apply(op, mouse.down.page).map(Some)
    }

    /// Have the note that was clicked on be muted, or not any more.
    fn mute_note(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let note = place::note_at_point(self.score(), mouse.down);
        let is_note = |n: &NoteRef| super::note_at(self.score(), *n).is_ok_and(|n| !n.rest);
        let Some(note) = note.filter(is_note) else {
            return Ok(None);
        };
        self.change_marks(mouse.down.page, |score| {
            super::marks::toggle_muted(score, &[note])
        })
    }

    fn change_marks(
        &mut self,
        page: usize,
        change: impl Fn(&mut InterpretedScore) -> Result<(), EditError>,
    ) -> Result<Option<usize>, String> {
        let done = self.session.change(change);
        done.map_err(|e| self.alert(e))?;
        self.changed(page);
        Ok(Some(page))
    }

    /// `InsertArpSign`: only at a note.
    fn add_arpeggio(&mut self, mouse: MouseDrag, bracket: bool) -> Result<Option<usize>, String> {
        let note = place::modifiable(self.score(), mouse.down).map(|(n, _)| n);
        let note = note.filter(|n| super::note_at(self.score(), *n).is_ok_and(|n| !n.rest));
        let op = note.map(|note| EditOp::InsertArpeggio { note, bracket });
        self.apply_if(op, mouse.down.page)
    }

    /// `InsertLine` and `TrackAndAddLine`.
    fn add_line(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let (dx, dy) = (mouse.up.x - mouse.down.x, mouse.up.y - mouse.down.y);
        let is_click = dx.abs() < LINE_MIN_LENGTH && dy.abs() < LINE_MIN_LENGTH;
        if is_click && mouse.up.page == mouse.down.page {
            return Ok(None);
        }
        let ends = [mouse.down, mouse.up].map(|p| place::note_at_point(self.score(), p));
        // A slide can go on in the next system. In OG no line can.
        let can_cross = matches!(ends, [Some(a), Some(b)]
            if super::cross_system::can_cross(self.score(), a, b));
        if !can_cross && !place::same_system(self.score(), mouse.down, mouse.up) {
            return Err(
                "A line to another system has to go from a note to one of the same part, in \
                        the system after it."
                    .into(),
            );
        }
        let [Some(from), Some(to)] = ends else {
            return Err("Lines can be attached only to notes, rests, or grace notes.".into());
        };
        self.apply(EditOp::InsertLine { from, to }, mouse.down.page)
            .map(Some)
    }

    /// Whether something can be entered here with a tool that asks for text: `Ok(true)`,
    /// `Ok(false)` if there is nothing here, or the text of an alert.
    pub fn check_text(&self, tool: &Tool, mouse: MouseDrag) -> Result<bool, String> {
        use ToolKind::{ChordSymbol, Ending, Rehearsal, Tempo};
        let score = self.score();
        if tool.kind == Ending {
            if (mouse.up.x - mouse.down.x).abs() < LINE_MIN_LENGTH {
                return Ok(false);
            }
            if !place::same_system(score, mouse.down, mouse.up) {
                return Err("An ending cannot start and end on different systems.".into());
            }
            return match place::ending_place(score, mouse.down, mouse.up) {
                Some(_) => Ok(true),
                None => Err(
                    "An ending must be attached to a barline, pseudo-measure, or \
                             note/rest."
                        .into(),
                ),
            };
        }
        let at = place::text_place(score, mouse.down, mouse.pitch_y);
        let on = match at {
            TextPlace::Object { link, .. } => score.get(link).map(|o| &o.data),
            TextPlace::Page { .. } => None,
        };
        match (tool.kind, on) {
            (ChordSymbol, Some(ObjData::Sync(_))) => Ok(true),
            (ChordSymbol, _) => Err("A chord symbol must be attached to a note or rest.".into()),
            (Rehearsal, None) => Err(
                "A rehearsal mark must be attached to a barline, note/rest, \
                                      clef, key signature, time signature, or spacer."
                    .into(),
            ),
            (Tempo, None | Some(ObjData::GrSync(_))) => Err(
                "A tempo mark must be attached to a barline, note/rest, clef, key sig., \
                     or time sig."
                    .into(),
            ),
            (_, Some(ObjData::GrSync(_))) => Err(
                "A Graphic within a system must be attached to a barline, note/rest, clef, key \
                 signature, time signature, or spacer."
                    .into(),
            ),
            _ => Ok(true),
        }
    }

    /// Enter text, a rehearsal mark or a chord symbol.
    pub fn add_text(&mut self, mouse: MouseDrag, text: NewText) -> Result<Option<usize>, String> {
        self.doing("Insert");
        let place = place::text_place(self.score(), mouse.down, mouse.pitch_y);
        self.apply(EditOp::InsertText { place, text }, mouse.down.page)
            .map(Some)
    }

    /// Enter a chord frame. See `ChordFrame::parse` for its text.
    pub fn add_chord_frame(
        &mut self,
        mouse: MouseDrag,
        text: &str,
    ) -> Result<Option<usize>, String> {
        let frame = ChordFrame::parse(text)?;
        let new = super::texts::chord_frame(self.score(), &frame);
        self.add_text(mouse, new.ok_or("This score has no text styles.")?)
    }

    pub fn add_tempo(
        &mut self,
        mouse: MouseDrag,
        tempo: NewTempo,
    ) -> Result<Option<usize>, String> {
        self.doing("Insert");
        let op = match place::text_place(self.score(), mouse.down, mouse.pitch_y) {
            TextPlace::Object {
                link,
                staffn,
                half_ln,
                ..
            } => Some(EditOp::InsertTempo {
                at: link,
                staffn,
                half_ln,
                tempo,
            }),
            TextPlace::Page { .. } => None,
        };
        self.apply_if(op, mouse.down.page)
    }

    /// Enter an ending with a label from `ENDING_LABELS`.
    pub fn add_ending(
        &mut self,
        mouse: MouseDrag,
        label: u8,
        closed_left: bool,
        closed_right: bool,
    ) -> Result<Option<usize>, String> {
        self.doing("Insert");
        let place = place::ending_place(self.score(), mouse.down, mouse.up);
        let op = place.map(|p| {
            EditOp::InsertEnding(NewEnding {
                label,
                closed_left,
                closed_right,
                ..p
            })
        });
        self.apply_if(op, mouse.down.page)
    }

    /// Put 1 to 6 slashes on the stem of the note at a point, or if `to` is at the next note, make the two a
    /// tremolo with up to 5 strokes between them.
    pub fn add_tremolo(
        &mut self,
        at: PagePoint,
        to: PagePoint,
        slashes: u8,
    ) -> Result<Option<usize>, String> {
        self.doing("Insert");
        let first = place::note_at_point(self.score(), at);
        let is_drag = at.page != to.page || (to.x - at.x).abs() >= TREMOLO_MIN_LENGTH;
        let other = is_drag.then(|| place::slur_end(self.score(), to)).flatten();
        if let (Some(first), Some(second)) = (first, other) {
            if first.sync != second {
                let voice = place::notes_of(self.score(), first.sync)[first.index].voice;
                // It can be dragged in either direction.
                let pairs = [[first.sync, second], [second, first.sync]];
                let pair = pairs
                    .into_iter()
                    .find(|p| tremolo_pairs::is_possible(self.score(), p, voice));
                let pair = pair.ok_or(
                    "A tremolo between two notes needs notes that are as long as each other, from eighths to \
                     whole notes, with nothing between them.",
                )?;
                let strokes = slashes.clamp(1, tremolo_pairs::MOST_STROKES);
                let put = self.session.change(|score| {
                    tremolo_pairs::set(score, pair, voice, strokes);
                    Ok(())
                });
                put.map_err(|e| self.alert(e))?;
                self.changed(at.page);
                return Ok(Some(at.page));
            }
        }
        let mouse = MouseDrag {
            down: at,
            pitch_y: at.y,
            accident: 0,
            up: at,
            extend: false,
            add: false,
        };
        self.add_modifier(mouse, ornaments::MOD_TREMOLO1 - 1 + slashes.clamp(1, 6))
    }

    fn add_clef(&mut self, at: PagePoint, clef: i8) -> Result<Option<usize>, String> {
        let Some(staffn) = place::clicked_staff(self.score(), at) else {
            return Ok(None);
        };
        let place = place::sign_place(self.score(), at, Some(staffn), true);
        let op = place.map(|place| EditOp::InsertClef {
            place,
            staffn,
            clef,
        });
        self.apply_if(op, at.page)
    }

    /// `InsertKeySig`, once the user has chosen: more than 0 for sharps, less for
    /// flats.
    pub fn add_key_sig(
        &mut self,
        at: PagePoint,
        sharps: i8,
        all_staves: bool,
    ) -> Result<Option<usize>, String> {
        self.doing("Insert");
        let op = self.sign_at(at, all_staves).map(|(place, staffn)| {
            let sharps = sharps.clamp(-7, 7);
            EditOp::InsertKeySig {
                place,
                staffn,
                sharps,
            }
        });
        self.apply_if(op, at.page)
    }

    /// `InsertTimeSig`, once the user has chosen. `kind` is from `TimeSigType`.
    pub fn add_time_sig(
        &mut self,
        at: PagePoint,
        kind: i8,
        numerator: i8,
        denominator: i8,
        all_staves: bool,
    ) -> Result<Option<usize>, String> {
        self.doing("Insert");
        if numerator < 1 || !matches!(denominator, 1 | 2 | 4 | 8 | 16 | 32 | 64) {
            return Err("Nightingale can't handle that time signature.".into());
        }
        if time_sig_dur(numerator, denominator) > MAX_SAFE_MEASDUR {
            return Err(format!(
                "{numerator}/{denominator} has too long a duration: the longest measure \
                 Nightingale can handle is about 34 whole notes."
            ));
        }
        let op = self
            .sign_at(at, all_staves)
            .map(|(place, staffn)| EditOp::InsertTimeSig {
                place,
                staffn,
                kind,
                numerator,
                denominator,
            });
        self.apply_if(op, at.page)
    }

    fn sign_at(&self, at: PagePoint, all_staves: bool) -> Option<(SignPlace, Option<i8>)> {
        let clicked = place::clicked_staff(self.score(), at)?;
        let staffn = (!all_staves).then_some(clicked);
        let place = place::sign_place(self.score(), at, staffn, false)?;
        Some((place, staffn))
    }

    /// `InsertMeasure`; or, if it is not to be a barline, `InsertPseudoMeas` or
    /// `InsertRptEnd`. `kind` is from `BarlineType`.
    pub fn add_barline(
        &mut self,
        at: PagePoint,
        kind: i8,
        barline: bool,
    ) -> Result<Option<usize>, String> {
        self.doing("Insert");
        const DOUBLE: i8 = BarlineType::BarDouble as i8;
        let before = place::barline_place(self.score(), at);
        let op = before.map(|before| match kind {
            _ if barline => EditOp::InsertBarline { before, kind },
            DOTTED => EditOp::InsertPseudoBarline { before, kind },
            DOUBLE => EditOp::InsertPseudoBarline {
                before,
                kind: PsMeasType::PsmDouble as i8,
            },
            _ => EditOp::InsertRepeat { before, kind },
        });
        self.apply_if(op, at.page)
    }

    fn apply_if(&mut self, op: Option<EditOp>, page: usize) -> Result<Option<usize>, String> {
        op.map(|op| self.apply(op, page)).transpose()
    }

    /// `DoSymbolDrag`, for moving a note up or down. OG takes a drag that is more
    /// across than down as moving the note sideways, which is not here yet.
    fn drag(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let Some((note, staffn)) = place::draggable(self.score(), mouse.down) else {
            return Ok(None);
        };
        let across = (mouse.up.x - mouse.down.x).abs();
        let down = (mouse.pitch_y - mouse.down.y).abs();
        if mouse.accident == 0 && (down < DRAG_SLOP || across > down) {
            self.selected = vec![Selected::Note(note)];
            return Ok(None);
        }
        let half_ln = place::half_line_at(self.score(), mouse.down, staffn, mouse.pitch_y);
        let half_ln = half_ln.ok_or("That note is no longer there.")?;
        if crate::tablature::is_tab(self.score(), staffn) {
            return self.drag_string(note, half_ln, mouse.down.page);
        }
        let op = EditOp::SetNotePitch {
            note,
            half_ln,
            accident: mouse.accident,
        };
        self.apply(op, mouse.down.page).map(Some)
    }

    /// `AddDot`, for the note, rest or chord at a point.
    fn add_dot(&mut self, at: PagePoint) -> Result<Option<usize>, String> {
        let Some(note) = place::note_at_point(self.score(), at) else {
            return Ok(None);
        };
        // Grace notes never have dots.
        if super::grace::is_grace(self.score(), note.sync) {
            return Ok(None);
        }
        let n = super::note_at(self.score(), note).map_err(|e| self.alert(e))?;
        let (l_dur, ndots) = (n.header.sub_type, n.ndots);
        if l_dur == 0 {
            return Err("You can't add a dot to a note of unknown duration.".into());
        }
        if l_dur < 0 {
            return Err(
                "You can't add a dot to a whole-measure rest. To get dotted \
                        whole-rests, use the Set Duration command."
                    .into(),
            );
        }
        if l_dur + ndots as i8 >= MAX_L_DUR {
            return Err("This note can't have any more dots.".into());
        }
        let ndots = ndots + 1;
        let op = EditOp::SetNoteDuration { note, l_dur, ndots };
        self.apply(op, at.page).map(Some)
    }

    /// `Clear`: delete what is selected. Returns the page that changed.
    pub fn delete_selection(&mut self) -> Result<Option<usize>, String> {
        self.doing("Clear");
        self.remove_selection()
    }

    fn remove_selection(&mut self) -> Result<Option<usize>, String> {
        if self.selected.is_empty() {
            return Ok(None);
        }
        let (after, staffn) = self.after_selection();
        let op = EditOp::RemoveAll(self.selected.clone());
        let page = self.selection().first().map_or(0, |r| r.page);
        self.apply(op, page)?;
        self.caret = still_there(self.score(), &after).map(|before| Caret { before, staffn });
        Ok(Some(page))
    }

    /// What comes after everything that is selected, and the staff of the first
    /// (`GetStaffFromSel`).
    fn after_selection(&self) -> (Vec<Link>, i8) {
        let selected: HashSet<Selected> = self.selected.iter().copied().collect();
        let all = select::items(self.score(), None);
        let mut chosen = all.iter().filter(|i| selected.contains(&i.what));
        let staffn = chosen.clone().next().map_or(1, |i| i.staffn.max(1));
        let last = chosen.next_back().map(|i| i.link);
        let after = self.score().walk().map(|o| o.index);
        let after = after.skip_while(|l| Some(*l) != last).skip(1).collect();
        (after, staffn)
    }

    /// Where the insertion point is, if there is one to show.
    pub fn caret(&self) -> Option<PageRect> {
        let caret = self.caret.filter(|_| self.selected.is_empty());
        let caret = self.step_caret().or(self.take_caret()).or(caret)?;
        place::caret_rect(self.score(), caret.before, caret.staffn)
    }

    /// The note to play while the mouse button is down with a tool that enters or moves a
    /// note. `None` for others, and if the score is set to be silent.
    pub fn feedback_note(&self, tool: &Tool, mouse: MouseDrag) -> Option<FeedbackNote> {
        let score = self.score();
        let (l_dur, grace) = match tool.kind {
            ToolKind::Note(l_dur) => (l_dur, false),
            ToolKind::Grace(l_dur) => (l_dur, true),
            ToolKind::Drag => {
                let to = place::dragged_pitch(score, mouse.down, mouse.pitch_y, mouse.accident);
                return to.and_then(|(staffn, n)| performance::feedback_note(score, staffn, n));
            }
            _ => return None,
        };
        let click = NoteClick {
            down: mouse.down,
            pitch_y: mouse.pitch_y,
            accident: mouse.accident,
            l_dur,
            rest: false,
            grace,
            by_position: self.by_position,
            voice: self.look.map(|l| l.voice),
        };
        let (staffn, note_num) = place::entry_pitch(score, &click)?;
        performance::feedback_note(score, staffn, note_num)
    }

    /// `PlayEntire`, `PlaySelection` or, from the selection or insertion point on,
    /// `PlaySequence`. What is selected stays so.
    pub fn perform(&self, what: PlayWhat) -> Performance {
        let score = self.score();
        let start = score.walk().next().map_or(NILINK, |o| o.index);
        match what {
            PlayWhat::Entire => return self.perform_from(start),
            PlayWhat::From(sync) => return self.perform_from(sync),
            PlayWhat::FromSelection | PlayWhat::Selection => {}
        }
        let selected: HashSet<Selected> = self.selected.iter().copied().collect();
        let all = select::items(score, None);
        // In the order of the list, `doc->selStartL`
        let links: HashSet<Link> = all
            .iter()
            .filter(|i| selected.contains(&i.what))
            .map(|i| i.link)
            .collect();
        let first = score.walk().map(|o| o.index).find(|l| links.contains(l));
        if what == PlayWhat::Selection {
            let notes = self.selected_notes().into_iter().collect();
            return performance::perform(score, first.unwrap_or(NILINK), Some(&notes), self.muted);
        }
        let from = first.or(self.caret.map(|c| c.before));
        self.perform_from(from.unwrap_or(start))
    }

    fn perform_from(&self, from: Link) -> Performance {
        let score = self.score();
        match crate::prefs::with(|p| p.play_repeats) {
            true => perform_repeats(score, from, self.muted),
            false => performance::perform(score, from, None, self.muted),
        }
    }

    /// `Sel2Part`: number, from 1, and name of the part with what is selected or the insertion
    /// point. If the name is long, it is the short one.
    pub fn part_to_mute(&self) -> (usize, String) {
        let items = select::items(self.score(), None);
        let selected = items
            .iter()
            .find(|i| i.staffn > 0 && self.selected.contains(&i.what));
        let staffn = selected.map(|i| i.staffn);
        let staffn = staffn.or(self.caret.map(|c| c.staffn)).unwrap_or(1);
        let parts = &self.score().part_infos;
        let has = |p: &crate::obj_types::PartInfo| {
            p.first_staff > 0 && (p.first_staff..=p.last_staff).contains(&staffn)
        };
        let number = parts.iter().position(has).unwrap_or(1);
        let text = systems::part_name;
        let name = parts
            .get(number)
            .map_or(String::new(), |p| match text(&p.name) {
                name if name.len() > 18 => text(&p.short_name),
                name => name,
            });
        (number, name)
    }

    /// After stopping while `sync` was playing: select that. If only what was selected was
    /// being played, just what is selected of it.
    pub fn select_played(&mut self, sync: Link, selected_only: bool) {
        let notes = place::notes_of(self.score(), sync).len();
        let notes = (0..notes).map(|index| Selected::Note(NoteRef { sync, index }));
        let old = &self.selected;
        self.selected = notes
            .filter(|n| !selected_only || old.contains(n))
            .collect();
    }

    /// The note that is selected, if it is only one.
    #[cfg(test)]
    pub(crate) fn selected_note(&self) -> Option<NoteRef> {
        match self.selected[..] {
            [Selected::Note(n)] => Some(n),
            _ => None,
        }
    }

    /// The first and last object selected, or the one before the insertion point twice.
    fn selected_range(&self) -> Option<(Link, Link)> {
        let score = self.score();
        let links: HashSet<Link> = self.selected.iter().map(|s| s.link()).collect();
        let mut chosen = score.walk().map(|o| o.index).filter(|l| links.contains(l));
        if let Some(first) = chosen.next() {
            return Some((first, chosen.last().unwrap_or(first)));
        }
        let before = self.caret.and_then(|c| score.get(c.before));
        let at = match before {
            Some(o) => o.header.left,
            None => score.walk().next()?.index,
        };
        Some((at, at))
    }

    /// `GetSysRange`: the numbers of the first and last system with anything selected, and
    /// all systems from one to the other.
    fn selected_systems(&self) -> Option<Vec<Link>> {
        let score = self.score();
        let (first, last) = self.selected_range()?;
        let mut systems: Vec<Link> = Vec::new();
        let mut before = None;
        let mut started = false;
        for obj in score.walk() {
            if matches!(obj.data, ObjData::System(_)) {
                before = Some(obj.index);
                if started {
                    systems.extend(before);
                }
            }
            if obj.index == first {
                started = true;
                systems.extend(before.filter(|b| !systems.contains(b)));
            }
            if obj.index == last {
                break;
            }
        }
        if systems.is_empty() {
            // Before the first system
            let mut all = score.walk();
            systems.extend(
                all.find(|o| matches!(o.data, ObjData::System(_)))
                    .map(|o| o.index),
            );
        }
        (!systems.is_empty()).then_some(systems)
    }

    /// What `reformat` would do something to.
    pub fn reformat_range(&self) -> Option<ReformatRange> {
        let systems = self.selected_systems()?;
        let score = self.score();
        let all = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::System(_)));
        let all: Vec<Link> = all.map(|o| o.index).collect();
        let number = |l: &Link| all.iter().position(|a| a == l).map_or(0, |i| i + 1);
        let (first, last) = (number(systems.first()?), number(systems.last()?));
        let title = if systems.len() == all.len() {
            "Reformat all systems:".into()
        } else if first == last {
            format!("Reformat system {first}:")
        } else {
            format!("Reformat systems {first} through {last}:")
        };
        Some(ReformatRange {
            title,
            has_first: first == 1,
            title_margin: Reformat::usual(score).title_margin,
        })
    }

    /// `SMReformat`: rearrange the systems with anything selected. If some have hidden
    /// staves, that is a question unless `anyway`.
    pub fn reformat(&mut self, how: &Reformat, anyway: bool) -> Result<Done, PasteProblem> {
        self.doing("Reformat");
        let Some(systems) = self.selected_systems() else {
            return Ok(Done::default());
        };
        let hidden = |&s: &Link| reformat::has_hidden_staves(self.score(), s);
        if !anyway && systems.iter().any(hidden) {
            return Err(PasteProblem::Ask(
                "The range to be reformatted contains one or more systems with hidden staves. \
                 Reformatting cannot handle this situation well. You may get better results by \
                 making all staves visible first. Reformat anyway?"
                    .into(),
            ));
        }
        let (first, last) = (systems[0], systems[systems.len() - 1]);
        let page = place::page_of(self.score(), first);
        let mut score = self.score().clone();
        let result = reformat::reformat(&mut score, first, last, how)
            .map_err(|e| PasteProblem::Alert(self.alert(EditError::CantReformat(e))))?;
        if !result.changed {
            return Ok(Done {
                page: None,
                note: "The selected systems are already formatted as you specified.".into(),
            });
        }
        self.replace(score, page)?;
        self.selected.clear();
        // Reformat leaves the insertion point at the end.
        let tail = self.score().walk().last().map(|o| o.index);
        self.caret = tail.map(|before| Caret { before, staffn: 1 });
        Ok(Done {
            page: Some(page),
            note: truncated_note(&result.truncated),
        })
    }

    /// Take over a changed copy of the score, as one step for undo.
    fn replace(&mut self, new: InterpretedScore, page: usize) -> Result<(), PasteProblem> {
        let put = self.session.change(|score| {
            *score = new;
            Ok(())
        });
        put.map_err(|e| PasteProblem::Alert(self.alert(e)))?;
        self.changed(page);
        Ok(())
    }

    /// `JustifySystems`: stretch or squeeze the systems with anything selected to fill their
    /// staves. If that takes a lot of stretching, it is a question unless `anyway`.
    pub fn justify(&mut self, anyway: bool) -> Result<Done, PasteProblem> {
        self.doing("Justify Systems");
        /// `config.justifyWarnThresh`, from the CNFG resource of Nightingale 5.6.
        const WARN: f64 = 1.5;
        let Some(systems) = self.selected_systems() else {
            return Ok(Done::default());
        };
        let factors = systems
            .iter()
            .filter_map(|&s| respace::just_factor(self.score(), s));
        let most = factors.map(|f| f.0).fold(0.0, f64::max);
        if most >= WARN && !anyway {
            return Err(PasteProblem::Ask(
                "The Justify command may not produce good spacing, especially around \
                 accidentals, when it needs to stretch systems this much. Continue?"
                    .into(),
            ));
        }
        let page = place::page_of(self.score(), systems[0]);
        let mut score = self.score().clone();
        let mut any = false;
        let mut note = String::new();
        clipboard::keep_slurs_flat(&mut score, |score| {
            for &system in &systems {
                match respace::justify_system(score, system) {
                    Ok(done) => any |= done,
                    Err(percent) => {
                        note = self.alert(EditError::CantJustify(percent));
                    }
                }
            }
        });
        if !any {
            return Ok(Done { page: None, note });
        }
        self.replace(score, page)?;
        Ok(Done {
            page: Some(page),
            note,
        })
    }

    /// Let the staves of the systems with anything selected end with their music, or at the
    /// margin if they all end with it. Justify Systems fills them again.
    fn toggle_short(&mut self) -> Result<Done, PasteProblem> {
        let Some(systems) = self.selected_systems() else {
            return Ok(Done::default());
        };
        let short = !systems.iter().all(|&s| respace::is_short(self.score(), s));
        self.change_selected(|score| {
            for &system in &systems {
                if short {
                    respace::relax(score, system);
                }
                respace::set_short(score, system, short);
            }
            Ok(String::new())
        })
    }

    /// `GetMSpaceRange`: the measures with anything selected, by system, and the narrowest
    /// and widest of their spacings, in percent of normal.
    fn selected_measures(&self) -> Option<(BySystem, (i16, i16))> {
        let score = self.score();
        let (first, last) = self.selected_range()?;
        let is_measure =
            |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Measure(_)));
        // A barline belongs to the measure it ends.
        let mut from = first;
        if is_measure(first) && !self.selected.is_empty() {
            from = score.get(first)?.header.left;
        }
        let from = crate::time_stamps::measure_of(score, from).or_else(|| {
            let mut all = score.walk();
            all.find(|o| matches!(o.data, ObjData::Measure(_)))
                .map(|o| o.index)
        })?;
        let mut found = BySystem::new();
        let (mut started, mut new_system) = (false, true);
        let (mut least, mut most) = (i16::MAX, 0);
        for obj in score.walk() {
            started |= obj.index == from;
            match &obj.data {
                ObjData::System(_) => new_system = true,
                ObjData::Measure(m) if started && !(obj.index == last && from != last) => {
                    if std::mem::take(&mut new_system) || found.is_empty() {
                        found.push(Vec::new());
                    }
                    found.last_mut()?.push(obj.index);
                    least = least.min(m.space_percent);
                    most = most.max(m.space_percent);
                }
                _ => {}
            }
            if started && obj.index == last {
                break;
            }
        }
        (!found.is_empty()).then_some((found, (least, most)))
    }

    /// The spacing of the measures with anything selected; see `selected_measures`.
    pub fn spacing(&self) -> Option<(i16, i16)> {
        self.selected_measures().map(|(_, range)| range)
    }

    /// `SMRespace`: give the measures with anything selected `percent` of normal spacing. If
    /// a system would be too long, it is a question whether to reformat, unless
    /// `reformat_too`.
    pub fn respace(&mut self, percent: i16, reformat_too: bool) -> Result<Done, PasteProblem> {
        self.doing("Respace Bars");
        let Some((measures, _)) = self.selected_measures() else {
            return Ok(Done::default());
        };
        let (first, last) = (
            measures[0][0],
            *measures.iter().flatten().last().expect("not empty"),
        );
        let page = place::page_of(self.score(), first);
        let mut score = self.score().clone();
        let mut too_long = false;
        clipboard::keep_slurs_flat(&mut score, |score| {
            for in_system in &measures {
                too_long |= respace::respace_to(score, in_system, percent);
            }
        });
        reformat::set_space_percent(&mut score, percent);
        let mut note = String::new();
        if too_long {
            if !reformat_too {
                return Err(PasteProblem::Ask(
                    "At least one system will overflow, so proceeding will require breaking the \
                     overflowing system(s) into pieces and perhaps reformatting."
                        .into(),
                ));
            }
            let how = Reformat::usual(&score);
            let result = reformat::reformat(&mut score, first, last, &how);
            let done =
                result.map_err(|e| PasteProblem::Alert(self.alert(EditError::CantReformat(e))))?;
            note = truncated_note(&done.truncated);
        }
        self.replace(score, page)?;
        if too_long {
            self.selected.clear();
            self.caret = None;
        }
        Ok(Done {
            page: Some(page),
            note,
        })
    }

    /// Whether any of the selected notes satisfies `is_it`.
    fn any_note(&self, is_it: impl Fn(&crate::obj_types::ANote) -> bool) -> bool {
        let mut notes = self.selected.iter().filter_map(|s| match s {
            Selected::Note(n) => super::note_at(self.score(), *n).ok(),
            _ => None,
        });
        notes.any(is_it)
    }

    /// The grace notes that are selected
    fn grace_notes(&self) -> impl Iterator<Item = &crate::obj_types::ANote> {
        let score = self.score();
        self.selected.iter().filter_map(move |s| match s {
            Selected::Note(n) if super::grace::is_grace(score, n.sync) => {
                place::notes_of(score, n.sync).get(n.index)
            }
            _ => None,
        })
    }

    /// Whether Beam Notes has anything to do, and whether that is to unbeam
    pub fn can_beam(&self) -> bool {
        self.has_notes() || self.grace_notes().next().is_some()
    }

    pub fn would_unbeam(&self) -> bool {
        self.has_beamed() || self.grace_notes().any(|n| n.beamed)
    }

    /// Whether the commands to beam and to make a tuplet would undo that instead.
    pub fn has_beamed(&self) -> bool {
        self.any_note(|n| n.beamed)
    }

    /// Some notes of a tuplet become one inside it, and notes with whole tuplets among them one around those.
    /// Two notes don't: they are rather chosen to take the tuplet apart.
    pub fn would_untuple(&self) -> bool {
        self.any_note(|n| n.in_tuplet) && self.fancy_tuplet().is_none_or(|t| t.num < 3)
    }

    pub fn has_notes(&self) -> bool {
        self.any_note(|_| true)
    }

    pub fn can_paste(&self) -> bool {
        self.clip.is_some()
    }

    /// Give up what is the same for all scores that are open, so that another can have it:
    /// `clipboard` and `searchPatDoc`.
    pub fn take_shared(&mut self) -> Shared {
        self.show_score();
        Shared {
            clip: self.clip.take(),
            clip_from: self.clip_from.take(),
            pattern_score: self.pattern_score.take(),
            pattern: self.pattern.take(),
            last_search: std::mem::take(&mut self.last_search),
            words: std::mem::take(&mut self.words),
        }
    }

    pub fn give_shared(&mut self, shared: Shared) {
        self.clip = shared.clip;
        self.clip_from = shared.clip_from;
        self.pattern_score = shared.pattern_score;
        self.pattern = shared.pattern;
        self.last_search = shared.last_search;
        self.words = shared.words;
    }

    /// `DoCopy`.
    pub fn copy(&mut self) -> Result<(), String> {
        self.copy_to_clip("Copy")
    }

    fn copy_to_clip(&mut self, what: &str) -> Result<(), String> {
        if !self.selected.is_empty() {
            let clip = clipboard::copy(self.score(), &self.selected).map_err(|_| {
                format!(
                    "You can't {what}: the only symbols selected are attached to unselected \
                     symbols."
                )
            })?;
            self.clip = Some(Clipboard::Music(Box::new(clip)));
            self.clip_from = Some(Box::new((self.score().clone(), self.selected.clone())));
            self.clip_is_new = true;
        }
        Ok(())
    }

    /// The same once after something was copied, and otherwise `None`
    pub fn new_clip_text(&mut self) -> Option<String> {
        std::mem::take(&mut self.clip_is_new).then(|| self.clip_text())?
    }

    /// The clipboard as text, for other windows. `None` if it is empty.
    pub fn clip_text(&self) -> Option<String> {
        match self.clip.as_ref()? {
            Clipboard::Music(_) => {
                let (score, selected) = self.clip_from.as_deref()?;
                clip_text::of_music(score, selected)
            }
            Clipboard::Systems(block) => clip_text::of_systems(block),
        }
    }

    /// Have what another window copied in the clipboard. Returns whether the text is that.
    pub fn take_clip_text(&mut self, text: &str) -> bool {
        match clip_text::read(text) {
            Some(Copied::Music(score, selected)) => {
                let Ok(clip) = clipboard::copy(&score, &selected) else {
                    return false;
                };
                self.clip = Some(Clipboard::Music(Box::new(clip)));
                self.clip_from = Some(Box::new((*score, selected)));
            }
            Some(Copied::Systems(block)) => self.clip = Some(Clipboard::Systems(block)),
            None => return false,
        }
        true
    }

    /// `DoCut`.
    pub fn cut(&mut self) -> Result<Option<usize>, String> {
        self.copy_to_clip("Cut")?;
        self.doing("Cut");
        self.remove_selection()
    }

    /// `DoPaste`: paste in place of what is selected, or at the insertion point. If there
    /// are too few staves below that, the problem is a question; if the answer is yes, call
    /// this again with `pin`.
    pub fn paste(&mut self, pin: bool) -> Result<Option<usize>, PasteProblem> {
        self.doing(match &self.clip {
            Some(Clipboard::Systems(b)) if b.pages => "Paste Pages",
            Some(Clipboard::Systems(_)) => "Paste System",
            _ => "Paste",
        });
        let Some(clip) = self.clip.take() else {
            return Ok(None);
        };
        let result = match &clip {
            Clipboard::Music(clip) => self.paste_clip(clip, pin),
            Clipboard::Systems(block) => self.paste_systems(block),
        };
        self.clip = Some(clip);
        result
    }

    fn paste_clip(&mut self, clip: &Clip, pin: bool) -> Result<Option<usize>, PasteProblem> {
        let (after, staffn) = match self.caret {
            _ if !self.selected.is_empty() => self.after_selection(),
            Some(c) => (vec![c.before], c.staffn),
            None => (Vec::new(), 1),
        };
        let old = std::mem::take(&mut self.selected);
        let pasted = self.session.change(|score| {
            remove_all(score, old.clone())?;
            let before = still_there(score, &after).ok_or(EditError::NoInsertionPoint)?;
            clipboard::paste(score, clip, before, staffn, pin)?;
            Ok(before)
        });
        let before = pasted.map_err(|e| {
            self.selected = old;
            self.paste_problem(e)
        })?;
        // The insertion point is after what was pasted.
        self.caret = Some(Caret { before, staffn });
        let page = self.caret().map_or(0, |r| r.page);
        self.changed(page);
        Ok(Some(page))
    }

    fn paste_problem(&self, error: EditError) -> PasteProblem {
        match error {
            EditError::StavesDontFit { clip, below } => PasteProblem::Ask(format!(
                "There are {clip} staves in the clipboard but only {below} stave(s) from the \
                 insertion point down in the score. Do you want to paste at the lowest level \
                 where all staves fit?"
            )),
            e => PasteProblem::Alert(self.alert(e)),
        }
    }

    fn apply(&mut self, op: EditOp, page: usize) -> Result<usize, String> {
        let note = self.session.apply(op).map_err(|e| self.alert(e))?;
        self.selected = note.map(Selected::Note).into_iter().collect();
        self.changed(page);
        Ok(page)
    }

    /// Note a change that can be undone.
    fn changed(&mut self, page: usize) {
        if self.saved_at.is_some_and(|n| n > self.undo_pages.len()) {
            self.saved_at = None;
        }
        self.undo_pages.push(page);
        self.redo_pages.clear();
        self.undo_names.push(std::mem::take(&mut self.doing));
        self.redo_names.clear();
        self.shaping = None;
        self.keep_caret();
    }

    /// If what the insertion point was before is gone, it goes to the end of the score, where
    /// OG leaves it after Reformat.
    fn keep_caret(&mut self) {
        let Some(caret) = self.caret else { return };
        let mut end = None;
        for o in self.session.score().walk() {
            if o.index == caret.before {
                return;
            }
            end = Some(o.index);
        }
        self.caret = end.map(|before| Caret { before, ..caret });
    }

    /// Undo the last change. Returns the page that changed.
    pub fn undo(&mut self) -> Option<usize> {
        let page = self.undo_pages.pop().filter(|_| self.session.undo())?;
        self.redo_pages.push(page);
        self.redo_names.extend(self.undo_names.pop());
        self.shaping = None;
        self.selected.clear();
        self.keep_caret();
        self.keep_settings();
        Some(page)
    }

    /// Redo the last undone change. Returns the page that changed.
    pub fn redo(&mut self) -> Option<usize> {
        let page = self.redo_pages.pop().filter(|_| self.session.redo())?;
        self.undo_pages.push(page);
        self.undo_names.extend(self.redo_names.pop());
        self.shaping = None;
        self.selected.clear();
        self.keep_caret();
        self.keep_settings();
        Some(page)
    }

    /// `SaveMIDIFile`: the score as the contents of a MIDI file, but for a part that is muted
    pub fn to_midi(&self) -> Vec<u8> {
        crate::midi::export::export_to_midi(self.score(), self.muted)
    }

    /// The score as a MusicXML file. `title` is for one that has none on its first page.
    pub fn to_musicxml(&self, title: &str) -> String {
        crate::musicxml::export::export_with_title(self.score(), title)
    }

    /// The score as the contents of a Nightingale file.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let mut score = self.main().with_view();
        if let Some(recording) = self.recording() {
            score.to_mut().recording = Some(recording);
        }
        NglWriter::new()
            .write_to_bytes(&score)
            .map_err(|e| e.to_string())
    }

    /// The recording that goes with the score, whether it is being played or not
    pub fn recording(&self) -> Option<Recording> {
        let main = self.main();
        let own = main.recording.as_ref();
        own.map(|r| r.recording(main.session.score()))
    }

    /// It is kept in the file, but undo leaves it alone.
    pub fn set_recording(&mut self, new: Option<&Recording>) {
        let text = |r: &Recording| r.to_string();
        if self.recording().as_ref().map(text) == new.map(text) {
            return;
        }
        let main = match &mut self.aside {
            Some((score, _)) => score,
            None => self,
        };
        main.recording = new.map(|r| KeptRecording::new(r, main.session.score()));
        main.saved_at = None;
    }

    /// Note that it isn't in any file as it is, such as one that was brought back.
    pub fn mark_unsaved(&mut self) {
        self.saved_at = None;
    }

    /// Note that what `to_bytes` gave is safely stored.
    pub fn mark_saved(&mut self) {
        let score = match &mut self.aside {
            Some((score, _)) => score,
            None => self,
        };
        score.saved_at = Some(score.undo_pages.len());
    }

    /// Text of the alert for an edit that was refused; from OG's 'STR#' 266 where
    /// it has one.
    pub(super) fn alert(&self, error: EditError) -> String {
        let voice_name = |v: i8| super::notes::user_voice(self.score(), v);
        match error {
            EditError::VoiceOnStaff { voice, staffn } => format!(
                "Can't insert in voice {} here; that voice already has something on staff {staffn}.",
                voice_name(voice)
            ),
            EditError::VoiceHasNote(voice) => format!(
                "Can't insert a rest in voice {} here; that voice already has a note, rest, or \
                 chord slash.",
                voice_name(voice)
            ),
            EditError::VoiceHasRest(voice) => format!(
                "Can't insert anything in voice {} here; that voice already has a rest.",
                voice_name(voice)
            ),
            EditError::BeamStaves => {
                "Nightingale cannot beam notes on non-adjacent staves.".into()
            }
            EditError::Attached(_) => {
                "A repeat sign is attached to this note. Delete that first.".into()
            }
            EditError::NoSlurEnd => "The slur or tie doesn't have a valid end note.".into(),
            EditError::SlurToSelf => {
                "The slur or tie can't begin and end on the same note.".into()
            }
            EditError::SlurOverlaps => "There is already a tie and/or slur here, and Nightingale \
                                        doesn't allow overlapping or nested ties or slurs."
                .into(),
            EditError::NoSlurHere => "You cannot insert a slur here.".into(),
            EditError::CrossStaff => {
                "A slur or tie can only go to a staff next to the one that it starts on.".into()
            },
            EditError::NoTuplet => "A tuplet must be two or more notes or rests, one after \
                                    another in the same voice and measure, that are not in a \
                                    tuplet already."
                .into(),
            EditError::TupletTooBig => {
                "The numbers of a tuplet can't be more than 255.".into()
            }
            EditError::NothingToBeam => {
                "None of the selected notes can be beamed together.".into()
            }
            EditError::NotMacRoman(c) => format!("Nightingale files can't hold the character \u{201c}{c}\u{201d}."),
            EditError::TooLong => "Text can't be longer than 255 characters.".into(),
            EditError::KeyByDiminishedSecond => {
                "Nightingale can't transpose key signatures a diminished second.".into()
            }
            EditError::OldHeader => "This score was saved by an old version of Nightingale, \
                                    and its settings can't be changed yet."
                .into(),
            EditError::NoSuchPlace => "That page is no longer there.".into(),
            EditError::HairpinStart => {
                "Hairpin cannot start in a different measure from its first note.".into()
            }
            EditError::TupletAcross(staffn) => {
                format!("Can't insert a barline in the middle of a tuplet (staff {staffn}).")
            }
            EditError::NothingToCopy | EditError::NoInsertionPoint => {
                "Click with the arrow where you want to paste first.".into()
            }
            EditError::StavesDontFit { clip, .. } | EditError::TooManyStaves { clip, .. } => {
                let there = crate::draw::helpers::count_staves(self.score());
                format!("There are {clip} staves in the clipboard but only {there} in the score.")
            }
            EditError::InTuplet(voice) => format!(
                "You can't paste notes in the middle of a tuplet (in voice {}).",
                voice_name(voice)
            ),
            EditError::CrossPart => "You can't paste a cross-staff beam, slur, or tuplet so it \
                                     ends up in two different parts."
                .into(),
            EditError::NestedSlurs => "You can't paste here: the clipboard contains slurs or ties \
                                       that would be illegally nested."
                .into(),
            EditError::NoKeyToCancel(staffn) => {
                format!("Staff {staffn} has no key signature to cancel.")
            }
            EditError::MergeConflict(voice) => format!(
                "Nightingale can\u{2019}t merge here because the material you\u{2019}ve copied and \
                 are now trying to merge has rhythm conflicts or barline conflicts with voice {}.\
                 \n\nCopy that voice\u{2019}s material separately, and then Paste Merge again.",
                voice_name(voice)
            ),
            EditError::CantEditSystem(why) => match why {
                CantEditSystem::ClearFirstSystem => {
                    "You can't Clear the first system of the score. To create a new first system, \
                     use Add System Before. (Select the first clef.)"
                }
                CantEditSystem::ClearOnlySystem => {
                    "You can't Clear the only system on the page. To remove the entire page, use \
                     the Clear Page command."
                }
                CantEditSystem::PasteSystem => {
                    "You can't Paste System into a score with a different part/staff format."
                }
                CantEditSystem::ClearFirstPage => {
                    "You can't Clear the first page of the score. To create a new first page, use \
                     Add Page Before. (Select the first clef.)"
                }
                CantEditSystem::PastePages => {
                    "You can't Paste Pages into a score with a different part/staff format."
                }
                CantEditSystem::NoRoom => {
                    "This page doesn\u{2019}t have room for another system."
                }
            }
            .into(),
            EditError::CantReformat(CantReformat::MeasuresTooWide) => {
                "Nightingale can't reformat this to the exact number of measures per system \
                 because some of the measures are too wide now. Try a smaller number of measures \
                 per system, or use Respace to shrink the measures first."
                    .into()
            }
            EditError::CantReformat(CantReformat::SystemTooTall) => {
                "Can't reformat: a single system is too tall for the height of a page.".into()
            }
            EditError::CantReformat(CantReformat::FirstSystemTooTall) => {
                "Can't reformat: the first system is too tall for a page because of the first \
                 page's extra top margin. Reduce the extra top margin."
                    .into()
            }
            EditError::CantReformat(CantReformat::OnlySystem) => {
                "Nightingale can't remove the only system on a page. Use Reformat to combine \
                 pages."
                    .into()
            }
            EditError::CantReformat(CantReformat::AllMeasures) => {
                "Nightingale can't move all of the measures out of a system. Use Reformat \
                 instead."
                    .into()
            }
            EditError::CantReformat(CantReformat::NoLayout) => {
                "Can't reformat: this score has no page layout to go by.".into()
            }
            EditError::CantJustify(percent) => format!(
                "Nightingale can't justify a system: {percent} percent of normal spacing is too \
                 much."
            ),
            EditError::NotInMeasure(_) => "That must be inside a measure.".into(),
            EditError::CantSharpen => {
                "Nightingale can't transpose double-sharps up an augmented unison.".into()
            }
            EditError::PitchRange => {
                "Transposing would lead to MIDI note number(s) below 1 or above 127.".into()
            }
            EditError::Follows => "This tablature shows the notes of the staff above it. Do that \
                 there, or choose Unlink Tablature in the Tab menu."
                .into(),
            EditError::NoFret => "That can't be played on that string.".into(),
            EditError::StringTaken => {
                "There is another note of the chord on that string already.".into()
            }
            EditError::PartOfTuplet => {
                "To halve or double durations in a tuplet, you must first select all the notes of \
                 the tuplet."
                    .into()
            }
            EditError::ShortestAlready => {
                "Can't halve note duration: it's already the minimum.".into()
            }
            EditError::LongestAlready => {
                "Can't double note duration: it's already the maximum.".into()
            }
            EditError::OttavaTooLong => {
                "The maximum number of notes/chords in an octave sign is 127.".into()
            }
            EditError::IsRest => "A rest has no pitch to change.".into(),
            EditError::NotASync(_) | EditError::NoSuchNote(_) => {
                "That note is no longer there.".into()
            }
        }
    }
}

/// The alerts for what could not go across a system break.
fn truncated_note(cut: &Truncated) -> String {
    let list = |kinds: &[(usize, &str)]| {
        let some = kinds.iter().filter(|k| k.0 > 0);
        let some = some.map(|(n, kind)| match n {
            1 => format!("1 {kind}"),
            n => format!("{n} {kind}s"),
        });
        some.collect::<Vec<_>>().join(", ")
    };
    let Some((first, last)) = cut.measures else {
        return String::new();
    };
    let two_parts = list(&[(cut.slurs, "slur"), (cut.beams, "beam")]);
    let one_part = list(&[
        (cut.hairpins, "hairpin"),
        (cut.octave_signs, "octave sign"),
        (cut.endings, "ending"),
        (cut.lines, "line"),
    ]);
    let mut notes = Vec::new();
    if !two_parts.is_empty() {
        notes.push(format!(
            "Nightingale can't handle slurs and beams that cross more than one system break, so \
             these symbols were truncated: {two_parts}."
        ));
    }
    if !one_part.is_empty() {
        notes.push(format!(
            "Nightingale can't handle hairpins, octave signs, endings, or lines that cross a \
             system break, so these symbols were truncated: {one_part}."
        ));
    }
    notes.push(format!("In measure numbers {first} through {last}."));
    notes.join("\n\n")
}

/// The first of these objects that is still in the score.
fn still_there(score: &InterpretedScore, links: &[Link]) -> Option<Link> {
    let all: HashSet<Link> = score.walk().map(|o| o.index).collect();
    links.iter().copied().find(|l| all.contains(l))
}
