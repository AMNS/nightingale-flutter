//! Making tuplets, and turning them back into plain notes.
//!
//! Port of `DoTuple`, `CreateTUPLET`, `RemoveTuplet` and what they call (OG
//! CFilesBoth/Tuplet.cp). A tuplet changes when its notes, and those after it in the
//! voice, begin. OG then builds the measure's syncs anew (`RearrangeNotes`); here, only
//! the syncs that change are moved, divided or joined.

use super::signs;
use super::spans::{for_voice, main_note, members, voice_notes};
use super::{find_insert_pt, insert_object, set_n_entries, unlink, EditError};
use crate::basic_types::Ddist;
use crate::basic_types::{Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{SYNC_TYPE, TUPLET_TYPE};
use crate::duration::simple_l_dur;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANoteTuple, ExtObjHeader, Sync, Tuplet};
use crate::space_time::stdist_to_ddist;
use crate::time_stamps::{end_meas_search, measure_of, object_times};
use std::collections::{HashMap, HashSet};

/// `STD_TUPLET_MARGIN_ABOVE` and `STD_TUPLET_MARGIN_BELOW`, in STDIST.
const ABOVE: f32 = -10.0;
const BELOW: f32 = 22.0;
/// `MAX_TUPLENUM`.
const MAX_NUM: i32 = 255;
/// Times this near each other, in PDUR ticks, are the same: tuplets are rounded.
pub(super) const SAME_TIME: i32 = 2;

/// `SetTupletYPos`: below the staff if the first notehead is above the middle line, or on it
fn usual_height(yd: Ddist, staff: Ddist) -> Ddist {
    if yd <= staff / 2 {
        staff + stdist_to_ddist(BELOW, staff)
    } else {
        stdist_to_ddist(ABOVE, staff)
    }
}

/// Put all tuplets at the usual height, as `NotelistToNight` does.
pub(super) fn place_all(score: &mut InterpretedScore) {
    let all = score.walk().filter_map(|o| {
        let ObjData::Tuplet(t) = &o.data else {
            return None;
        };
        let first = score.tuplets.get(&o.header.first_sub_obj)?.first()?.tp_sync;
        let note = main_note(score, first, t.voice)?;
        let staff = get_context_at(score, first, t.ext_header.staffn).staff_height;
        Some((o.index, usual_height(note.yd, staff)))
    });
    for (tuplet, yd) in all.collect::<Vec<_>>() {
        if let Some(ObjData::Tuplet(t)) = score.get_mut(tuplet).map(|o| &mut o.data) {
            (t.yd_first, t.yd_last) = (yd, yd);
        }
    }
}

/// `GetTupleDenom`: the usual number of notes that this many take the time of.
fn usual_denominator(num: i32) -> i32 {
    if num == 4 {
        return 3;
    }
    let mut denom = 1;
    while denom * 2 < num {
        denom *= 2;
    }
    denom
}

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Written duration of a voice's note or chord, without any tuplet.
fn written(score: &InterpretedScore, sync: Link, voice: i8) -> Option<i32> {
    let note = main_note(score, sync, voice)?;
    let l_dur = note.header.sub_type;
    (l_dur > 0).then(|| simple_l_dur(l_dur, note.ndots))
}

/// The syncs of a voice in a measure, in order, with the times they begin.
pub(super) fn voice_times(score: &InterpretedScore, measure: Link, voice: i8) -> Vec<(Link, i32)> {
    let (mut times, _) = object_times(score, measure);
    times.retain(|(l, _)| !voice_notes(score, *l, voice).is_empty());
    times
}

/// What Fancy Tuplet asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fancy {
    pub num: u8,
    pub denom: u8,
    pub num_vis: bool,
    pub denom_vis: bool,
    pub bracket: bool,
}

