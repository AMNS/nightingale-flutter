//! Taking away what is attached to a note that is deleted.
//!
//! Port of `FixDelSlurs`, `DeleteSlur`, `DSRemoveDynamic`, `DSRemoveGraphic` and
//! their like (OG CFilesEditor/Delete.cp). Ties and slurs go with either of their
//! notes. Lyrics, chord symbols and other graphics go with the last note of their
//! voice; dynamics, tempo marks and endings with the last note on their staff.

use super::unlink;
use crate::accidentals::{acc_before, effective_acc, keep_after_tied};
use crate::basic_types::{Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{AC_DBLFLAT, AC_DBLSHARP, FIRSTHAIRPIN_DYNAM};
use crate::midi::export::dynamic_to_velocity;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::pitch_utils::{pitch_to_midi, qd2half_ln};
use crate::time_stamps::measure_of;

/// `GRDraw`: a line, the only graphic attached at both ends.
const GR_DRAW: i8 = 5;

/// What is left at a sync after a note is deleted.
#[derive(Debug, Clone, Copy)]
pub struct Left {
    /// Anything in the note's voice.
    pub voice: bool,
    /// Anything on the note's staff.
    pub staff: bool,
    /// Anything at all.
    pub sync: bool,
}

/// `DeleteSlur`, for all ties and slurs of a voice that start or end at `sync`.
pub fn remove_slurs(score: &mut InterpretedScore, sync: Link, voice: i8, ties: bool, slurs: bool) {
    let at_sync = |s: &crate::obj_types::Slur| {
        let wanted = if s.tie { ties } else { slurs };
        s.voice == voice && wanted && (s.first_sync_l == sync || s.last_sync_l == sync)
    };
    let found: Vec<Link> = score
        .walk()
        .filter(|o| matches!(&o.data, ObjData::Slur(s) if at_sync(s)))
        .map(|o| o.index)
        .collect();
    for slur in found {
        remove_whole_slur(score, slur);
    }
}

/// Delete a slur or a set of ties, with its other half if it goes on in another system. Does
/// nothing if it is gone already.
pub fn remove_whole_slur(score: &mut InterpretedScore, slur: Link) {
    let left = score.get(slur).map_or(NILINK, |o| o.header.left);
    if score.get(left).map(|o| o.header.right) != Some(slur) {
        return;
    }
    // In old files, half of a slur can be all there is.
    let other = other_half(score, slur).filter(|&o| other_half(score, o) == Some(slur));
    if let Some(other) = other {
        remove_slur(score, other);
    }
    remove_slur(score, slur);
}

/// `XSysSlurMatch`: the rest of a slur that goes on to the next system. The first
/// part ends at a System object, and the second starts at a Measure.
pub(super) fn other_half(score: &InterpretedScore, slur: Link) -> Option<Link> {
    let part = |link: Link| match &score.get(link)?.data {
        ObjData::Slur(s) => {
            let is_system = |l| matches!(score.get(l).map(|o| &o.data), Some(ObjData::System(_)));
            let is_measure = |l| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Measure(_)));
            let ends = (is_measure(s.first_sync_l), is_system(s.last_sync_l));
            Some((s.voice, s.tie, ends))
        }
        _ => None,
    };
    let (voice, tie, (from_before, goes_on)) = part(slur)?;
    if !from_before && !goes_on {
        return None;
    }
    let mut cur = slur;
    loop {
        let header = &score.get(cur)?.header;
        cur = if goes_on { header.right } else { header.left };
        score.get(cur)?;
        if let Some((v, t, (from_before, on))) = part(cur) {
            if v == voice && t == tie && (if goes_on { from_before } else { on }) {
                return Some(cur);
            }
        }
    }
}

