//! Score editing: operations on notes and syncs, with undo and redo.
//!
//! The operations follow OG `AddNote` (InsNew.cp) and the note dragging and
//! deletion code: change the notes, then fix accidentals, stems, whole-measure
//! rests and time stamps, and respace the measure. OG does not limit how much a
//! measure holds, and neither does this.
//!
//! Undo keeps a snapshot of the whole score before each change.

pub mod attached;
pub mod barlines;
pub mod beaming;
pub mod clarify;
pub mod clip_text;
pub mod clipboard;
pub mod cross_system;
mod cue;
pub mod drag;
pub mod durations;
pub mod editor;
pub mod fill;
pub mod form;
pub mod format;
mod from_notelist;
pub mod grace;
pub mod harmonics;
#[cfg(test)]
mod issue_tests;
mod jumps;
pub mod marks;
pub mod master;
pub mod merge;
pub mod multivoice;
pub mod notes;
pub mod ottavas;
pub mod parts;
pub mod pitches;
pub mod place;
pub mod record;
pub mod reformat;
pub mod select;
pub mod settings;
pub mod signs;
pub mod slurs;
pub mod spans;
mod staves;
pub mod systems;
pub mod tab;
pub mod texts;
pub mod transpose_key;
pub mod tuplets;

use crate::accidentals::del_note_fix_accs;
use crate::basic_types::{Ddist, Link, NILINK};
use crate::defs::{SYNC_TYPE, WHOLE_L_DUR};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, ObjectHeader, Sync};
use crate::pitch_utils::qd2half_ln;
use crate::respace::respace_measure;
use crate::time_stamps::{end_meas_search, fix_time_stamps, measure_of};
use marks::HairpinEnd;
pub(crate) use place::{MarkRef, SignRef};
use select::Selected;
use signs::SignPlace;
use texts::{NewEnding, NewTempo, NewText, TextPlace};

/// Address of one note or grace note: its Sync's or grace Sync's link, and its index among the sync's notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteRef {
    pub sync: Link,
    pub index: usize,
}

/// A note or rest to enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewNote {
    pub staffn: i8,
    pub voice: i8,
    /// Position in half-lines from the top of the staff, 0 for the top line and
    /// increasing downwards (OG `pitchLev`). Ignored for rests.
    pub half_ln: i16,
    /// Accidental code, 0 for none. Ignored for rests.
    pub accident: u8,
    /// Duration code (`BREVE_L_DUR` and so on).
    pub l_dur: i8,
    pub ndots: u8,
    pub rest: bool,
}

/// One change to the score.
#[derive(Debug, Clone, PartialEq)]
pub enum EditOp {
    /// Enter a note or rest at a new time, before the object `before`, which is
    /// any object in a measure or the one that ends it.
    InsertSync {
        before: Link,
        note: NewNote,
    },
    /// Enter a note or rest at the time of an existing sync. If its voice is there
    /// already it joins the chord, and takes the chord's duration.
    AddNoteToSync {
        sync: Link,
        note: NewNote,
    },
    /// Enter a grace note as a new grace sync before the object `before`.
    InsertGrace {
        before: Link,
        note: NewNote,
    },
    /// Enter a grace note at an existing grace sync.
    AddToGrace {
        sync: Link,
        note: NewNote,
    },
    /// Move a note to another line or space, with accidental `accident`.
    SetNotePitch {
        note: NoteRef,
        half_ln: i16,
        accident: u8,
    },
    /// Change the duration of a note or rest, and of the rest of its chord.
    SetNoteDuration {
        note: NoteRef,
        l_dur: i8,
        ndots: u8,
    },
    /// Tie or slur a note to the sync `to`, or to the next in its voice. With a letter it is a
    /// slur: see `slurs::letter_slur`.
    AddSlur {
        note: NoteRef,
        to: Option<Link>,
        letter: Option<u8>,
    },
    /// Enter a clef on a staff.
    InsertClef {
        place: SignPlace,
        staffn: i8,
        clef: i8,
    },
    /// Enter a key signature on a staff, or on all: more than 0 for sharps, less for
    /// flats, or 0 to cancel the one before.
    InsertKeySig {
        place: SignPlace,
        staffn: Option<i8>,
        sharps: i8,
    },
    /// Enter a time signature on a staff, or on all. `kind` is from `TimeSigType`.
    InsertTimeSig {
        place: SignPlace,
        staffn: Option<i8>,
        kind: i8,
        numerator: i8,
        denominator: i8,
    },
    /// Put a barline before an object. `kind` is from `BarlineType`.
    InsertBarline {
        before: Link,
        kind: i8,
    },
    /// Put a dotted or double bar that is not a barline before an object. `kind` is
    /// from `PsMeasType`.
    InsertPseudoBarline {
        before: Link,
        kind: i8,
    },
    /// Put a repeat bar that is not a barline before an object. `kind` is from
    /// `RptEndType`.
    InsertRepeat {
        before: Link,
        kind: i8,
    },
    /// Enter a dynamic mark at a sync, or a hairpin that starts there. `kind` is from
    /// `DynamicType`. `x` is from the left edge of the staff, `half_ln` from its top.
    InsertDynamic {
        sync: Link,
        staffn: i8,
        kind: i8,
        x: Ddist,
        half_ln: i16,
        end: Option<HairpinEnd>,
    },
    /// Attach a modifier to a note or rest. `code` is from `ModCode`, and `q_level` is
    /// in quarter-lines from the top of the staff, or `None` for the usual place.
    AddModifier {
        note: NoteRef,
        code: u8,
        q_level: Option<i16>,
    },
    /// Delete everything in a list.
    RemoveAll(Vec<Selected>),
    /// Beam notes, or take them out of their beams.
    Beam(Vec<NoteRef>),
    Unbeam(Vec<NoteRef>),
    /// Make a tuplet of the notes of each voice, or give notes in tuplets their written
    /// durations.
    Tuple(Vec<NoteRef>),
    Untuple(Vec<NoteRef>),
    /// Enter text, a rehearsal mark or a chord symbol.
    InsertText {
        place: TextPlace,
        text: NewText,
    },
    /// Enter a tempo mark at an object, at a height in half-lines from the top of the
    /// staff.
    InsertTempo {
        at: Link,
        staffn: i8,
        half_ln: i16,
        tempo: NewTempo,
    },
    InsertEnding(NewEnding),
    /// Draw a line between two notes.
    InsertLine {
        from: NoteRef,
        to: NoteRef,
    },
    /// Put an arpeggio sign before the chord of a note, or a bracket.
    InsertArpeggio {
        note: NoteRef,
        bracket: bool,
    },
    /// Delete a slur, or a set of ties, also what there is of it in another system.
    RemoveSlur {
        link: Link,
    },
    /// Delete anything of the kinds above.
    RemoveText {
        link: Link,
    },
    /// Delete a dynamic mark or hairpin.
    RemoveDynamic {
        link: Link,
    },
    /// Delete one of a note's modifiers.
    RemoveModifier {
        note: NoteRef,
        index: usize,
    },
    /// Delete a clef, signature or bar. A clef or signature goes from the staves
    /// given, the first and last of a range; a bar goes from all.
    RemoveSign {
        link: Link,
        staves: (i8, i8),
    },
    /// Remove a note or rest. If it is the only one in its sync, that goes too.
    RemoveNote {
        note: NoteRef,
    },
}

