//! Grace notes: entering, moving and deleting them.
//!
//! Port of `AddGRNote` (OG CFilesEditor/InsNew.cp), `SetupGRNote`,
//! `FixGRSyncForChord` and `FixGRSyncNote` (CFilesBoth/Objects.cp), and
//! `FixDelGRBeams` (CFilesEditor/Delete.cp). Grace notes take no time, and their
//! stems always go up. As in OG, a beam over grace notes is removed, not made again,
//! when one is added or deleted.

use super::notes::{arrange_chord, setup_note};
use super::{attached, find_insert_pt, insert_object, spans, unlink, EditError, NewNote, NoteRef};
use crate::accidentals::{del_note_fix_accs, ins_note_fix_accs};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{BEAMSET_TYPE, GRSYNC_TYPE, QTR_L_DUR};
use crate::duration::simple_l_dur;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, ANoteBeam, BeamSet, Context, ExtObjHeader, GrSync};
use crate::pitch_utils::{clef_middle_c_half_ln, pitch_to_midi, qd2half_ln, NOTE_OFFSET};
use crate::respace::respace_measure;
use crate::time_stamps::{end_meas_search, measure_of};
use crate::utility::{calc_ystem, nflags, DFLT_XMOVEACC};

/// `config.stemLenGrace` in the 5.6 application's CNFG resource, in quarter-spaces.
const STEMLEN_GRACE: i16 = 10;

/// Whether an object holds grace notes.
pub fn is_grace(score: &InterpretedScore, link: Link) -> bool {
    matches!(score.get(link).map(|o| &o.data), Some(ObjData::GrSync(_)))
}

pub(super) fn key_of(score: &InterpretedScore, link: Link) -> Link {
    score.get(link).map_or(NILINK, |o| o.header.first_sub_obj)
}

fn grace_ystem(yd: Ddist, l_dur: i8, ctx: &Context, no_extend: bool) -> Ddist {
    let lines = ctx.staff_lines as i16;
    let (flags, height) = (nflags(l_dur), ctx.staff_height);
    calc_ystem(yd, flags, false, height, lines, STEMLEN_GRACE, no_extend)
}

/// `FixGRSyncForChord`, or `FixGRSyncNote` if the voice has a single note.
pub(super) fn fix_grace_voice(score: &mut InterpretedScore, link: Link, voice: i8) {
    let key = key_of(score, link);
    let notes = score.grnotes.get(&key).map_or(&[][..], |v| v);
    let mut members: Vec<usize> = (0..notes.len())
        .filter(|&i| notes[i].voice == voice)
        .collect();
    let Some(&first) = members.first() else {
        return;
    };
    let ctx = get_context_at(score, link, notes[first].header.staffn);
    let Some(notes) = score.grnotes.get_mut(&key) else {
        return;
    };
    if members.len() == 1 {
        let note = &mut notes[first];
        note.in_chord = false;
        note.other_stem_side = false;
        note.xmove_acc = DFLT_XMOVEACC as u8;
        note.ystem = grace_ystem(note.yd, note.header.sub_type, &ctx, true);
        return;
    }
    members.sort_by_key(|&i| notes[i].yd);
    let (high, low) = (members[0], members[members.len() - 1]);
    let ystem = grace_ystem(notes[high].yd, notes[high].header.sub_type, &ctx, false);
    arrange_chord(notes, members, false, low, ystem, &ctx);
}

/// Arrange the accidentals of a voice's grace notes, with the stem ending where it does.
pub(super) fn arrange(score: &mut InterpretedScore, link: Link, voice: i8, ystem: Ddist) {
    fix_grace_voice(score, link, voice);
    let key = key_of(score, link);
    let mut ours: Vec<&mut ANote> = Vec::new();
    let notes = score.grnotes.get_mut(&key).into_iter().flatten();
    ours.extend(notes.filter(|n| n.voice == voice));
    let main = ours.iter().position(|n| n.ystem != n.yd).unwrap_or(0);
    if let Some(n) = ours.get_mut(main) {
        n.ystem = ystem;
    }
}

/// The beams over this voice's grace notes, with the grace syncs each includes.
pub(super) fn grace_beams(score: &InterpretedScore, voice: i8) -> Vec<(Link, Vec<Link>)> {
    let beams = score.walk().filter_map(|o| match &o.data {
        ObjData::BeamSet(b) if b.grace != 0 && b.voice == voice => {
            let subs = score.notebeams.get(&o.header.first_sub_obj)?;
            Some((o.index, subs.iter().map(|s| s.bp_sync).collect()))
        }
        _ => None,
    });
    beams.collect()
}

