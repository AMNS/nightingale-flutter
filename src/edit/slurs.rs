//! Adding ties and slurs.
//!
//! Port of `NewSlur` and its helpers (OG CFilesEditor/NewSlur.cp), and of
//! `GetSlurContext` and `SetSlurCtlPoints` (CFilesBoth/Slurs.cp). As shipped, OG
//! makes a tie, without asking, whenever the two notes are neighbors in their
//! voice and have the same pitch (`config.assumeTie`).

use super::{insert_object, EditError, NoteRef};
use crate::basic_types::{DPoint, Ddist, Link, Point, NILINK};
use crate::context::get_context_at;
use crate::defs::SLUR_TYPE;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, ASlur, ExtObjHeader, Slur, SplineSeg};
use crate::objects::VoiceRole;
use crate::respace::{has_graphs, width_info};
use crate::space_time::{stdist_to_ddist, sync_width_right, STD_LINEHT_F};
use crate::time_stamps::measure_of;
use std::collections::{HashMap, HashSet};

/// Letters of slurs, for hammer-ons and pull-offs
pub const HAMMER: u8 = b'H';
pub const PULL: u8 = b'P';

/// `config.slurCurvature` and `config.tieCurvature` in the 5.6 application's CNFG
/// resource, in percent.
const SLUR_CURVATURE: i32 = 100;
const TIE_CURVATURE: i32 = 85;

/// A voice's notes at a sync, with their places in the list.
pub(crate) fn voice_notes(score: &InterpretedScore, sync: Link, voice: i8) -> Vec<(usize, &ANote)> {
    let Some(obj) = score.get(sync) else {
        return Vec::new();
    };
    if !matches!(obj.data, ObjData::Sync(_)) {
        return Vec::new();
    }
    let notes = score.notes.get(&obj.header.first_sub_obj);
    let notes = notes.into_iter().flatten().enumerate();
    notes.filter(|(_, n)| n.voice == voice).collect()
}

/// `SlurToNext`: the next sync with something in this voice, in any system.
pub fn next_in_voice(score: &InterpretedScore, sync: Link, voice: i8) -> Option<Link> {
    let mut cur = score.get(sync)?.header.right;
    while let Some(obj) = score.get(cur) {
        if !voice_notes(score, cur, voice).is_empty() {
            return Some(cur);
        }
        cur = obj.header.right;
    }
    None
}

/// The System object that `link` is in.
fn system_of(score: &InterpretedScore, link: Link) -> Option<Link> {
    let mut cur = link;
    while let Some(obj) = score.get(cur) {
        if matches!(obj.data, ObjData::System(_)) {
            return Some(cur);
        }
        cur = obj.header.left;
    }
    None
}

/// `NestingIsOK` with `CheckProposedSlur`: whether a tie, and whether a slur, may
/// go here beside the voice's others. OG skips this for slurs that cross systems.
fn allowed(score: &InterpretedScore, first: Link, last: Link, voice: i8) -> (bool, bool) {
    let order: HashMap<Link, usize> = score
        .walk()
        .enumerate()
        .map(|(i, o)| (o.index, i))
        .collect();
    let at = |l: Link| order.get(&l).copied().unwrap_or(0);
    let (new_first, new_last) = (at(first), at(last));
    let (mut tie, mut slur) = (true, true);
    for obj in score.walk() {
        let ObjData::Slur(old) = &obj.data else {
            continue;
        };
        if old.voice != voice {
            continue;
        }
        // One that crosses systems has an object in each. Take them together.
        let is = |l: Link, end: fn(&ObjData) -> bool| score.get(l).is_some_and(|o| end(&o.data));
        if is(old.first_sync_l, |d| matches!(d, ObjData::Measure(_))) {
            continue;
        }
        let old_first = at(old.first_sync_l);
        let mut old_last = at(old.last_sync_l);
        if is(old.last_sync_l, |d| matches!(d, ObjData::System(_))) {
            let other = super::attached::other_half(score, obj.index);
            old_last = match other.and_then(|l| score.get(l)).map(|o| &o.data) {
                Some(ObjData::Slur(rest)) => at(rest.last_sync_l),
                // Some files have a first part alone. It is in nobody's way.
                _ => continue,
            };
        }
        if new_last <= old_first || old_last <= new_first {
            continue;
        }
        // The new one around the old, which must then be a tie inside a slur; or
        // the other way around; or neither.
        let around = new_first <= old_first && new_last >= old_last;
        let inside = new_first >= old_first && new_last <= old_last;
        match (around, inside) {
            (true, false) => {
                tie = false;
                slur &= old.tie;
            }
            (false, true) => slur = false,
            _ => return (false, false),
        }
    }
    (tie, slur)
}