/// Why an edit could not be applied. The score is left unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// Notes can't be put on tablature that shows those of another staff.
    Follows,
    /// On tablature, a string doesn't have that note or fret.
    NoFret,
    /// There is another note of the chord on that string.
    StringTaken,
    /// The link is not a Sync object.
    NotASync(Link),
    /// The sync has no note at that index.
    NoSuchNote(NoteRef),
    /// There is no measure at that place in the object list.
    NotInMeasure(Link),
    /// A rest has no pitch.
    IsRest,
    /// A key signature can't go up or down a diminished second.
    KeyByDiminishedSecond,
    /// Double sharps can't go up an augmented unison.
    CantSharpen,
    /// A MIDI note number would be out of range.
    PitchRange,
    /// Only all of a tuplet can be halved or doubled.
    PartOfTuplet,
    /// A duration can't be halved.
    ShortestAlready,
    /// A duration can't be doubled.
    LongestAlready,
    /// Too many notes for one octave sign.
    OttavaTooLong,
    /// The voice has a note or rest in this sync already, so a rest cannot go there.
    VoiceHasNote(i8),
    /// The voice has a rest in this sync, so nothing else can go there.
    VoiceHasRest(i8),
    /// The voice has something in this sync on another staff.
    VoiceOnStaff { voice: i8, staffn: i8 },
    /// A beam would be on staves that aren't next to each other.
    BeamStaves,
    /// This object, attached to the note, stands in the way.
    Attached(Link),
    /// There is nothing at that place for a slur to end at.
    NoSlurEnd,
    /// A slur would start and end at the same note.
    SlurToSelf,
    /// A tie or slur there would overlap another.
    SlurOverlaps,
    /// Only a tie could go there, and the notes don't match.
    NoSlurHere,
    /// The slur would go to a staff that isn't next to its first note's.
    CrossStaff,
    /// A barline would divide a tuplet on this staff.
    TupletAcross(i8),
    /// A hairpin would start in another measure than the note it is attached to.
    HairpinStart,
    /// These notes can't be a tuplet: they are fewer than two, in several measures, not
    /// all there is between the first and the last, or in a tuplet already.
    NoTuplet,
    /// The numbers of a tuplet would be over 255.
    TupletTooBig,
    /// None of the notes can be beamed together.
    NothingToBeam,
    /// A Nightingale file can't hold this character.
    NotMacRoman(char),
    /// Text can be 255 characters long at most.
    TooLong,
    /// This voice of the clipboard would be where there is something already.
    MergeConflict(i8),
    /// The command for systems or pages can't do this.
    CantEditSystem(systems::CantEditSystem),
    /// The score is from an old version of Nightingale, whose settings are not known.
    OldHeader,
    /// There is no such page, or nothing on it.
    NoSuchPlace,
    /// There is nothing to copy but things attached to what would not be.
    NothingToCopy,
    /// There is no insertion point to paste at.
    NoInsertionPoint,
    /// The clipboard has more staves than there are from the insertion point down.
    StavesDontFit { clip: i8, below: i8 },
    /// The clipboard has more staves than the score.
    TooManyStaves { clip: i8, score: i8 },
    /// Notes would be pasted in the middle of a tuplet of this voice.
    InTuplet(i8),
    /// A beam, slur or tuplet would go from one part to another.
    CrossPart,
    /// Slurs or ties would be inside others.
    NestedSlurs,
    /// The score can't be laid out that way.
    CantReformat(reformat::CantReformat),
    /// A system would have to be stretched to this percentage of normal spacing.
    CantJustify(i32),
    /// There is no key signature on this staff to cancel.
    NoKeyToCancel(i8),
}

