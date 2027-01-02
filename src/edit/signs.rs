//! Clefs, key signatures and time signatures.
//!
//! Port of `NewClef`, `NewKeySig`, `NewTimeSig`, `ClefBeforeBar` and its like (OG
//! CFilesEditor/InsNew.cp), `ReplaceClef` and its like (Utilities/InsNewUtils.cp),
//! and the routines in CFilesBoth/Context.cp that carry a change on to where the
//! next one is. Notes keep their pitches: a new clef moves them, and a new key
//! signature gives them accidentals.

use super::notes::{calc_play_dur, fix_sync_voice};
use super::{find_insert_pt, grace, insert_object, spans, EditError};
use crate::accidentals::keep_pitches_in_key;
use crate::basic_types::{Ddist, KsInfo, Link, NILINK};
use crate::context::{get_context_at, main_staff};
use crate::defs::{CLEF_TYPE, KEYSIG_TYPE, SPACER_TYPE, TIMESIG_TYPE, WHOLEMR_L_DUR};
use crate::meter;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{
    AClef, AKeySig, ATimeSig, Clef, ExtObjHeader, KeySig, Spacer, SubObjHeader, TimeSig,
};
use crate::objects::{setup_ks_info, VoiceRole};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::respace::{move_system_start, respace_measure, respace_measures};
use crate::space_time::{clef_width_right, stdist_to_ddist, timesig_width_right};
use crate::time_stamps::{end_meas_search, fix_time_stamps, measure_of};
use std::collections::HashSet;

/// Where a clef or signature goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignPlace {
    /// Before the first barline of the score, in place of the one there.
    Opening,
    /// Before this object.
    Before(Link),
    /// With the clefs of other staves in this object.
    With(Link),
}

/// A key signature: more than 0 for sharps, less for flats.
pub fn key_signature(sharps: i8) -> KsInfo {
    setup_ks_info(sharps.unsigned_abs().min(7), sharps > 0)
}

pub(super) fn same_key(a: &KsInfo, b: &KsInfo) -> bool {
    let items = |k: &KsInfo| -> Vec<_> {
        let n = k.n_ks_items.clamp(0, 7) as usize;
        let items = k.ks_item[..n].iter();
        items.map(|i| (i.letcode, i.sharp != 0)).collect()
    };
    items(a) == items(b)
}

/// Marks notes whose dots `set_line_dots` is to place.
const UNSET_DOTS: u8 = u8::MAX;

fn header(staffn: i8, sub_type: i8) -> SubObjHeader {
    SubObjHeader {
        next: NILINK,
        staffn,
        sub_type,
        selected: false,
        visible: true,
        soft: false,
    }
}

/// The staves for `staffn`, or all of them.
fn staves(score: &InterpretedScore, staffn: Option<i8>) -> Vec<i8> {
    let all = crate::draw::helpers::count_staves(score) as i8;
    staffn.map_or_else(|| (1..=all).collect(), |s| vec![s])
}

/// The last object of a kind before the first barline of the score.
fn opening(score: &InterpretedScore, kind: impl Fn(&ObjData) -> bool) -> Option<Link> {
    let before = score
        .walk()
        .take_while(|o| !matches!(o.data, ObjData::Measure(_)));
    before.filter(|o| kind(&o.data)).last().map(|o| o.index)
}

pub(super) fn right_of(score: &InterpretedScore, link: Link) -> Link {
    score.get(link).map_or(NILINK, |o| o.header.right)
}

/// The next object of a kind after `link`.
fn next_after(
    score: &InterpretedScore,
    link: Link,
    kind: impl Fn(&ObjData) -> bool,
) -> Option<Link> {
    let mut cur = right_of(score, link);
    while let Some(obj) = score.get(cur) {
        if kind(&obj.data) {
            return Some(cur);
        }
        cur = obj.header.right;
    }
    None
}

pub(super) fn left_of(score: &InterpretedScore, link: Link) -> Link {
    score.get(link).map_or(NILINK, |o| o.header.left)
}

/// Check that new objects can go before `before`, and give the exact place.
pub(super) fn insert_point(score: &InterpretedScore, before: Link) -> Result<Link, EditError> {
    let before = find_insert_pt(score, before);
    let measure = measure_of(score, left_of(score, before));
    let measure = measure.ok_or(EditError::NotInMeasure(before))?;
    if end_meas_search(score, measure) != before && measure_of(score, before) != Some(measure) {
        return Err(EditError::NotInMeasure(before));
    }
    Ok(before)
}

/// `NewObjCleanup`: make space in the measure for a new object. If it comes first in
/// the measure, or the system had to be squeezed, OG respaces the rest of the system
/// too.
pub(super) fn make_space(score: &mut InterpretedScore, new: Link) {
    let Some(measure) = measure_of(score, new) else {
        return;
    };
    let place = |score: &InterpretedScore| score.get(measure).map(|o| o.header.xd);
    let before = place(score);
    respace_measure(score, measure);
    if place(score) != before || left_of(score, new) == measure {
        let mut last = measure;
        loop {
            let next = end_meas_search(score, last);
            if !matches!(score.get(next).map(|o| &o.data), Some(ObjData::Measure(_))) {
                break;
            }
            last = next;
        }
        respace_measures(score, measure, last);
    }
}

