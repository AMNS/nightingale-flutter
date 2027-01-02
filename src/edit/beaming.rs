//! Beam by Beat, Break Beam Before, Flip Fractional Beam and Flip Direction.
//!
//! Port of CFilesEditor/AutoBeam.cp, CFilesEditor/BeamBreak.cp, `DoFlipFractionalBeam`
//! (CFilesBoth/Beam.cp) and `FlipSelDirection`.

use super::notes::arrange_chord;
use super::spans::{
    beam_line, beam_notes, create_beam, lay_stems, main_note, members, remove_beam, slant_beam,
    unbeam_notes,
};
use super::EditError;
use crate::basic_types::{Link, NILINK};
use crate::context::get_context_at;
use crate::draw::draw_beam::STEMLETS;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::objects::VoiceRole;
use crate::utility::nflags;
use std::collections::HashSet;

/// Duration of a whole note, in PDUR ticks.
const WHOLE: i32 = 1920;

/// `CreateNBeamBeatList`: the times in a measure that beams don't go across, for the shipped
/// `config.autoBeamOptions` of 0. A fraction of a tick doesn't matter: times are whole.
fn beam_breaks(num: i32, denom: i32) -> Vec<i32> {
    let denom = denom.max(1);
    let after = |beats: i32, parts: i32| (WHOLE * beats) / (denom * parts);
    if num < 2 {
        Vec::new()
    } else if num % 4 == 0 {
        (1..4).map(|i| after(num * i, 4)).collect()
    } else if num % 2 == 0 {
        vec![after(num, 2)]
    } else if num % 3 == 0 {
        (1..3).map(|i| after(num * i, 3)).collect()
    } else {
        vec![after(1 + num / 2, 1)]
    }
}

/// `AutoBeam`: which of these syncs, in order, belong together in beams.
fn beam_groups(
    score: &InterpretedScore,
    syncs: &[Link],
    voice: i8,
    beam_rests: bool,
) -> Vec<Vec<Link>> {
    let wanted: HashSet<Link> = syncs.iter().copied().collect();
    let mut groups = Vec::new();
    let mut now: Vec<Link> = Vec::new();
    let mut breaks: Option<Vec<i32>> = None;
    // After each group but the last of an additive meter
    let mut additive: Option<Vec<i32>> = None;
    let ends_of = |t: &crate::obj_types::ATimeSig| {
        let groups = crate::meter::groups(t)?;
        let mut beats = 0;
        let ends = groups[..groups.len() - 1].iter().map(|g| {
            beats += g;
            WHOLE * beats / (t.denominator as i32).max(1)
        });
        Some(ends.collect::<Vec<i32>>())
    };
    let mut before = 0;
    for obj in score.walk() {
        match &obj.data {
            ObjData::Sync(s) if wanted.contains(&obj.index) => {
                let Some(note) = main_note(score, obj.index, voice) else {
                    continue;
                };
                // As in OG, one staff's time signature is used for all of the voice.
                let breaks = breaks.get_or_insert_with(|| {
                    let ctx = get_context_at(score, obj.index, note.header.staffn);
                    let usual = || beam_breaks(ctx.numerator as i32, ctx.denominator as i32);
                    additive.clone().unwrap_or_else(usual)
                });
                let time = s.time_stamp as i32;
                let crossed = breaks.iter().any(|&t| time >= t && before < t);
                before = time;
                let no_beam = nflags(note.header.sub_type) < 1 || (note.rest && !beam_rests);
                if no_beam || note.beamed || crossed {
                    groups.push(std::mem::take(&mut now));
                }
                if !no_beam && !note.beamed {
                    now.push(obj.index);
                }
            }
            ObjData::TimeSig(_) => {
                groups.push(std::mem::take(&mut now));
                let subs = score.timesigs.get(&obj.header.first_sub_obj);
                if let Some(sig) = subs.and_then(|s| s.first()) {
                    additive = ends_of(sig);
                    if breaks.is_some() {
                        let usual = || beam_breaks(sig.numerator as i32, sig.denominator as i32);
                        breaks = Some(additive.clone().unwrap_or_else(usual));
                    }
                }
            }
            ObjData::Measure(_) => groups.push(std::mem::take(&mut now)),
            _ => {}
        }
    }
    groups.push(now);
    groups.retain(|g| g.len() > 1);
    groups
}