/// An editing session over one score, with undo and redo.
#[derive(Debug, Clone)]
pub struct EditSession {
    score: InterpretedScore,
    undo: Vec<InterpretedScore>,
    redo: Vec<InterpretedScore>,
}

impl EditSession {
    pub fn new(mut score: InterpretedScore) -> Self {
        // In some files the links between pages, systems and measures are out of date.
        reformat::fix_structure(&mut score);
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

    /// Apply one operation. Returns the note entered or changed, or `None` if it
    /// was removed. On error the score and the undo history are unchanged.
    pub fn apply(&mut self, op: EditOp) -> Result<Option<NoteRef>, EditError> {
        self.change(|score| apply_to(score, op))
    }

    /// Make any change to the score, as one step for undo.
    fn change<T>(
        &mut self,
        change: impl FnOnce(&mut InterpretedScore) -> Result<T, EditError>,
    ) -> Result<T, EditError> {
        let mut score = self.score.clone();
        let result = change(&mut score)?;
        if crate::follow::has_strays(&score) {
            return Err(EditError::Follows);
        }
        harmonics::settle(&self.score, &mut score);
        tab::keep_brackets(&self.score, &mut score);
        tab::keep_slides(&self.score, &mut score);
        // The raw heap bytes from the file no longer match the objects. Without
        // them the writer rebuilds the heaps.
        score.heaps_raw = None;
        self.undo.push(std::mem::replace(&mut self.score, score));
        self.redo.clear();
        Ok(result)
    }

    /// Change something that isn't undone, such as the table of voices.
    fn change_quietly<T>(&mut self, change: impl FnOnce(&mut InterpretedScore) -> T) -> T {
        change(&mut self.score)
    }

    /// Undo the last change. Returns `false` if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.score, previous));
        true
    }

    /// Redo the last undone change. Returns `false` if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.score, next));
        true
    }
}

/// A whole rest that is alone in its voice is for the whole measure, so it goes to the first sync
/// wherever it is put. In OG it can be at another, and the measure is then too long (its issue 126).
fn whole_rest_first(score: &InterpretedScore, op: EditOp) -> EditOp {
    let (at, note) = match op {
        EditOp::InsertSync { before, note } => {
            (score.get(before).map_or(NILINK, |o| o.header.left), note)
        }
        EditOp::AddNoteToSync { sync, note } => (sync, note),
        op => return op,
    };
    if !note.rest || note.l_dur != WHOLE_L_DUR {
        return op;
    }
    let Some(measure) = crate::time_stamps::measure_of(score, at) else {
        return op;
    };
    let end = end_meas_search(score, measure);
    let all = std::iter::successors(score.get(measure), |o| score.get(o.header.right));
    let all = all.take_while(|o| o.index != end);
    let syncs = all.filter(|o| matches!(o.data, ObjData::Sync(_)));
    let syncs: Vec<Link> = syncs.map(|o| o.index).collect();
    let is_there = |s: &Link| !spans::voice_notes(score, *s, note.voice).is_empty();
    match syncs.first() {
        Some(&sync) if !syncs.iter().any(is_there) => EditOp::AddNoteToSync { sync, note },
        _ => op,
    }
}

