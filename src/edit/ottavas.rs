//! Making and removing octave signs.
//!
//! Port of CFilesBoth/Ottava.cp. The notes keep their pitches, but go an octave or more down
//! or up on the staff.
//!
//! OG doesn't look at accidentals when it moves the notes. Here they are shown where a note
//! would get another one from its new line or space.

use super::notes::qd2d;
use super::pitches::{change_pitches, Change};
use super::spans::members;
use super::{grace, insert_object, unlink, EditError, NoteRef};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::OTTAVA_TYPE;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, ANoteOttava, ExtObjHeader, Ottava};
use crate::pitch_utils::NOTE_OFFSET;
use crate::time_stamps::measure_of;
use std::collections::{BTreeSet, HashSet};

/// `MAXINOTTAVA`
const MOST: usize = 127;
/// `OTTAVA8vaBassa`: this kind and those after it go below.
const FIRST_BASSA: u8 = 4;

/// The notes and grace notes at a place, whichever it is.
pub(super) fn notes_at(score: &InterpretedScore, link: Link) -> &[ANote] {
    let Some(obj) = score.get(link) else {
        return &[];
    };
    let found = match obj.data {
        ObjData::Sync(_) => score.notes.get(&obj.header.first_sub_obj),
        ObjData::GrSync(_) => score.grnotes.get(&obj.header.first_sub_obj),
        _ => None,
    };
    found.map_or(&[], |v| v)
}

fn on_staff(score: &InterpretedScore, link: Link, staffn: i8) -> Vec<NoteRef> {
    let notes = notes_at(score, link).iter().enumerate();
    let ours = notes.filter(|(_, n)| n.header.staffn == staffn && !n.rest);
    ours.map(|(index, _)| NoteRef { sync: link, index })
        .collect()
}

/// Of these syncs and grace syncs, in order, those with notes on a staff, if no others with
/// notes on it come between: what an octave sign can be over. By system, since it can't go on
/// in the next.
pub fn can_cover(score: &InterpretedScore, syncs: &[Link], staffn: i8) -> Option<Vec<Vec<Link>>> {
    let wanted: HashSet<Link> = syncs.iter().copied().collect();
    let mut found: Vec<Vec<Link>> = Vec::new();
    let (mut ended, mut new_system) = (false, true);
    for obj in score.walk() {
        if matches!(obj.data, ObjData::System(_)) {
            new_system = true;
        }
        let notes = on_staff(score, obj.index, staffn);
        let Some(first) = notes.first() else { continue };
        if !wanted.contains(&obj.index) {
            ended = !found.is_empty();
            continue;
        }
        let in_ottava = notes_at(score, obj.index)[first.index].in_ottava;
        if ended || in_ottava {
            return None;
        }
        if std::mem::take(&mut new_system) || found.is_empty() {
            found.push(Vec::new());
        }
        found.last_mut()?.push(obj.index);
    }
    (!found.is_empty()).then_some(found)
}

/// `CreateOTTAVA`: put an octave sign of one of the six kinds, from 1, over (or below) syncs
/// that `can_cover` gave.
pub fn create(
    score: &mut InterpretedScore,
    syncs: &[Link],
    staffn: i8,
    kind: u8,
) -> Result<Link, EditError> {
    let first = *syncs.first().ok_or(EditError::NothingToBeam)?;
    // OG counts chords, one for each voice.
    let mut subs = Vec::new();
    for &sync in syncs {
        let ours = notes_at(score, sync).iter();
        let ours = ours.filter(|n| n.header.staffn == staffn && !n.rest);
        let voices: BTreeSet<i8> = ours.map(|n| n.voice).collect();
        subs.extend(voices.iter().map(|_| ANoteOttava {
            next: NILINK,
            op_sync: sync,
        }));
    }
    if subs.len() > MOST {
        return Err(EditError::OttavaTooLong);
    }
    let down = NOTE_OFFSET[(kind.clamp(1, 6) - 1) as usize];
    move_notes(score, syncs, staffn, -down)?;

    let key = score.ottavas.keys().max().map_or(1, |k| k + 1);
    let ottava = insert_object(score, first, OTTAVA_TYPE, key, subs.len(), |header| {
        ObjData::Ottava(Ottava {
            header,
            ext_header: ExtObjHeader { staffn },
            no_cutoff: 0,
            cross_staff: 0,
            cross_system: 0,
            oct_sign_type: kind,
            filler: 0,
            number_vis: true,
            unused1: false,
            brack_vis: false,
            unused2: false,
            nxd: 0,
            nyd: 0,
            // OTTAVA_XDPOS_FIRST and OTTAVA_XDPOS_LAST
            xd_first: -2 * 16,
            yd_first: 0,
            xd_last: 16,
            yd_last: 0,
        })
    });
    score.ottavas.insert(key, subs);
    set_in_ottava(score, syncs, staffn, true);
    set_height(score, ottava, first, staffn, kind);
    Ok(ottava)
}