/// `CompareNCNotes`: pairs of notes, by their places among the voice's, that can be
/// tied. Across a barline, a note without an accidental on the same line or space
/// counts, since the accidental carries over.
fn matching(
    score: &InterpretedScore,
    first: Link,
    last: Link,
    voice: i8,
) -> Vec<((usize, usize), (usize, usize))> {
    let pitched = |sync| {
        let notes = voice_notes(score, sync, voice);
        let mut notes: Vec<_> = notes.into_iter().enumerate().collect();
        notes.retain(|(_, (_, n))| !n.rest);
        notes.sort_by_key(|(_, (_, n))| n.note_num);
        notes
    };
    let same_measure = measure_of(score, first) == measure_of(score, last);
    // A tie into this measure carries its accidental too.
    let tied_in = voice_notes(score, first, voice)
        .iter()
        .any(|(_, n)| n.tied_l);
    let mut others = pitched(last);
    let mut pairs = Vec::new();
    for (i, (at, n)) in pitched(first) {
        let same = others
            .iter()
            .position(|(_, (_, o))| o.note_num == n.note_num);
        let carried = || {
            let line = |o: &ANote| o.yqpit == n.yqpit && o.accident == 0;
            let found = others.iter().position(|(_, (_, o))| line(o));
            found.filter(|_| !same_measure || tied_in)
        };
        if let Some(k) = same.or_else(carried) {
            let (j, (other_at, _)) = others.remove(k);
            pairs.push(((i, at), (j, other_at)));
        }
    }
    pairs
}

/// Add a tie or slur from a note to the sync `last`, which may come before it.
/// Between chords, a tie joins each pair of notes that match.
pub fn add_slur(score: &mut InterpretedScore, note: NoteRef, last: Link) -> Result<(), EditError> {
    connect(score, note, last, true)
}

/// Slur a note to the sync `last` with a letter, for a hammer-on or pull-off. A slur that is there
/// already gets the letter, or loses it if it has the same one.
pub fn letter_slur(
    score: &mut InterpretedScore,
    note: NoteRef,
    last: Link,
    letter: u8,
) -> Result<(), EditError> {
    let voice = super::note_at(score, note)?.voice;
    let mut ends = [note.sync, last];
    ends.sort_by_key(|l| score.walk().position(|o| o.index == *l));
    if let Some(key) = slur_from(score, ends[0], voice, Some(ends[1])) {
        for s in score.slurs.get_mut(&key).into_iter().flatten() {
            s.reserved = if letter_of(s) == Some(letter) {
                0
            } else {
                letter as i32
            };
        }
        return Ok(());
    }
    connect(score, note, last, false)?;
    let key = slur_from(score, ends[0], voice, None).ok_or(EditError::NoSlurHere)?;
    for s in score.slurs.get_mut(&key).into_iter().flatten() {
        s.reserved = letter as i32;
    }
    Ok(())
}

/// The subobjects of the slur of a voice that starts at a sync. One to the next system is two
/// objects, of which this is the first, and only that has a letter.
fn slur_from(score: &InterpretedScore, first: Link, voice: i8, last: Option<Link>) -> Option<Link> {
    let mut all = score.walk().filter_map(|o| match &o.data {
        ObjData::Slur(s) if !s.tie && s.voice == voice => Some((o.header.first_sub_obj, s)),
        _ => None,
    });
    let (key, slur) = all.find(|(_, s)| s.first_sync_l == first)?;
    let end = match slur.cross_system != 0 {
        true => all.next().map(|(_, s)| s.last_sync_l),
        false => Some(slur.last_sync_l),
    };
    (last.is_none() || last == end).then_some(key)
}

/// The letter of a slur, `H` or `P`. OG has a field "for later expansion" there, which is always
/// 0, and which it keeps in its files.
pub(crate) fn letter_of(slur: &ASlur) -> Option<u8> {
    let letter = u8::try_from(slur.reserved).ok()?;
    [HAMMER, PULL].contains(&letter).then_some(letter)
}