/// The beam that includes `link`, or that goes across it.
pub(super) fn beam_across(
    score: &InterpretedScore,
    link: Link,
    voice: i8,
) -> Option<(Link, Vec<Link>)> {
    let order: Vec<Link> = score.walk().map(|o| o.index).collect();
    let at = |l: Link| order.iter().position(|&o| o == l);
    let here = at(link)?;
    grace_beams(score, voice).into_iter().find(|(_, syncs)| {
        let ends = syncs.first().and_then(|&s| at(s));
        let ends = ends.zip(syncs.last().and_then(|&s| at(s)));
        ends.is_some_and(|(first, last)| (first..=last).contains(&here))
    })
}

/// `RemoveGRBeam`, then `RecomputeGRNoteStems`.
pub(super) fn remove_beam(
    score: &mut InterpretedScore,
    (beam, syncs): (Link, Vec<Link>),
    voice: i8,
) {
    let key = key_of(score, beam);
    unlink(score, beam);
    score.notebeams.remove(&key);
    for sync in syncs {
        let key = key_of(score, sync);
        for n in score.grnotes.get_mut(&key).into_iter().flatten() {
            if n.voice == voice {
                n.beamed = false;
            }
        }
        fix_grace_voice(score, sync, voice);
    }
}

/// `CreateGRBeams`: put a beam over grace notes, given all that are selected in a voice. There
/// has to be more than one sync, in one measure, all of the same duration, on the same staff and
/// with none in between that is left out. Returns whether that was possible.
pub(super) fn beam(score: &mut InterpretedScore, syncs: &[Link], voice: i8) -> bool {
    let all: Vec<Link> = score.walk().map(|o| o.index).collect();
    let first = all.iter().position(|l| syncs.contains(l));
    let last = all.iter().rposition(|l| syncs.contains(l));
    let (Some(first), Some(last)) = (first, last) else {
        return false;
    };
    let in_voice = |link: Link| {
        let notes = score
            .grnotes
            .get(&key_of(score, link))
            .into_iter()
            .flatten();
        notes.filter(|n| n.voice == voice).collect::<Vec<_>>()
    };
    let inside = all[first..=last].iter().copied();
    let inside: Vec<Link> = inside
        .filter(|&l| is_grace(score, l) && !in_voice(l).is_empty())
        .collect();
    let notes: Vec<&ANote> = inside.iter().flat_map(|&l| in_voice(l)).collect();
    let (l_dur, staffn) = match notes.first() {
        Some(n) => (n.header.sub_type, n.header.staffn),
        None => return false,
    };
    let fits = |n: &&ANote| {
        !n.beamed
            && nflags(n.header.sub_type) > 0
            && (n.header.sub_type, n.header.staffn) == (l_dur, staffn)
    };
    let same_measure = measure_of(score, all[first]) == measure_of(score, all[last]);
    let all_chosen = inside.iter().all(|l| syncs.contains(l));
    if inside.len() < 2 || !same_measure || !all_chosen || !notes.iter().all(fits) {
        return false;
    }
    // CalcGRBeamYLevel: level, and above the notes
    let ctx = get_context_at(score, inside[0], staffn);
    let stems = notes.iter().flat_map(|n| {
        let to = |l_dur| grace_ystem(n.yd, l_dur, &ctx, true);
        [to(l_dur), to(QTR_L_DUR)]
    });
    let ystem = stems.min().unwrap_or(0);

    let flags = nflags(l_dur) as i8;
    let ends = inside.len() - 1;
    let subs = inside.iter().enumerate().map(|(i, &bp_sync)| ANoteBeam {
        next: NILINK,
        bp_sync,
        startend: match i {
            0 => flags,
            i if i == ends => -flags,
            _ => 0,
        },
        fracs: 0,
        frac_go_left: 0,
        filler: 0,
    });
    let subs: Vec<ANoteBeam> = subs.collect();
    let key = score.notebeams.keys().max().map_or(1, |k| k + 1);
    insert_object(score, inside[0], BEAMSET_TYPE, key, subs.len(), |header| {
        ObjData::BeamSet(BeamSet {
            header,
            ext_header: ExtObjHeader { staffn },
            voice,
            thin: 0,
            beam_rests: 0,
            feather: 0,
            grace: 1,
            first_system: 0,
            cross_staff: 0,
            cross_system: 0,
        })
    });
    score.notebeams.insert(key, subs);
    // SetBeamGRNoteStems: of a chord, the lowest note has the stem.
    for link in inside {
        let notes = score.grnotes.get_mut(&key_of(score, link));
        let mut ours: Vec<&mut ANote> = Vec::new();
        ours.extend(notes.into_iter().flatten().filter(|n| n.voice == voice));
        let lowest = ours.iter().map(|n| n.yd).max().unwrap_or(0);
        for n in ours {
            n.beamed = true;
            n.ystem = if n.yd == lowest { ystem } else { n.yd };
        }
    }
    true
}

