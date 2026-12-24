//! Setting durations, and removing gaps in the rhythm.
//!
//! Port of `NMSetDuration`, `SetSelNoteDur`, `SetDoubleHalveSelNoteDur`, `SetPDur` (OG
//! CFilesBoth/RhythmDur.cp) and `CompactVoices`, `SetDurCptV` (CFilesEditor/CompactVoices.cp).
//!
//! OG builds the syncs of a measure anew to remove gaps; here, only those that change are moved
//! (`tuplets::retime`), with what is attached to them.

use super::beaming::flip_stem;
use super::notes::{fix_sync_voice, x_move_dots};
use super::spans::{self, main_note, members, voice_notes};
use super::tuplets::{retime, voice_times, SAME_TIME};
use super::{grace, EditError};
use crate::basic_types::Link;
use crate::defs::{BREVE_L_DUR, HALF_L_DUR, WHOLEMR_L_DUR};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::time_stamps::{calc_note_l_dur, measure_of, object_times};
use std::collections::BTreeMap;

/// `ONE28TH_L_DUR`: OG halves nothing to this.
const ONE28TH_L_DUR: i8 = 9;

/// The syncs with notes or rests to change, by voice and in order. That is always all of a
/// chord.
pub type ByVoice = BTreeMap<i8, Vec<Link>>;

/// What to do to the written durations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewDuration {
    Halve,
    Double,
    /// A duration code and the number of dots
    To(i8, u8),
}

/// `SetDurDialog`'s choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetDuration {
    pub written: Option<NewDuration>,
    /// Remove the gaps that shorter durations leave.
    pub compact: bool,
    /// The percentage of its written duration that a note is to be played.
    pub played: Option<i32>,
}

/// Whether any of the notes is in a tuplet, and whether any tuplet is there only in part.
fn tuplets_there(score: &InterpretedScore, voices: &ByVoice) -> (bool, bool) {
    let (mut any, mut part) = (false, false);
    for obj in score.walk() {
        let ObjData::Tuplet(t) = &obj.data else {
            continue;
        };
        let Some(syncs) = voices.get(&t.voice) else {
            continue;
        };
        let inside = members(score, obj.index);
        let n = inside.iter().filter(|s| syncs.contains(s)).count();
        any |= n > 0;
        part |= n > 0 && n < inside.len();
    }
    (any, part)
}

/// `NMSetDuration`. Notes have to be taken out of their beams for this. Returns where the
/// notes are afterwards.
pub fn set(
    score: &mut InterpretedScore,
    mut voices: ByVoice,
    how: &SetDuration,
) -> Result<ByVoice, EditError> {
    if let Some(new) = how.written {
        let (any, part) = tuplets_there(score, &voices);
        match new {
            NewDuration::To(..) if any => return Err(EditError::DurationInTuplet),
            NewDuration::Halve | NewDuration::Double if part => {
                return Err(EditError::PartOfTuplet)
            }
            _ => {}
        }
        for (&voice, syncs) in &voices {
            spans::unbeam_notes(score, syncs, voice)?;
            for &sync in syncs {
                set_written(score, sync, voice, new)?;
            }
        }
        if how.compact {
            for (&voice, syncs) in voices.iter_mut() {
                compact_among(score, syncs, voice);
            }
        }
        let mut measures = Vec::new();
        for &sync in voices.values().flatten() {
            let measure = measure_of(score, sync);
            if !measures.contains(&measure) {
                measures.push(measure);
                super::finish(score, sync);
            }
        }
    }
    if let Some(percent) = how.played {
        for (&voice, syncs) in &voices {
            for &sync in syncs {
                set_played(score, sync, voice, percent);
            }
        }
    }
    Ok(voices)
}

/// `SetNRCDur`, or `SetSyncNoteDur` for a voice.
fn set_written(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
    new: NewDuration,
) -> Result<(), EditError> {
    let Some(old) = main_note(score, sync, voice).cloned() else {
        return Ok(());
    };
    let now = old.header.sub_type;
    let (l_dur, dots) = match new {
        NewDuration::To(l_dur, dots) => (l_dur, dots),
        // Whole-measure and multibar rests stay.
        _ if now <= WHOLEMR_L_DUR => return Ok(()),
        NewDuration::Halve if now + 1 >= ONE28TH_L_DUR => return Err(EditError::ShortestAlready),
        NewDuration::Double if now <= BREVE_L_DUR => return Err(EditError::LongestAlready),
        NewDuration::Halve => (now + 1, old.ndots),
        NewDuration::Double => (now - 1, old.ndots),
    };
    spans::for_voice(score, sync, voice, |n| {
        n.header.sub_type = l_dur;
        n.ndots = dots;
        n.x_move_dots = x_move_dots(l_dur);
    });
    if l_dur >= HALF_L_DUR && !old.rest {
        // FixNCStem: the stem stays on its side.
        let had = old.ystem - old.yd;
        fix_sync_voice(score, sync, voice);
        let has = main_note(score, sync, voice).map_or(0, |n| n.ystem - n.yd);
        if had != 0 && (had > 0) != (has > 0) {
            flip_stem(score, sync, voice);
        }
    }
    Ok(())
}