/// `HandleTie`: whether `add_slur` would make ties to notes that only have the same pitch if
/// the tie carries the accidental, so that they would change.
pub fn ties_carry_accidentals(score: &InterpretedScore, note: NoteRef, last: Link) -> bool {
    let Ok(clicked) = super::note_at(score, note) else {
        return false;
    };
    let order = |l: Link| score.walk().position(|o| o.index == l);
    let (first, last) = match order(last) < order(note.sync) {
        true => (last, note.sync),
        false => (note.sync, last),
    };
    let voice = clicked.voice;
    let may_tie = || allowed(score, first, last, voice).0;
    if next_in_voice(score, first, voice) != Some(last) || !may_tie() {
        return false;
    }
    let (a, b) = (
        voice_notes(score, first, voice),
        voice_notes(score, last, voice),
    );
    let pairs = matching(score, first, last, voice);
    let mut pairs = pairs.iter().map(|(i, j)| (a[i.0].1, b[j.0].1));
    pairs.any(|(a, b)| a.note_num != b.note_num)
}

/// `add_slur`, but only make a tie if `may_tie`.
pub(crate) fn connect(
    score: &mut InterpretedScore,
    note: NoteRef,
    last: Link,
    may_tie: bool,
) -> Result<(), EditError> {
    let clicked = super::note_at(score, note)?;
    let (voice, staffn) = (clicked.voice, clicked.header.staffn);
    let (mut first, mut last) = (note.sync, last);
    let ends = voice_notes(score, last, voice);
    let Some((_, end)) = ends.first() else {
        return Err(EditError::NoSlurEnd);
    };
    if first == last {
        return Err(EditError::SlurToSelf);
    }
    // A slur has room for two staves next to each other.
    if (end.header.staffn - staffn).abs() > 1 {
        return Err(EditError::CrossStaff);
    }
    // SwapEndpoints, if it was drawn from right to left.
    let backwards = score
        .walk()
        .find(|o| o.index == first || o.index == last)
        .is_some_and(|o| o.index == last);
    if backwards {
        std::mem::swap(&mut first, &mut last);
    }

    // NewSlurOrTie
    let (can_tie, can_slur) = allowed(score, first, last, voice);
    let neighbors = next_in_voice(score, first, voice) == Some(last);
    let pairs = if neighbors && may_tie {
        matching(score, first, last, voice)
    } else {
        Vec::new()
    };
    let tie = !pairs.is_empty();
    if !can_slur && !(can_tie && neighbors) || tie && !can_tie {
        return Err(EditError::SlurOverlaps);
    }
    if !tie && !can_slur {
        return Err(EditError::NoSlurHere);
    }
    let indices: Vec<(i8, i8)> = if tie {
        let ends = pairs.iter().map(|(a, b)| (a.0 as i8, b.0 as i8));
        ends.collect()
    } else {
        vec![(0, 0)]
    };

    // The end notes' flags.
    let keys = [first, last].map(|l| score.get(l).map_or(NILINK, |o| o.header.first_sub_obj));
    if tie {
        for ((_, a), (_, b)) in &pairs {
            let note_num = match score.notes.get_mut(&keys[0]).and_then(|v| v.get_mut(*a)) {
                Some(n) => {
                    n.tied_r = true;
                    n.note_num
                }
                None => continue,
            };
            if let Some(n) = score.notes.get_mut(&keys[1]).and_then(|v| v.get_mut(*b)) {
                n.tied_l = true;
                n.note_num = note_num;
            }
        }
    } else {
        for (sync, key, starts) in [(first, keys[0], true), (last, keys[1], false)] {
            let main = main_note(score, sync, voice).map(|(i, _)| i);
            let notes = score.notes.get_mut(&key);
            if let Some(n) = main.and_then(|i| notes?.get_mut(i)) {
                if starts {
                    n.slurred_r = true;
                } else {
                    n.slurred_l = true;
                }
            }
        }
    }

    put(score, [first, last], staffn, voice, tie, &indices)
}