/// `GRUnbeamx`: take grace notes out of their beams, and beam again what is left on either
/// side. Returns whether there were any.
pub(super) fn unbeam(score: &mut InterpretedScore, syncs: &[Link], voice: i8) -> bool {
    let mut any = false;
    for found in grace_beams(score, voice) {
        let inside = found.1.clone();
        let first = inside.iter().position(|s| syncs.contains(s));
        let last = inside.iter().rposition(|s| syncs.contains(s));
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        any = true;
        remove_beam(score, found, voice);
        beam(score, &inside[..first], voice);
        beam(score, &inside[last + 1..], voice);
    }
    any
}

/// Put a grace note on a line or space: its height, pitch and accidental.
fn set_pitch(
    score: &mut InterpretedScore,
    link: Link,
    note: &mut ANote,
    half_ln: i16,
    accident: u8,
) {
    let staffn = note.header.staffn;
    let ctx = get_context_at(score, link, staffn);
    let below_mid_c = half_ln - clef_middle_c_half_ln(ctx.clef_type as u8);
    note.yd =
        (half_ln as i32 * ctx.staff_height as i32 / (2 * (ctx.staff_lines as i32 - 1))) as Ddist;
    note.yqpit = (2 * below_mid_c) as i8;
    note.accident = accident;
    note.acc_soft = false;
    note.y_move_dots = if half_ln % 2 == 0 { 1 } else { 2 };
    let acc = ins_note_fix_accs(score, link, staffn, below_mid_c, accident);
    let ottava = spans::spans_at(score, link, note.voice, staffn, false).ottava;
    let octave = match ottava.and_then(|l| score.get(l)).map(|o| &o.data) {
        Some(ObjData::Ottava(o)) => NOTE_OFFSET.get((o.oct_sign_type as usize).wrapping_sub(1)),
        _ => None,
    };
    let octave = octave.copied().unwrap_or(0);
    note.note_num = pitch_to_midi(octave - below_mid_c, acc).clamp(0, 127) as u8;
}

/// `SetupGRNote`.
fn setup_grace(score: &mut InterpretedScore, link: Link, new: &NewNote) -> ANote {
    // As a rest, so that nothing is done for its pitch yet.
    let as_rest = NewNote { rest: true, ..*new };
    let mut note = setup_note(score, link, &as_rest);
    note.rest = false;
    note.x_move_dots = 3;
    note.play_dur = simple_l_dur(new.l_dur, new.ndots) as i16;
    set_pitch(score, link, &mut note, new.half_ln, new.accident);
    note.ystem = note.yd;
    note
}

/// Find a note of the voice on the same line or space.
fn unison(score: &InterpretedScore, link: Link, note: &ANote, but: Option<usize>) -> Option<usize> {
    let notes = score.grnotes.get(&key_of(score, link))?;
    let mut others = notes.iter().enumerate();
    let same =
        others.find(|(i, n)| Some(*i) != but && n.voice == note.voice && n.yqpit == note.yqpit);
    same.map(|(i, _)| i)
}

fn finish(score: &mut InterpretedScore, at: Link) {
    if let Some(measure) = measure_of(score, at) {
        respace_measure(score, measure);
    }
}

/// `AddGRNote`, for a new grace sync before the object `before`.
pub fn insert(
    score: &mut InterpretedScore,
    before: Link,
    new: &NewNote,
) -> Result<NoteRef, EditError> {
    let before = find_insert_pt(score, before);
    let left = score.get(before).map_or(NILINK, |o| o.header.left);
    let measure = measure_of(score, left).ok_or(EditError::NotInMeasure(before))?;
    if end_meas_search(score, measure) != before && measure_of(score, before) != Some(measure) {
        return Err(EditError::NotInMeasure(before));
    }
    let key = score.grnotes.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, before, GRSYNC_TYPE, key, 1, |header| {
        ObjData::GrSync(GrSync { header })
    });
    let note = setup_grace(score, link, new);
    score.grnotes.insert(key, vec![note]);
    fix_grace_voice(score, link, new.voice);
    if let Some(beam) = beam_across(score, link, new.voice) {
        remove_beam(score, beam, new.voice);
    }
    super::barlines::note_entered(score, link);
    finish(score, link);
    Ok(NoteRef {
        sync: link,
        index: 0,
    })
}