/// Take away one slur object, and the flags of the notes at its ends.
pub(super) fn remove_slur(score: &mut InterpretedScore, slur: Link) {
    let Some(obj) = score.get(slur) else { return };
    let key = obj.header.first_sub_obj;
    let ObjData::Slur(s) = &obj.data else { return };
    let (voice, tie) = (s.voice, s.tie);
    if tie {
        let (staffn, last) = (s.ext_header.staffn, s.last_sync_l);
        // The second half of a tie starts at the first measure of its system.
        let from_note = matches!(
            score.get(s.first_sync_l).map(|o| &o.data),
            Some(ObjData::Sync(_))
        );
        let same_measure =
            from_note && measure_of(score, s.first_sync_l) == measure_of(score, last);
        if !same_measure {
            fix_accs_for_no_tie(score, last, voice, staffn);
        }
    }
    let Some(ObjData::Slur(s)) = score.get(slur).map(|o| &o.data) else {
        return;
    };
    for (sync, starts) in [(s.first_sync_l, true), (s.last_sync_l, false)] {
        // FixSyncForSlur
        let is_sync = matches!(score.get(sync).map(|o| &o.data), Some(ObjData::Sync(_)));
        if !is_sync {
            continue;
        }
        let notes = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
        for n in score.notes.get_mut(&notes).into_iter().flatten() {
            if n.voice == voice {
                match (tie, starts) {
                    (true, true) => n.tied_r = false,
                    (true, false) => n.tied_l = false,
                    (false, true) => n.slurred_r = false,
                    (false, false) => n.slurred_l = false,
                }
            }
        }
    }
    unlink(score, slur);
    score.slurs.remove(&key);
}

/// `FixAccsForNoTie`: a note tied across a barline keeps the first note's
/// accidental without showing it. When the tie goes, show it, so that the pitch
/// stays. OG also does it where the key signature already gives the accidental.
fn fix_accs_for_no_tie(score: &mut InterpretedScore, sync: Link, voice: i8, staffn: i8) {
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    let octave = super::notes::ottava_offset(score, sync, staffn);
    let notes = score.notes.get(&key).map_or(&[][..], |v| v);
    let mut fixes = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        if n.voice != voice || !n.tied_l || n.accident != 0 {
            continue;
        }
        let pitch = |acc| pitch_to_midi(octave - qd2half_ln(n.yqpit), acc);
        let sounding = (AC_DBLFLAT..=AC_DBLSHARP).find(|&a| pitch(a) == n.note_num as i16);
        if let Some(acc) = sounding.filter(|&a| a != effective_acc(score, sync, n)) {
            fixes.push((i, acc));
        }
    }
    for (i, acc) in fixes {
        if let Some(n) = score.notes.get_mut(&key).and_then(|v| v.get_mut(i)) {
            n.accident = acc;
            // Notes after it sound as before.
            let (staffn, pos) = (n.header.staffn, qd2half_ln(n.yqpit));
            let before = acc_before(score, sync, staffn, pos);
            keep_after_tied(score, sync, staffn, pos, before);
        }
    }
}

/// Take away what was attached to a note at `sync` and no longer has anything to be
/// attached to. Ties and slurs are left to `remove_slurs`.
pub fn remove_others(score: &mut InterpretedScore, sync: Link, voice: i8, staffn: i8, left: Left) {
    let found: Vec<Link> = score
        .walk()
        .filter(|o| match &o.data {
            ObjData::Graphic(g) => {
                let here = g.first_obj == sync || g.graphic_type == GR_DRAW && g.last_obj == sync;
                here && (!left.sync || g.voice == voice && !left.voice)
            }
            ObjData::Tempo(t) => {
                let on_staff = t.ext_header.staffn == staffn;
                t.first_obj_l == sync && (!left.sync || on_staff && !left.staff)
            }
            ObjData::Ending(e) => {
                let here = e.first_obj_l == sync || e.last_obj_l == sync;
                here && (!left.sync || e.ext_header.staffn == staffn && !left.staff)
            }
            ObjData::Dynamic(d) => {
                let hairpin = d.dynamic_type >= FIRSTHAIRPIN_DYNAM as i8;
                let here = d.first_sync_l == sync || hairpin && d.last_sync_l == sync;
                let subs = score.dynamics.get(&o.header.first_sub_obj);
                let first = subs.and_then(|v| v.first());
                let on_staff = first.is_some_and(|s| s.header.staffn == staffn);
                here && (!left.sync || on_staff && !left.staff)
            }
            _ => false,
        })
        .map(|o| o.index)
        .collect();
    for link in found {
        fix_dynamic_context(score, link);
        let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
        match score.get(link).map(|o| &o.data) {
            Some(ObjData::Graphic(_)) => drop(score.graphics.remove(&key)),
            Some(ObjData::Dynamic(_)) => drop(score.dynamics.remove(&key)),
            _ => {}
        }
        unlink(score, link);
    }
}

