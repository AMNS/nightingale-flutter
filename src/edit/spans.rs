//! Beams, tuplets and octave signs around an edited note.
//!
//! Port of `AddNoteFixBeams`, `AddNoteFixTuplets` and `AddNoteFixOttavas` (OG
//! Utilities/InsUtils.cp), and the parts of CFilesBoth/Beam.cp and
//! CFilesEditor/Delete.cp they rely on. As in OG, a beam that changes is removed
//! and made again. OG sets stems before respacing; here `slant_beam` comes after,
//! so that they end on the beam.
//!
//! A beam that goes on in the next system is two objects, each with the notes of one system.

use super::clarify::Meter;
use super::notes::{fix_sync_voice, set_beamed_ystem, voice_role};
use super::{insert_object, unlink, EditError};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::BEAMSET_TYPE;
use crate::draw::draw_beam::{analyze, flag_leading};
use crate::duration::simple_l_dur;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, ANoteBeam, ANoteOttava, BeamSet, Context, ExtObjHeader};
use crate::objects::VoiceRole;
use crate::prefs;
use crate::time_stamps::{measure_of, time_sig_at};
use crate::utility::{calc_ystem, nflags};
use std::collections::HashSet;

/// The beam, tuplet and octave sign that cover a place, if any.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Spans {
    pub beam: Option<Link>,
    pub tuplet: Option<Link>,
    pub ottava: Option<Link>,
}

/// The syncs a beam, tuplet or octave sign includes.
pub(crate) fn members(score: &InterpretedScore, link: Link) -> Vec<Link> {
    let Some(obj) = score.get(link) else {
        return Vec::new();
    };
    let key = &obj.header.first_sub_obj;
    match &obj.data {
        ObjData::BeamSet(b) if b.grace == 0 => {
            let subs = score.notebeams.get(key).into_iter().flatten();
            subs.map(|s| s.bp_sync).collect()
        }
        ObjData::Tuplet(_) => {
            let subs = score.tuplets.get(key).into_iter().flatten();
            subs.map(|s| s.tp_sync).collect()
        }
        ObjData::Ottava(_) => {
            let subs = score.ottavas.get(key).into_iter().flatten();
            subs.map(|s| s.op_sync).collect()
        }
        _ => Vec::new(),
    }
}

/// What covers the place just before `at`, for a note in this voice and staff.
/// With `inclusive`, also what starts at `at`.
pub fn spans_at(
    score: &InterpretedScore,
    at: Link,
    voice: i8,
    staffn: i8,
    inclusive: bool,
) -> Spans {
    let mut found = Spans::default();
    // These objects come before their first sync, so none starts to the right.
    let mut before = HashSet::new();
    let mut cur = score.get(at).map_or(NILINK, |o| o.header.left);
    while let Some(obj) = score.get(cur) {
        let slot = match &obj.data {
            ObjData::BeamSet(b) if b.voice == voice => Some(&mut found.beam),
            ObjData::Tuplet(t) if t.voice == voice => Some(&mut found.tuplet),
            ObjData::Ottava(o) if o.ext_header.staffn == staffn => Some(&mut found.ottava),
            _ => None,
        };
        if let Some(slot) = slot.filter(|s| s.is_none()) {
            let syncs = members(score, cur);
            let started = syncs.iter().any(|s| before.contains(s));
            let continues = syncs.iter().any(|s| !before.contains(s));
            if continues && (started || (inclusive && syncs.contains(&at))) {
                *slot = Some(cur);
            }
        }
        before.insert(cur);
        cur = obj.header.left;
    }
    found
}

pub(super) fn voice_notes(score: &InterpretedScore, sync: Link, voice: i8) -> Vec<&ANote> {
    let Some(obj) = score.get(sync) else {
        return Vec::new();
    };
    match obj.data {
        ObjData::Sync(_) => {
            let notes = score.notes.get(&obj.header.first_sub_obj);
            let notes = notes.into_iter().flatten();
            notes.filter(|n| n.voice == voice).collect()
        }
        _ => Vec::new(),
    }
}