/// `CreateAllTies` and `IICreateAllSlurs`, for a score from a Notelist: that only says which
/// notes have them. Notes for which there is no other end don't any more
/// (`IIFixAllNoteSlurTieFlags`).
pub(crate) fn create_all(score: &mut InterpretedScore) {
    type Flag = fn(&mut ANote) -> &mut bool;
    let of: [Flag; 4] = [
        |n| &mut n.tied_r,
        |n| &mut n.tied_l,
        |n| &mut n.slurred_r,
        |n| &mut n.slurred_l,
    ];
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let syncs: Vec<Link> = syncs.map(|o| o.index).collect();
    // Which notes of which syncs have each of the flags, and which can keep it
    let mut have: [HashSet<NoteRef>; 4] = Default::default();
    let mut keep: [HashSet<NoteRef>; 4] = Default::default();
    // Voices with a tie or a slur from a sync, and the staff
    let mut from: Vec<(Link, i8, i8, bool)> = Vec::new();
    for &sync in &syncs {
        let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
        for (index, n) in (score.notes.get_mut(&key).into_iter().flatten()).enumerate() {
            for (have, flag) in have.iter_mut().zip(of) {
                if std::mem::take(flag(n)) {
                    have.insert(NoteRef { sync, index });
                }
            }
            for (have, tie) in [(&have[0], true), (&have[2], false)] {
                let new = (sync, n.voice, n.header.staffn, tie);
                let is_new = !from.iter().rev().take(64).any(|f| *f == new);
                if have.contains(&NoteRef { sync, index }) && is_new {
                    from.push(new);
                }
            }
        }
    }
    // A slur can go around ties, so they are first.
    from.sort_by_key(|f| !f.3);
    for (first, voice, staffn, tie) in from {
        let mut last = next_in_voice(score, first, voice);
        let ends = if tie {
            let Some(last) = last else { continue };
            let is = |sync, index, flag: usize| have[flag].contains(&NoteRef { sync, index });
            let mut pairs = matching(score, first, last, voice);
            pairs.retain(|(a, b)| is(first, a.1, 0) && is(last, b.1, 1));
            for (a, b) in &pairs {
                keep[0].insert(NoteRef {
                    sync: first,
                    index: a.1,
                });
                keep[1].insert(NoteRef {
                    sync: last,
                    index: b.1,
                });
            }
            pairs.iter().map(|(a, b)| (a.0 as i8, b.0 as i8)).collect()
        } else {
            let of_voice = |score: &InterpretedScore, sync: Link, flag: &HashSet<NoteRef>| {
                let notes = voice_notes(score, sync, voice).into_iter();
                let notes = notes.map(|(index, _)| NoteRef { sync, index });
                notes.filter(|n| flag.contains(n)).collect::<Vec<_>>()
            };
            while let Some(l) = last.filter(|&l| of_voice(score, l, &have[3]).is_empty()) {
                last = next_in_voice(score, l, voice);
            }
            let Some(last) = last else { continue };
            keep[2].extend(of_voice(score, first, &have[2]));
            keep[3].extend(of_voice(score, last, &have[3]));
            vec![(0, 0)]
        };
        if let Some(last) = last.filter(|_| !ends.is_empty()) {
            // The flags are as good as it gets if it can't be.
            let _ = put(score, [first, last], staffn, voice, tie, &ends);
        }
    }
    for (keep, flag) in keep.iter().zip(of) {
        for &n in keep {
            let key = score.get(n.sync).map_or(NILINK, |o| o.header.first_sub_obj);
            if let Some(n) = (score.notes.get_mut(&key)).and_then(|all| all.get_mut(n.index)) {
                *flag(n) = true;
            }
        }
    }
}

/// Make the objects: one, or one in each system.
fn put(
    score: &mut InterpretedScore,
    [first, last]: [Link; 2],
    staffn: i8,
    voice: i8,
    tie: bool,
    indices: &[(i8, i8)],
) -> Result<(), EditError> {
    let systems = [first, last].map(|l| system_of(score, l));
    if systems[0] == systems[1] {
        insert(
            score,
            first,
            [first, last],
            staffn,
            voice,
            tie,
            false,
            indices,
        );
    } else {
        let (Some(old), Some(new)) = (systems[0], systems[1]) else {
            return Err(EditError::NoSlurEnd);
        };
        let mut start = new;
        while let Some(obj) = score.get(start) {
            if matches!(obj.data, ObjData::Measure(_)) {
                break;
            }
            start = obj.header.right;
        }
        let after = score.get(start).map_or(NILINK, |o| o.header.right);
        insert(
            score,
            first,
            [first, old],
            staffn,
            voice,
            tie,
            true,
            indices,
        );
        insert(
            score,
            after,
            [start, last],
            staffn,
            voice,
            tie,
            true,
            indices,
        );
    }
    Ok(())
}

/// `FindMainNote`, with its place in the sync's list.
fn main_note(score: &InterpretedScore, sync: Link, voice: i8) -> Option<(usize, &ANote)> {
    let notes = voice_notes(score, sync, voice);
    let stemmed = notes.iter().find(|(_, n)| n.ystem != n.yd);
    stemmed.or(notes.first()).copied()
}

