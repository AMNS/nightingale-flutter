//! Double Selection and Paste Merge: putting copied notes at the same times as what is there.
//!
//! OG has two ways of doing this (CFilesEditor/Double.cp and Merge.cp). Here they are one:
//! notes go into the syncs that are at their times, or into new ones in between. Unlike OG,
//! Merge doesn't make chords in a voice that has something at those times already.

use super::clipboard::{
    crosses_parts, fix_cross_links, insert_some, map_voices, notes_mut, show_pitch, staves_down,
    Clip,
};
use super::notes::{fix_sync_voice, fix_whole_rests};
use super::{barlines, find_insert_pt, place, signs, spans, EditError, NoteRef};
use crate::accidentals::effective_acc;
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::ANote;
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::time_stamps::{
    calc_note_l_dur, end_meas_search, fix_time_stamps, measure_of, object_times,
};
use std::collections::{BTreeSet, HashMap};

/// Where each sync of the clipboard goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Into this one.
    In(Link),
    /// Into a new one before this object.
    Before(Link),
}

/// When something is: which measure, counting from the first, and at what time in it.
type Time = (usize, i32);

/// Times that differ by less than this are the same: those in tuplets are rounded.
const CLOSE: i32 = 3;

fn is_sync(score: &InterpretedScore, link: Link) -> bool {
    matches!(score.get(link).map(|o| &o.data), Some(ObjData::Sync(_)))
}

/// When a sync is in its measure, as last worked out. In the clipboard there may be only some
/// of the notes that would tell.
fn time_in_measure(score: &InterpretedScore, link: Link) -> i32 {
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Sync(s)) => s.time_stamp as i32,
        _ => 0,
    }
}

/// The measures from the one that holds `link` on. Barlines that only end a system don't
/// count.
fn measures_from(score: &InterpretedScore, link: Link) -> Vec<Link> {
    let first = measure_of(score, link);
    let all = score
        .walk()
        .skip_while(|o| Some(o.index) != first)
        .filter(|o| matches!(o.data, ObjData::Measure(_)));
    all.map(|o| o.index)
        .filter(|&m| Some(m) == first || !barlines::is_fake(score, m))
        .collect()
}

/// `MergeFromClip`: put the clipboard's notes, and what is attached to them, at the same
/// times from the object `before` on, with its top staff on `staffn`. Returns the first and
/// last of the notes' syncs.
pub fn merge(
    score: &mut InterpretedScore,
    clip: &Clip,
    before: Link,
    staffn: i8,
    pin: bool,
) -> Result<Vec<NoteRef>, EditError> {
    let before = signs::insert_point(score, before)?;
    let from = &clip.score;
    let syncs = clip.links.iter().copied();
    let syncs: Vec<Link> = syncs.filter(|&l| is_sync(from, l)).collect();
    let first = *syncs.first().ok_or(EditError::NothingToCopy)?;
    let down = staves_down(score, clip, staffn, pin)?;

    // The insertion point is at the time of the next note.
    let left = signs::left_of(score, before);
    let measure = measure_of(score, left).ok_or(EditError::NotInMeasure(before))?;
    let end = end_meas_search(score, measure);
    let mut next = before;
    while next != end && !is_sync(score, next) {
        next = signs::right_of(score, next);
    }
    let (times, length) = object_times(score, measure);
    let found = times.iter().find(|t| t.0 == next);
    let start = found.map_or(length, |t| t.1);

    let old = measures_from(from, first);
    let there = measures_from(score, left);
    let clip_start = time_in_measure(from, first);
    let mut places = HashMap::new();
    for &sync in &syncs {
        let measure = measure_of(from, sync);
        let number = old.iter().position(|&m| Some(m) == measure);
        let number = number.ok_or(EditError::MergeConflict(1))?;
        let time = time_in_measure(from, sync);
        let time = match number {
            0 => time - clip_start + start,
            _ => time,
        };
        let place = place_at(score, &there, (number, time), sync, from)?;
        places.insert(sync, (place, time));
    }
    put(score, clip, down, &places)
}