/// `FindMainNote`: the note with the stem, or the only one.
pub(super) fn main_note(score: &InterpretedScore, sync: Link, voice: i8) -> Option<&ANote> {
    let notes = voice_notes(score, sync, voice);
    let stemmed = notes.iter().find(|n| n.ystem != n.yd);
    stemmed.or(notes.first()).copied()
}

pub(super) fn for_voice(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
    f: impl Fn(&mut ANote),
) {
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get_mut(&key).into_iter().flatten();
    notes.filter(|n| n.voice == voice).for_each(f);
}

/// A beam that has been taken away, and what is needed to make it again.
#[derive(Debug, Clone)]
pub struct RemovedBeam {
    pub(super) syncs: Vec<Link>,
    voice: i8,
    beam_rests: u8,
    thin: u8,
    feather: u8,
    /// The half in the other system
    other: Option<Link>,
}

/// `RemoveBeam`, with stems as for notes that are not beamed.
pub fn remove_beam(score: &mut InterpretedScore, beam: Link) -> Option<RemovedBeam> {
    let syncs = members(score, beam);
    let obj = score.get(beam)?;
    let ObjData::BeamSet(b) = &obj.data else {
        return None;
    };
    let removed = RemovedBeam {
        voice: b.voice,
        beam_rests: b.beam_rests,
        thin: b.thin,
        feather: b.feather,
        other: other_half(score, beam),
        syncs,
    };
    let key = obj.header.first_sub_obj;
    if let Some(other) = removed.other {
        set_half(score, other, None);
    }
    unlink(score, beam);
    score.notebeams.remove(&key);
    for &sync in &removed.syncs {
        for_voice(score, sync, removed.voice, |n| n.beamed = false);
        fix_sync_voice(score, sync, removed.voice);
    }
    Some(removed)
}

/// `CountBeamable`, except that it gives the syncs a beam over these would include:
/// none if any has a note without flags or in another beam. Rests are left out
/// unless `beam_rests`, but a rest at either end counts.
fn beamable(score: &InterpretedScore, syncs: &[Link], voice: i8, beam_rests: bool) -> Vec<Link> {
    let mut included = Vec::new();
    let mut any_note = false;
    for (i, &sync) in syncs.iter().enumerate() {
        let Some(note) = main_note(score, sync, voice) else {
            continue;
        };
        if note.rest && !beam_rests {
            if i == 0 || i == syncs.len() - 1 {
                included.push(sync);
            }
            continue;
        }
        if nflags(note.header.sub_type) < 1 || note.beamed {
            return Vec::new();
        }
        any_note = true;
        included.push(sync);
    }
    if !any_note || included.len() < 2 {
        included.clear();
    }
    included
}

/// Make a removed beam again now that `changed`, one of its syncs or one added
/// among them, is different: over everything if that can be beamed, else over what
/// is on each side. Returns the new beams, whose stems `slant_beam` must set.
pub fn beam_again(
    score: &mut InterpretedScore,
    old: &RemovedBeam,
    changed: Link,
) -> Result<Vec<Link>, EditError> {
    // The voice's syncs there are now, from the first of the beam's to the last.
    let still: HashSet<Link> = old.syncs.iter().copied().collect();
    let all = score.walk().map(|o| o.index);
    let mut syncs: Vec<Link> = all
        .filter(|&s| !voice_notes(score, s, old.voice).is_empty())
        .collect();
    let first = syncs.iter().position(|s| still.contains(s));
    let last = syncs.iter().rposition(|s| still.contains(s));
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(Vec::new());
    };
    syncs.truncate(last + 1);
    syncs.drain(..first);

    let rests = old.beam_rests != 0;
    let whole = beamable(score, &syncs, old.voice, rests);
    let parts = if whole.is_empty() {
        let at = syncs.iter().position(|&s| s == changed);
        let (left, right) = at.map_or((&syncs[..], &[][..]), |i| (&syncs[..i], &syncs[i + 1..]));
        vec![
            beamable(score, left, old.voice, rests),
            beamable(score, right, old.voice, rests),
        ]
    } else {
        vec![whole]
    };
    let mut beams = Vec::new();
    for part in parts.iter().filter(|p| !p.is_empty()) {
        beams.push(create_beam(score, part, old)?);
    }
    Ok(beams)
}