fn apply_to(score: &mut InterpretedScore, op: EditOp) -> Result<Option<NoteRef>, EditError> {
    match whole_rest_first(score, op) {
        EditOp::InsertSync { before, note } => insert_sync(score, before, &note).map(Some),
        EditOp::AddNoteToSync { sync, note } => add_note_to_sync(score, sync, note).map(Some),
        EditOp::InsertGrace { before, note } => grace::insert(score, before, &note).map(Some),
        EditOp::AddToGrace { sync, note } => grace::add(score, sync, note).map(Some),
        EditOp::SetNotePitch {
            note,
            half_ln,
            accident,
        } if grace::is_grace(score, note.sync) => {
            grace::move_to(score, note, half_ln, accident).map(|_| Some(note))
        }
        EditOp::RemoveNote { note } if grace::is_grace(score, note.sync) => {
            grace::remove(score, note).map(|_| None)
        }
        EditOp::SetNotePitch {
            note,
            half_ln,
            accident,
        } => set_note_pitch(score, note, half_ln, accident).map(|_| Some(note)),
        EditOp::SetNoteDuration { note, l_dur, ndots } => {
            set_note_duration(score, note, l_dur, ndots).map(|_| Some(note))
        }
        EditOp::AddSlur { note, to, letter } => {
            let voice = note_at(score, note)?.voice;
            let to = to.or_else(|| slurs::next_in_voice(score, note.sync, voice));
            let to = to.ok_or(EditError::NoSlurEnd)?;
            match letter {
                Some(letter) => slurs::letter_slur(score, note, to, letter)?,
                None => slurs::add_slur(score, note, to)?,
            }
            Ok(Some(note))
        }
        EditOp::RemoveNote { note } => remove_note(score, note).map(|_| None),
        EditOp::InsertDynamic {
            sync,
            staffn,
            kind,
            x,
            half_ln,
            end,
        } => marks::insert_dynamic(score, sync, staffn, kind, x, half_ln, end).map(|_| None),
        EditOp::AddModifier {
            note,
            code,
            q_level,
        } => marks::add_modifier(score, note, code, q_level).map(|_| Some(note)),
        EditOp::RemoveAll(all) => remove_all(score, all).map(|_| None),
        EditOp::Beam(notes) => {
            let mut any = false;
            for (voice, syncs) in by_voice(score, &notes)? {
                any |= !spans::beam_notes(score, &syncs, voice)?.is_empty();
            }
            for (voice, syncs) in grace_by_voice(score, &notes) {
                any |= grace::beam(score, &syncs, voice);
            }
            any.then_some(None).ok_or(EditError::NothingToBeam)
        }
        EditOp::Tuple(notes) => {
            for (voice, syncs) in by_voice(score, &notes)? {
                tuplets::make(score, &syncs, voice)?;
            }
            Ok(None)
        }
        EditOp::Untuple(notes) => {
            for (voice, syncs) in by_voice(score, &notes)? {
                let has_any = |o: &&InterpretedObject| match &o.data {
                    ObjData::Tuplet(t) if t.voice == voice => {
                        let inside = spans::members(score, o.index);
                        inside.iter().any(|s| syncs.contains(s))
                    }
                    _ => false,
                };
                let mut found: Vec<Link> = score.walk().filter(has_any).map(|o| o.index).collect();
                // Only the one inside another if all are in that
                let inner = found.iter().find(|t| {
                    let inside = spans::members(score, **t);
                    tuplets::around(score, **t).is_some()
                        && syncs.iter().all(|s| inside.contains(s))
                });
                if let Some(&inner) = inner {
                    found = vec![inner];
                }
                for tuplet in found {
                    tuplets::unmake(score, tuplet)?;
                }
            }
            Ok(None)
        }
        EditOp::Unbeam(notes) => {
            for (voice, syncs) in by_voice(score, &notes)? {
                spans::unbeam_notes(score, &syncs, voice)?;
            }
            for (voice, syncs) in grace_by_voice(score, &notes) {
                grace::unbeam(score, &syncs, voice);
            }
            Ok(None)
        }
        EditOp::InsertText { place, text } => texts::insert_text(score, place, &text).map(|_| None),
        EditOp::InsertTempo {
            at,
            staffn,
            half_ln,
            tempo,
        } => texts::insert_tempo(score, at, staffn, half_ln, &tempo).map(|_| None),
        EditOp::InsertEnding(ending) => texts::insert_ending(score, ending).map(|_| None),
        EditOp::InsertLine { from, to } => {
            texts::insert_line(score, from, to, Default::default()).map(|_| None)
        }
        EditOp::InsertArpeggio { note, bracket } => {
            let how = match bracket {
                true => crate::obj_types::ArpeggioType::NonArp,
                false => crate::obj_types::ArpeggioType::Arp,
            };
            texts::insert_arpeggio(score, note, how).map(|_| Some(note))
        }
        EditOp::RemoveSlur { link } => {
            attached::remove_whole_slur(score, link);
            Ok(None)
        }
        EditOp::RemoveText { link } => {
            texts::remove(score, link);
            Ok(None)
        }
        EditOp::RemoveDynamic { link } => {
            marks::remove_dynamic(score, link);
            Ok(None)
        }
        EditOp::RemoveModifier { note, index } => {
            marks::remove_modifier(score, note, index).map(|_| None)
        }
        EditOp::RemoveSign { link, staves } => match score.get(link).map(|o| &o.data) {
            Some(ObjData::Measure(_)) => barlines::remove_barline(score, link).map(|_| None),
            Some(ObjData::PsMeas(_) | ObjData::RptEnd(_)) => {
                barlines::remove_bar(score, link).map(|_| None)
            }
            _ => {
                let on: Vec<i8> = (staves.0..=staves.1).collect();
                signs::remove(score, link, &on).map(|_| None)
            }
        },
        EditOp::InsertClef {
            place,
            staffn,
            clef,
        } => signs::insert_clef(score, place, staffn, clef).map(|_| None),
        EditOp::InsertKeySig {
            place,
            staffn,
            sharps,
        } => signs::insert_key_sig(score, place, staffn, sharps).map(|_| None),
        EditOp::InsertTimeSig {
            place,
            staffn,
            kind,
            numerator,
            denominator,
        } => {
            signs::insert_time_sig(score, place, staffn, kind, numerator, denominator).map(|_| None)
        }
        EditOp::InsertBarline { before, kind } => {
            barlines::insert_barline(score, before, kind).map(|_| None)
        }
        EditOp::InsertPseudoBarline { before, kind } => {
            barlines::insert_pseudo_barline(score, before, kind).map(|_| None)
        }
        EditOp::InsertRepeat { before, kind } => {
            barlines::insert_repeat(score, before, kind).map(|_| None)
        }
    }
}