/// `GetTupleNum`, and the usual denominator: what a tuplet of these notes would be, or
/// `None` if they can't be one.
pub fn usual(score: &InterpretedScore, syncs: &[Link], voice: i8) -> Option<Fancy> {
    if syncs.len() < 2 {
        return None;
    }
    let durations = syncs.iter().map(|&s| written(score, s, voice));
    let durations: Vec<i32> = durations.collect::<Option<_>>()?;
    let unit = durations.iter().copied().fold(0, gcd).max(1);
    let num: i32 = durations.iter().map(|d| d / unit).sum();
    Some(Fancy {
        num: u8::try_from(num).ok().filter(|&n| n >= 2)?,
        denom: usual_denominator(num) as u8,
        num_vis: true,
        denom_vis: false,
        bracket: needs_bracket(score, syncs, voice),
    })
}

/// Make a tuplet of a voice's notes, chords and rests at these syncs, which must be all
/// there is from the first to the last, in one measure.
pub fn make(score: &mut InterpretedScore, syncs: &[Link], voice: i8) -> Result<Link, EditError> {
    make_as(score, syncs, voice, None)
}

/// The same, but with these numbers if they are given.
pub fn make_as(
    score: &mut InterpretedScore,
    syncs: &[Link],
    voice: i8,
    fancy: Option<Fancy>,
) -> Result<Link, EditError> {
    let (&first, &last) = match syncs {
        [first, .., last] => (first, last),
        _ => return Err(EditError::NoTuplet),
    };
    let measure = measure_of(score, first).ok_or(EditError::NoTuplet)?;
    if measure_of(score, last) != Some(measure) {
        return Err(EditError::NoTuplet);
    }
    let times = voice_times(score, measure, voice);
    let at = |l: Link| times.iter().position(|(s, _)| *s == l);
    let (Some(i), Some(j)) = (at(first), at(last)) else {
        return Err(EditError::NoTuplet);
    };
    let inside = &times[i..=j];
    if inside.iter().map(|(l, _)| *l).ne(syncs.iter().copied()) {
        return Err(EditError::NoTuplet);
    }

    // GetTupleNum
    let mut durations = Vec::new();
    for &(sync, _) in inside {
        if voice_notes(score, sync, voice).iter().any(|n| n.in_tuplet) {
            return Err(EditError::NoTuplet);
        }
        durations.push(written(score, sync, voice).ok_or(EditError::NoTuplet)?);
    }
    let unit = durations.iter().copied().fold(0, gcd).max(1);
    let num: i32 = durations.iter().map(|d| d / unit).sum();
    let (num, denom) = match fancy {
        Some(f) => (f.num as i32, f.denom as i32),
        None => (num, usual_denominator(num)),
    };
    if num < 2 {
        return Err(EditError::NoTuplet);
    }
    if num >= MAX_NUM && fancy.is_none() {
        return Err(EditError::TupletTooBig);
    }
    // CheckContinSel: no holes
    let start = inside[0].1;
    let mut end = start;
    for ((_, time), dur) in inside.iter().zip(&durations) {
        if (time - end).abs() > SAME_TIME {
            return Err(EditError::NoTuplet);
        }
        end = time + dur;
    }

    let squeeze = |t: i32| start + (t - start) * denom / num;
    let earlier = end - squeeze(end);
    let new_times = times[i..].iter().map(|&(l, t)| {
        let new = if t < end { squeeze(t) } else { t - earlier };
        (l, new)
    });
    let new_times: Vec<(Link, i32)> = new_times.collect();
    let (line, _) = object_times(score, measure);
    let n = inside.len();
    let moved = retime(score, measure, line, voice, &new_times);
    let syncs = &moved[..n];

    // CreateTUPLET
    let bracket = fancy.map_or_else(|| needs_bracket(score, syncs, voice), |f| f.bracket);
    let (staffn, yd) = {
        let note = main_note(score, syncs[0], voice).ok_or(EditError::NoTuplet)?;
        let staffn = note.header.staffn;
        let height = get_context_at(score, syncs[0], staffn).staff_height;
        (staffn, usual_height(note.yd, height))
    };
    let key = score.tuplets.keys().max().map_or(1, |k| k + 1);
    insert_object(score, syncs[0], TUPLET_TYPE, key, n, |header| {
        ObjData::Tuplet(Tuplet {
            header,
            ext_header: ExtObjHeader { staffn },
            acc_num: num as u8,
            acc_denom: denom as u8,
            voice,
            num_vis: fancy.is_none_or(|f| f.num_vis) as u8,
            denom_vis: fancy.is_some_and(|f| f.denom_vis) as u8,
            brack_vis: bracket as u8,
            small: 0,
            filler: 0,
            acnxd: 0,
            acnyd: 0,
            xd_first: 0,
            yd_first: yd,
            xd_last: 0,
            yd_last: yd,
        })
    });
    let subs = syncs.iter().map(|&tp_sync| ANoteTuple {
        next: NILINK,
        tp_sync,
    });
    score.tuplets.insert(key, subs.collect());
    for (&sync, &dur) in syncs.iter().zip(&durations) {
        let played = dur * denom / num * super::notes::LEGATO_PCT / 100;
        for_voice(score, sync, voice, |n| {
            n.in_tuplet = true;
            n.play_dur = played as i16;
        });
    }
    super::finish(score, syncs[0]);
    Ok(syncs[0])
}