/// Which way the fractional beam of the second of these notes points, between the first and
/// the third: away from a rest, or else as the meter has it. OG has it always go left.
fn fraction_goes_left(score: &InterpretedScore, syncs: &[Link], notes: &[&ANote]) -> bool {
    let (&[a, b, c, ..], &[before, own, after, ..]) = (syncs, notes) else {
        return true;
    };
    // Strengths don't mean anything in tuplets.
    if before.in_tuplet || own.in_tuplet || after.in_tuplet {
        return true;
    }
    let time = |sync: Link| match score.get(sync).map(|o| &o.data) {
        Some(ObjData::Sync(s)) => s.time_stamp as i32,
        _ => 0,
    };
    let times = [a, b, c].map(time);
    let is_next = |note: &ANote, from: i32, to: i32| {
        !note.rest && from + simple_l_dur(note.header.sub_type, note.ndots) >= to
    };
    // A note in another measure is as far as a rest.
    let joins_left = !before.rest && times[0] < times[1] && is_next(before, times[0], times[1]);
    let joins_right = !after.rest && times[1] < times[2] && is_next(own, times[1], times[2]);
    if joins_left != joins_right {
        return joins_left;
    }
    let Some((num, denom)) = time_sig_at(score, b, own.header.staffn) else {
        return true;
    };
    let (num, denom) = (num as i32, denom as i32);
    !joins_right || Meter { num, denom }.fraction_goes_left(times)
}

/// `AddNewBeam`, and the part of `FillSlantBeam` that says where secondary and
/// fractional beams start and end.
pub(super) fn create_beam(
    score: &mut InterpretedScore,
    syncs: &[Link],
    like: &RemovedBeam,
) -> Result<Link, EditError> {
    let voice = like.voice;
    let notes: Vec<&ANote> = syncs
        .iter()
        .filter_map(|&s| main_note(score, s, voice))
        .collect();
    // `CheckBeamStaves`
    let staves = notes.iter().map(|n| n.header.staffn);
    let staffn = staves.clone().min().unwrap_or(1);
    let bottom = staves.max().unwrap_or(1);
    if bottom > staffn + 1 {
        return Err(EditError::BeamStaves);
    }
    let flags: Vec<i8> = notes
        .iter()
        .map(|n| nflags(n.header.sub_type) as i8)
        .collect();
    let subs = syncs.iter().enumerate().map(|(i, &bp_sync)| {
        let mut left = flags[i] - i.checked_sub(1).map_or(0, |j| flags[j]);
        let mut right = flags[i] - flags.get(i + 1).copied().unwrap_or(0);
        let fracs = if left > 0 && right > 0 {
            left.min(right)
        } else {
            0
        };
        left -= fracs;
        right -= fracs;
        let (startend, frac_go_left) = if left > 0 {
            (left, false)
        } else if right > 0 {
            (-right, true)
        } else {
            (
                0,
                i > 0
                    && (fracs == 0 || fraction_goes_left(score, &syncs[i - 1..], &notes[i - 1..])),
            )
        };
        ANoteBeam {
            next: NILINK,
            bp_sync,
            startend,
            fracs: fracs as u8,
            frac_go_left: frac_go_left as u8,
            filler: 0,
        }
    });
    let subs: Vec<ANoteBeam> = subs.collect();

    let key = score.notebeams.keys().max().map_or(1, |k| k + 1);
    let (beam_rests, thin) = (like.beam_rests, like.thin);
    let beam = insert_object(score, syncs[0], BEAMSET_TYPE, key, subs.len(), |header| {
        ObjData::BeamSet(BeamSet {
            header,
            ext_header: ExtObjHeader { staffn },
            voice,
            thin,
            beam_rests,
            feather: like.feather,
            grace: 0,
            first_system: 0,
            cross_staff: (bottom > staffn) as u8,
            cross_system: 0,
        })
    });
    score.notebeams.insert(key, subs);
    for &sync in syncs {
        for_voice(score, sync, voice, |n| n.beamed = true);
    }
    if let Some(other) = like.other {
        join_halves(score, beam, other);
    }
    Ok(beam)
}

