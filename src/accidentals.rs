//! Accidentals in effect, and keeping later notes' pitches when they change.
//!
//! Port of the accidental table routines in OG `Utilities/PitchUtils.cp`.
//! Positions are half-lines below middle C, the units of `yqpit / 2`.

use crate::basic_types::{KsInfo, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{AC_FLAT, AC_NATURAL, AC_SHARP};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::ANote;
use crate::pitch_utils::qd2half_ln;

/// `MAX_STAFFPOS` (NLimits.h): number of lines and spaces in a table.
const MAX_STAFFPOS: usize = 76;
/// `ACCTABLE_OFF` (defs.h): table index of middle C.
const ACCTABLE_OFF: i16 = 30;

/// The accidental on each line and space, 0 if none.
struct AccTable([u8; MAX_STAFFPOS]);

impl AccTable {
    /// `KeySig2AccTable`.
    fn from_key_sig(ks: &KsInfo) -> Self {
        const LET_OFFSET: i16 = 3; // key signature letter code for C
        let mut table = [0; MAX_STAFFPOS];
        for item in ks.ks_item.iter().take(ks.n_ks_items.max(0) as usize) {
            let acc = if item.sharp != 0 { AC_SHARP } else { AC_FLAT };
            let base = (item.letcode as i16 - LET_OFFSET + ACCTABLE_OFF).rem_euclid(7);
            for slot in table.iter_mut().skip(base as usize).step_by(7) {
                *slot = acc;
            }
        }
        AccTable(table)
    }

    fn slot(&mut self, pos: i16) -> Option<&mut u8> {
        self.0.get_mut(usize::try_from(pos + ACCTABLE_OFF).ok()?)
    }
}

/// Notes of a Sync or grace Sync.
fn notes_of(score: &InterpretedScore, link: Link) -> Option<&Vec<ANote>> {
    let obj = score.get(link)?;
    match obj.data {
        ObjData::Sync(_) => score.notes.get(&obj.header.first_sub_obj),
        ObjData::GrSync(_) => score.grnotes.get(&obj.header.first_sub_obj),
        _ => None,
    }
}

/// `GetPitchTable`, for one position: the accidental in effect on `staffn` just
/// before `target`, from the key signature and earlier notes in the measure.
/// `AC_NATURAL` if there is none.
pub(crate) fn acc_before(score: &InterpretedScore, target: Link, staffn: i8, pos: i16) -> u8 {
    let mut table = AccTable::from_key_sig(&get_context_at(score, target, staffn).ks_info);
    let mut acc = table.slot(pos).map_or(0, |a| *a);

    // The nearest earlier note with an accidental here wins, so search leftwards.
    let mut cur = score.get(target).map_or(NILINK, |o| o.header.left);
    'measure: while let Some(obj) = score.get(cur) {
        if matches!(obj.data, ObjData::Measure(_)) {
            break;
        }
        for note in notes_of(score, cur).into_iter().flatten().rev() {
            if note.header.staffn == staffn
                && !note.rest
                && note.accident != 0
                && qd2half_ln(note.yqpit) == pos
            {
                acc = note.accident;
                break 'measure;
            }
        }
        cur = obj.header.left;
    }
    if acc == 0 {
        AC_NATURAL
    } else {
        acc
    }
}

/// `EffectiveAcc`: a note's own accidental, or the one in effect on its line or
/// space. Does not look through ties; for that, pass the first tied note.
pub fn effective_acc(score: &InterpretedScore, sync: Link, note: &ANote) -> u8 {
    if note.accident != 0 {
        note.accident
    } else {
        acc_before(score, sync, note.header.staffn, qd2half_ln(note.yqpit))
    }
}