/// Enter a clef on one staff.
pub fn insert_clef(
    score: &mut InterpretedScore,
    place: SignPlace,
    staffn: i8,
    clef: i8,
) -> Result<(), EditError> {
    let new = |small: bool| AClef {
        header: header(staffn, clef),
        filler1: 0,
        small: small as u8,
        filler2: 0,
        xd: 0,
        yd: 0,
    };
    let (link, old) = match place {
        SignPlace::Opening => {
            let first = opening(score, |d| matches!(d, ObjData::Clef(_)));
            let link = first.ok_or(EditError::NotInMeasure(NILINK))?;
            let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
            let subs = score.clefs.get_mut(&key).into_iter().flatten();
            let sub = subs.into_iter().find(|c| c.header.staffn == staffn);
            let sub = sub.ok_or(EditError::NotInMeasure(link))?;
            let (old, was_visible) = (sub.header.sub_type, sub.header.visible);
            *sub = new(false);
            let mut others = score.clefs.get(&key).into_iter().flatten();
            let any_other = others.any(|c| c.header.staffn != staffn && c.header.visible);
            if !was_visible && !any_other {
                // FixInitialxds, in this system only
                let height = get_context_at(score, link, main_staff(score)).staff_height;
                let after = right_of(score, link);
                let width = stdist_to_ddist(clef_width_right(false) as f32, height);
                widen_openings(score, after, after, width);
            }
            let staff = opening(score, |d| matches!(d, ObjData::Staff(_)));
            set_clef_context(score, staff.unwrap_or(NILINK), staffn, clef);
            (link, old)
        }
        SignPlace::With(link) => {
            let old = get_context_at(score, link, staffn).clef_type;
            let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
            let subs = score.clefs.entry(key).or_default();
            subs.push(new(true));
            let n = subs.len();
            super::set_n_entries(score, link, n);
            (link, old)
        }
        SignPlace::Before(before) => {
            let before = insert_point(score, before)?;
            let old = get_context_at(score, before, staffn).clef_type;
            let key = score.clefs.keys().max().map_or(1, |k| k + 1);
            let link = insert_object(score, before, CLEF_TYPE, key, 1, |header| {
                ObjData::Clef(Clef {
                    header,
                    in_measure: true,
                })
            });
            score.clefs.insert(key, vec![new(true)]);
            (link, old)
        }
    };
    let beams = clef_changed(score, (link, NILINK), staffn, old, clef)?;
    if place != SignPlace::Opening {
        make_space(score, link);
    }
    for (beam, role) in beams {
        spans::slant_beam(score, beam, role);
    }
    Ok(())
}

/// Make a clef that is there on a staff another one. Notes after it move so as to keep their
/// pitches.
pub(super) fn change_clef(
    score: &mut InterpretedScore,
    link: Link,
    staffn: i8,
    clef: i8,
) -> Result<(), EditError> {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let subs = score.clefs.get_mut(&key).into_iter().flatten();
    let Some(sub) = subs.into_iter().find(|c| c.header.staffn == staffn) else {
        return Ok(());
    };
    let old = std::mem::replace(&mut sub.header.sub_type, clef);
    if opening(score, |d| matches!(d, ObjData::Clef(_))) == Some(link) {
        let staff = opening(score, |d| matches!(d, ObjData::Staff(_)));
        set_clef_context(score, staff.unwrap_or(NILINK), staffn, clef);
    }
    for (beam, role) in clef_changed(score, (link, NILINK), staffn, old, clef)? {
        spans::slant_beam(score, beam, role);
    }
    Ok(())
}

/// Set the clef a Staff or Measure object says is in effect.
pub(super) fn set_clef_context(score: &mut InterpretedScore, link: Link, staffn: i8, clef: i8) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Staff(_)) => {
            let subs = score.staffs.get_mut(&key).into_iter().flatten();
            subs.filter(|s| s.staffn == staffn)
                .for_each(|s| s.clef_type = clef);
        }
        Some(ObjData::Measure(_)) => {
            let subs = score.measures.get_mut(&key).into_iter().flatten();
            subs.filter(|m| m.header.staffn == staffn)
                .for_each(|m| m.clef_type = clef);
        }
        _ => {}
    }
}

/// The first system after `from` that `differs` for, which gets the clef or key signature
/// it starts with. What announced a change there can have been cleared, so a sign put in
/// before it doesn't go on past it. OG goes on, and then the notes there are wrong.
fn changes_at_system(
    score: &InterpretedScore,
    from: Link,
    differs: impl Fn(&crate::ngl::interpret::InterpretedObject) -> bool,
) -> Link {
    let mut system = NILINK;
    for obj in score.walk().skip_while(|o| o.index != from).skip(1) {
        if matches!(obj.data, ObjData::System(_)) {
            system = obj.index;
        } else if system != NILINK && differs(obj) {
            return system;
        }
    }
    NILINK
}