/// Say whether a beam is the first or second half of one that goes across systems, or neither.
fn set_half(score: &mut InterpretedScore, beam: Link, is_first: Option<bool>) {
    if let Some(ObjData::BeamSet(b)) = score.get_mut(beam).map(|o| &mut o.data) {
        b.cross_system = is_first.is_some() as u8;
        b.first_system = is_first.unwrap_or(false) as u8;
    }
}

/// The half in the other system of a beam that goes across systems
pub(crate) fn other_half(score: &InterpretedScore, beam: Link) -> Option<Link> {
    let ObjData::BeamSet(b) = &score.get(beam)?.data else {
        return None;
    };
    if b.cross_system == 0 {
        return None;
    }
    let (voice, is_first) = (b.voice, b.first_system != 0);
    let mut cur = beam;
    loop {
        let header = &score.get(cur)?.header;
        cur = if is_first { header.right } else { header.left };
        match &score.get(cur)?.data {
            ObjData::BeamSet(b) if b.voice == voice && b.grace == 0 => {
                let is_it = b.cross_system != 0 && (b.first_system != 0) != is_first;
                return is_it.then_some(cur);
            }
            _ => {}
        }
    }
}

/// Make two beams the halves of one if they are in systems next to each other, with nothing
/// of their voice between them.
fn join_halves(score: &mut InterpretedScore, a: Link, b: Link) {
    let ends = |beam: Link| {
        let syncs = members(score, beam);
        syncs.first().copied().zip(syncs.last().copied())
    };
    let (Some(a_ends), Some(b_ends)) = (ends(a), ends(b)) else {
        return;
    };
    let voice = match score.get(a).map(|o| &o.data) {
        Some(ObjData::BeamSet(b)) => b.voice,
        _ => return,
    };
    let next_to = |from: Link, to: Link| {
        let mut systems = 0;
        let mut cur = score.get(from).map_or(NILINK, |o| o.header.right);
        while let Some(obj) = score.get(cur).filter(|_| cur != to) {
            match obj.data {
                ObjData::System(_) => systems += 1,
                ObjData::Sync(_) if voice_notes(score, cur, voice).iter().any(|n| !n.rest) => {
                    return false
                }
                _ => {}
            }
            cur = obj.header.right;
        }
        cur == to && systems == 1
    };
    let (first, second) = if next_to(a_ends.1, b_ends.0) {
        (a, b)
    } else if next_to(b_ends.1, a_ends.0) {
        (b, a)
    } else {
        return;
    };
    set_half(score, first, Some(true));
    set_half(score, second, Some(false));
}

