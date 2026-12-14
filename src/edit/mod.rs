//! Score editing: operations on notes, with undo and redo.
//!
//! This is the first slice of the editing core. Each operation changes one
//! note in place and does not relink objects. Undo keeps a snapshot of the
//! whole score before each change. OG keeps undo in the same spirit (it saves
//! the affected objects), and snapshots are simpler to get right while the
//! model is still settling. Revisit if snapshots become too costly on large
//! scores.

use crate::basic_types::{Link, NILINK};
use crate::ngl::interpret::{InterpretedScore, ObjData};

/// Address of one note: the Sync object's link, plus the note's index within
/// that sync. Notes are stored per sync in `InterpretedScore::notes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteRef {
    pub sync: Link,
    pub index: usize,
}

/// One change to the score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOp {
    /// Set the note's vertical pitch (`ANote::yqpit`), in clef-independent units.
    SetNotePitch { note: NoteRef, yqpit: i8 },
    /// Set the note's logical duration code (`ANote::header.sub_type`).
    SetNoteDuration { note: NoteRef, l_dur: i8 },
    /// Add a note to the sync that holds `template`, copying the template and
    /// setting its pitch. Chord entry. The sync keeps its existing notes.
    AddNoteToSync { template: NoteRef, yqpit: i8 },
    /// Remove one note from its sync. A sync always keeps at least one note.
    RemoveNote { note: NoteRef },
}

/// Why an edit could not be applied. The score is left unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// The link is not a Sync object.
    NotASync(Link),
    /// The sync has no note at that index.
    NoSuchNote(NoteRef),
    /// Removing this note would leave its sync empty.
    LastNoteInSync(NoteRef),
}

/// An editing session over one score, with undo and redo.
#[derive(Debug, Clone)]
pub struct EditSession {
    score: InterpretedScore,
    undo: Vec<InterpretedScore>,
    redo: Vec<InterpretedScore>,
}

impl EditSession {
    pub fn new(score: InterpretedScore) -> Self {
        Self {
            score,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// The current score.
    pub fn score(&self) -> &InterpretedScore {
        &self.score
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Apply one operation. On error the score and the undo history are unchanged.
    pub fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        let before = self.score.clone();
        apply_to(&mut self.score, op)?;
        self.undo.push(before);
        self.redo.clear();
        Ok(())
    }

    /// Undo the last change. Returns `false` if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(previous) => {
                let current = std::mem::replace(&mut self.score, previous);
                self.redo.push(current);
                true
            }
            None => false,
        }
    }

    /// Redo the last undone change. Returns `false` if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                let current = std::mem::replace(&mut self.score, next);
                self.undo.push(current);
                true
            }
            None => false,
        }
    }
}

fn sync_first_sub(score: &InterpretedScore, sync: Link) -> Result<Link, EditError> {
    let obj = score.get(sync).ok_or(EditError::NotASync(sync))?;
    if !matches!(obj.data, ObjData::Sync(_)) {
        return Err(EditError::NotASync(sync));
    }
    Ok(obj.header.first_sub_obj)
}

fn note_mut(
    score: &mut InterpretedScore,
    note: NoteRef,
) -> Result<&mut crate::obj_types::ANote, EditError> {
    let obj = score.get(note.sync).ok_or(EditError::NotASync(note.sync))?;
    if !matches!(obj.data, ObjData::Sync(_)) {
        return Err(EditError::NotASync(note.sync));
    }
    let first_sub = obj.header.first_sub_obj;
    if first_sub == NILINK {
        return Err(EditError::NoSuchNote(note));
    }
    score
        .notes
        .get_mut(&first_sub)
        .and_then(|notes| notes.get_mut(note.index))
        .ok_or(EditError::NoSuchNote(note))
}

