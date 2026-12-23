//! Score editing: operations on notes, with undo and redo.
//!
//! This is the first slice of the editing core. Each operation changes one
//! note in place and does not relink objects. Undo keeps a snapshot of the
//! whole score before each change. OG keeps undo in the same spirit (it saves
//! the affected objects), and snapshots are simpler to get right while the
//! model is still settling. Revisit if snapshots become too costly on large
//! scores.

pub mod pitch_entry;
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
    /// Delete a sync that is the last one in its measure, with its notes. Refused
    /// if any span covers it. The measure keeps its width, as in append.
    DeleteSync { sync: Link },
    /// Append a one-note sync just before `measure`, after the measure's last sync.
    /// The new note copies `template`, with pitch `yqpit` and logical duration `l_dur`.
    /// Its time stamp is the previous sync's time stamp plus that sync's note
    /// playback duration. The measure length is not checked yet.
    AppendSyncBeforeMeasure {
        measure: Link,
        template: NoteRef,
        yqpit: i8,
        l_dur: i8,
    },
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
    /// The sync is not the last one in its measure, so deleting it would move others.
    NotLastSyncInMeasure(Link),
    /// The link is not a Measure object.
    NotAMeasure(Link),
    /// The measure has no time signature before it.
    NoTimeSignature(Link),
    /// The measure has no room for another sync.
    MeasureFull(Link),
    /// No Sync precedes the measure in the object list.
    NoPrecedingSync(Link),
    /// A span (beam, tuplet, ottava, slur or hairpin) would cover the new sync.
    SpanWouldCross(Link),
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
        let touched = touched_measure(&self.score, op);
        apply_to(&mut self.score, op)?;
        // The raw heap bytes from the file no longer match the objects, and the
        // writer would write them back unchanged. Drop them so the writer
        // rebuilds the heaps from the objects.
        self.score.heaps_raw = None;
        // Respace the measure the edit touched, as OG does after an edit.
        if let Some(measure) = touched {
            crate::layout::respace_measure(
                &mut self.score,
                measure,
                &crate::layout::LayoutConfig::default(),
            );
        }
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
        EditOp::DeleteSync { sync } => delete_sync(score, sync)?,
        EditOp::AddNoteToSync { template, yqpit } => {
            let mut copy = note_mut(score, template)?.clone();
            copy.yqpit = yqpit;
            let first_sub = sync_first_sub(score, template.sync)?;
            score.notes.entry(first_sub).or_default().push(copy);
        }
        EditOp::AppendSyncBeforeMeasure {
            measure,
            template,
            yqpit,
            l_dur,
        } => append_sync_before_measure(score, measure, template, yqpit, l_dur)?,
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

/// The sync links a span object covers, in no particular order.
fn span_sync_links(
    score: &InterpretedScore,
    obj: &crate::ngl::interpret::InterpretedObject,
) -> Vec<Link> {
    let first_sub = obj.header.first_sub_obj;
    match &obj.data {
        ObjData::BeamSet(_) => score
            .notebeams
            .get(&first_sub)
            .map(|subs| subs.iter().map(|s| s.bp_sync).collect())
            .unwrap_or_default(),
        ObjData::Tuplet(_) => score
            .tuplets
            .get(&first_sub)
            .map(|subs| subs.iter().map(|s| s.tp_sync).collect())
            .unwrap_or_default(),
        ObjData::Ottava(_) => score
            .ottavas
            .get(&first_sub)
            .map(|subs| subs.iter().map(|s| s.op_sync).collect())
            .unwrap_or_default(),
        ObjData::Slur(s) => vec![s.first_sync_l, s.last_sync_l],
        ObjData::Dynamic(d) => vec![d.first_sync_l, d.last_sync_l],
        _ => Vec::new(),
    }
}