/// `CreateBeams`: beam notes of one voice, in order. Where one of the voice's that is
/// not among them comes between, the beam ends. If only the system ends, it goes on in the
/// next, as long as there are two notes for it there.
pub fn beam_notes(
    score: &mut InterpretedScore,
    syncs: &[Link],
    voice: i8,
) -> Result<Vec<Link>, EditError> {
    let wanted: HashSet<Link> = syncs.iter().copied().collect();
    let mut runs = vec![Vec::new()];
    for obj in score.walk() {
        match &obj.data {
            ObjData::System(_) => runs.push(Vec::new()),
            ObjData::Sync(_) if wanted.contains(&obj.index) => {
                runs.last_mut().expect("never empty").push(obj.index)
            }
            ObjData::Sync(_) if !voice_notes(score, obj.index, voice).is_empty() => {
                runs.push(Vec::new())
            }
            _ => {}
        }
    }
    let like = RemovedBeam {
        syncs: Vec::new(),
        voice,
        beam_rests: super::beaming::beam_rests(score) as u8,
        thin: 0,
        feather: 0,
        other: None,
    };
    let mut beams = Vec::new();
    for run in runs {
        let run = beamable(score, &run, voice, like.beam_rests != 0);
        if !run.is_empty() {
            beams.push(create_beam(score, &run, &like)?);
        }
    }
    for pair in beams.windows(2) {
        join_halves(score, pair[0], pair[1]);
    }
    for &beam in &beams {
        slant_beam(score, beam, None);
    }
    Ok(beams)
}

/// `UnbeamV`: take these notes out of their beams, and beam what is left of each beam on
/// either side.
pub fn unbeam_notes(
    score: &mut InterpretedScore,
    syncs: &[Link],
    voice: i8,
) -> Result<bool, EditError> {
    let is_voices = |o: &&crate::ngl::interpret::InterpretedObject| match &o.data {
        ObjData::BeamSet(b) => b.voice == voice && b.grace == 0,
        _ => false,
    };
    let beams: Vec<Link> = score.walk().filter(is_voices).map(|o| o.index).collect();
    let mut any = false;
    for beam in beams {
        let inside = members(score, beam);
        let first = inside.iter().position(|s| syncs.contains(s));
        let last = inside.iter().rposition(|s| syncs.contains(s));
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        let Some(old) = remove_beam(score, beam) else {
            continue;
        };
        any = true;
        for rest in [&inside[..first], &inside[last + 1..]] {
            let rest = beamable(score, rest, voice, old.beam_rests != 0);
            if !rest.is_empty() {
                let beam = create_beam(score, &rest, &old)?;
                slant_beam(score, beam, None);
            }
        }
    }
    Ok(any)
}

/// The role to use when notes of a beam have only moved (`Rebeam`): if other
/// voices share its staff, stems keep their direction.
pub fn role_for_moved(score: &InterpretedScore, beam: Link) -> Option<VoiceRole> {
    let Some(ObjData::BeamSet(b)) = score.get(beam).map(|o| &o.data) else {
        return None;
    };
    let (voice, staffn) = (b.voice, b.ext_header.staffn);
    let syncs = members(score, beam);
    let shared = syncs.iter().any(|&s| {
        let key = score.get(s).map_or(NILINK, |o| o.header.first_sub_obj);
        let mut notes = score.notes.get(&key).into_iter().flatten();
        notes.any(|n| n.header.staffn == staffn && n.voice != voice)
    });
    let first = main_note(score, *syncs.first()?, voice)?;
    shared.then_some(if first.ystem < first.yd {
        VoiceRole::Upper
    } else {
        VoiceRole::Lower
    })
}

