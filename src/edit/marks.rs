//! Dynamics, and what is attached to single notes: articulations, ornaments,
//! fingerings and tremolo slashes.
//!
//! Port of `NewDynamic`, `NewMODNR` and `ModNRPitchLev` (OG CFilesEditor/InsNew.cp),
//! and `InitDynamic` and `SetupHairpin` (CFilesBoth/Objects.cp).

use super::attached::carry_dynamic;
use super::notes::{fix_sync_voice, qd2d, voice_role};
use super::{insert_object, note_at, unlink, EditError, NoteRef};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{DYNAMIC_TYPE, FIRSTHAIRPIN_DYNAM};
use crate::edit::clipboard::notes_mut;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ADynamic, AModNr, ANote, Dynamic, HeadShape, SubObjHeader, XSTD_OFFSET};
use crate::objects::VoiceRole;
use crate::ornaments::{
    excludes, guitar_sign, pluck, usual_data, MOD_BREATH, MOD_CAESURA, MOD_INV_TURN, MOD_SNAP,
    MOD_TREMOLO1, MOD_TREMOLO6, MOD_WAVY,
};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::time_stamps::end_meas_search;
use crate::utility::nflags;

/// `config.hairpinMouthWidth` in the 5.6 application's CNFG resource, in
/// quarter-spaces.
pub const HAIRPIN_MOUTH: u8 = 5;

pub const MOD_FERMATA: u8 = 10;

/// Where a hairpin ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HairpinEnd {
    /// The sync its end is attached to.
    pub sync: Link,
    /// The end's distance from the left edge of the staff.
    pub x: Ddist,
}

/// Enter a dynamic mark or hairpin, attached to `sync`. `kind` is from
/// `DynamicType`, `x` is from the left edge of the staff, and `half_ln` from its top.
pub fn insert_dynamic(
    score: &mut InterpretedScore,
    sync: Link,
    staffn: i8,
    kind: i8,
    x: Ddist,
    half_ln: i16,
    end: Option<HairpinEnd>,
) -> Result<Link, EditError> {
    super::sync_key(score, sync)?;
    let ctx = get_context_at(score, sync, staffn);
    let left = score.sys_rel_xd(sync) as Ddist;
    let mut endxd = 0;
    if let Some(end) = end {
        let barline_after = |sync: Link| {
            let next = end_meas_search(score, sync);
            let next = score.get(next)?;
            matches!(next.data, ObjData::Measure(_)).then_some(next.header.xd)
        };
        if barline_after(sync).is_some_and(|b| b < x) {
            return Err(EditError::HairpinStart);
        }
        let last = score.sys_rel_xd(end.sync) as Ddist;
        endxd = match barline_after(end.sync) {
            // Two points short of the barline
            Some(b) if b < end.x => b - last - 2 * 16,
            _ => end.x - last,
        };
    }
    let yd = (half_ln as i32 * ctx.staff_height as i32 / (2 * (ctx.staff_lines as i32 - 1)).max(1))
        as Ddist;
    let sub = ADynamic {
        header: SubObjHeader {
            next: NILINK,
            staffn,
            sub_type: 0,
            selected: false,
            visible: true,
            soft: false,
        },
        mouth_width: if end.is_some() { HAIRPIN_MOUTH } else { 0 },
        small: 0,
        other_width: 0,
        xd: 0,
        yd,
        endxd,
        endyd: yd,
        d_mod_code: 0,
        cross_staff: 0,
    };
    let key = score.dynamics.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, sync, DYNAMIC_TYPE, key, 1, |header| {
        ObjData::Dynamic(Dynamic {
            header,
            dynamic_type: kind,
            filler: false,
            cross_sys: false,
            first_sync_l: sync,
            last_sync_l: end.map_or(NILINK, |e| e.sync),
        })
    });
    if let Some(o) = score.get_mut(link) {
        o.header.xd = x - left;
    }
    score.dynamics.insert(key, vec![sub]);
    // FixContextForDynamic. Hairpins don't affect velocities.
    if kind < FIRSTHAIRPIN_DYNAM as i8 && kind != ctx.dynamic_type {
        carry_dynamic(score, (sync, NILINK), staffn, kind);
    }
    Ok(link)
}