fn place_at(
    score: &InterpretedScore,
    measures: &[Link],
    (number, time): Time,
    sync: Link,
    from: &InterpretedScore,
) -> Result<Place, EditError> {
    let voice = place::notes_of(from, sync).first().map_or(1, |n| n.voice);
    let conflict = EditError::MergeConflict(voice);
    let &measure = measures.get(number).ok_or(conflict)?;
    let (times, _) = object_times(score, measure);
    let syncs = || times.iter().filter(|t| is_sync(score, t.0));
    if let Some(same) = syncs().find(|t| (t.1 - time).abs() < CLOSE) {
        return Ok(Place::In(same.0));
    }
    let later = syncs().find(|t| t.1 > time).map(|t| t.0);
    // Grace notes stay with the note after them.
    let mut at = later.unwrap_or(end_meas_search(score, measure));
    at = find_insert_pt(score, at);
    while later.is_some() {
        let left = signs::left_of(score, at);
        if !matches!(score.get(left).map(|o| &o.data), Some(ObjData::GrSync(_))) {
            break;
        }
        at = find_insert_pt(score, left);
    }
    Ok(Place::Before(at))
}

/// `Double`: put copies of what is in the clipboard, which is from this score as it is, on
/// another staff.
pub fn double(
    score: &mut InterpretedScore,
    clip: &Clip,
    down: i8,
) -> Result<Vec<NoteRef>, EditError> {
    let has_notes = |l: &&Link| !place::notes_of(&clip.score, **l).is_empty();
    let syncs = clip.links.iter().filter(has_notes);
    let time = |l: Link| time_in_measure(&clip.score, l);
    let places = syncs.map(|&l| (l, (Place::In(l), time(l)))).collect();
    put(score, clip, down, &places)
}