/// Set the stems of a beam's notes: `CalcBeamYLevel`, `GetBeamEndYStems` and
/// `SlantBeamNoteStems`. The voice's own role is used unless one is given. As in OG, beams
/// across staves or systems are level.
pub fn slant_beam(score: &mut InterpretedScore, beam: Link, role: Option<VoiceRole>) {
    let syncs = members(score, beam);
    let Some(ObjData::BeamSet(b)) = score.get(beam).map(|o| &o.data) else {
        return;
    };
    let (voice, staffn) = (b.voice, b.ext_header.staffn);
    let (cross_staff, cross_system) = (b.cross_staff != 0, b.cross_system != 0);
    if cross_staff {
        // `GetCrossStaffYLevel`: halfway between the staves
        let height = syncs
            .first()
            .map_or(0, |&s| get_context_at(score, s, staffn).staff_height);
        let level = (staff_distance(score, beam) + height) / 2;
        lay_stems(score, beam, level, level, true);
        return;
    }
    let role = role.unwrap_or_else(|| voice_role(score, voice, staffn));
    let (Some(&first), Some(&last)) = (syncs.first(), syncs.last()) else {
        return;
    };
    let ctx = get_context_at(score, first, staffn);
    let engraving = prefs::with(|p| p.engraving);
    let stem_len = match role {
        VoiceRole::Single => engraving.stem,
        _ => engraving.stem_two_voices,
    } as i16;

    let heads: Vec<(Link, Ddist, i8)> = syncs
        .iter()
        .flat_map(|&s| {
            let notes = voice_notes(score, s, voice);
            notes.into_iter().map(move |n| (s, n.yd, n.header.sub_type))
        })
        .collect();
    let high = heads.iter().map(|h| h.1).min().unwrap_or(0);
    let low = heads.iter().map(|h| h.1).max().unwrap_or(0);
    let mid = ctx.staff_height / 2;
    let stem_up = match role {
        VoiceRole::Single if high > mid && low > mid => true,
        VoiceRole::Single if high < mid && low < mid => false,
        VoiceRole::Single => (low - mid).abs() > (high - mid).abs(),
        VoiceRole::Upper => true,
        VoiceRole::Lower => false,
    };
    let stem_end = |yd: Ddist, flags| stem_end(yd, flags, !stem_up, stem_len, &ctx);

    // The sync whose stem would end furthest out sets the beam's level.
    let mut level = stem_end(if stem_up { low } else { high }, 0);
    let mut base = first;
    let mut furthest: Option<Ddist> = None;
    for &(sync, yd, l_dur) in &heads {
        let end = stem_end(yd, nflags(l_dur));
        let further = |a: Ddist, b: Ddist| if stem_up { a <= b } else { a >= b };
        if furthest.is_none_or(|f| further(end, f)) {
            furthest = Some(end);
            base = sync;
        }
        if further(end, level) {
            level = end;
        }
    }

    let end_of = |sync: Link| {
        main_note(score, sync, voice).map_or(level, |n| stem_end(n.yd, nflags(n.header.sub_type)))
    };
    if cross_system {
        lay_stems(score, beam, level, level, false);
        return;
    }
    let slope = (end_of(first) - end_of(last)) as f64 * engraving.beam_slope as f64 / 100.0;
    let xd = |link: Link| score.get(link).map_or(0, |o| o.header.xd as i32);
    let sys_xd = |link: Link| xd(link) + measure_of(score, link).map_or(0, xd);
    let start = sys_xd(first);
    let length = (sys_xd(last) - start) as f64;
    if length == 0.0 {
        lay_stems(score, beam, level, level, false);
        return;
    }
    let along = |sync: Link| (sys_xd(sync) - start) as f64 / length;
    let first_ystem = level + (slope * along(base)) as Ddist;
    let last_ystem = first_ystem - slope as Ddist;
    lay_stems(score, beam, first_ystem, last_ystem, false);
}

/// How far the lower staff of a beam across staves is below the upper one; 0 for others
fn staff_distance(score: &InterpretedScore, beam: Link) -> Ddist {
    match score.get(beam).map(|o| &o.data) {
        Some(ObjData::BeamSet(b)) if b.cross_staff != 0 => {
            let top = |staffn| get_context_at(score, beam, staffn).staff_top;
            top(b.ext_header.staffn + 1) - top(b.ext_header.staffn)
        }
        _ => 0,
    }
}

/// The stem of each sync in a beam: its note, how far its staff is below the beam's, and how
/// much longer than to the beam's line it is.
struct BeamStem<'a> {
    note: &'a ANote,
    down: Ddist,
    more: Ddist,
}