/// Make a dynamic mark another one.
pub(super) fn change_dynamic(score: &mut InterpretedScore, link: Link, kind: i8) {
    let Some(obj) = score.get_mut(link) else {
        return;
    };
    let (key, after) = (obj.header.first_sub_obj, obj.header.right);
    if let ObjData::Dynamic(d) = &mut obj.data {
        d.dynamic_type = kind;
    }
    let sub = score.dynamics.get(&key).and_then(|d| d.first());
    if let Some(staffn) = sub.map(|s| s.header.staffn) {
        carry_dynamic(score, (after, NILINK), staffn, kind);
    }
}

/// Delete a dynamic mark or hairpin.
pub fn remove_dynamic(score: &mut InterpretedScore, link: Link) {
    super::attached::fix_dynamic_context(score, link);
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    unlink(score, link);
    score.dynamics.remove(&key);
}

/// Where `n` tremolo slashes sit on a note's stem, and how long the stem has to be for
/// them to be clear of the heads and flags, in quarter-spaces. Not in OG, which leaves the
/// stem alone, so that the slashes can run into the heads or the flags; Don's issue #56.
fn tremolo_room(n: u8, flags: i16, stem_down: bool) -> (i16, i16) {
    // Slashes start a space from the stem's end and are 3/4 of a space apart. Each
    // slants up half a space, which with a downward stem is further from the head.
    let slashes = 4 + 3 * (n as i16 - 1) + if stem_down { 2 } else { 0 };
    // They start below the flags.
    let shift = if flags > 0 { 6 + 3 * (flags - 1) } else { 0 };
    // Half a head and as much again of space.
    (shift, slashes + shift + 4)
}

/// The stem of a voice in a sync, if it has one and is not beamed: the note it belongs
/// to, its length from the nearest head, and whether it goes down.
fn free_stem(notes: &[ANote], voice: i8) -> Option<(usize, Ddist, bool)> {
    let in_voice = || notes.iter().enumerate().filter(|(_, n)| n.voice == voice);
    let (main, note) = in_voice().find(|(_, n)| n.ystem != n.yd)?;
    if note.rest || note.beamed {
        return None;
    }
    let down = note.ystem > note.yd;
    let length = in_voice().map(|(_, n)| (note.ystem - n.yd).abs()).min()?;
    Some((main, length, down))
}

/// Lengthen a stem for `n` tremolo slashes. Returns how far the slashes move towards
/// the head, in quarter-spaces.
fn make_tremolo_room(
    score: &mut InterpretedScore,
    at: NoteRef,
    key: Link,
    voice: i8,
    n: u8,
) -> i16 {
    let Some(notes) = score.notes.get(&key) else {
        return 0;
    };
    let Some((main, length, down)) = free_stem(notes, voice) else {
        return 0;
    };
    let staffn = notes[main].header.staffn;
    let flags = nflags(notes[main].header.sub_type);
    let ctx = get_context_at(score, at.sync, staffn);
    let (shift, needed) = tremolo_room(n, flags, down);
    let more = qd2d(needed, &ctx) - length;
    if let Some(note) = score.notes.get_mut(&key).and_then(|v| v.get_mut(main)) {
        if more > 0 {
            note.ystem += if down { more } else { -more };
        }
    }
    if down {
        -shift
    } else {
        shift
    }
}

/// Give a stem that was lengthened for `n` slashes its usual length again. A stem of
/// any other length is left as it is.
fn take_tremolo_room(score: &mut InterpretedScore, sync: Link, key: Link, voice: i8, n: u8) {
    let Some(notes) = score.notes.get(&key) else {
        return;
    };
    let Some((main, length, down)) = free_stem(notes, voice) else {
        return;
    };
    let note = &notes[main];
    let ctx = get_context_at(score, sync, note.header.staffn);
    let (_, needed) = tremolo_room(n, nflags(note.header.sub_type), down);
    if length == qd2d(needed, &ctx) {
        fix_sync_voice(score, sync, voice);
    }
}