/// `GetBracketVis`: a bracket is only left out if one beam goes over exactly these.
fn needs_bracket(score: &InterpretedScore, syncs: &[Link], voice: i8) -> bool {
    !score.walk().any(|o| match &o.data {
        ObjData::BeamSet(b) if b.voice == voice && b.grace == 0 => {
            let beamed = members(score, o.index);
            beamed.first() == syncs.first() && beamed.last() == syncs.last()
        }
        _ => false,
    })
}

/// `RemoveTuplet`: give the notes of a tuplet their written durations.
pub fn unmake(score: &mut InterpretedScore, tuplet: Link) -> Result<Link, EditError> {
    let syncs = members(score, tuplet);
    let Some(ObjData::Tuplet(t)) = score.get(tuplet).map(|o| &o.data) else {
        return Err(EditError::NoTuplet);
    };
    let voice = t.voice;
    let (Some(&first), Some(&last)) = (syncs.first(), syncs.last()) else {
        return Err(EditError::NoTuplet);
    };
    let measure = measure_of(score, first).ok_or(EditError::NoTuplet)?;
    let times = voice_times(score, measure, voice);
    let at = |l: Link| times.iter().position(|(s, _)| *s == l);
    let (Some(i), Some(j)) = (at(first), at(last)) else {
        return Err(EditError::NoTuplet);
    };
    // When the tuplet ends now, and when it will.
    let mut time = times[i].1;
    let mut new_times = Vec::new();
    let mut durations = Vec::new();
    for &(sync, _) in &times[i..=j] {
        new_times.push((sync, time));
        let dur = written(score, sync, voice).ok_or(EditError::NoTuplet)?;
        durations.push(dur);
        time += dur;
    }
    let old_end = {
        let note = main_note(score, last, voice).ok_or(EditError::NoTuplet)?;
        times[j].1 + crate::time_stamps::calc_note_l_dur(score, note, last)
    };
    let later = time - old_end;
    new_times.extend(times[j + 1..].iter().map(|&(l, t)| (l, t + later)));

    // As they are with the tuplet
    let (line, _) = object_times(score, measure);
    let key = score.get(tuplet).map_or(NILINK, |o| o.header.first_sub_obj);
    unlink(score, tuplet);
    score.tuplets.remove(&key);
    let n = durations.len();
    let moved = retime(score, measure, line, voice, &new_times);
    for (&sync, &dur) in moved[..n].iter().zip(&durations) {
        for_voice(score, sync, voice, |n| {
            n.in_tuplet = false;
            n.play_dur = dur as i16;
        });
    }
    super::finish(score, moved[0]);
    Ok(moved[0])
}