/// `ExtendStems`: in a center beam, which has stems in both directions, those have to overlap.
fn beam_stems(score: &InterpretedScore, beam: Link) -> Option<Vec<BeamStem<'_>>> {
    let obj = score.get(beam)?;
    let ObjData::BeamSet(b) = &obj.data else {
        return None;
    };
    let staffn = b.ext_header.staffn;
    let subs = score.notebeams.get(&obj.header.first_sub_obj)?;
    let notes = subs.iter().map(|s| main_note(score, s.bp_sync, b.voice));
    let notes: Vec<&ANote> = notes.collect::<Option<_>>()?;
    let stems_up: Vec<bool> = notes.iter().map(|n| n.ystem < n.yd).collect();
    let stacking = analyze(subs, &stems_up);
    let ctx = get_context_at(score, subs.first()?.bp_sync, staffn);
    let space = ctx.staff_height / (ctx.staff_lines as Ddist - 1).max(1);
    let thick = space / if b.thin != 0 { 4 } else { 2 };
    let distance = staff_distance(score, beam);
    let stems = notes.into_iter().enumerate().map(|(i, note)| {
        let (above, below) = (stacking.above[i] as Ddist, stacking.below[i] as Ddist);
        let levels = stacking.primary as Ddist - 1 + above;
        let more = match (stacking.way, stems_up[i]) {
            (0, true) => -(thick + levels * flag_leading(space)),
            (0, false) => below * flag_leading(space),
            _ => 0,
        };
        let down = if note.header.staffn == staffn {
            0
        } else {
            distance
        };
        BeamStem { note, down, more }
    });
    Some(stems.collect())
}

/// Where the line of a beam is at its first and last stems, from the top of its staff
pub(super) fn beam_line(score: &InterpretedScore, beam: Link) -> Option<(Ddist, Ddist)> {
    let stems = beam_stems(score, beam)?;
    let y = |s: &BeamStem| s.note.ystem + s.down - s.more;
    Some((y(stems.first()?), y(stems.last()?)))
}

/// `SlantBeamNoteStems` and `ExtendStems`: end the stems on a line between two places, as
/// `beam_line` gives them. With `by_staff`, stems on the upper staff go down and on the lower
/// up; otherwise they go to where the line is.
pub(super) fn lay_stems(
    score: &mut InterpretedScore,
    beam: Link,
    first: Ddist,
    last: Ddist,
    by_staff: bool,
) {
    let syncs = members(score, beam);
    let Some(stems) = beam_stems(score, beam) else {
        return;
    };
    let upper = score.get(beam).map(|o| &o.data);
    let upper = match upper {
        Some(ObjData::BeamSet(b)) => b.ext_header.staffn,
        _ => return,
    };
    let voice = stems.first().map_or(0, |s| s.note.voice);
    let places = syncs.iter().zip(&stems);
    let places: Vec<(Link, i32, Ddist, bool)> = places
        .map(|(&sync, s)| {
            let x = score.sys_rel_xd(sync) + s.note.xd as i32;
            (sync, x, s.down, s.note.header.staffn == upper)
        })
        .collect();
    let start = places.first().map_or(0, |p| p.1);
    let length = places.last().map_or(0, |p| p.1 - start).max(1) as f64;
    for (sync, x, down, on_upper) in places {
        let along = (x - start) as f64 / length;
        let y = first + ((last - first) as f64 * along) as Ddist - down;
        set_beamed_ystem(score, sync, voice, y, by_staff.then_some(on_upper));
    }
    let more = beam_stems(score, beam).unwrap_or_default();
    let more: Vec<Ddist> = more.iter().map(|s| s.more).collect();
    for (sync, more) in syncs.into_iter().zip(more).filter(|(_, more)| *more != 0) {
        let main = main_note(score, sync, voice).map(|n| (n.yd, n.ystem));
        let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
        let mut notes = score.notes.get_mut(&key).into_iter().flatten();
        if let Some(n) = notes.find(|n| n.voice == voice && Some((n.yd, n.ystem)) == main) {
            n.ystem += more;
        }
    }
}

