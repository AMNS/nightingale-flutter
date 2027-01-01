//! What goes from one system to another when measures have been moved.
//!
//! Port of `FixCrossSysObjects` (OG CFilesEditor/CrossSystem.cp). Slurs and beams can cross
//! one system break, and are then in two parts. Hairpins, octave signs, endings and lines
//! can't, so they are cut short.

use super::attached::{other_half, remove_slur};
use super::notes::{fix_sync_voice, ottava_offset};
use super::reformat::{
    find_left, find_right, is_system, link_before, range, staff_length, system_end,
};
use super::{insert_object, place, spans, unlink, NoteRef};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::SLUR_TYPE;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANoteBeam, GraphicType, Slur};
use crate::time_stamps::measure_of;
use std::collections::HashSet;

/// How many of each kind were cut short, and the first and last measures of those.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Truncated {
    pub slurs: usize,
    pub beams: usize,
    pub hairpins: usize,
    pub octave_signs: usize,
    pub endings: usize,
    pub lines: usize,
    pub measures: Option<(i16, i16)>,
    /// Slurs that were divided or joined. They need their shape again once everything is in
    /// its place.
    pub(super) shaped: Vec<Link>,
}

impl Truncated {
    fn note(&mut self, score: &InterpretedScore, link: Link) {
        let number = measure_of(score, link)
            .and_then(|m| score.get(m))
            .and_then(|o| score.measures.get(&o.header.first_sub_obj)?.first())
            .map_or(0, |m| m.measure_num + score.first_mn_number);
        let (first, last) = self.measures.unwrap_or((number, number));
        self.measures = Some((first.min(number), last.max(number)));
    }
}

fn system_of(score: &InterpretedScore, link: Link) -> Option<Link> {
    find_left(score, link, is_system)
}

/// Whether two objects are in different systems
pub(crate) fn crosses_system(score: &InterpretedScore, a: Link, b: Link) -> bool {
    let systems = system_of(score, a).zip(system_of(score, b));
    systems.is_some_and(|(a, b)| a != b)
}

/// Whether a line can go from one note to another in the next system: both are in one part.
pub(crate) fn can_cross(score: &InterpretedScore, a: NoteRef, b: NoteRef) -> bool {
    let note = |at: NoteRef| {
        let is_sync = matches!(score.get(at.sync).map(|o| &o.data), Some(ObjData::Sync(_)));
        let note = place::notes_of(score, at.sync).get(at.index);
        note.filter(|n| is_sync && !n.rest)
            .map(|n| super::clipboard::part_of(score, n.header.staffn))
    };
    let systems = system_of(score, a.sync).zip(system_of(score, b.sync));
    let is_next = systems
        .is_some_and(|(a, b)| next_system(score, a) == Some(b) || next_system(score, b) == Some(a));
    is_next && note(a).is_some() && note(a) == note(b)
}

fn next_system(score: &InterpretedScore, system: Link) -> Option<Link> {
    find_right(score, system_end(score, system), is_system)
}

/// The last sync in a system for which `is_there`.
fn last_sync(
    score: &InterpretedScore,
    system: Link,
    is_there: impl Fn(&crate::obj_types::ANote) -> bool,
) -> Option<Link> {
    let inside = range(
        score,
        score.get(system)?.header.right,
        system_end(score, system),
    );
    inside.into_iter().rev().find(|&l| {
        let Some(obj) = score.get(l) else {
            return false;
        };
        let notes = score.notes.get(&obj.header.first_sub_obj);
        matches!(obj.data, ObjData::Sync(_)) && notes.is_some_and(|v| v.iter().any(&is_there))
    })
}

/// `FixCrossSysObjects`, for what is between `start` and `end`, or from `start` to the end
/// of the score if `end` comes before it.
pub(super) fn fix(score: &mut InterpretedScore, start: Link, end: Link, truncated: &mut Truncated) {
    let links = range(score, start, end);
    // Beams last: they change which notes have flags, but not where anything is.
    for &link in &links {
        match score.get(link).map(|o| &o.data) {
            Some(ObjData::Slur(_)) => fix_slur(score, link, &links, truncated),
            Some(ObjData::Dynamic(_)) => fix_hairpin(score, link, truncated),
            Some(ObjData::Graphic(_)) => fix_line(score, link, truncated),
            Some(ObjData::Ottava(_)) => fix_ottava(score, link, truncated),
            Some(ObjData::Ending(_)) => fix_ending(score, link, truncated),
            _ => {}
        }
    }
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    // Some old files have slurs that go to something far away, which may be gone now.
    let astray = score.walk().filter(|o| match &o.data {
        ObjData::Slur(s) => !there.contains(&s.first_sync_l) || !there.contains(&s.last_sync_l),
        _ => false,
    });
    for link in astray.map(|o| o.index).collect::<Vec<_>>() {
        unlink(score, link);
    }
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    let mut done = HashSet::new();
    for link in links.into_iter().filter(|l| there.contains(l)) {
        if matches!(score.get(link).map(|o| &o.data), Some(ObjData::BeamSet(_)))
            && !done.contains(&link)
        {
            fix_beam(score, link, truncated, &mut done);
        }
    }
}