/// What the two have in common, once it is clear where each sync goes.
fn put(
    score: &mut InterpretedScore,
    clip: &Clip,
    down: i8,
    places: &HashMap<Link, (Place, i32)>,
) -> Result<Vec<NoteRef>, EditError> {
    if crosses_parts(score, clip, down) {
        return Err(EditError::CrossPart);
    }
    let from = &clip.score;
    let voices = map_voices(score, clip, down);
    let bad = conflicts(score, clip, &voices, places);
    if let Some(&voice) = bad.first() {
        return Err(EditError::MergeConflict(voice));
    }

    // The accidentals of what is there, in the measures where anything changes
    let mut measures: Vec<Link> = Vec::new();
    for link in &clip.links {
        let at = match places.get(link) {
            Some((Place::In(l), _)) => *l,
            Some((Place::Before(l), _)) => signs::left_of(score, *l),
            None => continue,
        };
        if let Some(m) = measure_of(score, at).filter(|m| !measures.contains(m)) {
            measures.push(m);
        }
    }
    let mut wanted = HashMap::new();
    let notes_in = |score: &InterpretedScore, measure: Link| -> Vec<Link> {
        let inside = super::reformat::range(score, measure, end_meas_search(score, measure));
        let has = |l: &Link| !place::notes_of(score, *l).is_empty();
        inside.into_iter().filter(has).collect()
    };
    for &m in &measures {
        for sync in notes_in(score, m) {
            for (index, n) in place::notes_of(score, sync).iter().enumerate() {
                if !n.rest {
                    let acc = effective_acc(score, sync, n);
                    wanted.insert(NoteRef { sync, index }, acc);
                }
            }
        }
    }

    // Notes first, so that it is clear what other things go before.
    let mut map: HashMap<Link, Link> = HashMap::new();
    let mut new = Vec::new();
    for &link in &clip.links {
        let grace = matches!(from.get(link).map(|o| &o.data), Some(ObjData::GrSync(_)));
        let to = match places.get(&link) {
            Some((Place::In(to), _)) => {
                let to = *to;
                let mut notes = place::notes_of(from, link).to_vec();
                for n in &mut notes {
                    let size = |score, link, staffn| {
                        let c = get_context_at(score, link, staffn);
                        (c.staff_height as i32, (c.staff_lines as i32 - 1).max(1))
                    };
                    let staffn = n.header.staffn;
                    let sizes = [size(from, link, staffn), size(score, to, staffn + down)];
                    super::tab::fit_note(n, sizes);
                    n.header.staffn += down;
                    n.header.selected = false;
                    n.voice = voices.get(&n.voice).copied().unwrap_or(n.voice);
                    if n.first_mod != NILINK {
                        let mods = from.modnrs.get(&n.first_mod).cloned().unwrap_or_default();
                        let key = score.modnrs.keys().max().map_or(1, |k| k + 1);
                        score.modnrs.insert(key, mods);
                        n.first_mod = key;
                    }
                }
                let there = notes_mut(score, to).ok_or(EditError::NotASync(to))?;
                let count = there.len();
                there.extend(notes);
                let total = there.len();
                if let Some(o) = score.get_mut(to) {
                    o.header.n_entries = total as u8;
                }
                new.extend(
                    (count..total).map(|index| (NoteRef { sync: to, index }, link, index - count)),
                );
                map.insert(link, to);
                to
            }
            Some((Place::Before(before), _)) => {
                insert_some(score, clip, &[link], *before, down, &voices, &mut map)?;
                map[&link]
            }
            None if grace => {
                // With the note after them
                let after = clip.links.iter().skip_while(|l| **l != link);
                let next = after.copied().find(|l| places.contains_key(l));
                let before = match next.map(|n| places[&n].0) {
                    Some(Place::In(l) | Place::Before(l)) => find_insert_pt(score, l),
                    None => continue,
                };
                insert_some(score, clip, &[link], before, down, &voices, &mut map)?;
                map[&link]
            }
            None => continue,
        };
        if !matches!(places.get(&link), Some((Place::In(_), _))) {
            let count = place::notes_of(score, to).len();
            new.extend((0..count).map(|index| (NoteRef { sync: to, index }, link, index)));
        }
    }
    let mut beams = Vec::new();
    for &link in &clip.links {
        let Some(first) = first_of(from, link).and_then(|l| map.get(&l).copied()) else {
            continue;
        };
        let before = find_insert_pt(score, first);
        insert_some(score, clip, &[link], before, down, &voices, &mut map)?;
        if matches!(from.get(link).map(|o| &o.data), Some(ObjData::BeamSet(b)) if b.grace == 0) {
            beams.push(map[&link]);
        }
    }
    fix_cross_links(score, &map);

    // FixNoteYForClef, FixChordsForClef
    let mut changed: BTreeSet<(Link, i8)> = BTreeSet::new();
    for &(at, old, index) in &new {
        let Some(note) = place::notes_of(from, old).get(index) else {
            continue;
        };
        let staffn = note.header.staffn;
        let was = get_context_at(from, old, staffn);
        let now = get_context_at(score, at.sync, staffn + down);
        let half_lines = clef_middle_c_half_ln(now.clef_type as u8) as i32
            - clef_middle_c_half_ln(was.clef_type as u8) as i32;
        let rest = note.rest;
        if !rest {
            wanted.insert(at, effective_acc(from, old, note));
        }
        let shift =
            half_lines * now.staff_height as i32 / (2 * (now.staff_lines as i32 - 1)).max(1);
        let found = notes_mut(score, at.sync).and_then(|v| v.get_mut(at.index));
        if let Some(n) = found.filter(|_| !rest) {
            n.yd += shift as Ddist;
            n.ystem += shift as Ddist;
            if half_lines % 2 != 0 {
                n.y_move_dots = match n.y_move_dots {
                    1 | 3 => 2,
                    other => other,
                };
            }
            if !n.beamed && is_sync(score, at.sync) {
                let voice = place::notes_of(score, at.sync)[at.index].voice;
                changed.insert((at.sync, voice));
            }
        }
    }
    for (sync, voice) in changed {
        fix_sync_voice(score, sync, voice);
    }
    for beam in beams {
        spans::slant_beam(score, beam, None);
    }
    for &m in &measures {
        for sync in notes_in(score, m) {
            for index in 0..place::notes_of(score, sync).len() {
                let at = NoteRef { sync, index };
                if let Some(&acc) = wanted.get(&at) {
                    show_pitch(score, at, acc);
                }
            }
        }
        fix_whole_rests(score, m);
        fix_time_stamps(score, m);
    }
    barlines::number_measures(score, None);
    super::clipboard::keep_slurs_flat(score, |score| {
        for &m in &measures {
            crate::respace::respace_measure(score, m);
        }
    });
    Ok(new.into_iter().map(|n| n.0).collect())
}