/// `FixContextForClef`: carry a new clef on as far as the next one on the staff.
/// Notes move so as to keep their pitches. Returns the beams that were made again,
/// for `slant_beam`.
pub(super) fn clef_changed(
    score: &mut InterpretedScore,
    (from, end): (Link, Link),
    staffn: i8,
    old: i8,
    new: i8,
) -> Result<Vec<(Link, Option<VoiceRole>)>, EditError> {
    if old == new {
        return Ok(Vec::new());
    }
    // EFixContForClef
    let half_lines = clef_middle_c_half_ln(new as u8) - clef_middle_c_half_ln(old as u8);
    let other = changes_at_system(score, from, |o| {
        let opening = matches!(&o.data, ObjData::Clef(c) if !c.in_measure);
        let subs = score.clefs.get(&o.header.first_sub_obj).filter(|_| opening);
        let mut subs = subs.into_iter().flatten();
        subs.any(|c| c.header.staffn == staffn && c.header.sub_type != old)
    });
    let mut range = Vec::new();
    let mut cur = right_of(score, from);
    while let Some(obj) = score.get(cur).filter(|_| cur != end && cur != other) {
        let (right, key) = (obj.header.right, obj.header.first_sub_obj);
        if let ObjData::Clef(c) = &obj.data {
            let in_measure = c.in_measure;
            let subs = score.clefs.get_mut(&key).into_iter().flatten();
            let mut subs = subs.filter(|c| c.header.staffn == staffn);
            if let Some(sub) = subs.next() {
                if in_measure {
                    break;
                }
                sub.header.sub_type = new;
            }
        }
        set_clef_context(score, cur, staffn, new);
        range.push(cur);
        cur = right;
    }

    let ctx = get_context_at(score, from, staffn);
    let down = (half_lines as i32 * ctx.staff_height as i32
        / (2 * (ctx.staff_lines as i32 - 1)).max(1)) as Ddist;
    // Beams of grace notes keep their shape and move with the notes.
    let here: HashSet<Link> = range.iter().copied().collect();
    let mut beams = Vec::new();
    let mut kept: HashSet<(Link, i8)> = HashSet::new();
    for obj in score.walk() {
        let ObjData::BeamSet(b) = &obj.data else {
            continue;
        };
        let subs = score.notebeams.get(&obj.header.first_sub_obj);
        let syncs: Vec<Link> = subs.into_iter().flatten().map(|s| s.bp_sync).collect();
        if !syncs.iter().any(|s| here.contains(s)) {
            continue;
        }
        let members = syncs.iter().map(|&s| (s, b.voice));
        let staves = b.ext_header.staffn..=b.ext_header.staffn + (b.cross_staff != 0) as i8;
        if b.grace != 0 {
            kept.extend(members);
        } else if staves.contains(&staffn) {
            beams.push((obj.index, syncs[0]));
        }
    }

    for link in range {
        let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
        let is_grace = grace::is_grace(score, link);
        let notes = match score.get(link).map(|o| &o.data) {
            Some(ObjData::Sync(_)) => score.notes.get_mut(&key),
            Some(ObjData::GrSync(_)) => score.grnotes.get_mut(&key),
            _ => None,
        };
        let mut voices = Vec::new();
        let mut mods = Vec::new();
        for n in notes.into_iter().flatten() {
            if n.header.staffn != staffn || n.rest {
                continue;
            }
            // Rhythm slashes have no stem, and get none.
            let no_stem = n.ystem == n.yd;
            n.yd += down;
            n.ystem += down;
            if half_lines % 2 != 0 && !is_grace {
                // ToggleAugDotPos
                n.y_move_dots = match n.y_move_dots {
                    1 | 3 => 2,
                    2 => UNSET_DOTS,
                    other => other,
                };
            }
            if n.first_mod != NILINK && !is_grace {
                mods.push(n.first_mod);
            }
            let fixed = n.beamed || no_stem && !n.in_chord;
            let by_beam = kept.contains(&(link, n.voice));
            if !fixed && !by_beam && !voices.contains(&n.voice) {
                voices.push(n.voice);
            }
        }
        for voice in voices {
            if is_grace {
                grace::fix_grace_voice(score, link, voice);
            } else {
                fix_sync_voice(score, link, voice);
            }
        }
        for first in mods {
            move_mods(score, first, half_lines);
        }
        if half_lines % 2 != 0 && !is_grace {
            set_line_dots(score, link, staffn);
        }
    }

    let mut again = Vec::new();
    for (beam, first) in beams {
        let role = spans::role_for_moved(score, beam);
        if let Some(removed) = spans::remove_beam(score, beam) {
            let new = spans::beam_again(score, &removed, first)?;
            again.extend(new.into_iter().map(|b| (b, role)));
        }
    }
    Ok(again)
}

/// The clefs that a voice's notes are read in, by their syncs and staves
pub(super) fn clefs_of(score: &InterpretedScore, syncs: &[Link], voice: i8) -> Vec<Vec<(i8, i8)>> {
    let of = |&sync: &Link| {
        let notes = spans::voice_notes(score, sync, voice).into_iter();
        let mut staves: Vec<i8> = notes.map(|n| n.header.staffn).collect();
        staves.sort_unstable();
        staves.dedup();
        let clef = |s: i8| (s, get_context_at(score, sync, s).clef_type);
        staves.into_iter().map(clef).collect()
    };
    syncs.iter().map(of).collect()
}

/// Where a voice's notes have been moved to the other side of a clef, put them where their
/// pitches are in it. `old` is from `clefs_of`, before that.
pub(super) fn follow_clefs(
    score: &mut InterpretedScore,
    syncs: &[Link],
    voice: i8,
    old: &[Vec<(i8, i8)>],
) {
    let new = clefs_of(score, syncs, voice);
    let mut moved = Vec::new();
    for ((&sync, new), old) in syncs.iter().zip(new).zip(old) {
        for (staffn, clef) in new {
            let Some(&(_, before)) = old.iter().find(|o| o.0 == staffn) else {
                continue;
            };
            if before == clef {
                continue;
            }
            let half_lines =
                clef_middle_c_half_ln(clef as u8) - clef_middle_c_half_ln(before as u8);
            let ctx = get_context_at(score, sync, staffn);
            let down = (half_lines as i32 * ctx.staff_height as i32
                / (2 * (ctx.staff_lines as i32 - 1)).max(1)) as Ddist;
            let ours = |n: &&crate::obj_types::ANote| n.header.staffn == staffn && !n.rest;
            let notes = spans::voice_notes(score, sync, voice).into_iter();
            let mods: Vec<Link> = notes.filter(ours).map(|n| n.first_mod).collect();
            spans::for_voice(score, sync, voice, |n| {
                if ours(&&*n) {
                    n.yd += down;
                    n.ystem += down;
                }
            });
            for first in mods.into_iter().filter(|&m| m != NILINK) {
                move_mods(score, first, half_lines);
            }
            fix_sync_voice(score, sync, voice);
            super::notes::fix_dots(score, sync, voice);
            moved.push(sync);
        }
    }
    let beams = score.walk().filter_map(|o| match &o.data {
        ObjData::BeamSet(b) if b.voice == voice && b.grace == 0 => {
            let subs = score.notebeams.get(&o.header.first_sub_obj)?;
            let first = subs.first()?.bp_sync;
            let any = subs.iter().any(|s| moved.contains(&s.bp_sync));
            any.then_some((o.index, first))
        }
        _ => None,
    });
    for (beam, first) in beams.collect::<Vec<_>>() {
        if let Some(removed) = spans::remove_beam(score, beam) {
            // Without its beam, a note is still right.
            let _ = spans::beam_again(score, &removed, first);
        }
    }
}