/// Attach a modifier to a note or rest. `q_level` is its height in quarter-lines from
/// the top of the staff; without it, it goes where OG's `ModNRPitchLev` puts it.
/// Tremolo slashes go on the stem of the note's chord.
pub fn add_modifier(
    score: &mut InterpretedScore,
    at: NoteRef,
    code: u8,
    q_level: Option<i16>,
) -> Result<(), EditError> {
    let key = super::sync_key(score, at.sync)?;
    let voice = note_at(score, at)?.voice;
    let is_tremolo = (MOD_TREMOLO1..=MOD_TREMOLO6).contains(&code);
    let (index, level) = if is_tremolo {
        let n = code - MOD_TREMOLO1 + 1;
        let shift = make_tremolo_room(score, at, key, voice, n);
        (main_note(score, key, voice).unwrap_or(at.index), shift)
    } else {
        let level = q_level.unwrap_or_else(|| modifier_level(score, at, code));
        (at.index, level)
    };
    let new = AModNr {
        next: NILINK,
        selected: false,
        visible: true,
        soft: false,
        xstd: XSTD_OFFSET as u8,
        mod_code: code,
        data: 0,
        // qd2std
        ystdpit: (2 * level).clamp(i8::MIN as i16, i8::MAX as i16) as i8,
    };
    let new_key = score.modnrs.keys().max().map_or(1, |k| k + 1);
    let notes = score.notes.get_mut(&key);
    let note = notes
        .and_then(|v| v.get_mut(index))
        .ok_or(EditError::NoSuchNote(at))?;
    if note.first_mod == NILINK {
        note.first_mod = new_key;
    }
    score.modnrs.entry(note.first_mod).or_default().push(new);
    Ok(())
}

/// Attach a modifier that has data, where such ones go.
pub fn add_with_data(
    score: &mut InterpretedScore,
    at: NoteRef,
    code: u8,
    data: i8,
) -> Result<(), EditError> {
    add_modifier(score, at, code, None)?;
    if data != 0 {
        // Only slashes go to another note, and they have none.
        let first = note_at(score, at)?.first_mod;
        if let Some(m) = score.modnrs.get_mut(&first).and_then(|m| m.last_mut()) {
            m.data = data;
        }
    }
    Ok(())
}

/// Put a modifier that says how a note looks in place of those with such a code, or none.
pub(crate) fn set_look(
    score: &mut InterpretedScore,
    at: NoteRef,
    is_it: impl Fn(u8) -> bool,
    new: Option<(u8, i8)>,
) {
    let Ok(first) = note_at(score, at).map(|n| n.first_mod) else {
        return;
    };
    if let Some(mods) = score.modnrs.get_mut(&first).filter(|_| first != NILINK) {
        mods.retain(|m| !is_it(m.mod_code));
        if mods.is_empty() {
            score.modnrs.remove(&first);
            let note = notes_mut(score, at.sync).and_then(|n| n.get_mut(at.index));
            if let Some(n) = note {
                n.first_mod = NILINK;
            }
        }
    }
    let Some((code, data)) = new else {
        return;
    };
    if add_with_data(score, at, code, data).is_ok() {
        let first = note_at(score, at).map_or(NILINK, |n| n.first_mod);
        let mods = score.modnrs.get_mut(&first).into_iter().flatten();
        for m in mods.filter(|m| is_it(m.mod_code)) {
            m.visible = false;
        }
    }
}