/// The first note of what goes with several, or what something is attached to. Signs and
/// barlines are not copied.
fn first_of(score: &InterpretedScore, link: Link) -> Option<Link> {
    match &score.get(link)?.data {
        ObjData::BeamSet(b) if b.grace != 0 => {
            let subs = score
                .notebeams
                .get(&score.get(link)?.header.first_sub_obj)?;
            subs.first().map(|s| s.bp_sync)
        }
        ObjData::BeamSet(_) | ObjData::Tuplet(_) | ObjData::Ottava(_) => {
            spans::members(score, link).first().copied()
        }
        ObjData::Slur(s) => Some(s.first_sync_l),
        ObjData::Dynamic(d) => Some(d.first_sync_l),
        ObjData::Graphic(g) => Some(g.first_obj),
        ObjData::Tempo(t) => Some(t.first_obj_l),
        _ => None,
    }
}

/// `CheckMerge`: the voices, as they are in the clipboard, that have something in the score
/// from their first note to their last.
fn conflicts(
    score: &InterpretedScore,
    clip: &Clip,
    voices: &HashMap<i8, i8>,
    places: &HashMap<Link, (Place, i32)>,
) -> BTreeSet<i8> {
    let measure_time = |score: &InterpretedScore, link: Link| {
        let measure = measure_of(score, link).and_then(|m| score.get(m));
        match measure.map(|o| &o.data) {
            Some(ObjData::Measure(m)) => m.l_time_stamp,
            _ => 0,
        }
    };
    let end = |score: &InterpretedScore, sync: Link, n: &ANote| calc_note_l_dur(score, n, sync);
    let there: Vec<(i8, i32, i32)> = {
        let mut all = Vec::new();
        let mut times: HashMap<Link, i32> = HashMap::new();
        for o in score.walk() {
            match &o.data {
                ObjData::Measure(m) => {
                    let inside = object_times(score, o.index).0.into_iter();
                    times.extend(inside.map(|(l, t)| (l, t + m.l_time_stamp)));
                }
                ObjData::Sync(_) => {
                    let start = times.get(&o.index).copied().unwrap_or(0);
                    let notes = place::notes_of(score, o.index).iter();
                    all.extend(notes.map(|n| (n.voice, start, start + end(score, o.index, n))));
                }
                _ => {}
            }
        }
        all
    };
    let mut bad = BTreeSet::new();
    for (&sync, &(place, time)) in places {
        let (Place::In(at) | Place::Before(at)) = place;
        // What is before the end of a measure is in it.
        let at = match place {
            Place::In(_) => at,
            Place::Before(_) => signs::left_of(score, at),
        };
        let start = measure_time(score, at) + time;
        for n in place::notes_of(&clip.score, sync) {
            let stop = start + end(&clip.score, sync, n);
            let voice = voices.get(&n.voice);
            let overlaps = |t: &&(i8, i32, i32)| {
                Some(&t.0) == voice && start.max(t.1) + CLOSE <= stop.min(t.2)
            };
            if there.iter().any(|t| overlaps(&t)) {
                bad.insert(n.voice);
            }
        }
    }
    bad
}