/// `MoveModNRs`: move what is attached to a note, but for tremolo slashes.
pub(super) fn move_mods(score: &mut InterpretedScore, first: Link, half_lines: i16) {
    for m in score.modnrs.get_mut(&first).into_iter().flatten() {
        if !(crate::ornaments::MOD_TREMOLO1..=crate::ornaments::MOD_TREMOLO6).contains(&m.mod_code)
        {
            // halfLn2std
            let moved = m.ystdpit as i16 + 4 * half_lines;
            m.ystdpit = moved.clamp(i8::MIN as i16, i8::MAX as i16) as i8;
        }
    }
}

/// `GetLineAugDotPos`, for the notes marked in `clef_changed`.
fn set_line_dots(score: &mut InterpretedScore, link: Link, staffn: i8) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get(&key).map_or(&[][..], |v| v);
    let places: Vec<Option<u8>> = notes
        .iter()
        .map(|n| {
            let marked = n.header.staffn == staffn && !n.rest && n.y_move_dots == UNSET_DOTS;
            marked.then(|| {
                let role = super::notes::voice_role(score, n.voice, staffn);
                let mut chord = notes.iter().filter(|m| m.voice == n.voice);
                let stem_down = chord.any(|m| m.ystem > m.yd);
                super::notes::line_dot_pos(role, stem_down)
            })
        })
        .collect();
    for (n, place) in score.notes.get_mut(&key).into_iter().flatten().zip(places) {
        n.y_move_dots = place.unwrap_or(n.y_move_dots);
    }
}

/// Enter a key signature on one staff or on all. With no sharps or flats, it cancels
/// the one before.
pub fn insert_key_sig(
    score: &mut InterpretedScore,
    place: SignPlace,
    staffn: Option<i8>,
    sharps: i8,
) -> Result<(), EditError> {
    let new = key_signature(sharps);
    let on = staves(score, staffn);
    if place == SignPlace::Opening {
        // ReplaceKeySig
        let first = opening(score, |d| matches!(d, ObjData::KeySig(_)));
        let link = first.ok_or(EditError::NotInMeasure(NILINK))?;
        let staff = opening(score, |d| matches!(d, ObjData::Staff(_))).unwrap_or(NILINK);
        let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
        let mut end = link;
        for s in on {
            let subs = score.keysigs.get_mut(&key).into_iter().flatten();
            let Some(sub) = subs.into_iter().find(|k| k.header.staffn == s) else {
                continue;
            };
            let old = sub.ks_info;
            sub.ks_info = new;
            sub.header.sub_type = 0;
            sub.header.visible = sharps != 0;
            sub.xd = 0;
            set_key_context(score, staff, s, &new);
            let stop = key_changed(score, link, s, &old, &new);
            end = later(score, end, stop);
        }
        fit_opening_key(score, link, end);
        return Ok(());
    }

    let SignPlace::Before(before) = place else {
        return Err(EditError::NotInMeasure(NILINK));
    };
    let before = insert_point(score, before)?;
    let olds: Vec<KsInfo> = on
        .iter()
        .map(|&s| get_context_at(score, before, s).ks_info)
        .collect();
    // ChkInsKSCancel
    if sharps == 0 {
        let none = olds.iter().position(|k| k.n_ks_items <= 0);
        if let Some(i) = none {
            return Err(EditError::NoKeyToCancel(on[i]));
        }
    }
    let subs = on.iter().zip(&olds).map(|(&s, old)| AKeySig {
        // How many naturals to show
        header: header(s, if sharps == 0 { old.n_ks_items } else { 0 }),
        nonstandard: 0,
        filler1: 0,
        small: 0,
        filler2: 0,
        xd: 0,
        ks_info: new,
    });
    let subs: Vec<AKeySig> = subs.collect();
    let key = score.keysigs.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, before, KEYSIG_TYPE, key, subs.len(), |header| {
        ObjData::KeySig(KeySig {
            header,
            in_measure: true,
        })
    });
    score.keysigs.insert(key, subs);
    let mut end = link;
    for (&s, old) in on.iter().zip(&olds) {
        let stop = key_changed(score, link, s, old, &new);
        end = later(score, end, stop);
    }
    fit_following_keys(score, link, end);
    make_space(score, link);
    Ok(())
}

/// `TranspKeySig`: give one staff another key where there is a signature already.
pub(super) fn set_key_sig(score: &mut InterpretedScore, link: Link, staffn: i8, new: &KsInfo) {
    let Some(obj) = score.get(link) else { return };
    let ObjData::KeySig(k) = &obj.data else {
        return;
    };
    let (in_measure, key) = (k.in_measure, obj.header.first_sub_obj);
    let before = get_context_at(score, link, staffn).ks_info;
    let subs = score.keysigs.get_mut(&key).into_iter().flatten();
    let Some(sub) = subs.into_iter().find(|k| k.header.staffn == staffn) else {
        return;
    };
    let old = std::mem::replace(&mut sub.ks_info, *new);
    // Naturals, to cancel the key before
    sub.header.sub_type = match in_measure && new.n_ks_items == 0 {
        true => before.n_ks_items,
        false => 0,
    };
    sub.header.visible = in_measure || new.n_ks_items != 0;
    if !in_measure {
        let staff = opening(score, |d| matches!(d, ObjData::Staff(_))).unwrap_or(NILINK);
        set_key_context(score, staff, staffn, new);
    }
    let end = key_changed(score, link, staffn, &old, new);
    if in_measure {
        fit_following_keys(score, link, end);
        make_space(score, link);
    } else {
        fit_opening_key(score, link, end);
    }
}