fn append_sync_before_measure(
    score: &mut InterpretedScore,
    measure: Link,
    template: NoteRef,
    yqpit: i8,
    l_dur: i8,
) -> Result<(), EditError> {
    use crate::defs::{MEASURE_TYPE, SYNC_TYPE};

    let measure_obj = score.get(measure).ok_or(EditError::NotAMeasure(measure))?;
    if measure_obj.header.obj_type as u8 != MEASURE_TYPE {
        return Err(EditError::NotAMeasure(measure));
    }
    let measure_left = measure_obj.header.left;

    // The previous sync: walk left from the measure until a Sync, stopping at
    // the previous Measure (the new sync must belong to this measure).
    let mut prev_link = measure_left;
    let prev_sync = loop {
        let obj = score
            .get(prev_link)
            .ok_or(EditError::NoPrecedingSync(measure))?;
        match obj.data {
            ObjData::Sync(_) => break prev_link,
            _ if obj.header.obj_type as u8 == MEASURE_TYPE => {
                return Err(EditError::NoPrecedingSync(measure))
            }
            _ => prev_link = obj.header.left,
        }
    };

    // Span check. Position of each object in list order.
    let order: Vec<(Link, usize)> = score
        .walk()
        .enumerate()
        .map(|(pos, obj)| (obj.index, pos))
        .collect();
    let pos_of = |link: Link| order.iter().find(|(l, _)| *l == link).map(|(_, p)| *p);
    let measure_pos = pos_of(measure).ok_or(EditError::NotAMeasure(measure))?;
    for obj in score.walk() {
        let syncs = span_sync_links(score, obj);
        let positions: Vec<usize> = syncs.iter().filter_map(|l| pos_of(*l)).collect();
        if positions.is_empty() {
            continue;
        }
        let first = *positions.iter().min().unwrap();
        let last = *positions.iter().max().unwrap();
        if first < measure_pos && last >= measure_pos {
            return Err(EditError::SpanWouldCross(obj.index));
        }
    }

    // The new sync starts at the measure's current end, and the measure has a fixed length.
    let time_stamp = measure_end_ticks(score, measure);
    let length = measure_length_ticks(score, measure).ok_or(EditError::NoTimeSignature(measure))?;

    // New note, copied from the template.

    let mut note = note_mut(score, template)?.clone();
    let template_l_dur = note.header.sub_type;
    note.yqpit = yqpit;
    note.header.sub_type = l_dur;
    note.in_chord = false;
    note.ndots = 0;
    let old = crate::duration::simple_l_dur(template_l_dur, 0);
    let new = crate::duration::simple_l_dur(l_dur, 0);
    if old > 0 {
        note.play_dur = (note.play_dur as i64 * new as i64 / old as i64) as i16;
    }

    if time_stamp as u64 + note.play_dur.max(0) as u64 > length as u64 {
        return Err(EditError::MeasureFull(measure));
    }

    // New object index and note key.
    let new_index = score.objects.iter().map(|o| o.index).max().unwrap_or(0) + 1;
    let new_key = score.notes.keys().copied().max().unwrap_or(0) + 1;
    let prev_header = score.get(prev_sync).unwrap().header.clone();
    let mut header = prev_header;
    header.right = measure;
    header.left = measure_left;
    header.first_sub_obj = new_key;
    header.n_entries = 1;
    header.obj_type = SYNC_TYPE as i8;

    // Link the new sync in between the measure's left neighbour and the measure.
    let left = measure_left;
    score.notes.insert(new_key, vec![note]);
    score
        .objects
        .push(crate::ngl::interpret::InterpretedObject {
            index: new_index,
            header,
            data: ObjData::Sync(crate::obj_types::Sync {
                header: Default::default(),
                time_stamp,
            }),
        });
    if let Some(l) = score.objects.iter_mut().find(|o| o.index == left) {
        l.header.right = new_index;
    }
    if let Some(m) = score.objects.iter_mut().find(|o| o.index == measure) {
        m.header.left = new_index;
    }
    Ok(())
}

#[cfg(test)]
mod append_tests {
    use super::*;
    use crate::ngl::{interpret_heap, NglFile};

    fn load() -> InterpretedScore {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/01_me_and_lucy.ngl");
        let bytes = std::fs::read(path).expect("fixture present");
        interpret_heap(&NglFile::read_from_bytes(&bytes).expect("parses")).expect("interprets")
    }

    /// A measure whose left neighbour chain reaches a sync, and a note to copy.
    pub(super) fn measure_and_template(score: &InterpretedScore) -> Option<(Link, NoteRef)> {
        for obj in score.walk() {
            if obj.header.obj_type as u8 != crate::defs::MEASURE_TYPE {
                continue;
            }
            let mut cur = obj.header.left;
            while let Some(o) = score.get(cur) {
                match o.data {
                    ObjData::Sync(_) => {
                        let first = o.header.first_sub_obj;
                        if score.notes.get(&first).is_some_and(|v| !v.is_empty()) {
                            return Some((
                                obj.index,
                                NoteRef {
                                    sync: o.index,
                                    index: 0,
                                },
                            ));
                        }
                        break;
                    }
                    _ if o.header.obj_type as u8 == crate::defs::MEASURE_TYPE => break,
                    _ => cur = o.header.left,
                }
            }
        }
        None
    }