/// `FixDynamicContext`: if `link` is a dynamic mark about to go, the one before it
/// applies to what follows, as far as the next.
pub(super) fn fix_dynamic_context(score: &mut InterpretedScore, link: Link) {
    let is_mark = |data: &ObjData| matches!(data, ObjData::Dynamic(d) if d.dynamic_type < FIRSTHAIRPIN_DYNAM as i8);
    let Some(obj) = score.get(link).filter(|o| is_mark(&o.data)) else {
        return;
    };
    let subs = score.dynamics.get(&obj.header.first_sub_obj);
    let Some(staffn) = subs.and_then(|v| v.first()).map(|s| s.header.staffn) else {
        return;
    };
    let after = obj.header.right;
    let old = match &obj.data {
        ObjData::Dynamic(d) => d.dynamic_type,
        _ => return,
    };
    let new = get_context_at(score, link, staffn).dynamic_type;
    if new == old || !(1..FIRSTHAIRPIN_DYNAM as i8).contains(&new) {
        return;
    }
    carry_dynamic(score, (after, NILINK), staffn, new);
}

/// `EFixContForDynamic`: a dynamic mark applies from `from` as far as the next one on
/// the staff.
pub(super) fn carry_dynamic(
    score: &mut InterpretedScore,
    (from, end): (Link, Link),
    staffn: i8,
    new: i8,
) {
    let is_mark = |data: &ObjData| matches!(data, ObjData::Dynamic(d) if d.dynamic_type < FIRSTHAIRPIN_DYNAM as i8);
    let mut cur = from;
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        let key = obj.header.first_sub_obj;
        let next = obj.header.right;
        match &obj.data {
            ObjData::Sync(_) => {
                for n in score.notes.get_mut(&key).into_iter().flatten() {
                    if !n.rest && n.header.staffn == staffn {
                        n.on_velocity = dynamic_to_velocity(new);
                    }
                }
            }
            ObjData::Staff(_) => {
                for s in score.staffs.get_mut(&key).into_iter().flatten() {
                    if s.staffn == staffn {
                        s.dynamic_type = new;
                    }
                }
            }
            ObjData::Measure(_) => {
                for m in score.measures.get_mut(&key).into_iter().flatten() {
                    if m.header.staffn == staffn {
                        m.dynamic_type = new;
                    }
                }
            }
            data if is_mark(data) => {
                let subs = score.dynamics.get(&key);
                if subs.is_some_and(|v| v.iter().any(|s| s.header.staffn == staffn)) {
                    return;
                }
            }
            _ => {}
        }
        cur = next;
    }
}

/// `DSRemoveGraphic`, `DSObjRemGraphic` and their like: take away the text, tempo
/// marks and endings attached to a clef, signature or barline that goes from these
/// staves, or from all with `whole`.
pub(super) fn remove_from_sign(
    score: &mut InterpretedScore,
    link: Link,
    staves: &[i8],
    whole: bool,
) {
    let gone = |staffn: i8| whole || staves.contains(&staffn);
    let found: Vec<Link> = score
        .walk()
        .filter(|o| match &o.data {
            ObjData::Graphic(g) => {
                let here = g.first_obj == link || g.graphic_type == GR_DRAW && g.last_obj == link;
                here && gone(g.ext_header.staffn)
            }
            ObjData::Tempo(t) => t.first_obj_l == link && gone(t.ext_header.staffn),
            ObjData::Ending(e) => {
                let here = e.first_obj_l == link || e.last_obj_l == link;
                here && gone(e.ext_header.staffn)
            }
            _ => false,
        })
        .map(|o| o.index)
        .collect();
    for attached in found {
        let key = score
            .get(attached)
            .map_or(NILINK, |o| o.header.first_sub_obj);
        if matches!(
            score.get(attached).map(|o| &o.data),
            Some(ObjData::Graphic(_))
        ) {
            score.graphics.remove(&key);
        }
        unlink(score, attached);
    }
}