/// Put one of our ornaments on notes, instead of others like it, or take it off if they all have
/// it. `q_level` is as for `add_modifier`.
pub fn toggle(
    score: &mut InterpretedScore,
    notes: &[NoteRef],
    code: u8,
    q_level: Option<i16>,
) -> Result<(), EditError> {
    if code == crate::ornaments::MOD_ARTIFICIAL {
        // Where there is no tablature, they are notes with diamonds above.
        let (own, others): (Vec<NoteRef>, Vec<_>) = notes.iter().partition(|at| {
            let staffn = note_at(score, **at).map_or(0, |n| n.header.staffn);
            super::harmonics::has_diamonds(score, staffn)
        });
        if !own.is_empty() {
            super::harmonics::toggle(score, &own)?;
            return match others.is_empty() {
                true => Ok(()),
                false => toggle(score, &others, code, q_level),
            };
        }
    }
    let like = |score: &InterpretedScore, at: NoteRef, is_like: &dyn Fn(u8) -> bool| {
        let first = note_at(score, at).map_or(NILINK, |n| n.first_mod);
        let mods = score.modnrs.get(&first).into_iter().flatten().enumerate();
        let all = mods.filter(|(_, m)| is_like(m.mod_code)).map(|m| m.0);
        all.collect::<Vec<usize>>()
    };
    let has = |at: &NoteRef| !like(score, *at, &|c| c == code).is_empty();
    let all_have = notes.iter().all(has);
    for &at in notes {
        for i in like(score, at, &|c| excludes(code, c)).into_iter().rev() {
            remove_modifier(score, at, i)?;
        }
        if !all_have {
            add_modifier(score, at, code, q_level)?;
            let first = note_at(score, at)?.first_mod;
            if let Some(m) = score.modnrs.get_mut(&first).and_then(|m| m.last_mut()) {
                m.data = usual_data(code);
            }
        }
    }
    let syncs: std::collections::BTreeSet<_> = notes.iter().map(|n| n.sync).collect();
    for sync in syncs {
        crate::respace::make_room_beside(score, sync, code);
    }
    Ok(())
}

/// Give notes x-shaped heads, which mean that they are muted, or the usual ones if they all are.
pub fn toggle_muted(score: &mut InterpretedScore, notes: &[NoteRef]) -> Result<(), EditError> {
    let x = HeadShape::XShape as u8;
    let is_muted = |at: &NoteRef| note_at(score, *at).is_ok_and(|n| n.head_shape == x);
    let new = match notes.iter().all(is_muted) {
        true => HeadShape::NormalVis as u8,
        false => x,
    };
    for &at in notes {
        // Rests have no heads.
        note_at(score, at)
            .ok()
            .filter(|n| !n.rest)
            .ok_or(EditError::NoSuchNote(at))?;
        let notes = super::clipboard::notes_mut(score, at.sync);
        if let Some(n) = notes.and_then(|v| v.get_mut(at.index)) {
            n.head_shape = new;
        }
    }
    crate::drums::settle(score, notes);
    Ok(())
}

/// Delete one of the modifiers of a note.
pub fn remove_modifier(
    score: &mut InterpretedScore,
    at: NoteRef,
    index: usize,
) -> Result<(), EditError> {
    let note = note_at(score, at)?;
    let (first, voice) = (note.first_mod, note.voice);
    let gone = EditError::NoSuchNote(at);
    let mods = score.modnrs.get_mut(&first).ok_or(gone)?;
    if index >= mods.len() {
        return Err(gone);
    }
    let code = mods.remove(index).mod_code;
    if (MOD_TREMOLO1..=MOD_TREMOLO6).contains(&code) {
        let key = super::sync_key(score, at.sync)?;
        take_tremolo_room(score, at.sync, key, voice, code - MOD_TREMOLO1 + 1);
    }
    let Some(mods) = score.modnrs.get_mut(&first) else {
        return Ok(());
    };
    if mods.is_empty() {
        score.modnrs.remove(&first);
        let key = super::sync_key(score, at.sync)?;
        let notes = score.notes.get_mut(&key);
        if let Some(n) = notes.and_then(|v| v.get_mut(at.index)) {
            n.first_mod = NILINK;
        }
    }
    Ok(())
}

/// `FindMainNote`: the voice's note with the stem, or its only note.
pub(super) fn main_note(score: &InterpretedScore, key: Link, voice: i8) -> Option<usize> {
    let notes = score.notes.get(&key)?;
    let in_voice = || (0..notes.len()).filter(|&i| notes[i].voice == voice);
    let stemmed = in_voice().find(|&i| notes[i].ystem != notes[i].yd);
    stemmed.or_else(|| in_voice().next())
}