    /// Doubles the first time signature, so every later measure has room for one more sync.
    fn with_room(mut score: InterpretedScore) -> InterpretedScore {
        let first = score
            .walk()
            .find(|o| matches!(o.data, ObjData::TimeSig(_)))
            .map(|o| o.header.first_sub_obj)
            .expect("fixture has a time signature");
        for sub in score
            .timesigs
            .get_mut(&first)
            .expect("time signature subobjects")
            .iter_mut()
        {
            sub.numerator *= 2;
        }
        score
    }

    #[test]
    fn a_full_measure_refuses_an_append() {
        let score = load();
        let (measure, template) = measure_and_template(&score).expect("fixture has a measure");
        let mut session = EditSession::new(score);
        assert_eq!(
            session.apply(EditOp::AppendSyncBeforeMeasure {
                measure,
                template,
                yqpit: 0,
                l_dur: 5,
            }),
            Err(EditError::MeasureFull(measure))
        );
    }

    #[test]
    fn append_places_the_new_sync_just_before_the_measure() {
        let score = with_room(load());
        let (measure, template) = measure_and_template(&score).expect("fixture has a measure");
        let before_count = score.walk().count();
        let mut session = EditSession::new(score);

        session
            .apply(EditOp::AppendSyncBeforeMeasure {
                measure,
                template,
                yqpit: 2,
                l_dur: 5,
            })
            .unwrap();

        let objs: Vec<_> = session.score().walk().collect();
        assert_eq!(objs.len(), before_count + 1);
        let pos = objs.iter().position(|o| o.index == measure).unwrap();
        let new_sync = objs[pos - 1];
        assert!(matches!(new_sync.data, ObjData::Sync(_)));
        assert_eq!(
            session.score().get_notes(new_sync.header.first_sub_obj)[0].yqpit,
            2
        );
        assert_eq!(
            session.score().get_notes(new_sync.header.first_sub_obj)[0]
                .header
                .sub_type,
            5
        );

        // The respacing step puts the new sync to the right of the previous one.
        let prev_xd = session
            .score()
            .get(objs[pos - 2].index)
            .map(|o| o.header.xd)
            .unwrap();
        let new_xd = session
            .score()
            .get(new_sync.index)
            .map(|o| o.header.xd)
            .unwrap();
        assert!(
            new_xd > prev_xd,
            "new sync at {new_xd} must be right of previous at {prev_xd}"
        );

        assert!(session.undo());
        assert_eq!(session.score().walk().count(), before_count);
    }

    #[test]
    fn a_non_measure_link_is_rejected() {
        let score = load();
        let (_, template) = measure_and_template(&score).expect("fixture has a measure");
        let mut session = EditSession::new(score);
        let not_a_measure = template.sync;
        assert_eq!(
            session.apply(EditOp::AppendSyncBeforeMeasure {
                measure: not_a_measure,
                template,
                yqpit: 0,
                l_dur: 5,
            }),
            Err(EditError::NotAMeasure(not_a_measure))
        );
        assert!(!session.can_undo());
    }
}

/// Ticks per whole note, from the fixture data: a 4/4 measure ends at 1920.
const WHOLE_NOTE_TICKS: u32 = 1920;

/// The latest end time (`time_stamp + play_dur`) of any sync in `measure`'s
/// measure, measured from the start of the measure. Scans left until the
/// previous Measure object.
fn measure_end_ticks(score: &InterpretedScore, measure: Link) -> u16 {
    let mut end: u32 = 0;
    let mut cur = score.get(measure).map_or(NILINK, |m| m.header.left);
    while let Some(obj) = score.get(cur) {
        if obj.header.obj_type as u8 == crate::defs::MEASURE_TYPE {
            break;
        }
        if let ObjData::Sync(s) = &obj.data {
            let play = score
                .notes
                .get(&obj.header.first_sub_obj)
                .and_then(|notes| notes.iter().map(|n| n.play_dur.max(0) as u32).max())
                .unwrap_or(0);
            end = end.max(s.time_stamp as u32 + play);
        }
        cur = obj.header.left;
    }
    end.min(u16::MAX as u32) as u16
}