/// Notes key (`first_sub_obj`) of a Sync.
fn sync_key(score: &InterpretedScore, sync: Link) -> Result<Link, EditError> {
    match score.get(sync) {
        Some(o) if matches!(o.data, ObjData::Sync(_)) => Ok(o.header.first_sub_obj),
        _ => Err(EditError::NotASync(sync)),
    }
}

pub(crate) fn note_at(score: &InterpretedScore, note: NoteRef) -> Result<&ANote, EditError> {
    score
        .notes
        .get(&sync_key(score, note.sync)?)
        .and_then(|v| v.get(note.index))
        .ok_or(EditError::NoSuchNote(note))
}

/// `FindInsertPt`: symbols attached to the object at `link` come just before it,
/// so a new object goes before those.
fn find_insert_pt(score: &InterpretedScore, link: Link) -> Link {
    let mut at = link;
    while let Some(left) = score.get(at).and_then(|o| score.get(o.header.left)) {
        let attached = match &left.data {
            // The first half of a cross-system slur ends at the System object.
            ObjData::Slur(s) => {
                let last = score.get(s.last_sync_l).map(|o| &o.data);
                !matches!(last, Some(ObjData::System(_)))
            }
            ObjData::BeamSet(_)
            | ObjData::Connect(_)
            | ObjData::Dynamic(_)
            | ObjData::Graphic(_)
            | ObjData::Ottava(_)
            | ObjData::Tuplet(_)
            | ObjData::Tempo(_)
            | ObjData::Ending(_) => true,
            _ => false,
        };
        if !attached {
            break;
        }
        at = left.index;
    }
    at
}

/// The voices of some notes, and the syncs they are at. Grace notes are left out.
fn by_voice(
    score: &InterpretedScore,
    notes: &[NoteRef],
) -> Result<std::collections::BTreeMap<i8, Vec<Link>>, EditError> {
    let mut found = std::collections::BTreeMap::<i8, Vec<Link>>::new();
    for &at in notes.iter().filter(|n| !grace::is_grace(score, n.sync)) {
        let syncs = found.entry(note_at(score, at)?.voice).or_default();
        if !syncs.contains(&at.sync) {
            syncs.push(at.sync);
        }
    }
    for syncs in found.values_mut() {
        let wanted = std::mem::take(syncs);
        let all = score.walk().map(|o| o.index);
        syncs.extend(all.filter(|l| wanted.contains(l)));
    }
    Ok(found)
}

/// The voices of the grace notes among some notes, and the syncs they are at
fn grace_by_voice(
    score: &InterpretedScore,
    notes: &[NoteRef],
) -> std::collections::BTreeMap<i8, Vec<Link>> {
    let mut found = std::collections::BTreeMap::<i8, Vec<Link>>::new();
    for &at in notes.iter().filter(|n| grace::is_grace(score, n.sync)) {
        if let Some(note) = place::notes_of(score, at.sync).get(at.index) {
            found.entry(note.voice).or_default().push(at.sync);
        }
    }
    found
}

/// Take away a tuplet, an octave sign or a beam, and leave its notes.
fn remove_span(score: &mut InterpretedScore, link: Link) -> Result<(), EditError> {
    let syncs = spans::members(score, link);
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Tuplet(_)) => {
            spans::remove_tuplet(score, link, true);
            if let Some(&first) = syncs.first() {
                finish(score, first);
            }
        }
        Some(ObjData::Ottava(_)) => {
            let syncs = ottavas::remove(score, link)?;
            for measure in ottavas::measures_of(score, &syncs) {
                respace_measure(score, measure);
            }
        }
        Some(ObjData::BeamSet(b)) if b.grace != 0 => {
            let voice = b.voice;
            let beams = grace::grace_beams(score, voice);
            for beam in beams.into_iter().filter(|b| b.0 == link) {
                grace::remove_beam(score, beam, voice);
            }
        }
        Some(ObjData::BeamSet(b)) => {
            let voice = b.voice;
            spans::unbeam_notes(score, &syncs, voice)?;
        }
        _ => {}
    }
    Ok(())
}