fn stem_end(yd: Ddist, flags: i16, stem_down: bool, stem_len: i16, ctx: &Context) -> Ddist {
    let lines = ctx.staff_lines as i16;
    calc_ystem(
        yd,
        flags,
        stem_down,
        ctx.staff_height,
        lines,
        stem_len,
        false,
    )
}

/// `UntupleObj`: take a tuplet away, leaving its notes with their full durations.
/// Without `rescale`, play durations stay as they are (`DelTupletForSync`).
pub fn remove_tuplet(score: &mut InterpretedScore, tuplet: Link, rescale: bool) {
    let syncs = members(score, tuplet);
    let Some(obj) = score.get(tuplet) else { return };
    let ObjData::Tuplet(t) = &obj.data else {
        return;
    };
    let voice = t.voice;
    let (num, denom) = (t.acc_num as i32, (t.acc_denom as i32).max(1));
    let free = super::tuplets::take_out(score, tuplet);
    for sync in syncs {
        for_voice(score, sync, voice, |n| {
            n.in_tuplet &= !free.contains(&sync);
            if rescale {
                n.play_dur = (n.play_dur as i32 * num / denom) as i16;
            }
        });
    }
}

/// The same for the one around it too, if it is inside another.
pub fn remove_tuplets(score: &mut InterpretedScore, tuplet: Link, rescale: bool) {
    let outer = super::tuplets::around(score, tuplet);
    remove_tuplet(score, tuplet, rescale);
    if let Some(outer) = outer {
        remove_tuplet(score, outer, rescale);
    }
}

/// Take a new sync into an octave sign that is across it, before its note is set
/// up, so the note gets the right pitch.
pub fn add_to_ottava(score: &mut InterpretedScore, ottava: Link, sync: Link) {
    if members(score, ottava).contains(&sync) {
        return;
    }
    // Subobjects are in order. Its place is before the first that comes later.
    let mut later = HashSet::new();
    let mut cur = sync;
    while let Some(obj) = score.get(cur) {
        later.insert(cur);
        cur = obj.header.right;
    }
    let key = score.get(ottava).map_or(NILINK, |o| o.header.first_sub_obj);
    let Some(subs) = score.ottavas.get_mut(&key) else {
        return;
    };
    let at = subs.iter().position(|s| later.contains(&s.op_sync));
    let new = ANoteOttava {
        next: NILINK,
        op_sync: sync,
    };
    subs.insert(at.unwrap_or(subs.len()), new);
    let n = subs.len();
    super::set_n_entries(score, ottava, n);
}

/// `DelOttavaForSync`: take a sync out of an octave sign, and the sign away if it
/// was the only one.
pub fn remove_from_ottava(score: &mut InterpretedScore, ottava: Link, sync: Link) {
    let key = score.get(ottava).map_or(NILINK, |o| o.header.first_sub_obj);
    let Some(subs) = score.ottavas.get_mut(&key) else {
        return;
    };
    subs.retain(|s| s.op_sync != sync);
    let n = subs.len();
    if n == 0 {
        unlink(score, ottava);
        score.ottavas.remove(&key);
    } else {
        super::set_n_entries(score, ottava, n);
    }
}

/// `HasTupleAcross`: the staff of a tuplet with notes on both sides of the place just
/// before `at`.
pub fn tuplet_across(score: &InterpretedScore, at: Link) -> Option<i8> {
    let before: HashSet<Link> = score
        .walk()
        .map(|o| o.index)
        .take_while(|&l| l != at)
        .collect();
    let across = score.walk().find_map(|o| match &o.data {
        ObjData::Tuplet(t) => {
            let syncs = members(score, o.index);
            let some = syncs.iter().any(|s| before.contains(s));
            let all = syncs.iter().all(|s| before.contains(s));
            (some && !all).then_some(t.ext_header.staffn)
        }
        _ => None,
    });
    across
}