/// Whether a modifier can be inside the staff, whether it always goes above, and how
/// much further out it goes than a staccato dot, below and above: `modInfoTable`, as it is in the
/// 5.6 application, which differs from the source for accents and circles.
fn modifier_info(code: u8) -> (bool, bool, i16, i16) {
    match code {
        0..=9 => (false, false, 2, -2),
        code if pluck(code).is_some() => (false, false, 2, -2),
        10 | 11 | 18..=20 | 31 | MOD_WAVY | MOD_INV_TURN | MOD_BREATH | MOD_CAESURA => {
            (false, true, 0, -2)
        }
        12 => (false, false, 2, -1),
        13 | 30 => (false, false, 3, -2),
        17 | 22 | 23 | MOD_SNAP => (false, true, 0, -3),
        code if guitar_sign(code).is_some() => (false, true, 0, -3),
        _ => (true, false, 0, 0),
    }
}

/// `ModNRPitchLev`: where to put a modifier, in quarter-lines from the top of the
/// staff.
pub fn modifier_level(score: &InterpretedScore, at: NoteRef, code: u8) -> i16 {
    let main = super::sync_key(score, at.sync).ok().and_then(|key| {
        let voice = note_at(score, at).ok()?.voice;
        score.notes.get(&key)?.get(main_note(score, key, voice)?)
    });
    let Some(main) = main else { return 0 };
    let ctx = get_context_at(score, at.sync, main.header.staffn);
    if crate::ornaments::is_beside_note(code) {
        let note = note_at(score, at).map_or(main, |n| n);
        return note.yqpit as i16 + 2 * clef_middle_c_half_ln(ctx.clef_type as u8);
    }
    let stem_down = main.yd <= main.ystem;
    let (top, bottom) = match ctx.show_lines {
        // Only the middle line shows, or none.
        0 | 1 => (8, 8),
        _ => (0, 4 * (ctx.staff_lines as i16 - 1)),
    };
    let (in_staff, always_above, below_by, above_by) = modifier_info(code);
    let above = match voice_role(score, main.voice, main.header.staffn) {
        VoiceRole::Upper => true,
        _ if always_above => true,
        VoiceRole::Lower => false,
        VoiceRole::Single => stem_down,
    };

    // Work as if it goes below; above is the same upside down.
    let flip = if above { -1 } else { 1 };
    let use_stem = above != stem_down;
    let mut from = if use_stem {
        let height = ctx.staff_height as i32;
        let quarters = 4 * (ctx.staff_lines as i32 - 1);
        (main.ystem as i32 * quarters / height.max(1)) as i16
    } else {
        main.yqpit as i16 + 2 * clef_middle_c_half_ln(ctx.clef_type as u8)
    };
    let edge = if above { top } else { bottom };
    let inside = (edge - from) * flip > 0;
    let mut level = match (in_staff, inside) {
        (true, true) => {
            // The end of a stem may not be at a line or space.
            if use_stem && from % 2 != 0 {
                from -= flip;
            }
            let past_line = if from % 4 == 0 { 2 } else { 0 };
            from + flip * (4 + past_line)
        }
        (true, false) if use_stem => from + flip * 3,
        (false, true) => edge + flip * 3,
        _ => from + flip * 4,
    };
    level += if above { above_by } else { below_by };

    // OG moves it only out of the way of the main note's first modifier. But there can be more, and a
    // chord of harmonics has a circle for each note.
    let key = super::sync_key(score, at.sync).unwrap_or(NILINK);
    let chord = score.notes.get(&key).into_iter().flatten();
    let chord = chord.filter(|n| n.voice == main.voice && n.first_mod != NILINK);
    let mods = chord.flat_map(|n| score.modnrs.get(&n.first_mod).into_iter().flatten());
    let is_there = |m: &&AModNr| {
        let is_slash = (MOD_TREMOLO1..=MOD_TREMOLO6).contains(&m.mod_code);
        !is_slash && !crate::ornaments::is_beside_note(m.mod_code)
    };
    let mut taken: Vec<i16> = mods
        .filter(is_there)
        .map(|m| m.ystdpit as i16 / 2)
        .collect();
    taken.sort_unstable_by_key(|t| t * flip);
    for there in taken {
        if (there - level).abs() < 4 {
            level = there + flip * 4;
        }
    }
    level
}