/// `DeleteSelection`: first what is attached to notes, then notes and signs, and bars
/// last, since taking those away joins measures.
fn remove_all(score: &mut InterpretedScore, mut all: Vec<Selected>) -> Result<(), EditError> {
    let order: std::collections::HashMap<Link, usize> = score
        .walk()
        .enumerate()
        .map(|(i, o)| (o.index, i))
        .collect();
    let is_bar = |link: Link| score.get(link).is_some_and(|o| place::is_bar(&o.data));
    // From the end of the score, and the end of each chord, so places stay right.
    all.sort_by_key(|what| {
        let (step, link, index) = match *what {
            Selected::Mark(MarkRef::Modifier(n, i)) => (0, n.sync, (n.index, i)),
            Selected::Mark(MarkRef::Dynamic(l) | MarkRef::Text(l)) => (1, l, (0, 0)),
            Selected::Mark(MarkRef::Slur(l, i)) => (1, l, (i, 0)),
            Selected::Mark(MarkRef::Span(l) | MarkRef::Space(l)) => (0, l, (0, 0)),
            Selected::Note(n) => (2, n.sync, (n.index, 0)),
            Selected::Sign(s) if is_bar(s.link) => (4, s.link, (0, 0)),
            Selected::Sign(s) => (3, s.link, (s.staves.0 as usize, 0)),
        };
        let place = order.get(&link).copied().unwrap_or(0);
        (step, std::cmp::Reverse((place, index)))
    });
    for what in all {
        let op = match what {
            Selected::Note(note) => EditOp::RemoveNote { note },
            Selected::Sign(SignRef { link, staves }) => EditOp::RemoveSign { link, staves },
            Selected::Mark(MarkRef::Dynamic(link)) => EditOp::RemoveDynamic { link },
            Selected::Mark(MarkRef::Modifier(note, index)) => {
                EditOp::RemoveModifier { note, index }
            }
            Selected::Mark(MarkRef::Text(link)) => EditOp::RemoveText { link },
            Selected::Mark(MarkRef::Slur(link, _)) => EditOp::RemoveSlur { link },
            Selected::Mark(MarkRef::Span(link)) => {
                remove_span(score, link)?;
                continue;
            }
            Selected::Mark(MarkRef::Space(link)) => {
                let measure = measure_of(score, link);
                attached::remove_from_sign(score, link, &[], true);
                unlink(score, link);
                if let Some(measure) = measure {
                    respace_measure(score, measure);
                }
                continue;
            }
        };
        apply_to(score, op)?;
    }
    Ok(())
}

/// The "Fix" calls at the end of OG `AddNote`, in the same order.
fn finish(score: &mut InterpretedScore, at: Link) {
    notes::fix_whole_rests(score, at);
    fix_time_stamps(score, at);
    if let Some(measure) = measure_of(score, at) {
        respace_measure(score, measure);
    }
}

/// `finish`, after making again a beam that was removed because `changed`, a sync
/// in it, is different. `at` is any object in the measure.
fn finish_with_beam(
    score: &mut InterpretedScore,
    at: Link,
    changed: Link,
    removed: Option<spans::RemovedBeam>,
) -> Result<(), EditError> {
    let beams = match &removed {
        Some(old) => spans::beam_again(score, old, changed)?,
        None => Vec::new(),
    };
    finish(score, at);
    for beam in beams {
        spans::slant_beam(score, beam, None);
    }
    Ok(())
}

/// The beam a note is in. Some old files have notes that are said to be beamed, but aren't.
fn beam_of(score: &InterpretedScore, at: NoteRef, note: &ANote) -> Option<Link> {
    let around = spans::spans_at(score, at.sync, note.voice, note.header.staffn, true);
    around.beam.filter(|_| note.beamed)
}

/// `InsertNode`: put a new object before `before`, with `n_entries` subobjects
/// under `key`.
pub(crate) fn insert_object(
    score: &mut InterpretedScore,
    before: Link,
    obj_type: u8,
    key: Link,
    n_entries: usize,
    data: impl FnOnce(ObjectHeader) -> ObjData,
) -> Link {
    let left = score.get(before).map_or(NILINK, |o| o.header.left);
    let link = score.objects.iter().map(|o| o.index).max().unwrap_or(0) + 1;
    let header = ObjectHeader {
        right: before,
        left,
        first_sub_obj: key,
        xd: 0,
        yd: 0,
        obj_type: obj_type as i8,
        selected: false,
        visible: true,
        soft: false,
        valid: false,
        tweaked: false,
        spare_flag: false,
        ohdr_filler1: 0,
        obj_rect: Default::default(),
        rel_size: 0,
        ohdr_filler2: 0,
        n_entries: n_entries as u8,
    };
    score.objects.push(InterpretedObject {
        index: link,
        header: header.clone(),
        data: data(header),
    });
    if let Some(o) = score.get_mut(left) {
        o.header.right = link;
    }
    if let Some(o) = score.get_mut(before) {
        o.header.left = link;
    }
    link
}

/// Take an object out of the list. It keeps its slot, so other links stay valid,
/// and the writer leaves out objects that are not in the list.
pub(crate) fn unlink(score: &mut InterpretedScore, link: Link) {
    let Some((left, right)) = score.get(link).map(|o| (o.header.left, o.header.right)) else {
        return;
    };
    if let Some(o) = score.get_mut(left) {
        o.header.right = right;
    }
    if let Some(o) = score.get_mut(right) {
        o.header.left = left;
    }
}