fn slur_mut(score: &mut InterpretedScore, link: Link) -> Option<&mut Slur> {
    match score.get_mut(link).map(|o| &mut o.data) {
        Some(ObjData::Slur(s)) => Some(s),
        _ => None,
    }
}

/// `FixCrossSysSlurs`.
fn fix_slur(score: &mut InterpretedScore, link: Link, links: &[Link], truncated: &mut Truncated) {
    let Some(ObjData::Slur(s)) = score.get(link).map(|o| o.data.clone()) else {
        return;
    };
    // The other half may have been taken away already.
    let before = score.get(link).map_or(NILINK, |o| o.header.left);
    let in_list = score.get(before).map(|o| o.header.right) == Some(link);
    if !in_list {
        return;
    }
    let is = |l: Link, kind: fn(&ObjData) -> bool| score.get(l).is_some_and(|o| kind(&o.data));
    let is_measure = |d: &ObjData| matches!(d, ObjData::Measure(_));

    if is(s.last_sync_l, is_system) {
        // The first part
        let other = other_half(score, link).and_then(|other| {
            let ObjData::Slur(second) = &score.get(other)?.data else {
                return None;
            };
            Some((other, second.clone()))
        });
        let system = system_of(score, s.first_sync_l);
        // In one old file, the second part of one is missing.
        let joined = other.filter(|(_, second)| system == system_of(score, second.last_sync_l));
        if let Some((other, second)) = joined {
            // MakeSlurNoncrossSys
            if let Some(s) = slur_mut(score, link) {
                s.last_sync_l = second.last_sync_l;
                s.cross_system = 0;
            }
            unlink(score, other);
            truncated.shaped.push(link);
        } else if let (Some(s), Some(system)) = (slur_mut(score, link), system) {
            s.last_sync_l = system;
        }
        return;
    }
    if is(s.first_sync_l, is_measure) {
        // The second part. In one old file, one ends at a barline, with no first part.
        if !is(s.last_sync_l, |d| matches!(d, ObjData::Sync(_))) {
            unlink(score, link);
            return;
        }
        let mut system = system_of(score, s.last_sync_l);
        // The first part may be in a system that stays, and this now two systems after it.
        // In old files, a second part can be without a first.
        let is_its = |l: &Link| !links.contains(l) && other_half(score, *l) == Some(link);
        let first = other_half(score, link).filter(is_its);
        let first = first.and_then(|l| system_of(score, l));
        let second = first.and_then(|l| next_system(score, l));
        if second.is_some() && second != system {
            let nearest = second.and_then(|l| last_sync(score, l, |n| n.voice == s.voice));
            let Some(nearest) = nearest else {
                remove_slur(score, link);
                return;
            };
            move_slur_end(score, &s, s.last_sync_l, nearest);
            truncated.slurs += 1;
            truncated.note(score, nearest);
            system = second;
            // It has to be in the system that it is drawn in.
            unlink(score, link);
            let bar = system.and_then(|l| find_right(score, l, is_measure));
            let before = bar
                .and_then(|b| score.get(b))
                .map_or(NILINK, |o| o.header.right);
            link_before(score, link, before);
            if let Some(s) = slur_mut(score, link) {
                s.last_sync_l = nearest;
            }
            truncated.shaped.push(link);
        }
        let measure = system.and_then(|l| find_right(score, l, is_measure));
        if let (Some(s), Some(measure)) = (slur_mut(score, link), measure) {
            s.first_sync_l = measure;
        }
        return;
    }

    let (Some(from), Some(to)) = (
        system_of(score, s.first_sync_l),
        system_of(score, s.last_sync_l),
    ) else {
        return;
    };
    if from == to {
        return;
    }
    let Some(second) = next_system(score, from) else {
        return;
    };
    let mut last = s.last_sync_l;
    if to != second {
        let Some(nearest) = last_sync(score, second, |n| n.voice == s.voice) else {
            // It has nowhere to end.
            remove_slur(score, link);
            truncated.slurs += 1;
            truncated.note(score, s.first_sync_l);
            return;
        };
        move_slur_end(score, &s, last, nearest);
        last = nearest;
        truncated.slurs += 1;
        truncated.note(score, s.first_sync_l);
    }
    // MakeSlurCrossSys
    let Some(bar) = find_right(score, second, is_measure) else {
        return;
    };
    if let Some(s) = slur_mut(score, link) {
        s.cross_system = 1;
        s.last_sync_l = from;
    }
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let subs = score.slurs.get(&key).cloned().unwrap_or_default();
    let new_key = score.slurs.keys().max().map_or(1, |k| k + 1);
    let before = score.get(bar).map_or(NILINK, |o| o.header.right);
    let other = insert_object(score, before, SLUR_TYPE, new_key, subs.len(), |header| {
        ObjData::Slur(Slur {
            header,
            cross_system: 1,
            first_sync_l: bar,
            last_sync_l: last,
            ..s
        })
    });
    score.slurs.insert(new_key, subs);
    if let Some(o) = score.get_mut(other) {
        o.header.soft = true;
    }
    truncated.shaped.extend([link, other]);
}