/// `AddGRNote`, for a grace sync that is there already.
pub fn add(
    score: &mut InterpretedScore,
    link: Link,
    mut new: NewNote,
) -> Result<NoteRef, EditError> {
    if !is_grace(score, link) {
        return Err(EditError::NotASync(link));
    }
    let key = key_of(score, link);
    let existing = score.grnotes.get(&key).map_or(&[][..], |v| v);
    let chord = existing.iter().find(|n| n.voice == new.voice).cloned();
    if let Some(n) = &chord {
        // AddGRNoteCheck
        if n.header.staffn != new.staffn {
            return Err(EditError::VoiceOnStaff {
                voice: n.voice,
                staffn: n.header.staffn,
            });
        }
        new.l_dur = n.header.sub_type;
        new.ndots = n.ndots;
    }
    let mut note = setup_grace(score, link, &new);
    if let Some(index) = unison(score, link, &note, None) {
        return Err(EditError::Unison(NoteRef { sync: link, index }));
    }
    if let Some(n) = &chord {
        note.xd = n.xd;
    }
    let list = score.grnotes.entry(key).or_default();
    list.push(note);
    let index = list.len() - 1;
    super::set_n_entries(score, link, index + 1);
    fix_grace_voice(score, link, new.voice);
    if let Some(beam) = beam_across(score, link, new.voice) {
        remove_beam(score, beam, new.voice);
    }
    finish(score, link);
    Ok(NoteRef { sync: link, index })
}

/// Move a grace note to another line or space.
pub fn move_to(
    score: &mut InterpretedScore,
    at: NoteRef,
    half_ln: i16,
    accident: u8,
) -> Result<(), EditError> {
    let key = key_of(score, at.sync);
    let notes = score.grnotes.get(&key);
    let mut note = notes
        .and_then(|v| v.get(at.index))
        .cloned()
        .ok_or(EditError::NoSuchNote(at))?;
    let (staffn, old) = (note.header.staffn, qd2half_ln(note.yqpit));
    del_note_fix_accs(score, at.sync, staffn, old, note.accident);
    set_pitch(score, at.sync, &mut note, half_ln, accident);
    if let Some(index) = unison(score, at.sync, &note, Some(at.index)) {
        return Err(EditError::Unison(NoteRef { index, ..at }));
    }
    note.ystem = note.yd;
    let voice = note.voice;
    if let Some(slot) = score
        .grnotes
        .get_mut(&key)
        .and_then(|v| v.get_mut(at.index))
    {
        *slot = note;
    }
    if let Some(beamed) = beam_across(score, at.sync, voice) {
        let syncs = beamed.1.clone();
        remove_beam(score, beamed, voice);
        beam(score, &syncs, voice);
    } else {
        fix_grace_voice(score, at.sync, voice);
    }
    Ok(())
}

/// Delete a grace note, and its grace sync if it is the only one.
pub fn remove(score: &mut InterpretedScore, at: NoteRef) -> Result<(), EditError> {
    let key = key_of(score, at.sync);
    let notes = score.grnotes.get(&key).map_or(&[][..], |v| v);
    let note = notes.get(at.index).ok_or(EditError::NoSuchNote(at))?;
    let (voice, staffn) = (note.voice, note.header.staffn);
    let (pos, accident) = (qd2half_ln(note.yqpit), note.accident);
    let others = || {
        let others = notes.iter().enumerate();
        others.filter(|(i, _)| *i != at.index).map(|(_, n)| n)
    };
    let left = attached::Left {
        voice: others().any(|n| n.voice == voice),
        staff: others().any(|n| n.header.staffn == staffn),
        sync: notes.len() > 1,
    };
    let beam = beam_across(score, at.sync, voice);
    del_note_fix_accs(score, at.sync, staffn, pos, accident);
    if let Some(beam) = beam {
        remove_beam(score, beam, voice);
    }
    attached::remove_others(score, at.sync, voice, staffn, left);
    if !left.sync {
        let before = score.get(at.sync).map_or(NILINK, |o| o.header.left);
        unlink(score, at.sync);
        score.grnotes.remove(&key);
        finish(score, before);
        return Ok(());
    }
    if let Some(list) = score.grnotes.get_mut(&key) {
        list.remove(at.index);
        let n = list.len();
        super::set_n_entries(score, at.sync, n);
    }
    fix_grace_voice(score, at.sync, voice);
    finish(score, at.sync);
    Ok(())
}