/// The length of `measure` in ticks: 1920 × numerator / denominator, using the
/// nearest time signature to its left. `None` if there is none.
fn measure_length_ticks(score: &InterpretedScore, measure: Link) -> Option<u32> {
    let mut cur = score.get(measure).map_or(NILINK, |m| m.header.left);
    while let Some(obj) = score.get(cur) {
        if let ObjData::TimeSig(_) = obj.data {
            let sub = score.timesigs.get(&obj.header.first_sub_obj)?.first()?;
            let num = sub.numerator.max(1) as u32;
            let den = sub.denominator.max(1) as u32;
            return Some(WHOLE_NOTE_TICKS * num / den);
        }
        cur = obj.header.left;
    }
    None
}

#[cfg(test)]
mod roundtrip_tests {
    use super::*;
    use crate::ngl::writer::NglWriter;
    use crate::ngl::{interpret_heap, NglFile};

    #[test]
    fn an_appended_sync_survives_an_ngl_round_trip() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/01_me_and_lucy.ngl");
        let bytes = std::fs::read(path).expect("fixture present");
        let score =
            interpret_heap(&NglFile::read_from_bytes(&bytes).expect("parses")).expect("interprets");
        let before = score.walk().count();
        let (measure, template) =
            super::append_tests::measure_and_template(&score).expect("fixture has a measure");
        // Give the measure room, as in the append tests.
        let mut score = score;
        let first_ts = score
            .walk()
            .find(|o| matches!(o.data, ObjData::TimeSig(_)))
            .map(|o| o.header.first_sub_obj)
            .expect("time signature");
        for sub in score.timesigs.get_mut(&first_ts).unwrap().iter_mut() {
            sub.numerator *= 2;
        }
        let mut session = EditSession::new(score);
        session
            .apply(EditOp::AppendSyncBeforeMeasure {
                measure,
                template,
                yqpit: 2,
                l_dur: 5,
            })
            .expect("append succeeds");

        let written = NglWriter::new()
            .write_to_bytes(session.score())
            .expect("writer succeeds");
        let reread = interpret_heap(&NglFile::read_from_bytes(&written).expect("re-parses"))
            .expect("re-interprets");
        assert_eq!(reread.walk().count(), before + 1);
        // Every note, in order, must come back unchanged, not just the object count.
        let notes = |s: &InterpretedScore| -> Vec<_> {
            s.walk()
                .filter_map(|o| match &o.data {
                    ObjData::Sync(sync) => Some((sync, s.get_notes(o.header.first_sub_obj))),
                    _ => None,
                })
                .flat_map(|(sync, notes)| {
                    let time = sync.time_stamp;
                    notes.into_iter().map(move |n| {
                        (
                            time,
                            n.header.staffn,
                            n.voice,
                            n.yqpit,
                            n.header.sub_type,
                            n.yd,
                        )
                    })
                })
                .collect()
        };
        assert_eq!(notes(session.score()), notes(&reread));
    }
}

/// The Measure object whose measure contains `link`: the nearest Measure at or
/// to the left. Measures in NGL start with their barline, so a sync belongs to
/// the measure whose Measure object is to its left.
fn measure_containing(score: &InterpretedScore, link: Link) -> Option<Link> {
    let mut cur = link;
    while let Some(o) = score.get(cur) {
        if o.header.obj_type as u8 == crate::defs::MEASURE_TYPE {
            return Some(cur);
        }
        cur = o.header.left;
    }
    None
}

/// The measure an edit changed, if any. Pitch-only edits do not change spacing,
/// but respacing them is harmless and keeps the rule simple.
fn touched_measure(score: &InterpretedScore, op: EditOp) -> Option<Link> {
    match op {
        EditOp::AppendSyncBeforeMeasure { measure, .. } => {
            // The new sync sits just before `measure`, so it belongs to the measure to its left.
            let left = score.get(measure)?.header.left;
            measure_containing(score, left)
        }
        EditOp::DeleteSync { sync } => measure_containing(score, sync),
        EditOp::SetNotePitch { note, .. }
        | EditOp::SetNoteDuration { note, .. }
        | EditOp::RemoveNote { note } => measure_containing(score, note.sync),
        EditOp::AddNoteToSync { template, .. } => measure_containing(score, template.sync),
    }
}