/// `DoAutoBeam`: beam notes of one voice by the meter, after taking apart the beams they are
/// in.
pub fn beam_by_beat(
    score: &mut InterpretedScore,
    syncs: &[Link],
    voice: i8,
) -> Result<(), EditError> {
    unbeam_notes(score, syncs, voice)?;
    for group in beam_groups(score, syncs, voice, beam_rests(score)) {
        beam_notes(score, &group, voice)?;
    }
    Ok(())
}

/// `doc->beamRests`: whether beams treat rests like notes.
pub fn beam_rests(score: &InterpretedScore) -> bool {
    let Some(raw) = &score.score_header_raw else {
        return false;
    };
    let mut raw = raw.clone();
    raw.resize(raw.len().max(crate::doc_types::SCORE_HDR_SIZE_N105), 0);
    crate::doc_types::ScoreHeader::from_n105_bytes(&raw).is_ok_and(|h| h.beam_rests != 0)
}

/// The beams any of these notes of a voice are in.
fn beams_of(score: &InterpretedScore, syncs: &[Link], voice: i8) -> Vec<Link> {
    let ours = score.walk().filter(|o| match &o.data {
        ObjData::BeamSet(b) => b.voice == voice && b.grace == 0,
        _ => false,
    });
    let ours = ours.map(|o| o.index);
    ours.filter(|&b| members(score, b).iter().any(|s| syncs.contains(s)))
        .collect()
}

/// Why one of the commands here could not do its thing to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CantBeam {
    /// Breaking the beam here would break the primary beam or need a fractional beam.
    Break,
    /// The fractional beam would point outside of its group.
    Flip,
}

/// The beam of a voice before or at a place (`LVSearch`), if it isn't one of grace notes.
pub(crate) fn beam_before(score: &InterpretedScore, sync: Link, voice: i8) -> Option<Link> {
    let mut cur = sync;
    while let Some(obj) = score.get(cur) {
        if let ObjData::BeamSet(b) = &obj.data {
            if b.voice == voice {
                return (b.grace == 0).then_some(cur);
            }
        }
        cur = obj.header.left;
    }
    None
}

/// `BreakBeamBefore`: break the secondary beams before a note. Once more breaks the next
/// one, up to the primary beam. `Ok(false)` if there is no beam to break.
pub fn break_beam_before(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
) -> Result<bool, CantBeam> {
    let Some(beam) = beam_before(score, sync, voice) else {
        return Ok(false);
    };
    let line = beam_line(score, beam);
    let key = score.get(beam).map_or(NILINK, |o| o.header.first_sub_obj);
    let subs = score.notebeams.get_mut(&key).ok_or(CantBeam::Break)?;
    let at = subs.iter().position(|s| s.bp_sync == sync);
    let at = at
        .filter(|&i| i > 1 && i < subs.len() - 1)
        .ok_or(CantBeam::Break)?;
    let beams_now: i32 = subs[..at].iter().map(|s| s.startend as i32).sum();
    if beams_now <= 1 || subs[at - 1].startend > 0 || subs[at].startend < 0 {
        return Err(CantBeam::Break);
    }
    subs[at - 1].startend -= 1;
    subs[at].startend += 1;
    // `BBFixCenterSecBeams`
    if let Some((first, last)) = line {
        lay_stems(score, beam, first, last, false);
    }
    Ok(true)
}

