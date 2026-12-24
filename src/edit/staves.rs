//! Moving notes and rests to another staff of their part, as QuickChange does: `SetSelStaff`
//! (OG Utilities/SetUtils.cp).

use super::clipboard::{notes_mut, part_of};
use super::notes::{fix_dots, fix_sync_voice, set_pitch};
use super::pitches::{delete_redundant, sounding_acc};
use super::{finish, note_at, NoteRef};
use crate::accidentals::del_note_fix_accs;
use crate::basic_types::Link;
use crate::context::get_context_at;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::DynamicType;
use crate::pitch_utils::{clef_middle_c_half_ln, qd2half_ln};
use std::collections::BTreeSet;

/// `SSSObjCheck`: whether something is attached to all the notes that a staff has at a sync.
fn attached_to(score: &InterpretedScore, sync: Link, staffn: i8) -> Option<&'static str> {
    score.walk().find_map(|o| match &o.data {
        ObjData::Dynamic(d) => {
            let hairpin = d.dynamic_type >= DynamicType::DimDynam as i8;
            let here = d.first_sync_l == sync || hairpin && d.last_sync_l == sync;
            let subs = score.dynamics.get(&o.header.first_sub_obj)?;
            let on_staff = subs.iter().any(|s| s.header.staffn == staffn);
            (here && on_staff).then_some("dynamics")
        }
        ObjData::Graphic(g) => {
            let here = g.first_obj == sync || g.last_obj == sync;
            let what = "Graphics (text, rehearsal mark, chord symbol, line, or arpeggio sign)";
            (here && g.ext_header.staffn == staffn).then_some(what)
        }
        ObjData::Tempo(t) => {
            (t.first_obj_l == sync && t.ext_header.staffn == staffn).then_some("tempo marks")
        }
        ObjData::Ending(e) => {
            let here = e.first_obj_l == sync || e.last_obj_l == sync;
            (here && e.ext_header.staffn == staffn).then_some("Endings")
        }
        _ => None,
    })
}

/// Move them to a staff, counting from 1 in their part. The notes of a chord go together, and
/// keep their pitches. If it can't be done, says why.
pub fn move_to_staff(
    score: &mut InterpretedScore,
    notes: &[NoteRef],
    number: i32,
) -> Result<(), String> {
    let chosen = |score: &InterpretedScore| -> Vec<(Link, i8, i8)> {
        let all = notes.iter().filter_map(|at| {
            let n = note_at(score, *at).ok()?;
            Some((at.sync, n.voice, n.header.staffn))
        });
        all.collect()
    };
    let chosen = chosen(score);
    let Some(&(_, _, first)) = chosen.first() else {
        return Ok(());
    };
    let part = part_of(score, first);
    if chosen.iter().any(|c| part_of(score, c.2) != part) {
        return Err(
            "Can't QuickChange Staff because not all selected notes/rests are in the same part."
                .into(),
        );
    }
    let staves = score
        .part_infos
        .get(part)
        .map_or((1, 1), |p| (p.first_staff, p.last_staff));
    if !(1..=(staves.1 - staves.0 + 1) as i32).contains(&number) {
        return Err(
            "Staff number can't be less than 1 or larger than the number of staves in the part."
                .into(),
        );
    }
    let to = staves.0 + number as i8 - 1;

    // Whole chords, those that aren't there yet
    let mut chords: Vec<(Link, i8)> = Vec::new();
    for &(sync, voice, staffn) in &chosen {
        if staffn != to && !chords.contains(&(sync, voice)) {
            chords.push((sync, voice));
        }
    }
    let moving: BTreeSet<(Link, i8)> = chords.iter().copied().collect();
    let mut all: Vec<NoteRef> = Vec::new();
    for &(sync, voice) in &chords {
        let here = super::place::notes_of(score, sync);
        for (index, n) in here.iter().enumerate().filter(|(_, n)| n.voice == voice) {
            if n.beamed || n.tied_l || n.tied_r || n.slurred_l || n.slurred_r {
                return Err(
                    "QuickChange can't change staff of beamed, slurred, or tied notes.".into(),
                );
            }
            let from = n.header.staffn;
            let mut on_staff = here.iter().filter(|o| o.header.staffn == from);
            let all_leave = on_staff.all(|o| moving.contains(&(sync, o.voice)));
            if let Some(what) = attached_to(score, sync, from).filter(|_| all_leave) {
                return Err(format!(
                    "QuickChange can't change staff of notes with {what} attached to them."
                ));
            }
            all.push(NoteRef { sync, index });
        }
    }

    for &at in &all {
        let Ok(mut n) = note_at(score, at).cloned() else {
            continue;
        };
        let sounding = sounding_acc(score, at);
        let below_mid_c = qd2half_ln(n.yqpit);
        if !n.rest {
            del_note_fix_accs(score, at.sync, n.header.staffn, below_mid_c, n.accident);
        }
        n.header.staffn = to;
        if !n.rest {
            let (own, soft, key) = (n.accident, n.acc_soft, n.note_num);
            let clef = get_context_at(score, at.sync, to).clef_type as u8;
            let half_ln = below_mid_c + clef_middle_c_half_ln(clef);
            let accident = if own == 0 { sounding } else { own };
            set_pitch(score, at.sync, &mut n, half_ln, accident);
            n.acc_soft = own == 0 || soft;
            n.note_num = key;
        }
        if let Some(slot) = notes_mut(score, at.sync).and_then(|v| v.get_mut(at.index)) {
            *slot = n;
        }
    }
    for &(sync, voice) in &chords {
        fix_sync_voice(score, sync, voice);
        fix_dots(score, sync, voice);
    }
    delete_redundant(score, &all, true);
    for &(sync, _) in &chords {
        finish(score, sync);
    }
    Ok(())
}