/// OG keeps a sync as its own object. Deleting it unlinks it and drops its notes.
/// Layout is recomputed for the containing measure by the caller.
fn delete_sync(score: &mut InterpretedScore, sync: Link) -> Result<(), EditError> {
    let (left, right, first_sub) = {
        let obj = score.get(sync).ok_or(EditError::NotASync(sync))?;
        if !matches!(obj.data, ObjData::Sync(_)) {
            return Err(EditError::NotASync(sync));
        }
        (obj.header.left, obj.header.right, obj.header.first_sub_obj)
    };

    // The sync must be followed by a Measure before any other sync.
    let mut cur = right;
    let last_in_measure = loop {
        match score.get(cur) {
            Some(o) if o.header.obj_type as u8 == crate::defs::MEASURE_TYPE => break true,
            Some(o) if matches!(o.data, ObjData::Sync(_)) => break false,
            Some(o) => cur = o.header.right,
            None => break false,
        }
    };
    if !last_in_measure {
        return Err(EditError::NotLastSyncInMeasure(sync));
    }

    // Spans that cover this sync, including one that starts or ends on it.
    let order: Vec<Link> = score.walk().map(|o| o.index).collect();
    let pos_of = |link: Link| order.iter().position(|l| *l == link);
    let sync_pos = pos_of(sync).ok_or(EditError::NotASync(sync))?;
    for obj in score.walk() {
        let positions: Vec<usize> = span_sync_links(score, obj)
            .iter()
            .filter_map(|l| pos_of(*l))
            .collect();
        if let (Some(&first), Some(&last)) = (positions.iter().min(), positions.iter().max()) {
            if first <= sync_pos && sync_pos <= last {
                return Err(EditError::SpanWouldCross(obj.index));
            }
        }
    }

    // Unlink, then drop the notes and the object.
    if let Some(l) = crate::layout::obj_mut_by_link(score, left) {
        l.header.right = right;
    }
    if let Some(r) = crate::layout::obj_mut_by_link(score, right) {
        r.header.left = left;
    }
    score.notes.remove(&first_sub);
    score.objects.retain(|o| o.index != sync);
    Ok(())
}

#[cfg(test)]
mod delete_tests {
    use super::*;
    use crate::ngl::{interpret_heap, NglFile};

    fn load() -> InterpretedScore {
        let bytes = std::fs::read(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/01_me_and_lucy.ngl"),
        )
        .expect("fixture present");
        interpret_heap(&NglFile::read_from_bytes(&bytes).expect("parses")).expect("interprets")
    }

    fn with_room(mut score: InterpretedScore) -> InterpretedScore {
        let ts = score
            .walk()
            .find(|o| matches!(o.data, ObjData::TimeSig(_)))
            .map(|o| o.header.first_sub_obj)
            .expect("time signature");
        for s in score.timesigs.get_mut(&ts).unwrap().iter_mut() {
            s.numerator *= 2;
        }
        score
    }

    #[test]
    fn append_then_delete_restores_the_object_list() {
        let score = with_room(load());
        let before = score.walk().count();
        let (measure, template) =
            super::append_tests::measure_and_template(&score).expect("fixture has a measure");
        let mut session = EditSession::new(score);
        session
            .apply(EditOp::AppendSyncBeforeMeasure {
                measure,
                template,
                yqpit: 2,
                l_dur: 5,
            })
            .unwrap();
        let added = session.score().get(measure).unwrap().header.left;
        session.apply(EditOp::DeleteSync { sync: added }).unwrap();
        assert_eq!(session.score().walk().count(), before);
    }

    #[test]
    fn a_sync_that_is_not_last_in_its_measure_is_refused() {
        let score = load();
        // The first sync in the score is followed by more syncs in its measure.
        let first_sync = score
            .walk()
            .find(|o| matches!(o.data, ObjData::Sync(_)))
            .map(|o| o.index)
            .expect("fixture has a sync");
        let mut session = EditSession::new(score);
        assert_eq!(
            session.apply(EditOp::DeleteSync { sync: first_sync }),
            Err(EditError::NotLastSyncInMeasure(first_sync))
        );
        assert!(!session.can_undo());
    }
}