/// Have a voice's notes at some syncs of a measure begin at other times: with what other
/// voices have then, or in a sync of their own. Gives the syncs they are in afterwards.
/// The times must be in order. `line` has those of all the measure's objects until now.
pub(super) fn retime(
    score: &mut InterpretedScore,
    measure: Link,
    mut line: Vec<(Link, i32)>,
    voice: i8,
    new_times: &[(Link, i32)],
) -> Vec<Link> {
    let end = end_meas_search(score, measure);
    let syncs: Vec<Link> = new_times.iter().map(|t| t.0).collect();
    let clefs = signs::clefs_of(score, &syncs, voice);
    let old_times: HashMap<Link, i32> = line.iter().copied().collect();
    let stays = new_times.iter();
    let stays = stays.map(|(l, t)| old_times.get(l).is_some_and(|o| (o - t).abs() <= SAME_TIME));
    let stays: Vec<bool> = stays.collect();
    // Syncs with only this voice can move. The others stay for the rest of their notes.
    let alone = |score: &InterpretedScore, sync: Link| {
        let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
        let mut notes = score.notes.get(&key).into_iter().flatten();
        notes.all(|n| n.voice == voice)
    };
    let mut free = HashSet::new();
    for (&(sync, _), stays) in new_times.iter().zip(&stays) {
        if !stays && alone(score, sync) {
            free.insert(sync);
        }
    }
    line.retain(|(l, _)| !free.contains(l));

    // One must not arrive where another of the voice's still is, so start with the last if
    // they go later.
    let later = |&(l, t): &(Link, i32)| old_times.get(&l).is_some_and(|old| t > *old);
    let mut order: Vec<usize> = (0..new_times.len()).filter(|i| !stays[*i]).collect();
    if order.iter().any(|&i| later(&new_times[i])) {
        order.reverse();
    }
    let mut result: Vec<Link> = new_times.iter().map(|(l, _)| *l).collect();
    for i in order {
        let (sync, time) = new_times[i];
        let is_sync = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
        let there = line
            .iter()
            .find(|(l, t)| is_sync(*l) && (t - time).abs() <= SAME_TIME);
        let there = there.map(|(l, _)| *l);
        let is_free = free.contains(&sync);
        let to = match there {
            Some(to) => to,
            None => {
                let at = line
                    .iter()
                    .position(|(_, t)| *t > time)
                    .unwrap_or(line.len());
                let before = line.get(at).map_or(end, |(l, _)| *l);
                let to = if is_free {
                    let anchor = first_attached(score, before, sync);
                    relink(score, sync, anchor);
                    sync
                } else {
                    let before = find_insert_pt(score, before);
                    new_sync(score, before)
                };
                line.insert(at, (to, time));
                to
            }
        };
        if to != sync {
            move_notes(score, sync, to, voice);
        }
        move_attached(score, sync, to, voice);
        result[i] = to;
    }
    signs::follow_clefs(score, &result, voice, &clefs);
    result
}

/// Where the things attached to `before` start, but not those of `but`, which may be
/// just to its left.
fn first_attached(score: &InterpretedScore, before: Link, but: Link) -> Link {
    match find_insert_pt(score, before) {
        at if at == but => before,
        at => at,
    }
}

/// Take an object from its place in the list, and put it before another.
fn relink(score: &mut InterpretedScore, link: Link, before: Link) {
    if link == before {
        return;
    }
    unlink(score, link);
    let left = score.get(before).map_or(NILINK, |o| o.header.left);
    if let Some(o) = score.get_mut(link) {
        (o.header.left, o.header.right) = (left, before);
    }
    if let Some(o) = score.get_mut(left) {
        o.header.right = link;
    }
    if let Some(o) = score.get_mut(before) {
        o.header.left = link;
    }
}

pub(super) fn new_sync(score: &mut InterpretedScore, before: Link) -> Link {
    let key = score.notes.keys().max().map_or(1, |k| k + 1);
    score.notes.insert(key, Vec::new());
    insert_object(score, before, SYNC_TYPE, key, 0, |header| {
        ObjData::Sync(Sync {
            header,
            time_stamp: 0,
        })
    })
}