/// `AddNewSlur` and `NewSlurSetCtlPts`.
#[allow(clippy::too_many_arguments)]
fn insert(
    score: &mut InterpretedScore,
    before: Link,
    [first, last]: [Link; 2],
    staffn: i8,
    voice: i8,
    tie: bool,
    cross_system: bool,
    indices: &[(i8, i8)],
) {
    let key = score.slurs.keys().max().map_or(1, |k| k + 1);
    let slur = insert_object(score, before, SLUR_TYPE, key, indices.len(), |header| {
        ObjData::Slur(Slur {
            header,
            ext_header: ExtObjHeader { staffn },
            voice,
            philler: 0,
            cross_staff: 0,
            cross_stf_back: 0,
            cross_system: cross_system as u8,
            temp_flag: false,
            used: false,
            tie,
            first_sync_l: first,
            last_sync_l: last,
        })
    });
    let subs = indices
        .iter()
        .map(|&(first_ind, last_ind)| ASlur {
            next: NILINK,
            selected: false,
            visible: true,
            soft: false,
            dashed: false,
            filler: false,
            bounds: Default::default(),
            first_ind,
            last_ind,
            reserved: 0,
            seg: SplineSeg {
                knot: DPoint { v: 0, h: 0 },
                c0: DPoint { v: 0, h: 0 },
                c1: DPoint { v: 0, h: 0 },
            },
            start_pt: Point { v: 0, h: 0 },
            end_pt: Point { v: 0, h: 0 },
            end_knot: DPoint { v: 0, h: 0 },
        })
        .collect();
    score.slurs.insert(key, subs);
    shape_slur(score, slur);
}

/// The control points of a curve `span` wide whose right end is `rise` lower than
/// its left, relative to its ends. `line` is the distance between staff lines. They are `least`
/// away from the line between the ends, or more.
pub fn control_points(
    span: i32,
    rise: i32,
    line: i32,
    tie: bool,
    up: bool,
    least: i32,
) -> (DPoint, DPoint) {
    let (x, y) = usual_control_point(span, line, tie);
    let y = y.max(least);
    let y = if up { -y } else { y };

    // RotateSlurCtrlPts, so that it is symmetrical about its own axis.
    let length = (span as f64).hypot(rise as f64);
    let (cos, sin) = if length > 0.0 {
        (span as f64 / length, rise as f64 / length)
    } else {
        (1.0, 0.0)
    };
    let turn = |x: i32, y: i32| DPoint {
        h: (x as f64 * cos - y as f64 * sin) as Ddist,
        v: (x as f64 * sin + y as f64 * cos) as Ddist,
    };
    (turn(x, y), turn(-x, y))
}

/// How far the control points of a curve are in from its ends, and how far from the line
/// between them: one rule for short spans, another for long, and a blend between.
fn usual_control_point(span: i32, line: i32, tie: bool) -> (i32, i32) {
    let mut x = (2 * line).min(span / 3);
    let curvature = if tie { TIE_CURVATURE } else { SLUR_CURVATURE };
    let mut y = curvature * line / 100;
    let (long_x, long_y, medium) = (span / 4, span / 16, 6 * line);
    if span > 2 * medium {
        (x, y) = (long_x, long_y);
    } else if span > medium {
        let t = (span - medium) as f64 / medium as f64;
        x = (x as f64 + t * (long_x - x) as f64) as i32;
        y = (y as f64 + t * (long_y - y) as f64) as i32;
    }
    (x, y)
}

/// `CheckCrossness` and `SwapEndpoints`: say which staves a slur goes between. Its own staff is
/// the upper one. A half of one across systems has only the staff that its note is on.
fn set_staves(score: &mut InterpretedScore, slur: Link) {
    let Some(ObjData::Slur(s)) = score.get(slur).map(|o| &o.data) else {
        return;
    };
    let staff = |sync| main_note(score, sync, s.voice).map(|(_, n)| n.header.staffn);
    let ends = [staff(s.first_sync_l), staff(s.last_sync_l)];
    let (first, last) = match ends {
        [Some(first), Some(last)] => (first, last),
        [Some(one), None] | [None, Some(one)] => (one, one),
        [None, None] => return,
    };
    if let Some(ObjData::Slur(s)) = score.get_mut(slur).map(|o| &mut o.data) {
        s.ext_header.staffn = first.min(last);
        s.cross_staff = (first != last) as u8;
        s.cross_stf_back = (last < first) as u8;
    }
}

