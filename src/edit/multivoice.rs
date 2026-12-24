//! Multivoice Notation (OG CFilesBoth/Multivoice.cp), multibar rests, and Realign.

use super::notes::{fix_dots_as, fix_sync_voice_as, qd2d, set_voice_role};
use super::spans::{members, slant_beam};
use super::NoteRef;
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::WHOLE_L_DUR;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::objects::VoiceRole;
use crate::time_stamps::measure_of;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// How a voice is written, as the voice table has it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notation {
    /// `VCROLE_SINGLE`: as if alone on its staff
    Single = 6,
    Upper = 3,
    Lower = 4,
    /// Lower on the part's top staff, and upper below that
    CrossStaff = 5,
}

impl Notation {
    fn on(self, score: &InterpretedScore, staffn: i8) -> VoiceRole {
        match self {
            Self::Single => VoiceRole::Single,
            Self::Upper => VoiceRole::Upper,
            Self::Lower => VoiceRole::Lower,
            Self::CrossStaff => match score.part_infos.iter().any(|p| p.first_staff == staffn) {
                true => VoiceRole::Lower,
                false => VoiceRole::Upper,
            },
        }
    }
}

/// `DoMultivoiceRules`: turn the stems of these notes and move the rests. If
/// `only_multi`, only in measures with several voices on the staff. If `from_now_on`, the
/// voices stay so for what is entered later.
pub fn set_notation(
    score: &mut InterpretedScore,
    notes: &[NoteRef],
    notation: Notation,
    only_multi: bool,
    from_now_on: bool,
) {
    let mut by_sync: BTreeMap<Link, BTreeSet<usize>> = BTreeMap::new();
    for n in notes {
        by_sync.entry(n.sync).or_default().insert(n.index);
    }
    let order: Vec<Link> = score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Sync(_)) && by_sync.contains_key(&o.index))
        .map(|o| o.index)
        .collect();
    let several = several_voices(score);
    let mut voices = BTreeSet::new();
    let mut beamed: BTreeMap<(Link, i8), VoiceRole> = BTreeMap::new();
    for sync in order {
        let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
        let measure = measure_of(score, sync).unwrap_or(NILINK);
        let chosen: BTreeSet<(i8, i8)> = {
            let all = score.get_notes(key);
            let chosen = by_sync[&sync].iter().filter_map(|&i| all.get(i));
            chosen.map(|n| (n.voice, n.header.staffn)).collect()
        };
        for (voice, staffn) in chosen {
            voices.insert(voice);
            if only_multi && !several.contains(&(measure, staffn)) {
                continue;
            }
            let role = notation.on(score, staffn);
            let ctx = get_context_at(score, sync, staffn);
            for n in score.notes.get_mut(&key).into_iter().flatten() {
                if n.voice == voice && n.rest {
                    n.yd = qd2d(rest_height(ctx.staff_lines, role), &ctx);
                    n.ystem = n.yd;
                }
            }
            let is_beamed = score
                .get_notes(key)
                .iter()
                .any(|n| n.voice == voice && n.beamed);
            if is_beamed {
                beamed.insert((sync, voice), role);
            } else {
                fix_sync_voice_as(score, sync, voice, Some(role));
            }
            fix_dots_as(score, sync, voice, Some(role));
        }
    }
    // RebeamList
    let mut done = HashSet::new();
    for ((sync, voice), role) in beamed {
        let beam = score.walk().find(|o| match &o.data {
            ObjData::BeamSet(b) if b.voice == voice && b.grace == 0 => {
                members(score, o.index).contains(&sync)
            }
            _ => false,
        });
        let Some(beam) = beam.map(|o| o.index).filter(|&b| done.insert(b)) else {
            continue;
        };
        slant_beam(score, beam, Some(role));
        for sync in members(score, beam) {
            fix_dots_as(score, sync, voice, Some(role));
        }
    }
    if from_now_on {
        for voice in voices {
            set_voice_role(score, voice, notation as u8);
        }
    }
}

/// `GetRestMultivoiceRole`, in quarter-lines from the top of the staff
fn rest_height(staff_lines: i8, role: VoiceRole) -> i16 {
    /// `config.restMVOffset`, in half-spaces
    const OFFSET: i16 = 4;
    let middle = staff_lines as i16 - 1;
    2 * match role {
        VoiceRole::Single => middle,
        VoiceRole::Upper => middle - OFFSET,
        VoiceRole::Lower => middle + OFFSET,
    }
}

/// `FindMultivoice`: the measures and staves with more than one voice.
fn several_voices(score: &InterpretedScore) -> HashSet<(Link, i8)> {
    let mut found: BTreeMap<(Link, i8), BTreeSet<i8>> = BTreeMap::new();
    let mut measure = NILINK;
    for o in score.walk() {
        match &o.data {
            ObjData::Measure(_) => measure = o.index,
            ObjData::Sync(_) => {
                for n in score.get_notes(o.header.first_sub_obj) {
                    let voices = found.entry((measure, n.header.staffn)).or_default();
                    voices.insert(n.voice);
                }
            }
            _ => {}
        }
    }
    let several = found.into_iter().filter(|(_, v)| v.len() > 1);
    several.map(|(k, _)| k).collect()
}

/// Whether a note is a whole-measure or whole rest, or lasts several measures.
pub fn can_last_measures(note: &crate::obj_types::ANote) -> bool {
    note.rest && note.header.sub_type <= WHOLE_L_DUR && note.header.sub_type != 0
}

/// `SetSelMBRest`: have rests last this many measures. Returns whether there are any.
pub fn set_multibar_rests(score: &mut InterpretedScore, notes: &[NoteRef], measures: i8) -> bool {
    let mut any = false;
    for at in notes {
        let key = score
            .get(at.sync)
            .map_or(NILINK, |o| o.header.first_sub_obj);
        let note = score.notes.get_mut(&key).and_then(|n| n.get_mut(at.index));
        if let Some(n) = note.filter(|n| can_last_measures(n)) {
            n.header.sub_type = -measures;
            any = true;
        }
    }
    any
}

/// `RealignObj`: put all of an object at the place of one of its subobjects. Returns whether
/// it can be done to this kind of object.
pub fn realign(score: &mut InterpretedScore, link: Link, staffn: i8, index: Option<usize>) -> bool {
    let Some(obj) = score.get(link) else {
        return false;
    };
    let key = obj.header.first_sub_obj;
    macro_rules! level {
        ($map:ident) => {{
            let subs = score.$map.get_mut(&key).into_iter().flatten();
            let mut to: Option<Ddist> = None;
            for (i, s) in subs.enumerate() {
                let first = match index {
                    Some(index) => i == index,
                    None => s.header.staffn == staffn,
                };
                if first && to.is_none() {
                    to = Some(s.xd);
                }
                s.xd = 0;
            }
            to
        }};
    }
    let by = match obj.data {
        ObjData::Clef(_) => level!(clefs),
        ObjData::KeySig(_) => level!(keysigs),
        ObjData::TimeSig(_) => level!(timesigs),
        ObjData::Sync(_) => level!(notes),
        ObjData::GrSync(_) => level!(grnotes),
        ObjData::Dynamic(_) => level!(dynamics),
        _ => return false,
    };
    if let (Some(o), Some(by)) = (score.get_mut(link), by) {
        o.header.xd += by;
    }
    true
}