/// `FlipFractional`: make a fractional beam point the other way. `Ok(false)` if the note has
/// none.
pub fn flip_fractional(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
) -> Result<bool, CantBeam> {
    let Some(beam) = beam_before(score, sync, voice) else {
        return Ok(false);
    };
    let key = score.get(beam).map_or(NILINK, |o| o.header.first_sub_obj);
    let mut subs = score.notebeams.get_mut(&key).into_iter().flatten();
    match subs.find(|s| s.bp_sync == sync) {
        Some(s) if s.fracs == 0 => Ok(false),
        Some(s) if s.startend != 0 => Err(CantBeam::Flip),
        Some(s) => {
            s.frac_go_left = (s.frac_go_left == 0) as u8;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The next way of feathering for the beams of these notes: the one after that of the first
pub fn feather(score: &mut InterpretedScore, syncs: &[Link], voice: i8) {
    let all = beams_of(score, syncs, voice);
    let now = all.first().and_then(|b| score.get(*b)).map(|o| &o.data);
    let next = match now {
        Some(ObjData::BeamSet(b)) => (b.feather + 1) % 3,
        _ => return,
    };
    set_feather(score, &all, next);
}

/// Give the rests in the beams of these notes stemlets, or take them away.
pub fn toggle_stemlets(score: &mut InterpretedScore, syncs: &[Link], voice: i8) {
    let all = beams_of(score, syncs, voice);
    let has = |l: &Link| match score.get(*l).map(|o| &o.data) {
        Some(ObjData::BeamSet(b)) => b.feather == STEMLETS,
        _ => false,
    };
    let new = if all.iter().all(has) { 0 } else { STEMLETS };
    set_feather(score, &all, new);
}

/// Feather beams, with their other halves on other systems
pub(crate) fn set_feather(score: &mut InterpretedScore, beams: &[Link], how: u8) {
    for &beam in beams {
        for half in [Some(beam), super::spans::other_half(score, beam)] {
            if let Some(ObjData::BeamSet(b)) =
                half.and_then(|h| score.get_mut(h)).map(|o| &mut o.data)
            {
                b.feather = how;
            }
        }
    }
}

/// `FlipSelDirection`, for notes of one voice: turn stems the other way, as long as they
/// are. A beam goes to the other side of its notes, with new stems. One across staves is made
/// again between them.
pub fn flip_stems(
    score: &mut InterpretedScore,
    syncs: &[Link],
    voice: i8,
) -> Result<(), EditError> {
    for beam in beams_of(score, syncs, voice) {
        let first = members(score, beam).first().copied();
        let Some(main) = first.and_then(|s| main_note(score, s, voice)) else {
            continue;
        };
        let role = if main.ystem > main.yd {
            VoiceRole::Upper
        } else {
            VoiceRole::Lower
        };
        if let Some(old) = remove_beam(score, beam) {
            let again = create_beam(score, &old.syncs, &old)?;
            slant_beam(score, again, Some(role));
        }
    }
    for &sync in syncs {
        flip_stem(score, sync, voice);
    }
    Ok(())
}

/// `SetNRCStem` and `SetGRNStem`: turn a stem that isn't beamed the other way.
pub(super) fn flip_stem(score: &mut InterpretedScore, sync: Link, voice: i8) {
    let Some(obj) = score.get(sync) else { return };
    let (key, grace) = (
        obj.header.first_sub_obj,
        matches!(obj.data, ObjData::GrSync(_)),
    );
    let all = if grace {
        score.grnotes.get(&key)
    } else {
        score.notes.get(&key)
    };
    let notes = all.map_or(&[][..], |v| v);
    let mut members: Vec<usize> = (0..notes.len())
        .filter(|&i| notes[i].voice == voice)
        .collect();
    members.sort_by_key(|&i| notes[i].yd);
    let stemmed = members.iter().find(|&&i| notes[i].ystem != notes[i].yd);
    let Some(&main) = stemmed else { return };
    if notes[main].beamed || notes[main].rest {
        return;
    }
    let length = notes[main].ystem - notes[main].yd;
    let stem_down = length < 0;
    let ctx = get_context_at(score, sync, notes[main].header.staffn);
    let all = if grace {
        score.grnotes.get_mut(&key)
    } else {
        score.notes.get_mut(&key)
    };
    let Some(notes) = all else { return };
    // FindExtremeNote: the stem belongs to the note furthest from where it goes.
    let far = if stem_down {
        members[0]
    } else {
        members[members.len() - 1]
    };
    let ystem = notes[far].yd - length;
    if members.len() == 1 {
        notes[far].ystem = ystem;
    } else {
        arrange_chord(notes, members, stem_down, far, ystem, &ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::beam_breaks;

    #[test]
    fn beams_break_where_og_breaks_them() {
        assert_eq!(beam_breaks(4, 4), [480, 960, 1440]);
        assert_eq!(beam_breaks(2, 4), [480]);
        assert_eq!(beam_breaks(3, 4), [480, 960]);
        assert_eq!(beam_breaks(6, 8), [720]);
        assert_eq!(beam_breaks(9, 8), [720, 1440]);
        assert_eq!(beam_breaks(12, 8), [720, 1440, 2160]);
        assert_eq!(beam_breaks(5, 8), [720]);
        assert_eq!(beam_breaks(7, 8), [960]);
        assert_eq!(beam_breaks(1, 4), []);
    }
}