/// `FixAccidental`: keep the next note on this line or space sounding the same by
/// giving it `acc_keep`, if it has no accidental. Looks from `from` to the end of
/// the measure, and into the next measure if its first notes are tied back.
fn fix_accidental(score: &mut InterpretedScore, from: Link, staffn: i8, pos: i16, acc_keep: u8) {
    if acc_keep == 0 {
        return;
    }
    let mut barlines = 0;
    let mut cur = from;
    while let Some(obj) = score.get(cur) {
        let right = obj.header.right;
        let first_sub = obj.header.first_sub_obj;
        let is_sync = matches!(obj.data, ObjData::Sync(_));
        match obj.data {
            ObjData::Measure(_) => barlines += 1,
            ObjData::Tail(_) => return,
            ObjData::GrSync(_) if barlines > 0 => {}
            ObjData::Sync(_) | ObjData::GrSync(_) => {
                let notes = if is_sync {
                    score.notes.get_mut(&first_sub)
                } else {
                    score.grnotes.get_mut(&first_sub)
                };
                let notes = notes.map_or(&mut [][..], |n| &mut n[..]);
                let on_staff = notes.iter().any(|n| n.header.staffn == staffn);
                if barlines > 0 {
                    let tied = |n: &ANote| n.header.staffn == staffn && n.tied_l;
                    if barlines > 1 || (is_sync && on_staff && !notes.iter().any(tied)) {
                        return;
                    }
                }
                // OG also matches rests here, whose yqpit is -1 (middle C). That
                // would end the search early, so skip them.
                // OG fixes only the first, but voices can share a line or space.
                let (mut found, mut fixed) = (false, false);
                let same = |n: &&mut ANote| {
                    n.header.staffn == staffn && !n.rest && qd2half_ln(n.yqpit) == pos
                };
                for n in notes.iter_mut().filter(same) {
                    found = true;
                    if n.accident == 0 {
                        n.accident = acc_keep;
                        n.acc_soft = true;
                        fixed = true;
                    }
                }
                if found {
                    // It had this by a tie, without effect on notes after it. They stay as
                    // they were too, which OG doesn't see to.
                    let before = acc_before(score, cur, staffn, pos);
                    if fixed && barlines > 0 && before != acc_keep {
                        keep_after_tied(score, cur, staffn, pos, before);
                    }
                    return;
                }
                if barlines > 0 && is_sync && on_staff {
                    return;
                }
            }
            _ => {}
        }
        cur = right;
    }
}

/// A note at `sync` that had its accidental by a tie shows it now. The next note at `pos` in the
/// measure that isn't tied to it keeps the one it had, `acc_keep`.
pub(crate) fn keep_after_tied(
    score: &mut InterpretedScore,
    sync: Link,
    staffn: i8,
    pos: i16,
    acc_keep: u8,
) {
    let here = |n: &ANote| n.header.staffn == staffn && !n.rest && qd2half_ln(n.yqpit) == pos;
    let mut tied: Vec<i8> = Vec::new();
    let mut cur = sync;
    while let Some(obj) = score.get(cur) {
        let is_sync = matches!(obj.data, ObjData::Sync(_));
        let is_end = matches!(
            obj.data,
            ObjData::Measure(_) | ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_)
        );
        let (key, right) = (obj.header.first_sub_obj, obj.header.right);
        if is_end {
            return;
        }
        let notes = notes_of(score, cur).into_iter().flatten();
        let ours: Vec<(i8, bool, bool)> = notes
            .filter(|n| here(n))
            .map(|n| (n.voice, n.tied_l, n.tied_r))
            .collect();
        let goes_on = |v: &(i8, bool, bool)| cur == sync || v.1 && tied.contains(&v.0);
        if !ours.is_empty() && !ours.iter().any(goes_on) {
            let notes = match is_sync {
                true => score.notes.get_mut(&key),
                false => score.grnotes.get_mut(&key),
            };
            for n in notes.into_iter().flatten() {
                if here(n) && n.accident == 0 {
                    n.accident = acc_keep;
                    n.acc_soft = true;
                }
            }
            return;
        }
        for (voice, _, on) in ours {
            tied.retain(|&v| v != voice);
            if on {
                tied.push(voice);
            }
        }
        cur = right;
    }
}

/// `DelNoteFixAccs`: call before removing or moving a note. If its accidental
/// changed the pitch here, the next note at `pos` needs that accidental itself.
pub fn del_note_fix_accs(
    score: &mut InterpretedScore,
    link: Link,
    staffn: i8,
    pos: i16,
    accident: u8,
) {
    if accident != 0 && accident != acc_before(score, link, staffn, pos) {
        let from = score.get(link).map_or(NILINK, |o| o.header.right);
        fix_accidental(score, from, staffn, pos, accident);
    }
}

/// `InsNoteFixAccs`: for a new note, keep the next note at `pos` as it was.
/// Returns the new note's effective accidental.
pub fn ins_note_fix_accs(
    score: &mut InterpretedScore,
    link: Link,
    staffn: i8,
    pos: i16,
    accident: u8,
) -> u8 {
    let before = acc_before(score, link, staffn, pos);
    if accident == 0 || accident == before {
        return before;
    }
    let from = score.get(link).map_or(NILINK, |o| o.header.right);
    fix_accidental(score, from, staffn, pos, before);
    accident
}