/// `SetOttavaYPos`: a standard distance from the first note, but outside of the staff.
fn set_height(score: &mut InterpretedScore, ottava: Link, first: Link, staffn: i8, kind: u8) {
    let ctx = get_context_at(score, ottava, staffn);
    let half_spaces = |n: i16| qd2d(2 * n, &ctx) as i32;
    let ours = notes_at(score, first).iter();
    let mut ours = ours.filter(|n| n.header.staffn == staffn && !n.rest);
    let main = ours.clone().find(|n| n.ystem != n.yd).or(ours.next());
    let yd = main.map_or(0, |n| n.yd as i32);
    let y = if kind >= FIRST_BASSA {
        (yd + half_spaces(5)).max(ctx.staff_height as i32 + half_spaces(2))
    } else {
        (yd - half_spaces(3)).min(-half_spaces(1))
    };
    if let Some(ObjData::Ottava(o)) = score.get_mut(ottava).map(|o| &mut o.data) {
        o.yd_first = y as Ddist;
        o.yd_last = y as Ddist;
    }
}

fn move_notes(
    score: &mut InterpretedScore,
    syncs: &[Link],
    staffn: i8,
    up: i16,
) -> Result<(), EditError> {
    let mut notes = Vec::new();
    for &sync in syncs {
        notes.extend(on_staff(score, sync, staffn));
    }
    change_pitches(score, &notes, &[], Change::Place { up }, true).map(|_| ())
}

fn set_in_ottava(score: &mut InterpretedScore, syncs: &[Link], staffn: i8, inside: bool) {
    for &sync in syncs {
        let key = grace::key_of(score, sync);
        let all = if grace::is_grace(score, sync) {
            score.grnotes.get_mut(&key)
        } else {
            score.notes.get_mut(&key)
        };
        for n in all.into_iter().flatten() {
            if n.header.staffn == staffn && !n.rest {
                n.in_ottava = inside;
            }
        }
    }
}

/// `RemoveOctOnStf`: take away an octave sign, and put its notes where they are without.
pub fn remove(score: &mut InterpretedScore, ottava: Link) -> Result<Vec<Link>, EditError> {
    let Some(ObjData::Ottava(o)) = score.get(ottava).map(|o| &o.data) else {
        return Ok(Vec::new());
    };
    let (staffn, kind) = (o.ext_header.staffn, o.oct_sign_type.clamp(1, 6));
    let mut syncs = members(score, ottava);
    syncs.dedup();
    let up = NOTE_OFFSET[(kind - 1) as usize];
    move_notes(score, &syncs, staffn, up)?;
    set_in_ottava(score, &syncs, staffn, false);
    let key = grace::key_of(score, ottava);
    unlink(score, ottava);
    score.ottavas.remove(&key);
    Ok(syncs)
}

/// `UnOttavaStaff`: take these syncs, and those between them, out of the octave signs of a
/// staff. What is left of a sign on either side stays one. OG makes that an 8va, whatever it
/// was.
pub fn take_out(
    score: &mut InterpretedScore,
    syncs: &[Link],
    staffn: i8,
) -> Result<bool, EditError> {
    let signs = score.walk().filter_map(|o| match &o.data {
        ObjData::Ottava(sign) if sign.ext_header.staffn == staffn => {
            Some((o.index, sign.oct_sign_type))
        }
        _ => None,
    });
    let signs: Vec<(Link, u8)> = signs.collect();
    let mut any = false;
    for (sign, kind) in signs {
        let inside = members(score, sign);
        if !inside.iter().any(|s| syncs.contains(s)) {
            continue;
        }
        any = true;
        let all = remove(score, sign)?;
        let first = all.iter().position(|s| syncs.contains(s)).unwrap_or(0);
        let last = all.iter().rposition(|s| syncs.contains(s)).unwrap_or(0);
        for rest in [&all[..first], &all[last + 1..]] {
            if !rest.is_empty() {
                create(score, rest, staffn, kind)?;
            }
        }
    }
    Ok(any)
}

/// The measures that these are in.
pub fn measures_of(score: &InterpretedScore, syncs: &[Link]) -> Vec<Link> {
    let mut found: Vec<Link> = Vec::new();
    for measure in syncs.iter().filter_map(|&s| measure_of(score, s)) {
        if !found.contains(&measure) {
            found.push(measure);
        }
    }
    found
}