fn apply_to(score: &mut InterpretedScore, op: EditOp) -> Result<(), EditError> {
    match op {
        EditOp::SetNotePitch { note, yqpit } => {
            note_mut(score, note)?.yqpit = yqpit;
        }
        EditOp::SetNoteDuration { note, l_dur } => {
            note_mut(score, note)?.header.sub_type = l_dur;
        }
        EditOp::AddNoteToSync { template, yqpit } => {
            let mut copy = note_mut(score, template)?.clone();
            copy.yqpit = yqpit;
            let first_sub = sync_first_sub(score, template.sync)?;
            score.notes.entry(first_sub).or_default().push(copy);
        }
        EditOp::RemoveNote { note } => {
            let first_sub = sync_first_sub(score, note.sync)?;
            let notes = score
                .notes
                .get_mut(&first_sub)
                .ok_or(EditError::NoSuchNote(note))?;
            if notes.len() <= 1 {
                return Err(EditError::LastNoteInSync(note));
            }
            if note.index >= notes.len() {
                return Err(EditError::NoSuchNote(note));
            }
            notes.remove(note.index);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ngl::{interpret_heap, NglFile};
    use std::path::PathBuf;

    /// First sync with at least one note, as a `NoteRef`.
    fn first_note(score: &InterpretedScore) -> Option<NoteRef> {
        score.walk().find_map(|obj| {
            if let ObjData::Sync(_) = obj.data {
                let first = obj.header.first_sub_obj;
                score
                    .notes
                    .get(&first)
                    .filter(|v| !v.is_empty())
                    .map(|_| NoteRef {
                        sync: obj.index,
                        index: 0,
                    })
            } else {
                None
            }
        })
    }

    fn load_fixture() -> Option<InterpretedScore> {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/01_me_and_lucy.ngl");
        let bytes = std::fs::read(path).ok()?;
        let ngl = NglFile::read_from_bytes(&bytes).ok()?;
        interpret_heap(&ngl).ok()
    }

    #[test]
    fn set_pitch_then_undo_and_redo() {
        let Some(score) = load_fixture() else {
            eprintln!("SKIP: fixture unavailable");
            return;
        };
        let note = first_note(&score).expect("fixture has a note");
        let original = score.get_notes(score.get(note.sync).unwrap().header.first_sub_obj)[0].yqpit;
        let target = original.wrapping_add(3);

        let mut session = EditSession::new(score);
        session
            .apply(EditOp::SetNotePitch {
                note,
                yqpit: target,
            })
            .unwrap();
        let after = session
            .score()
            .get_notes(session.score().get(note.sync).unwrap().header.first_sub_obj)[0]
            .yqpit;
        assert_eq!(after, target);
        assert!(session.can_undo());

        assert!(session.undo());
        let restored = session
            .score()
            .get_notes(session.score().get(note.sync).unwrap().header.first_sub_obj)[0]
            .yqpit;
        assert_eq!(restored, original);

        assert!(session.redo());
        let redone = session
            .score()
            .get_notes(session.score().get(note.sync).unwrap().header.first_sub_obj)[0]
            .yqpit;
        assert_eq!(redone, target);
    }

    #[test]
    fn a_bad_address_leaves_the_score_and_history_unchanged() {
        let Some(score) = load_fixture() else {
            eprintln!("SKIP: fixture unavailable");
            return;
        };
        let note = first_note(&score).expect("fixture has a note");
        let mut session = EditSession::new(score);
        let bad = NoteRef {
            sync: note.sync,
            index: 999,
        };
        assert_eq!(
            session.apply(EditOp::SetNotePitch {
                note: bad,
                yqpit: 0
            }),
            Err(EditError::NoSuchNote(bad))
        );
        assert!(!session.can_undo());
    }

    #[test]
    fn a_non_sync_link_is_rejected() {
        let Some(score) = load_fixture() else {
            return;
        };
        let note = NoteRef {
            sync: score.head_l,
            index: 0,
        };
        let mut session = EditSession::new(score);
        assert_eq!(
            session.apply(EditOp::SetNoteDuration { note, l_dur: 4 }),
            Err(EditError::NotASync(note.sync))
        );
    }

    #[test]
    fn a_new_edit_clears_redo() {
        let Some(score) = load_fixture() else {
            return;
        };
        let note = first_note(&score).expect("fixture has a note");
        let mut session = EditSession::new(score);
        session
            .apply(EditOp::SetNoteDuration { note, l_dur: 5 })
            .unwrap();
        session.undo();
        assert!(session.can_redo());
        session
            .apply(EditOp::SetNotePitch { note, yqpit: 1 })
            .unwrap();
        assert!(!session.can_redo());
    }
}

#[cfg(test)]
mod chord_tests {
    use super::*;
    use crate::ngl::{interpret_heap, NglFile};

    fn sync_with_notes(score: &InterpretedScore) -> Option<NoteRef> {
        score.walk().find_map(|obj| {
            if matches!(obj.data, ObjData::Sync(_)) {
                score
                    .notes
                    .get(&obj.header.first_sub_obj)
                    .filter(|v| !v.is_empty())
                    .map(|_| NoteRef {
                        sync: obj.index,
                        index: 0,
                    })
            } else {
                None
            }
        })
    }

    fn notes_of(score: &InterpretedScore, sync: Link) -> usize {
        score
            .notes
            .get(&score.get(sync).unwrap().header.first_sub_obj)
            .map_or(0, |v| v.len())
    }

    fn load() -> Option<InterpretedScore> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/01_me_and_lucy.ngl");
        let bytes = std::fs::read(path).ok()?;
        interpret_heap(&NglFile::read_from_bytes(&bytes).ok()?).ok()
    }

    #[test]
    fn add_then_remove_a_chord_note() {
        let Some(score) = load() else {
            panic!("fixture must load");
        };
        let template = sync_with_notes(&score).expect("fixture has a sync with notes");
        let before = notes_of(&score, template.sync);
        let mut session = EditSession::new(score);

        session
            .apply(EditOp::AddNoteToSync { template, yqpit: 7 })
            .unwrap();
        assert_eq!(notes_of(session.score(), template.sync), before + 1);

        let added = NoteRef {
            sync: template.sync,
            index: before,
        };
        session.apply(EditOp::RemoveNote { note: added }).unwrap();
        assert_eq!(notes_of(session.score(), template.sync), before);
    }

    #[test]
    fn a_sync_keeps_its_last_note() {
        let Some(score) = load() else {
            panic!("fixture must load");
        };
        let template = sync_with_notes(&score).expect("fixture has a sync with notes");
        let mut session = EditSession::new(score);
        // Remove notes until one is left; the next removal must be refused.
        while notes_of(session.score(), template.sync) > 1 {
            session
                .apply(EditOp::RemoveNote {
                    note: NoteRef {
                        sync: template.sync,
                        index: 0,
                    },
                })
                .unwrap();
        }
        let last = NoteRef {
            sync: template.sync,
            index: 0,
        };
        assert_eq!(
            session.apply(EditOp::RemoveNote { note: last }),
            Err(EditError::LastNoteInSync(last))
        );
        assert_eq!(notes_of(session.score(), template.sync), 1);
    }
}