/// The accidentals written on `staffn` in the measure before `target`; the last one
/// on each line or space, 0 for none.
fn written_before(score: &InterpretedScore, target: Link, staffn: i8) -> AccTable {
    let mut table = AccTable([0; MAX_STAFFPOS]);
    let mut cur = score.get(target).map_or(NILINK, |o| o.header.left);
    while let Some(obj) = score.get(cur) {
        if matches!(obj.data, ObjData::Measure(_)) {
            break;
        }
        for note in notes_of(score, cur).into_iter().flatten().rev() {
            if note.header.staffn == staffn && !note.rest {
                if let Some(slot) = table.slot(qd2half_ln(note.yqpit)).filter(|s| **s == 0) {
                    *slot = note.accident;
                }
            }
        }
        cur = obj.header.left;
    }
    table
}

/// `FixAllAccidentals`: give the first note on each line or space of a measure the
/// accidental `keep` has for it, if it has none. Goes from `from` as far as `end`,
/// or the end of the measure. With `skip_tied`, notes tied to the one before are left alone.
fn show_accidentals(
    score: &mut InterpretedScore,
    from: Link,
    end: Link,
    staffn: i8,
    mut keep: AccTable,
    skip_tied: bool,
) {
    let mut cur = from;
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        let (right, key) = (obj.header.right, obj.header.first_sub_obj);
        let notes = match obj.data {
            ObjData::Measure(_) | ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_) => {
                return
            }
            ObjData::Sync(_) => score.notes.get_mut(&key),
            ObjData::GrSync(_) => score.grnotes.get_mut(&key),
            _ => None,
        };
        for note in notes.into_iter().flatten() {
            if note.header.staffn != staffn || note.rest || skip_tied && note.tied_l {
                continue;
            }
            if let Some(slot) = keep.slot(qd2half_ln(note.yqpit)) {
                if note.accident == 0 && *slot != 0 {
                    note.accident = *slot;
                    note.acc_soft = true;
                }
                *slot = 0;
            }
        }
        cur = right;
    }
}

/// `FixNewMeasAccs`: a barline has been put in at `measure`. Notes after it no
/// longer take the accidentals of those before, so show them.
pub fn keep_pitches_after_barline(score: &mut InterpretedScore, measure: Link, staffn: i8) {
    let Some(from) = score.get(measure).map(|o| o.header.right) else {
        return;
    };
    let mut keep = written_before(score, measure, staffn);
    let key_sig = get_context_at(score, measure, staffn).ks_info;
    for (slot, after) in keep.0.iter_mut().zip(AccTable::from_key_sig(&key_sig).0) {
        if *slot == after {
            *slot = 0;
        }
    }
    show_accidentals(score, from, NILINK, staffn, keep, false);
}

/// `EFixAccsForKeySig`: the key signature on `staffn` changes from `old` to `new`
/// from the object `from` as far as `end`. Show accidentals so that the notes sound
/// the same.
///
/// OG does this also where an accidental earlier in the measure still applies, which
/// changes the pitch. Here such notes are left alone.
pub fn keep_pitches_in_key(
    score: &mut InterpretedScore,
    from: Link,
    end: Link,
    staffn: i8,
    old: &KsInfo,
    new: &KsInfo,
) {
    let modifiers = |ks| {
        let table = AccTable::from_key_sig(ks).0;
        table.map(|acc| if acc == 0 { AC_NATURAL } else { acc })
    };
    let mut keep = modifiers(old);
    for (slot, now) in keep.iter_mut().zip(modifiers(new)) {
        if *slot == now {
            *slot = 0;
        }
    }
    let mut starts = vec![from];
    let mut cur = from;
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        if matches!(obj.data, ObjData::Measure(_)) {
            starts.push(obj.header.right);
        }
        cur = obj.header.right;
    }
    let written = written_before(score, from, staffn).0;
    for (i, start) in starts.into_iter().enumerate() {
        let mut keep = keep;
        for (slot, _) in keep
            .iter_mut()
            .zip(written)
            .filter(|(_, w)| i == 0 && *w != 0)
        {
            *slot = 0;
        }
        show_accidentals(score, start, end, staffn, AccTable(keep), false);
    }
}

/// `FixDelAccidentals`, for a barline that is about to go: accidentals before it will
/// apply to the notes after it, so show what those need to sound the same. A note
/// tied across it is left alone.
pub fn keep_pitches_without_barline(score: &mut InterpretedScore, measure: Link, staffn: i8) {
    let Some(from) = score.get(measure).map(|o| o.header.right) else {
        return;
    };
    let mut keep = written_before(score, measure, staffn);
    let key_sig = get_context_at(score, measure, staffn).ks_info;
    for (slot, key) in keep.0.iter_mut().zip(AccTable::from_key_sig(&key_sig).0) {
        let now = if key == 0 { AC_NATURAL } else { key };
        *slot = if *slot == 0 || *slot == now { 0 } else { now };
    }
    show_accidentals(score, from, NILINK, staffn, keep, true);
}