/// The side of its voice for what is on a staff from `from` to `to`, or to the end of the system:
/// up for an upper voice and down for a lower one, if there is another voice on the staff.
pub(super) fn voice_side(
    score: &InterpretedScore,
    voice: i8,
    staffn: i8,
    from: Link,
    to: Link,
) -> Option<bool> {
    let up = match super::notes::voice_role(score, voice, staffn) {
        VoiceRole::Upper => true,
        VoiceRole::Lower => false,
        VoiceRole::Single => return None,
    };
    let mut link = from;
    while let Some(o) = score.get(link) {
        match &o.data {
            ObjData::System(_) if link != from => break,
            ObjData::Sync(_) => {
                let notes = score.notes.get(&o.header.first_sub_obj);
                let mut notes = notes.into_iter().flatten();
                if notes.any(|n| n.header.staffn == staffn && n.voice != voice) {
                    return Some(up);
                }
            }
            _ => {}
        }
        if link == to {
            break;
        }
        link = o.header.right;
    }
    None
}

/// Give a tie or slur its standard shape: `GetSlurContext`, `GetTiesCurveDir` or
/// `GetSlurTieCurveDir`, and `SetSlurCtlPoints`. OG goes by the first note's stem only. Here,
/// what is in one of two voices on a staff is on the side of that voice, from stem to stem, and
/// goes around the notes in between. Another slur is as OG has it, but if there are notes in its
/// way, it also goes from stem to stem and around them.
pub fn shape_slur(score: &mut InterpretedScore, slur: Link) {
    shape(score, slur, Side::Usual);
}

/// The same for one that has been broken in two at the end of a system, or joined again, but it
/// curves the way it did before.
pub(super) fn reshape_slur(score: &mut InterpretedScore, slur: Link) {
    shape(score, slur, Side::AsItIs);
}

/// Which side a slur is to curve to
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Usual,
    AsItIs,
    Up(bool),
}

fn shape(score: &mut InterpretedScore, slur: Link, to: Side) {
    set_staves(score, slur);
    let blocked = shape_on(score, slur, to, false);
    if blocked {
        shape_on(score, slur, to, true);
    }
}