fn insert_sync(
    score: &mut InterpretedScore,
    before: Link,
    new: &NewNote,
) -> Result<NoteRef, EditError> {
    let before = find_insert_pt(score, before);
    let left = score.get(before).map_or(NILINK, |o| o.header.left);
    // The place must be in a measure: nothing but its contents since the barline.
    let measure = measure_of(score, left).ok_or(EditError::NotInMeasure(before))?;
    if end_meas_search(score, measure) != before && measure_of(score, before) != Some(measure) {
        return Err(EditError::NotInMeasure(before));
    }
    let around = spans::spans_at(score, before, new.voice, new.staffn, false);

    let key = score.notes.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, before, SYNC_TYPE, key, 1, |header| {
        ObjData::Sync(Sync {
            header,
            time_stamp: 0,
        })
    });
    if let Some(ottava) = around.ottava {
        spans::add_to_ottava(score, ottava, link);
    }
    let mut note = notes::setup_note(score, link, new);
    note.in_ottava = around.ottava.is_some() && !new.rest;
    score.notes.insert(key, vec![note]);
    if let Some(tuplet) = around.tuplet {
        spans::remove_tuplets(score, tuplet, true);
    }
    let removed = around.beam.and_then(|b| spans::remove_beam(score, b));
    barlines::note_entered(score, link);
    finish_with_beam(score, link, link, removed)?;
    Ok(NoteRef {
        sync: link,
        index: 0,
    })
}

fn add_note_to_sync(
    score: &mut InterpretedScore,
    sync: Link,
    mut new: NewNote,
) -> Result<NoteRef, EditError> {
    let key = sync_key(score, sync)?;
    let around = spans::spans_at(score, sync, new.voice, new.staffn, true);
    let existing = score.notes.get(&key).map_or(&[][..], |v| &v[..]);
    let chord = existing.iter().find(|n| n.voice == new.voice).cloned();
    if let Some(n) = &chord {
        // AddNoteCheck
        if n.header.staffn != new.staffn {
            return Err(EditError::VoiceOnStaff {
                voice: n.voice,
                staffn: n.header.staffn,
            });
        }
        if new.rest {
            return Err(EditError::VoiceHasNote(n.voice));
        }
        if n.rest {
            return Err(EditError::VoiceHasRest(n.voice));
        }
        // Use the chord's values for duration.
        new.l_dur = n.header.sub_type;
        new.ndots = n.ndots;
    }

    if let Some(ottava) = around.ottava {
        spans::add_to_ottava(score, ottava, sync);
    }
    let mut note = notes::setup_note(score, sync, &new);
    note.in_ottava = around.ottava.is_some() && !new.rest;
    if let Some(n) = &chord {
        // Not the main note, so no stem until FixSyncForChord decides.
        note.ystem = note.yd;
        note.xd = n.xd;
        note.in_tuplet = n.in_tuplet;
        note.play_dur = n.play_dur;
    } else if let Some(tuplet) = around.tuplet {
        spans::remove_tuplets(score, tuplet, true);
    }
    let list = score.notes.entry(key).or_default();
    list.push(note);
    let index = list.len() - 1;
    set_n_entries(score, sync, index + 1);
    if chord.is_some() {
        notes::fix_sync_voice(score, sync, new.voice);
    }
    let removed = around.beam.and_then(|b| spans::remove_beam(score, b));
    finish_with_beam(score, sync, sync, removed)?;
    Ok(NoteRef { sync, index })
}

pub(crate) fn set_n_entries(score: &mut InterpretedScore, sync: Link, n: usize) {
    if let Some(o) = score.get_mut(sync) {
        o.header.n_entries = n as u8;
    }
}

fn set_note_pitch(
    score: &mut InterpretedScore,
    at: NoteRef,
    half_ln: i16,
    accident: u8,
) -> Result<(), EditError> {
    let note = note_at(score, at)?;
    if note.rest {
        return Err(EditError::IsRest);
    }
    let key = sync_key(score, at.sync)?;
    let beam = beam_of(score, at, note);
    // SetForNewPitch: a tied note that moves is no longer tied.
    if note.tied_l || note.tied_r {
        let voice = note.voice;
        attached::remove_slurs(score, at.sync, voice, true, false);
    }
    let mut note = note_at(score, at)?.clone();

    // As in SetNoteFields: undo the effect of the accidental at the old place,
    // then apply it at the new one.
    let (staffn, old_pos) = (note.header.staffn, qd2half_ln(note.yqpit));
    del_note_fix_accs(score, at.sync, staffn, old_pos, note.accident);
    notes::set_pitch(score, at.sync, &mut note, half_ln, accident);
    let down = qd2half_ln(note.yqpit) - old_pos;
    if note.first_mod != NILINK && down != 0 {
        signs::move_mods(score, note.first_mod, down);
    }
    let role = beam.and_then(|b| spans::role_for_moved(score, b));
    let removed = beam.and_then(|b| spans::remove_beam(score, b));
    note.beamed = false;
    let (voice, in_chord) = (note.voice, note.in_chord);
    if let Some(slot) = score.notes.get_mut(&key).and_then(|v| v.get_mut(at.index)) {
        if in_chord {
            note.ystem = note.yd;
        }
        *slot = note;
    }
    notes::fix_sync_voice(score, at.sync, voice);
    // Rebeam
    if let Some(old) = removed {
        for beam in spans::beam_again(score, &old, at.sync)? {
            spans::slant_beam(score, beam, role);
        }
    }
    Ok(())
}