/// The key signatures at the start of the systems after `from` have a new width.
pub(super) fn fit_following_keys(score: &mut InterpretedScore, from: Link, end: Link) {
    let next = next_after(score, from, |d| matches!(d, ObjData::KeySig(_)));
    let next = next.and_then(|l| score.get(l));
    if let Some(ObjData::KeySig(KeySig {
        in_measure: false, ..
    })) = next.map(|o| &o.data)
    {
        let next = next.map_or(NILINK, |o| o.index);
        fit_opening_key(score, next, end);
    }
}

/// Whichever comes later in the score.
pub(super) fn later(score: &InterpretedScore, a: Link, b: Link) -> Link {
    let mut objects = score.walk();
    match objects.find(|o| o.index == a || o.index == b) {
        Some(first) if first.index == a => b,
        _ => a,
    }
}

pub(super) fn set_key_context(score: &mut InterpretedScore, link: Link, staffn: i8, ks: &KsInfo) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Staff(_)) => {
            let subs = score.staffs.get_mut(&key).into_iter().flatten();
            subs.filter(|s| s.staffn == staffn)
                .for_each(|s| s.ks_info = *ks);
        }
        Some(ObjData::Measure(_)) => {
            let subs = score.measures.get_mut(&key).into_iter().flatten();
            subs.filter(|m| m.header.staffn == staffn)
                .for_each(|m| m.ks_info = *ks);
        }
        _ => {}
    }
}

/// `FixContextForKeySig` and `FixAccsForKeySig`: carry a new key signature on as far
/// as the next one on the staff, and show the accidentals that keep notes' pitches.
/// Returns the object it stops at, or `from` if nothing changes.
pub(super) fn key_changed(
    score: &mut InterpretedScore,
    from: Link,
    staffn: i8,
    old: &KsInfo,
    new: &KsInfo,
) -> Link {
    if same_key(old, new) {
        return from;
    }
    let start = right_of(score, from);
    let mut cur = start;
    let mut last = from;
    let other = changes_at_system(score, from, |o| {
        let opening = matches!(&o.data, ObjData::KeySig(k) if !k.in_measure);
        let subs = score.keysigs.get(&o.header.first_sub_obj);
        let mut subs = subs.filter(|_| opening).into_iter().flatten();
        subs.any(|k| k.header.staffn == staffn && !same_key(&k.ks_info, old))
    });
    while let Some(obj) = score.get(cur).filter(|_| cur != other) {
        let (right, key) = (obj.header.right, obj.header.first_sub_obj);
        if let ObjData::KeySig(k) = &obj.data {
            let in_measure = k.in_measure;
            let subs = score.keysigs.get_mut(&key).into_iter().flatten();
            let mut subs = subs.filter(|k| k.header.staffn == staffn);
            if let Some(sub) = subs.next() {
                if in_measure {
                    break;
                }
                sub.ks_info = *new;
                sub.header.visible = new.n_ks_items != 0;
            }
        }
        set_key_context(score, cur, staffn, new);
        last = cur;
        cur = right;
    }
    keep_pitches_in_key(score, start, cur, staffn, old, new);
    if score.get(cur).is_some() {
        cur
    } else {
        last
    }
}

/// `FixInitialKSxds`: move what follows the key signature at the start of a system,
/// there and in the systems after it as far as `end`, to fit its new width.
fn fit_opening_key(score: &mut InterpretedScore, key_sig: Link, end: Link) {
    // GetKeySigWidth
    let subs = score
        .get(key_sig)
        .and_then(|o| score.keysigs.get(&o.header.first_sub_obj));
    let widths = subs.into_iter().flatten().map(|k| {
        let width = (0.4 * k.ks_info.n_ks_items.max(0) as f32 * 32.0) as i16;
        let ctx = get_context_at(score, key_sig, k.header.staffn);
        stdist_to_ddist(width as f32, ctx.staff_height)
    });
    let needed = widths.max().unwrap_or(0);
    let xd = |l: Link| score.get(l).map_or(0, |o| o.header.xd);
    let next = next_after(score, key_sig, |d| {
        matches!(
            d,
            ObjData::TimeSig(_) | ObjData::Measure(_) | ObjData::Clef(_)
        )
    });
    let change = needed - next.map_or(0, |n| xd(n) - xd(key_sig));
    widen_openings(score, right_of(score, key_sig), end, change);
}

/// `EnlargeResAreas`: move what comes before the first barline, from `from` on, and
/// the start of every system from there to the one that holds `end`.
fn widen_openings(score: &mut InterpretedScore, from: Link, end: Link, shift: Ddist) {
    if shift == 0 {
        return;
    }
    let mut cur = from;
    let (mut in_first, mut reached, mut at_start) = (true, false, true);
    while let Some(obj) = score.get_mut(cur) {
        let right = obj.header.right;
        match obj.data {
            ObjData::System(_) | ObjData::Page(_) if reached => return,
            ObjData::System(_) => (in_first, at_start) = (false, true),
            ObjData::Measure(_) if at_start => {
                (in_first, at_start) = (false, false);
                move_system_start(score, cur, shift);
            }
            ObjData::TimeSig(_) | ObjData::KeySig(_) | ObjData::Clef(_) if in_first => {
                obj.header.xd += shift;
            }
            _ => {}
        }
        reached |= cur == end;
        cur = right;
    }
}