/// Shape a slur on one side; `clear` for it to go from stem to stem and around the notes in
/// between, as those in one of two voices do in any case. Says whether there are notes in its way
/// that it doesn't go around.
fn shape_on(score: &mut InterpretedScore, slur: Link, to: Side, clear: bool) -> bool {
    let mut blocked = false;
    let Some(obj) = score.get(slur) else {
        return false;
    };
    let key = obj.header.first_sub_obj;
    let ObjData::Slur(s) = &obj.data else {
        return false;
    };
    let (voice, staffn, tie) = (s.voice, s.ext_header.staffn, s.tie);
    let (first, last) = (s.first_sync_l, s.last_sync_l);
    let is_sync = |l| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
    let (from_note, to_note) = (is_sync(first), is_sync(last));
    let there = if from_note { first } else { last };
    // The second half of one that is broken starts at a measure.
    let first_place = first;
    let subs = score.slurs.get(&key).map_or(&[][..], |v| v);
    let ctx = get_context_at(score, there, staffn);
    let line = stdist_to_ddist(STD_LINEHT_F, ctx.staff_height) as i32;

    // Positions on the page.
    let xd = |l: Link| score.get(l).map_or(0, |o| o.header.xd as i32);
    let at = |sync: Link, n: &ANote| {
        let measure = measure_of(score, sync).map_or(0, xd);
        let x = ctx.staff_left as i32 + measure + xd(sync) + n.xd as i32;
        let top = match n.header.staffn == staffn {
            true => ctx.staff_top,
            false => get_context_at(score, sync, n.header.staffn).staff_top,
        };
        (x, top as i32 + n.yd as i32)
    };
    let end_note = |sync: Link, index: i8, starts: bool| {
        let notes = voice_notes(score, sync, voice);
        let slurred = |n: &ANote| if starts { n.slurred_r } else { n.slurred_l };
        let found = if tie {
            notes.get(index.max(0) as usize)
        } else {
            notes.iter().find(|(_, n)| slurred(n))
        };
        found.or(notes.first()).map(|(_, n)| (*n).clone())
    };
    // How far the notes at a sync reach to the right.
    let width = |sync: Link| {
        let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
        let notes = score.notes.get(&key).into_iter().flatten();
        let here = notes.filter(|n| n.header.staffn == staffn);
        let widths: Vec<_> = here.map(|n| width_info(n, has_graphs(score))).collect();
        stdist_to_ddist(sync_width_right(&widths, true) as f32, ctx.staff_height) as i32
    };

    let main = main_note(score, there, voice).map(|(_, n)| n);
    let single_up = main.is_some_and(|n| n.ystem > n.yd);
    // In a set of ties, those on the upper half of the notes curve up.
    let mut heights: Vec<Ddist> = voice_notes(score, there, voice)
        .iter()
        .map(|(_, n)| n.yd)
        .collect();
    heights.sort_unstable();

    let side = match s.cross_staff {
        0 => voice_side(score, voice, staffn, first_place, last),
        _ => None,
    };
    let clear = clear || side.is_some();
    // Between the ends: where the notes of this voice are, with their stems
    let mut between = Vec::new();
    if !tie {
        let mut link = score.get(first_place).map_or(NILINK, |o| o.header.right);
        while let Some(o) = score.get(link).filter(|_| link != last) {
            if matches!(o.data, ObjData::System(_)) {
                break;
            }
            if matches!(o.data, ObjData::Sync(_)) {
                let notes = voice_notes(score, link, voice).into_iter();
                let notes = notes.filter(|(_, n)| !n.rest && n.header.staffn == staffn);
                between.extend(notes.map(|(_, n)| {
                    let ((x, y), stem) = (at(link, n), (n.ystem - n.yd) as i32);
                    // The middle, top and bottom, of the head too
                    let half = line / 2;
                    (x + half, y + stem.min(-half), y + stem.max(half))
                }));
            }
            link = o.header.right;
        }
    }

    let mut shapes = Vec::new();
    for sub in subs {
        let start = from_note
            .then(|| end_note(first, sub.first_ind, true))
            .flatten();
        let end = to_note
            .then(|| end_note(last, sub.last_ind, false))
            .flatten();
        let (mut p0, mut p1) = match (&start, &end) {
            (Some(a), Some(b)) => (at(first, a), at(last, b)),
            (Some(a), None) => {
                let right = match score.get(last).map(|o| &o.data) {
                    Some(ObjData::System(s)) => s.system_rect.right as i32 - 64,
                    _ => ctx.staff_right as i32,
                };
                let a = at(first, a);
                (a, (right, a.1))
            }
            (None, Some(b)) => {
                let b = at(last, b);
                ((ctx.staff_left as i32 + xd(first), b.1), b)
            }
            (None, None) => continue,
        };
        // To or from a rest, it is horizontal.
        if start.as_ref().is_some_and(|n| n.rest) && end.is_some() {
            p0.1 = p1.1;
        }
        if end.as_ref().is_some_and(|n| n.rest) && start.is_some() {
            p1.1 = p0.1;
        }
        let up = match start.as_ref().or(end.as_ref()) {
            Some(n) if subs.len() > 1 => {
                let order = heights.iter().position(|&h| h == n.yd).unwrap_or(0);
                order < heights.len() / 2
            }
            _ => side.unwrap_or(single_up),
        };
        let up = match to {
            Side::Up(up) => up,
            Side::AsItIs if sub.seg.knot.v != 0 => sub.seg.knot.v < 0,
            _ => up,
        };

        // The note positions are kept in whole points.
        let point = |(x, y): (i32, i32)| ((x + 8) >> 4, (y + 8) >> 4);
        let (p0, p1) = (point(p0), point(p1));
        let knot_h = if from_note { 2 * width(first) / 3 } else { 0 };
        let end_h = if to_note { width(last) / 6 } else { 0 };
        let out = |by: i32| if up { -by } else { by };
        // How far from the note it is: from the head, or from the end of a stem on that side
        let away = |n: &Option<ANote>| {
            let n = n.as_ref()?;
            let stem = (n.ystem - n.yd) as i32;
            let there = clear && !tie && !n.rest && out(stem) > 0;
            Some(if there {
                stem + out(line / 2)
            } else {
                out(line)
            })
        };
        let (start_v, end_v) = (away(&start), away(&end));
        let knot_v = start_v.or(end_v).unwrap_or(out(line));
        let end_v = end_v.unwrap_or(knot_v);
        let rise = 16 * (p1.1 - p0.1) + end_v - knot_v;
        let span = 16 * (p1.0 - p0.0) + end_h - knot_h;
        // How high the control points must be for the curve to clear what is between
        let (x0, y0) = (16 * p0.0 + knot_h, 16 * p0.1 + knot_v);
        let needed = between
            .iter()
            .filter(|_| span > 0)
            .map(|&(x, top, bottom)| {
                let t = ((x - x0) as f32 / span as f32).clamp(0.15, 0.85);
                let straight = y0 as f32 + rise as f32 * t;
                let past = match up {
                    true => straight - top as f32,
                    false => bottom as f32 - straight,
                };
                ((past + line as f32 / 2.0) / (3.0 * t * (1.0 - t))) as i32
            });
        let needed = needed.max().unwrap_or(0).min(6 * line);
        blocked |= !clear && needed > usual_control_point(span, line, tie).1;
        let needed = if clear { needed } else { 0 };
        let (c0, c1) = control_points(span, rise, line, tie, up, needed);
        let seg = SplineSeg {
            knot: DPoint {
                h: knot_h as Ddist,
                v: knot_v as Ddist,
            },
            c0,
            c1,
        };
        let end_knot = DPoint {
            h: end_h as Ddist,
            v: end_v as Ddist,
        };
        let pt = |(x, y): (i32, i32)| Point {
            h: x as i16,
            v: y as i16,
        };
        shapes.push((seg, end_knot, pt(p0), pt(p1)));
    }
    let subs = score.slurs.get_mut(&key).into_iter().flatten();
    for (sub, (seg, end_knot, start, end)) in subs.zip(shapes) {
        sub.seg = seg;
        sub.end_knot = end_knot;
        sub.start_pt = start;
        sub.end_pt = end;
    }
    blocked
}

