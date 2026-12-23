//! An open score as the user works on it: tools, clicks, selection and undo.
//!
//! The front end passes mouse positions here and shows what comes back. As in OG,
//! an edit that cannot be done shows an alert and changes nothing.

use super::place::{self, NoteClick, PagePoint, PageRect};
use super::{EditError, EditOp, EditSession, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::ngl::{interpret_heap, NglFile};
use crate::ui::tools::{Tool, ToolKind};

/// `MAX_L_DUR`: code of the shortest duration, a 128th.
const MAX_L_DUR: i8 = 9;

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
    /// Where the button came up.
    pub up: PagePoint,
}

pub struct Editor {
    session: EditSession,
    selected: Option<NoteRef>,
    /// Page of each change that can be undone or redone, to redraw it.
    undo_pages: Vec<usize>,
    redo_pages: Vec<usize>,
    /// Length of `undo_pages` when last saved; `None` if that state is gone.
    saved_at: Option<usize>,
    pub by_position: bool,
}

impl Editor {
    /// Open the contents of a Nightingale file.
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let file = NglFile::read_from_bytes(bytes).map_err(|e| e.to_string())?;
        let score = interpret_heap(&file).map_err(|e| e.to_string())?;
        Ok(Self {
            session: EditSession::new(score),
            selected: None,
            undo_pages: Vec::new(),
            redo_pages: Vec::new(),
            saved_at: Some(0),
            by_position: false,
        })
    }

    pub fn score(&self) -> &InterpretedScore {
        self.session.score()
    }

    pub fn can_undo(&self) -> bool {
        self.session.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.session.can_redo()
    }

    /// Whether there are changes since the score was opened or saved.
    pub fn is_changed(&self) -> bool {
        self.saved_at != Some(self.undo_pages.len())
    }

    /// How many pages the score has.
    pub fn page_count(&self) -> usize {
        let pages = self.score().walk();
        pages
            .filter(|o| matches!(o.data, ObjData::Page(_)))
            .count()
            .max(1)
    }

    /// Where the selected note is.
    pub fn selection(&self) -> Option<PageRect> {
        place::note_rect(self.score(), self.selected?)
    }

    /// Use a tool. Returns the page that changed, if any, or the text of an alert.
    pub fn click(&mut self, tool: &Tool, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let page = mouse.down.page;
        let (l_dur, rest, grace) = match tool.kind {
            ToolKind::Arrow => {
                self.selected = place::note_at_point(self.score(), mouse.down);
                return Ok(None);
            }
            ToolKind::NotYet => return Err(format!("The {} tool isn't ready yet.", tool.name)),
            ToolKind::AugmentationDot => return self.add_dot(mouse.down),
            ToolKind::Slur => return self.add_slur(mouse),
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
        };
        match place::note_entry(self.score(), &click) {
            Some(op) => self.apply(op, page).map(Some),
            None => Ok(None),
        }
    }

    /// `InsertSlur`. A click without dragging goes to the next note in the voice.
    fn add_slur(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let Some(note) = place::slur_start(self.score(), mouse.down) else {
            return Ok(None);
        };
        let to = if (mouse.up.x - mouse.down.x).abs() < SLUR_SLOP {
            None
        } else {
            let end = place::slur_end(self.score(), mouse.up);
            Some(end.ok_or_else(|| self.alert(EditError::NoSlurEnd))?)
        };
        self.apply(EditOp::AddSlur { note, to }, mouse.down.page)?;
        Ok(Some(mouse.down.page))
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
            self.selected = Some(note);
            return Ok(None);
        }
        let half_ln = place::half_line_at(self.score(), mouse.down, staffn, mouse.pitch_y);
        let half_ln = half_ln.ok_or("That note is no longer there.")?;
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

    /// Delete the selected note or rest. Returns the page that changed.
    pub fn delete_selection(&mut self) -> Result<Option<usize>, String> {
        let Some(note) = self.selected else {
            return Ok(None);
        };
        let page = self.selection().map_or(0, |r| r.page);
        self.apply(EditOp::RemoveNote { note }, page).map(Some)
    }

    fn apply(&mut self, op: EditOp, page: usize) -> Result<usize, String> {
        self.selected = self.session.apply(op).map_err(|e| self.alert(e))?;
        if self.saved_at.is_some_and(|n| n > self.undo_pages.len()) {
            self.saved_at = None;
        }
        self.undo_pages.push(page);
        self.redo_pages.clear();
        Ok(page)
    }

    /// Undo the last change. Returns the page that changed.
    pub fn undo(&mut self) -> Option<usize> {
        let page = self.undo_pages.pop().filter(|_| self.session.undo())?;
        self.redo_pages.push(page);
        self.selected = None;
        Some(page)
    }

    /// Redo the last undone change. Returns the page that changed.
    pub fn redo(&mut self) -> Option<usize> {
        let page = self.redo_pages.pop().filter(|_| self.session.redo())?;
        self.undo_pages.push(page);
        self.selected = None;
        Some(page)
    }

    /// The score as the contents of a Nightingale file.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        NglWriter::new()
            .write_to_bytes(self.score())
            .map_err(|e| e.to_string())
    }

    /// Note that what `to_bytes` gave is safely stored.
    pub fn mark_saved(&mut self) {
        self.saved_at = Some(self.undo_pages.len());
    }

    /// Text of the alert for an edit that was refused; from OG's 'STR#' 266 where
    /// it has one.
    fn alert(&self, error: EditError) -> String {
        let voice_name = |v: i8| super::notes::user_voice(self.score(), v);
        match error {
            EditError::Unison(_) => "Nightingale can't handle chords containing unisons.".into(),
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
            EditError::InSpan(_) => {
                "Changing a beam across staves or systems, a beam of grace notes, or the length \
                 of a note in a tuplet isn't ready yet."
                    .into()
            }
            EditError::Attached(_) => {
                "Deleting a note with a repeat ending attached isn't ready yet.".into()
            }
            EditError::NoSlurEnd => "The slur or tie doesn't have a valid end note.".into(),
            EditError::SlurToSelf => {
                "The slur or tie can't begin and end on the same note.".into()
            }
            EditError::SlurOverlaps => "There is already a tie and/or slur here, and Nightingale \
                                        doesn't allow overlapping or nested ties or slurs."
                .into(),
            EditError::NoSlurHere => "You cannot insert a slur here.".into(),
            EditError::CrossStaff => "Slurs from one staff to another aren't ready yet.".into(),
            EditError::NotInMeasure(_) => "Notes and rests must be inside a measure.".into(),
            EditError::IsRest => "A rest has no pitch to change.".into(),
            EditError::NotASync(_) | EditError::NoSuchNote(_) => {
                "That note is no longer there.".into()
            }
        }
    }
}