/// `MoveSlurEnd`.
fn move_slur_end(score: &mut InterpretedScore, slur: &Slur, old: Link, new: Link) {
    spans::for_voice(score, old, slur.voice, |n| match slur.tie {
        true => n.tied_l = false,
        false => n.slurred_l = false,
    });
    let main = spans::main_note(score, new, slur.voice).map(|n| n.yqpit);
    spans::for_voice(score, new, slur.voice, |n| {
        if Some(n.yqpit) == main {
            match slur.tie {
                true => n.tied_l = true,
                false => n.slurred_l = true,
            }
        }
    });
}

/// `FixCrossSysBeams`.
fn fix_beam(
    score: &mut InterpretedScore,
    link: Link,
    truncated: &mut Truncated,
    done: &mut HashSet<Link>,
) {
    let Some(ObjData::BeamSet(b)) = score.get(link).map(|o| o.data.clone()) else {
        return;
    };
    // Grace notes and what they belong to are in one measure.
    if b.grace != 0 || (b.cross_system != 0 && b.first_system == 0) {
        return;
    }
    let mut syncs = spans::members(score, link);
    let mut old = vec![link];
    if b.cross_system != 0 {
        let after = range(
            score,
            score.get(link).map_or(NILINK, |o| o.header.right),
            NILINK,
        );
        let other = after
            .into_iter()
            .find(|&l| match score.get(l).map(|o| &o.data) {
                Some(ObjData::BeamSet(o)) => o.voice == b.voice && o.grace == 0,
                _ => false,
            });
        let Some(other) = other else { return };
        let second = spans::members(score, other);
        let one = |syncs: &[Link]| {
            let systems: HashSet<_> = syncs.iter().map(|&s| system_of(score, s)).collect();
            (systems.len() == 1).then(|| systems.into_iter().next().flatten())
        };
        let (first_in, second_in) = (one(&syncs), one(&second));
        if first_in.is_some() && second_in.is_some() && first_in != second_in {
            return;
        }
        syncs.extend(second);
        old.push(other);
    } else {
        let mut systems: Vec<_> = syncs.iter().map(|&s| system_of(score, s)).collect();
        systems.dedup();
        if systems.len() < 2 {
            return;
        }
    }

    // MakeBeamCrossSys and MakeBeamNoncrossSys: make it again, in as many parts as systems.
    for beam in old {
        spans::remove_beam(score, beam);
        done.insert(beam);
    }
    let count = syncs.len();
    let made = spans::beam_notes(score, &syncs, b.voice).unwrap_or_default();
    done.extend(made.iter().copied());
    let key =
        |score: &InterpretedScore, l: Link| score.get(l).map_or(NILINK, |o| o.header.first_sub_obj);
    let parts: Vec<Vec<ANoteBeam>> = made
        .iter()
        .map(|&l| {
            score
                .notebeams
                .get(&key(score, l))
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    if made.len() > 2 || parts.iter().map(Vec::len).sum::<usize>() != count {
        truncated.beams += 1;
        truncated.note(score, syncs[0]);
    }
}

/// Where something that has to end in the system of `sync` ends: just short of its right
/// edge, from `sync`.
fn to_right_edge(score: &InterpretedScore, system: Link, sync: Link) -> Ddist {
    let xd = |l: Link| score.get(l).map_or(0, |o| o.header.xd as i32);
    let at = xd(sync) + measure_of(score, sync).filter(|&m| m != sync).map_or(0, xd);
    (staff_length(score, system) - 4 * 16 - at) as Ddist
}

/// `FixCrossSysHairpins`.
fn fix_hairpin(score: &mut InterpretedScore, link: Link, truncated: &mut Truncated) {
    let Some(obj) = score.get(link) else { return };
    let ObjData::Dynamic(d) = &obj.data else {
        return;
    };
    let key = obj.header.first_sub_obj;
    let staffn = score
        .dynamics
        .get(&key)
        .and_then(|v| v.first())
        .map_or(1, |d| d.header.staffn);
    let is_hairpin = matches!(d.dynamic_type, 22 | 23) && d.last_sync_l != NILINK;
    let from = system_of(score, d.first_sync_l);
    let Some(from) = from.filter(|&f| is_hairpin && system_of(score, d.last_sync_l) != Some(f))
    else {
        return;
    };
    let Some(last) = last_sync(score, from, |n| n.header.staffn == staffn) else {
        return;
    };
    let end = to_right_edge(score, from, last);
    if let Some(ObjData::Dynamic(d)) = score.get_mut(link).map(|o| &mut o.data) {
        d.last_sync_l = last;
    }
    for d in score.dynamics.get_mut(&key).into_iter().flatten() {
        d.endxd = end;
    }
    truncated.hairpins += 1;
    truncated.note(score, link);
}

/// `FixCrossSysDrawObjs`.
fn fix_line(score: &mut InterpretedScore, link: Link, truncated: &mut Truncated) {
    let Some(ObjData::Graphic(g)) = score.get(link).map(|o| &o.data) else {
        return;
    };
    if g.graphic_type != GraphicType::GrDraw as i8 || g.last_obj == NILINK {
        return;
    }
    // Slides go on to their note, in two parts.
    let yd = score.get(link).map_or(0, |o| o.header.yd);
    if super::tab::slide_notes(score, g, yd).is_some() {
        return;
    }
    let from = system_of(score, g.first_obj);
    let Some(from) = from.filter(|&f| system_of(score, g.last_obj) != Some(f)) else {
        return;
    };
    // OG takes whatever object is last, even if that has no place of its own.
    let Some(last) = last_sync(score, from, |_| true) else {
        return;
    };
    let end = to_right_edge(score, from, last);
    if let Some(ObjData::Graphic(g)) = score.get_mut(link).map(|o| &mut o.data) {
        g.last_obj = last;
        g.info = end;
    }
    truncated.lines += 1;
    truncated.note(score, link);
}

/// `FixCrossSysEndings`.
fn fix_ending(score: &mut InterpretedScore, link: Link, truncated: &mut Truncated) {
    let Some(ObjData::Ending(e)) = score.get(link).map(|o| &o.data) else {
        return;
    };
    let staffn = e.ext_header.staffn;
    let from = system_of(score, e.first_obj_l);
    let crosses = |f: &Link| e.last_obj_l != NILINK && system_of(score, e.last_obj_l) != Some(*f);
    let Some(from) = from.filter(crosses) else {
        return;
    };
    let Some(last) = last_sync(score, from, |n| n.header.staffn == staffn) else {
        return;
    };
    let end = to_right_edge(score, from, last);
    if let Some(ObjData::Ending(e)) = score.get_mut(link).map(|o| &mut o.data) {
        e.last_obj_l = last;
        e.endxd = end;
        e.no_r_cutoff = 1;
    }
    truncated.endings += 1;
    truncated.note(score, link);
}

/// `FixCrossSysOttavas`: the notes after the system break are written where they sound.
fn fix_ottava(score: &mut InterpretedScore, link: Link, truncated: &mut Truncated) {
    let Some(ObjData::Ottava(o)) = score.get(link).map(|o| &o.data) else {
        return;
    };
    let staffn = o.ext_header.staffn;
    let syncs = spans::members(score, link);
    let Some(from) = syncs.first().and_then(|&s| system_of(score, s)) else {
        return;
    };
    let beyond: Vec<Link> = syncs
        .into_iter()
        .filter(|&s| system_of(score, s) != Some(from))
        .collect();
    if beyond.is_empty() {
        return;
    }
    for sync in beyond {
        let half_lines = ottava_offset(score, sync, staffn);
        let ctx = get_context_at(score, sync, staffn);
        let spaces = (2 * (ctx.staff_lines as i32 - 1)).max(1);
        let up = (half_lines as i32 * ctx.staff_height as i32 / spaces) as Ddist;
        spans::remove_from_ottava(score, link, sync);
        let mut voices = HashSet::new();
        // UnOttavaSync, or UnOttavaGRSync
        let Some(obj) = score.get(sync) else { continue };
        let key = obj.header.first_sub_obj;
        let notes = match obj.data {
            ObjData::GrSync(_) => score.grnotes.get_mut(&key),
            _ => score.notes.get_mut(&key),
        };
        for n in notes.into_iter().flatten() {
            if n.header.staffn == staffn && n.in_ottava {
                n.in_ottava = false;
                n.yqpit = (n.yqpit as i16 - 2 * half_lines) as _;
                n.yd -= up;
                n.ystem -= up;
                voices.insert((n.voice, n.beamed));
            }
        }
        for (voice, _) in voices.into_iter().filter(|(_, beamed)| !beamed) {
            fix_sync_voice(score, sync, voice);
        }
    }
    if let Some(ObjData::Ottava(o)) = score.get_mut(link).map(|o| &mut o.data) {
        o.no_cutoff = 1;
    }
    truncated.octave_signs += 1;
    truncated.note(score, link);
}