/// `SetSyncPDur`, for a voice.
fn set_played(score: &mut InterpretedScore, sync: Link, voice: i8, percent: i32) {
    let written = main_note(score, sync, voice).map(|n| calc_note_l_dur(score, n, sync));
    if let Some(written) = written {
        let played = (percent * written / 100).clamp(0, i16::MAX as i32) as i16;
        spans::for_voice(score, sync, voice, |n| n.play_dur = played);
    }
}

/// `SetDurCptV`: remove the gaps between these syncs of a voice, in each measure. They are
/// replaced by the ones their notes are in afterwards.
fn compact_among(score: &mut InterpretedScore, syncs: &mut [Link], voice: i8) {
    let mut from = 0;
    while from < syncs.len() {
        let measure = measure_of(score, syncs[from]);
        let same = |l: &&Link| measure_of(score, **l) == measure;
        let to = from + syncs[from..].iter().take_while(same).count().max(1);
        if let Some(measure) = measure {
            let times = voice_times(score, measure, voice);
            let at = |l: Link| times.iter().position(|(s, _)| *s == l);
            if let (Some(i), Some(j)) = (at(syncs[from]), at(syncs[to - 1])) {
                let old: Vec<Link> = times[i..=j].iter().map(|t| t.0).collect();
                let start = times[i].1;
                let new = close_gaps(score, measure, voice, &times[i..=j], start);
                for sync in &mut syncs[from..to] {
                    if let Some(k) = old.iter().position(|o| o == sync) {
                        *sync = new[k];
                    }
                }
            }
        }
        from = to;
    }
}

/// Have each of these begin when the one before ends, if it begins later now, and the first at
/// `start`.
fn close_gaps(
    score: &mut InterpretedScore,
    measure: Link,
    voice: i8,
    times: &[(Link, i32)],
    start: i32,
) -> Vec<Link> {
    let mut end = start;
    let mut new_times = Vec::new();
    let mut later = 0;
    for &(sync, time) in times {
        // Once something moves earlier, what comes after moves as much.
        let time = time - later;
        let gap = if time > end + SAME_TIME {
            time - end
        } else {
            0
        };
        later += gap;
        let time = time - gap;
        new_times.push((sync, time));
        let note = main_note(score, sync, voice);
        end = time + note.map_or(0, |n| calc_note_l_dur(score, n, sync));
    }
    if later == 0 {
        return times.iter().map(|t| t.0).collect();
    }
    let (line, _) = object_times(score, measure);
    retime(score, measure, line, voice, &new_times)
}

/// `DoCompactVoices`: remove all gaps from voices in measures, also at the start. Returns
/// whether there were any.
pub fn remove_gaps(score: &mut InterpretedScore, voices: &ByVoice) -> bool {
    let mut any = false;
    for (&voice, syncs) in voices {
        let mut measures: Vec<Link> = Vec::new();
        for measure in syncs.iter().filter_map(|&s| measure_of(score, s)) {
            if measures.last() != Some(&measure) {
                measures.push(measure);
            }
        }
        // All measures from the first to the last
        let (Some(&first), Some(&last)) = (measures.first(), measures.last()) else {
            continue;
        };
        let all = score.walk().map(|o| o.index);
        let mut between = Vec::new();
        for link in all.skip_while(|&l| l != first) {
            if matches!(score.get(link).map(|o| &o.data), Some(ObjData::Measure(_))) {
                between.push(link);
            }
            if link == last {
                break;
            }
        }
        for measure in between {
            let times = voice_times(score, measure, voice);
            let Some(&(before, _)) = times.first() else {
                continue;
            };
            let old: Vec<(Link, i32)> = times.clone();
            let new = close_gaps(score, measure, voice, &times, 0);
            let after = voice_times(score, measure, voice);
            let moved = new != old.iter().map(|t| t.0).collect::<Vec<_>>()
                || after.iter().map(|t| t.1).ne(old.iter().map(|t| t.1));
            if moved {
                any = true;
                let at = new.first().copied().unwrap_or(before);
                super::finish(score, at);
            }
        }
    }
    any
}

/// The syncs with any of these notes, by voice and in order. Grace notes are left out.
pub fn by_voice(score: &InterpretedScore, notes: &[super::NoteRef]) -> ByVoice {
    let mut wanted = std::collections::HashMap::<Link, Vec<usize>>::new();
    for at in notes.iter().filter(|n| !grace::is_grace(score, n.sync)) {
        wanted.entry(at.sync).or_default().push(at.index);
    }
    let mut found = ByVoice::new();
    for obj in score.walk() {
        for &index in wanted.get(&obj.index).into_iter().flatten() {
            let notes = score.notes.get(&obj.header.first_sub_obj);
            let Some(note) = notes.and_then(|v| v.get(index)) else {
                continue;
            };
            let syncs = found.entry(note.voice).or_default();
            if syncs.last() != Some(&obj.index) {
                syncs.push(obj.index);
            }
        }
    }
    found
}

/// All notes that the voices have at these syncs.
pub fn notes_of(score: &InterpretedScore, voices: &ByVoice) -> Vec<super::NoteRef> {
    let mut found = Vec::new();
    for (&voice, syncs) in voices {
        for &sync in syncs {
            if voice_notes(score, sync, voice).is_empty() {
                continue;
            }
            let key = grace::key_of(score, sync);
            let notes = score.notes.get(&key).into_iter().flatten().enumerate();
            let ours = notes.filter(|(_, n)| n.voice == voice);
            found.extend(ours.map(|(index, _)| super::NoteRef { sync, index }));
        }
    }
    found
}