/// Enter a time signature on one staff or on all. `kind` is from `TimeSigType`.
pub fn insert_time_sig(
    score: &mut InterpretedScore,
    place: SignPlace,
    staffn: Option<i8>,
    kind: i8,
    numerator: i8,
    denominator: i8,
) -> Result<(), EditError> {
    let on = staves(score, staffn);
    let new = |s: i8| ATimeSig {
        header: header(s, kind),
        filler: 0,
        small: 0,
        conn_staff: 0,
        xd: 0,
        yd: 0,
        numerator,
        denominator,
    };
    let link = if place == SignPlace::Opening {
        // ReplaceTimeSig
        let first = opening(score, |d| matches!(d, ObjData::TimeSig(_)));
        let link = first.ok_or(EditError::NotInMeasure(NILINK))?;
        // The space of groups of beats goes with them.
        divide_beats(score, link, &on, &[]);
        let staff = opening(score, |d| matches!(d, ObjData::Staff(_))).unwrap_or(NILINK);
        let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
        let mut was_visible = false;
        for sub in score.timesigs.get_mut(&key).into_iter().flatten() {
            was_visible |= sub.header.visible;
            if on.contains(&sub.header.staffn) {
                *sub = new(sub.header.staffn);
            }
        }
        for &s in &on {
            set_time_context(score, staff, s, (kind, numerator, denominator));
        }
        if !was_visible {
            // FixInitialxds, in this system only
            let height = get_context_at(score, link, main_staff(score)).staff_height;
            let width = timesig_width_right(numerator as u8, denominator as u8);
            let after = right_of(score, link);
            widen_openings(score, after, after, stdist_to_ddist(width as f32, height));
        }
        link
    } else {
        let SignPlace::Before(before) = place else {
            return Err(EditError::NotInMeasure(NILINK));
        };
        let before = insert_point(score, before)?;
        let key = score.timesigs.keys().max().map_or(1, |k| k + 1);
        let link = insert_object(score, before, TIMESIG_TYPE, key, on.len(), |header| {
            ObjData::TimeSig(TimeSig {
                header,
                in_measure: true,
            })
        });
        let subs = on.iter().map(|&s| new(s)).collect();
        score.timesigs.insert(key, subs);
        link
    };
    for s in on {
        time_changed(score, (link, NILINK), s, (kind, numerator, denominator));
    }
    fix_times_from(score, link);
    if place != SignPlace::Opening {
        make_space(score, link);
    }
    Ok(())
}

/// The same with beats in groups: `3+2+2`
pub fn insert_additive_time_sig(
    score: &mut InterpretedScore,
    place: SignPlace,
    staffn: Option<i8>,
    groups: &[i32],
    denominator: i8,
) -> Result<(), EditError> {
    const N_OVER_D: i8 = 1;
    let numerator = groups.iter().sum::<i32>().clamp(1, 99) as i8;
    let is_sign = |o: &InterpretedObject| matches!(o.data, ObjData::TimeSig(_));
    let before: Vec<Link> = score
        .walk()
        .filter(|o| is_sign(o))
        .map(|o| o.index)
        .collect();
    insert_time_sig(score, place, staffn, N_OVER_D, numerator, denominator)?;
    let link = match place {
        SignPlace::Opening => opening(score, |d| matches!(d, ObjData::TimeSig(_))),
        _ => {
            let mut all = score.walk().filter(|o| is_sign(o)).map(|o| o.index);
            all.find(|l| !before.contains(l))
        }
    };
    let link = link.ok_or(EditError::NotInMeasure(NILINK))?;
    divide_beats(score, link, &staves(score, staffn), groups);
    Ok(())
}

/// Put the beats of a time signature in groups on the staves `on`, and make space for that.
pub(crate) fn divide_beats(score: &mut InterpretedScore, link: Link, on: &[i8], groups: &[i32]) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let widest = |score: &InterpretedScore| {
        let subs = score.timesigs.get(&key).into_iter().flatten();
        // Others have the room of 4/4, as in OG, however many digits they have.
        let room = |t: &ATimeSig| match meter::groups(t) {
            Some(_) => meter::width(t),
            None => timesig_width_right(4, 4),
        };
        subs.map(room).max().unwrap_or(0)
    };
    let was = widest(score);
    let subs = score.timesigs.get_mut(&key).into_iter().flatten();
    for t in subs.filter(|t| on.contains(&t.header.staffn)) {
        meter::set_groups(t, groups);
    }
    let wider = widest(score) - was;
    if opening(score, |d| matches!(d, ObjData::TimeSig(_))) == Some(link) {
        let height = get_context_at(score, link, main_staff(score)).staff_height;
        let after = right_of(score, link);
        let mut shift = stdist_to_ddist(wider as f32, height);
        let first = {
            let mut all = score.walk().skip_while(|o| o.index != link);
            all.find(|o| matches!(o.data, ObjData::Measure(_)))
        };
        // Room that was never made can't be taken away: scores made before that was fixed
        if let Some((sign, first)) = score.get(link).zip(first).filter(|_| wider < 0) {
            if first.header.xd - sign.header.xd < stdist_to_ddist(was as f32, height) {
                shift = 0;
            }
        }
        widen_openings(score, after, after, shift);
    } else if wider != 0 {
        make_space(score, link);
    }
}

/// `NewSpace`: blank space on some staves, in STDIST. It is in the way of what comes after it on
/// all staves.
pub fn insert_space(
    score: &mut InterpretedScore,
    before: Link,
    (top, bottom): (i8, i8),
    width: i16,
) -> Result<(), EditError> {
    let before = insert_point(score, before)?;
    let link = insert_object(score, before, SPACER_TYPE, NILINK, 0, |header| {
        ObjData::Spacer(Spacer {
            header,
            ext_header: ExtObjHeader { staffn: top },
            bottom_staff: bottom,
            sp_width: width,
        })
    });
    make_space(score, link);
    Ok(())
}