/// Move a voice's notes from one sync to another. If nothing is left, the sync goes.
fn move_notes(score: &mut InterpretedScore, from: Link, to: Link, voice: i8) {
    let key =
        |score: &InterpretedScore, l: Link| score.get(l).map_or(NILINK, |o| o.header.first_sub_obj);
    let (from_key, to_key) = (key(score, from), key(score, to));
    let notes = score.notes.remove(&from_key).unwrap_or_default();
    let (moving, staying): (Vec<_>, Vec<_>) = notes.into_iter().partition(|n| n.voice == voice);
    let target = score.notes.entry(to_key).or_default();
    target.extend(moving);
    let (n_to, n_from) = (target.len(), staying.len());
    set_n_entries(score, to, n_to);
    if n_from == 0 {
        unlink(score, from);
    } else {
        score.notes.insert(from_key, staying);
        set_n_entries(score, from, n_from);
    }
}

/// `FixCrossPtrs` and `RelocateObjs`: what belongs to a voice's notes that went from one
/// sync to another, or with their sync to another place, goes with them.
fn move_attached(score: &mut InterpretedScore, from: Link, to: Link, voice: i8) {
    let gone = from == to || {
        let key = score.get(from).map_or(NILINK, |o| o.header.first_sub_obj);
        !score.notes.contains_key(&key)
    };
    // Whether anything of a staff's stays behind
    let key = score.get(from).map_or(NILINK, |o| o.header.first_sub_obj);
    let left: HashSet<i8> = match gone {
        true => HashSet::new(),
        false => score.notes[&key].iter().map(|n| n.header.staffn).collect(),
    };
    let all: Vec<Link> = score.walk().map(|o| o.index).collect();
    let mut to_place = Vec::new();
    for link in all {
        let Some(obj) = score.get(link) else { continue };
        let key = obj.header.first_sub_obj;
        let dynamic_staff = score.dynamics.get(&key).and_then(|v| v.first());
        let dynamic_staff = dynamic_staff.map_or(0, |d| d.header.staffn);
        let Some(obj) = score.get_mut(link) else {
            continue;
        };
        // Whether it goes along, and whether it stands before the sync.
        let mut goes = false;
        let swap = |l: &mut Link| {
            let hit = *l == from;
            if hit {
                *l = to;
            }
            hit
        };
        match &mut obj.data {
            ObjData::BeamSet(b) if b.voice == voice && b.grace == 0 => {
                let subs = score.notebeams.get_mut(&key).into_iter().flatten();
                for (i, s) in subs.enumerate() {
                    goes |= swap(&mut s.bp_sync) && i == 0;
                }
            }
            ObjData::Tuplet(t) if t.voice == voice => {
                let subs = score.tuplets.get_mut(&key).into_iter().flatten();
                for (i, s) in subs.enumerate() {
                    goes |= swap(&mut s.tp_sync) && i == 0;
                }
            }
            ObjData::Ottava(o) if !left.contains(&o.ext_header.staffn) => {
                let subs = score.ottavas.get_mut(&key).into_iter().flatten();
                for (i, s) in subs.enumerate() {
                    goes |= swap(&mut s.op_sync) && i == 0;
                }
            }
            ObjData::Slur(s) if s.voice == voice => {
                goes = swap(&mut s.first_sync_l);
                swap(&mut s.last_sync_l);
            }
            ObjData::Graphic(g) if g.voice == voice || gone => {
                goes = swap(&mut g.first_obj);
                swap(&mut g.last_obj);
            }
            ObjData::Dynamic(d) if !left.contains(&dynamic_staff) => {
                goes = swap(&mut d.first_sync_l);
                swap(&mut d.last_sync_l);
            }
            ObjData::Tempo(t) if gone => goes = swap(&mut t.first_obj_l),
            ObjData::Ending(e) if gone => {
                goes = swap(&mut e.first_obj_l);
                swap(&mut e.last_obj_l);
            }
            _ => {}
        }
        if goes {
            to_place.push(link);
        }
    }
    for link in to_place {
        relink(score, link, to);
    }
}