/// Turn over a slur that is as `shape_slur` makes it, so that it goes around the notes on the other
/// side. Others keep the shape that somebody gave them.
fn turn_over(score: &mut InterpretedScore, slur: Link, index: usize) -> bool {
    let Some(o) = score.get(slur) else {
        return false;
    };
    let ObjData::Slur(s) = &o.data else {
        return false;
    };
    if s.tie || s.cross_staff != 0 {
        return false;
    }
    let key = o.header.first_sub_obj;
    let Some(old) = score.slurs.get(&key).cloned() else {
        return false;
    };
    let Some(up) = old.get(index).map(|s| s.seg.knot.v < 0) else {
        return false;
    };
    shape(score, slur, Side::Up(up));
    let points = |s: &ASlur| [s.seg.knot, s.seg.c0, s.seg.c1, s.end_knot].map(|p| (p.h, p.v));
    let same = score.slurs[&key]
        .iter()
        .zip(&old)
        .all(|(a, b)| points(a) == points(b));
    if same {
        shape(score, slur, Side::Up(!up));
    } else {
        score.slurs.insert(key, old);
    }
    same
}

/// `FlipSelSlur`: turn a slur, or one of a set of ties, over: its curve to the other side of
/// the line between its ends, and the ends to the other side of the notes.
pub fn flip(score: &mut InterpretedScore, slur: Link, index: usize) {
    if turn_over(score, slur, index) {
        return;
    }
    let Some(ends) = ends_of(score, slur, index) else {
        return;
    };
    let ((x0, y0), (x1, y1)) = ends;
    let (x, y) = ((x1 - x0) as f64, (y1 - y0) as f64);
    let length = x.hypot(y);
    let key = score.get(slur).map_or(NILINK, |o| o.header.first_sub_obj);
    let Some(sub) = score.slurs.get_mut(&key).and_then(|v| v.get_mut(index)) else {
        return;
    };
    // RotateSlurCtrlPts there and back, and in between the other way up
    let mirrored = |p: DPoint| {
        let (cos, sin) = match length > 0.0 {
            true => (x / length, y / length),
            false => (1.0, 0.0),
        };
        let (h, v) = (p.h as f64, p.v as f64);
        let (along, across) = (h * cos + v * sin, h * sin - v * cos);
        DPoint {
            h: (along * cos - across * sin) as Ddist,
            v: (along * sin + across * cos) as Ddist,
        }
    };
    sub.seg.c0 = mirrored(sub.seg.c0);
    sub.seg.c1 = mirrored(sub.seg.c1);
    sub.seg.knot.v = -sub.seg.knot.v;
    sub.end_knot.v = -sub.end_knot.v;
}

/// Where the curve of a slur starts and ends on its page.
fn ends_of(score: &InterpretedScore, slur: Link, index: usize) -> Option<((i32, i32), (i32, i32))> {
    let obj = score.get(slur)?;
    if !matches!(obj.data, ObjData::Slur(_)) {
        return None;
    }
    let context = crate::context::ContextState::at(score, slur);
    let curves = crate::draw::draw_object::slur_curves(score, obj, &context);
    let (_, points, _) = curves.into_iter().find(|c| c.0 == index)?;
    let at = |p: &crate::render::types::Point| ((p.x * 16.0) as i32, (p.y * 16.0) as i32);
    Some((at(&points[0]), at(&points[3])))
}