/// `AddCautionaryTimeSigs`: where a system starts with a time signature, before any note, put
/// the same after the barline that ends the system before it. Returns how many were added,
/// and the number of a measure whose time signature isn't the same on all staves, if it came
/// to one: it does nothing after that.
pub fn add_cautionary(score: &mut InterpretedScore) -> Result<(usize, Option<i16>), EditError> {
    let mut places = Vec::new();
    let mut stopped = None;
    let (mut system, mut systems, mut at_start) = (NILINK, 0, true);
    for o in score.walk() {
        match &o.data {
            ObjData::System(_) => {
                (system, at_start) = (o.index, true);
                systems += 1;
            }
            ObjData::Sync(_) | ObjData::GrSync(_) => at_start = false,
            ObjData::TimeSig(_) if systems > 1 && at_start => {
                let subs = score.timesigs.get(&o.header.first_sub_obj);
                let Some(first) = subs.and_then(|s| s.first()) else {
                    continue;
                };
                let time = |t: &ATimeSig| {
                    let groups = meter::groups(t);
                    (t.header.sub_type, t.numerator, t.denominator, groups)
                };
                let all = subs.map_or(0, Vec::len);
                let same = subs.into_iter().flatten().all(|t| time(t) == time(first));
                if !same || all != staves(score, None).len() {
                    let measure = measure_of(score, o.index);
                    let numbers = super::fill::measures(score).into_iter();
                    stopped = numbers.clone().find(|m| Some(m.0) == measure).map(|m| m.1);
                    stopped = stopped.or(Some(0));
                    break;
                }
                let mut before = left_of(score, system);
                let mut after = system;
                if matches!(score.get(before).map(|o| &o.data), Some(ObjData::Page(_))) {
                    (after, before) = (before, left_of(score, before));
                }
                if matches!(
                    score.get(before).map(|o| &o.data),
                    Some(ObjData::Measure(_))
                ) {
                    places.push((after, time(first)));
                }
            }
            _ => {}
        }
    }
    let count = places.len();
    for (before, (kind, numerator, denominator, groups)) in places {
        let place = SignPlace::Before(before);
        match groups {
            Some(groups) => insert_additive_time_sig(score, place, None, &groups, denominator)?,
            None => insert_time_sig(score, place, None, kind, numerator, denominator)?,
        }
    }
    Ok((count, stopped))
}

fn set_time_context(score: &mut InterpretedScore, link: Link, staffn: i8, time: (i8, i8, i8)) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Staff(_)) => {
            for s in score.staffs.get_mut(&key).into_iter().flatten() {
                if s.staffn == staffn {
                    (s.time_sig_type, s.numerator, s.denominator) = time;
                }
            }
        }
        Some(ObjData::Measure(_)) => {
            for m in score.measures.get_mut(&key).into_iter().flatten() {
                if m.header.staffn == staffn {
                    (m.time_sig_type, m.numerator, m.denominator) = time;
                }
            }
        }
        _ => {}
    }
}

/// `FixContextForTimeSig`: carry a new time signature on as far as the next one on
/// the staff, and give whole-measure rests their new length.
pub(super) fn time_changed(
    score: &mut InterpretedScore,
    (from, end): (Link, Link),
    staffn: i8,
    time: (i8, i8, i8),
) {
    let mut cur = right_of(score, from);
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        let (right, key) = (obj.header.right, obj.header.first_sub_obj);
        match &obj.data {
            ObjData::TimeSig(t) => {
                let subs = score.timesigs.get(&key);
                let on_staff = subs.is_some_and(|v| v.iter().any(|t| t.header.staffn == staffn));
                if on_staff && t.in_measure {
                    return;
                }
            }
            ObjData::Sync(_) => {
                let rest = |n: &crate::obj_types::ANote| {
                    n.rest && n.header.staffn == staffn && n.header.sub_type == WHOLEMR_L_DUR
                };
                if score.notes.get(&key).is_some_and(|v| v.iter().any(rest)) {
                    let dur = calc_play_dur(score, cur, staffn, WHOLEMR_L_DUR, 0);
                    let notes = score.notes.get_mut(&key).into_iter().flatten();
                    notes.filter(|n| rest(n)).for_each(|n| n.play_dur = dur);
                }
            }
            _ => set_time_context(score, cur, staffn, time),
        }
        cur = right;
    }
}