fn set_note_duration(
    score: &mut InterpretedScore,
    at: NoteRef,
    l_dur: i8,
    ndots: u8,
) -> Result<(), EditError> {
    let note = note_at(score, at)?.clone();
    let (voice, staffn) = (note.voice, note.header.staffn);
    let only_dots = note.header.sub_type == l_dur;
    // Dots don't change a beam.
    let beam = if only_dots {
        None
    } else {
        beam_of(score, at, &note)
    };
    let key = sync_key(score, at.sync)?;
    let play_dur = notes::calc_play_dur(score, at.sync, staffn, l_dur, ndots);
    for note in score.notes.get_mut(&key).into_iter().flatten() {
        if note.voice == voice {
            note.header.sub_type = l_dur;
            note.ndots = ndots;
            note.play_dur = play_dur;
            note.x_move_dots = notes::x_move_dots(l_dur);
        }
    }
    let removed = beam.and_then(|b| spans::remove_beam(score, b));
    if !only_dots {
        notes::fix_sync_voice(score, at.sync, voice);
    }
    finish_with_beam(score, at.sync, at.sync, removed)?;
    Ok(())
}

fn remove_note(score: &mut InterpretedScore, at: NoteRef) -> Result<(), EditError> {
    let note = note_at(score, at)?.clone();
    let key = sync_key(score, at.sync)?;
    let (voice, staffn) = (note.voice, note.header.staffn);
    let beam = beam_of(score, at, &note);
    let is_last = score.notes.get(&key).map_or(0, |v| v.len()) == 1;
    if let Some(repeat) = is_last.then(|| repeat_at(score, at.sync)).flatten() {
        return Err(EditError::Attached(repeat));
    }

    let around = spans::spans_at(score, at.sync, voice, staffn, true);
    let others = score.notes.get(&key).into_iter().flatten().enumerate();
    let mut others = others.filter(|(i, _)| *i != at.index).map(|(_, n)| n);
    let (voice_stays, staff_stays) = others.by_ref().fold((false, false), |(v, s), n| {
        (v || n.voice == voice, s || n.header.staffn == staffn)
    });

    if !note.rest {
        let pos = qd2half_ln(note.yqpit);
        del_note_fix_accs(score, at.sync, staffn, pos, note.accident);
    }
    if let Some(tuplet) = around.tuplet.filter(|_| note.in_tuplet && !voice_stays) {
        spans::remove_tuplets(score, tuplet, false);
    }
    if let Some(ottava) = around.ottava.filter(|_| !staff_stays) {
        spans::remove_from_ottava(score, ottava, at.sync);
    }
    let ties = note.tied_l || note.tied_r;
    let slurs = note.slurred_l || note.slurred_r || !voice_stays;
    attached::remove_slurs(score, at.sync, voice, ties, slurs);
    let left_here = attached::Left {
        voice: voice_stays,
        staff: staff_stays,
        sync: !is_last,
    };
    attached::remove_others(score, at.sync, voice, staffn, left_here);
    let removed = beam.and_then(|b| spans::remove_beam(score, b));
    if is_last {
        let left = score.get(at.sync).map_or(NILINK, |o| o.header.left);
        unlink(score, at.sync);
        score.notes.remove(&key);
        finish_with_beam(score, left, at.sync, removed)?;
    } else {
        if let Some(list) = score.notes.get_mut(&key) {
            list.remove(at.index);
            let n = list.len();
            set_n_entries(score, at.sync, n);
        }
        notes::fix_sync_voice(score, at.sync, voice);
        finish_with_beam(score, at.sync, at.sync, removed)?;
    }
    Ok(())
}

/// A repeat ending attached to `link`. OG has no rule for these.
fn repeat_at(score: &InterpretedScore, link: Link) -> Option<Link> {
    let mut objects = score.walk();
    let found = objects.find(|o| matches!(&o.data, ObjData::RptEnd(r) if r.first_obj == link));
    found.map(|o| o.index)
}

#[cfg(test)]
mod tab_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod beaming_tests;
#[cfg(test)]
mod change_tests;
#[cfg(test)]
mod chord_frame_tests;
#[cfg(test)]
mod clipboard_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod cross_beam_tests;
#[cfg(test)]
mod drag_tests;
#[cfg(test)]
mod durations_tests;
#[cfg(test)]
mod follow_tests;
#[cfg(test)]
mod mark_tests;
#[cfg(test)]
mod master_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod monkey_tests;
#[cfg(test)]
mod n106_tests;
#[cfg(test)]
mod note_command_tests;
#[cfg(test)]
mod notelist_tests;
#[cfg(test)]
mod ottavas_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod parts_tests;
#[cfg(test)]
mod pitches_tests;
#[cfg(test)]
pub(crate) mod record_tests;
#[cfg(test)]
mod reformat_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod sign_tests;
#[cfg(test)]
mod span_tests;
#[cfg(test)]
mod status_tests;
#[cfg(test)]
mod systems_tests;
#[cfg(test)]
mod text_tests;
#[cfg(test)]
mod tool_tests;
#[cfg(test)]
mod tuplet_tests;
#[cfg(test)]
mod version6_tests;
#[cfg(test)]
pub(crate) mod view_tests;