/// Delete a clef, key signature or time signature from the staves `on`. What was in
/// effect before it is again, as far as the next one.
///
/// As in OG, those before the first barline of the score are only hidden, and become a
/// treble clef, no sharps or flats, and 4/4.
pub fn remove(score: &mut InterpretedScore, link: Link, on: &[i8]) -> Result<(), EditError> {
    let gone = EditError::NotInMeasure(link);
    let obj = score.get(link).ok_or(gone)?;
    let key = obj.header.first_sub_obj;
    let left = obj.header.left;
    let first_measure = opening(score, |_| true).map(|l| right_of(score, l));
    let is_opening = first_measure.is_some_and(|m| later(score, link, m) == m);
    let in_measure = match obj.data {
        ObjData::Clef(Clef { in_measure, .. })
        | ObjData::KeySig(KeySig { in_measure, .. })
        | ObjData::TimeSig(TimeSig { in_measure, .. }) => in_measure,
        _ => return Err(gone),
    };
    // Those at the start of the other systems show what is in effect there.
    if !is_opening && !in_measure {
        return Err(gone);
    }

    // What each staff had, and what was in effect before that.
    let had = |staffn: &i8| match score.get(link).map(|o| &o.data) {
        Some(ObjData::Clef(_)) => {
            let sub = score.clefs.get(&key)?.iter();
            let sub = sub.clone().find(|c| c.header.staffn == *staffn)?;
            Some((*staffn, Sign::Clef(sub.header.sub_type)))
        }
        Some(ObjData::KeySig(_)) => {
            let sub = score.keysigs.get(&key)?.iter();
            let sub = sub.clone().find(|k| k.header.staffn == *staffn)?;
            Some((*staffn, Sign::Key(sub.ks_info)))
        }
        _ => {
            let sub = score.timesigs.get(&key)?.iter();
            sub.clone().find(|t| t.header.staffn == *staffn)?;
            Some((*staffn, Sign::Time))
        }
    };
    let had: Vec<(i8, Sign)> = on.iter().filter_map(had).collect();
    if had.is_empty() {
        return Err(gone);
    }
    let before: Vec<_> = had
        .iter()
        .map(|(s, _)| {
            if is_opening {
                (TREBLE, key_signature(0), COMMON_TIME)
            } else {
                let c = get_context_at(score, link, *s);
                let time = (c.time_sig_type, c.numerator, c.denominator);
                (c.clef_type, c.ks_info, time)
            }
        })
        .collect();

    let whole = if is_opening {
        hide_opening(score, link, on)
    } else {
        let keep = |staffn: i8| !on.contains(&staffn);
        let mut left_here = 0;
        if let Some(v) = score.clefs.get_mut(&key).filter(|_| is_clef(&had)) {
            v.retain(|c| keep(c.header.staffn));
            left_here = v.len();
        } else if let Some(v) = score.keysigs.get_mut(&key).filter(|_| is_key(&had)) {
            v.retain(|k| keep(k.header.staffn));
            left_here = v.len();
        } else if let Some(v) = score.timesigs.get_mut(&key) {
            v.retain(|t| keep(t.header.staffn));
            left_here = v.len();
        }
        super::set_n_entries(score, link, left_here);
        left_here == 0
    };
    super::attached::remove_from_sign(score, link, on, whole);
    let mut from = link;
    if whole && !is_opening {
        super::unlink(score, link);
        match had[0].1 {
            Sign::Clef(_) => drop(score.clefs.remove(&key)),
            Sign::Key(_) => drop(score.keysigs.remove(&key)),
            Sign::Time => drop(score.timesigs.remove(&key)),
        }
        // What was attached is gone, and may have been just before it.
        from = left;
        while !score.walk().any(|o| o.index == from) {
            from = left_of(score, from);
        }
    }

    let staff = opening(score, |d| matches!(d, ObjData::Staff(_))).unwrap_or(NILINK);
    let mut beams = Vec::new();
    let mut end = from;
    for ((staffn, old), (clef, ks, time)) in had.iter().zip(&before) {
        match old {
            Sign::Clef(old) => {
                if is_opening {
                    set_clef_context(score, staff, *staffn, *clef);
                }
                beams.extend(clef_changed(score, (from, NILINK), *staffn, *old, *clef)?);
            }
            Sign::Key(old) => {
                if is_opening {
                    set_key_context(score, staff, *staffn, ks);
                }
                let stop = key_changed(score, from, *staffn, old, ks);
                end = later(score, end, stop);
            }
            Sign::Time => {
                if is_opening {
                    set_time_context(score, staff, *staffn, *time);
                }
                time_changed(score, (from, NILINK), *staffn, *time);
            }
        }
    }
    if is_key(&had) {
        let next = if is_opening {
            Some(link)
        } else {
            next_after(score, from, |d| matches!(d, ObjData::KeySig(_)))
        };
        let in_measure = match next.and_then(|l| score.get(l)).map(|o| &o.data) {
            Some(ObjData::KeySig(k)) => k.in_measure,
            _ => true,
        };
        if let Some(next) = next.filter(|_| !in_measure) {
            fit_opening_key(score, next, end);
        }
    }
    if matches!(had[0].1, Sign::Time) {
        fix_times_from(score, from);
    }
    if !is_opening {
        if let Some(measure) = measure_of(score, from) {
            respace_measure(score, measure);
        }
    }
    for (beam, role) in beams {
        spans::slant_beam(score, beam, role);
    }
    Ok(())
}

/// `DFLT_CLEF`.
const TREBLE: i8 = 3;
/// `DFLT_TSTYPE`, `config.defaultTSNum` and `config.defaultTSDenom`.
const COMMON_TIME: (i8, i8, i8) = (1, 4, 4);

/// What `remove` takes from a staff.
enum Sign {
    Clef(i8),
    Key(KsInfo),
    Time,
}

fn is_clef(had: &[(i8, Sign)]) -> bool {
    matches!(had[0].1, Sign::Clef(_))
}

fn is_key(had: &[(i8, Sign)]) -> bool {
    matches!(had[0].1, Sign::Key(_))
}

/// `DelClefBefFirst`, `DelKeySigBefFirst` and `DelTimeSigBefFirst`: hide an opening
/// sign on these staves. Returns whether it is now hidden on all.
fn hide_opening(score: &mut InterpretedScore, link: Link, on: &[i8]) -> bool {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let height = get_context_at(score, link, main_staff(score)).staff_height;
    let mut width = 0;
    let mut shown = false;
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Clef(_)) => {
            for c in score.clefs.get_mut(&key).into_iter().flatten() {
                if on.contains(&c.header.staffn) {
                    c.header.visible = false;
                    c.header.sub_type = TREBLE;
                }
                shown |= c.header.visible;
            }
            width = clef_width_right(false);
        }
        Some(ObjData::KeySig(_)) => {
            // `fit_opening_key` sees to its width.
            for k in score.keysigs.get_mut(&key).into_iter().flatten() {
                if on.contains(&k.header.staffn) {
                    k.header.visible = false;
                    k.ks_info = key_signature(0);
                }
                shown |= k.header.visible;
            }
        }
        Some(ObjData::TimeSig(_)) => {
            for t in score.timesigs.get_mut(&key).into_iter().flatten() {
                width = width.max(meter::width(t));
                if on.contains(&t.header.staffn) {
                    t.header.visible = false;
                    (t.header.sub_type, t.numerator, t.denominator) = COMMON_TIME;
                }
                shown |= t.header.visible;
            }
        }
        _ => {}
    }
    if !shown && width > 0 {
        let after = right_of(score, link);
        widen_openings(score, after, after, -stdist_to_ddist(width as f32, height));
    }
    !shown
}

/// `FixTimeStamps` from here to the end of the score.
pub(super) fn fix_times_from(score: &mut InterpretedScore, link: Link) {
    // Whole-measure rests may last longer or shorter now.
    let is_measure = |d: &ObjData| matches!(d, ObjData::Measure(_));
    let mut measure = measure_of(score, link).or_else(|| next_after(score, link, is_measure));
    while let Some(m) = measure {
        fix_time_stamps(score, m);
        measure = next_after(score, m, is_measure);
    }
}
