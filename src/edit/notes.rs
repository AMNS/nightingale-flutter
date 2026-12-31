//! Setting up notes the way OG does: position, pitch, stem, chord layout.
//!
//! Ports `SetupNote`, `FixSyncForChord`, `FixSyncNote` and `FixWholeRests`
//! (OG `CFilesBoth/Objects.cp`, `Utilities/InsUtils.cp`).

use super::{spans, NewNote};
use crate::accidentals::{acc_before, ins_note_fix_accs};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{BREVE_L_DUR, WHOLEMR_L_DUR, WHOLE_L_DUR};
use crate::drums;
use crate::duration::simple_l_dur;
use crate::midi::export::dynamic_to_velocity;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, Context, HeadShape, SubObjHeader};
use crate::objects::{arrange_chord_notes, VoiceRole};
use crate::pitch_utils::{clef_middle_c_half_ln, pitch_to_midi, qd2half_ln, NOTE_OFFSET};
use crate::prefs;
use crate::time_stamps::{end_meas_search, measure_of, time_sig_at, time_sig_dur};
use crate::utility::{calc_ystem, nflags, DFLT_XMOVEACC};

// From the CNFG resource of the Nightingale 5.6 application, which overrides the
// fallback values in Initialize.cp. In quarter-spaces, or as noted.
pub(super) const LEGATO_PCT: i32 = 95;
const NOTEOFF_VELOCITY: u8 = 64;
const REST_MV_OFFSET: i16 = 4; // half-spaces

/// Offset of `voiceTab` in the N103/N105 score header, two bytes per voice.
const VOICE_TAB_OFFSET: usize = 1636;

/// `voiceTab[voice].voiceRole`. A cross-staff voice is a lower voice on its part's
/// top staff and an upper voice below it. Single if the score has no voice table.
pub fn voice_role(score: &InterpretedScore, voice: i8, staffn: i8) -> VoiceRole {
    let code = score
        .score_header_raw
        .as_ref()
        .and_then(|h| h.get(VOICE_TAB_OFFSET + 2 * voice.max(0) as usize + 1))
        .map_or(0, |b| b >> 5);
    match code {
        3 => VoiceRole::Upper,
        4 => VoiceRole::Lower,
        5 if score.part_infos.iter().any(|p| p.first_staff == staffn) => VoiceRole::Lower,
        5 => VoiceRole::Upper,
        _ => VoiceRole::Single,
    }
}

/// `Int2UserVoice`: the part a voice is in, by its place in `part_infos`, and its
/// number there.
pub fn part_and_voice(score: &InterpretedScore, voice: i8) -> Option<(usize, i8)> {
    let at = VOICE_TAB_OFFSET + 2 * voice.max(0) as usize;
    let entry = score.score_header_raw.as_ref()?.get(at..at + 2)?;
    let (part, number) = (entry[0] as usize, (entry[1] & 0x1f) as i8);
    (part > 0 && number > 0).then_some((part, number))
}

/// `Int2UserVoice`: the number users know a voice by, counting from 1 in its part.
pub fn user_voice(score: &InterpretedScore, voice: i8) -> i8 {
    let header = score.score_header_raw.as_ref();
    let entry = header.and_then(|h| h.get(VOICE_TAB_OFFSET + 2 * voice.max(0) as usize + 1));
    match entry.map(|b| (b & 0x1f) as i8) {
        Some(n) if n > 0 => n,
        _ => voice,
    }
}

/// `qd2d`: quarter-lines to DDIST.
pub(super) fn qd2d(qd: i16, ctx: &Context) -> Ddist {
    (qd as i32 * ctx.staff_height as i32 / (4 * (ctx.staff_lines as i32 - 1))) as Ddist
}

/// Half-lines from the top of the staff to a note.
fn staff_half_ln(note: &ANote, ctx: &Context) -> i16 {
    qd2half_ln(note.yqpit) + clef_middle_c_half_ln(ctx.clef_type as u8)
}

/// `QSTEMLEN` with `ShortenStem`: stem length in quarter-spaces.
fn stem_len(half_ln: i16, stem_down: bool, role: VoiceRole, ctx: &Context) -> i16 {
    let outside = if stem_down {
        half_ln > 2 * (ctx.staff_lines as i16 - 1)
    } else {
        half_ln < 0
    };
    let engraving = prefs::with(|p| p.engraving);
    let len = match (role, outside) {
        (VoiceRole::Single, _) => engraving.stem,
        (_, true) => engraving.stem_outside,
        (_, false) => engraving.stem_two_voices,
    };
    len as i16
}

/// `GetNoteYStem`: stem end for a note that is not in a chord or beamed.
pub fn note_ystem(note: &ANote, role: VoiceRole, ctx: &Context) -> Ddist {
    let half_ln = staff_half_ln(note, ctx);
    let stem_down = match role {
        VoiceRole::Single => half_ln < ctx.staff_lines as i16,
        VoiceRole::Upper => false,
        VoiceRole::Lower => true,
    };
    calc_ystem(
        note.yd,
        nflags(note.header.sub_type),
        stem_down,
        ctx.staff_height,
        ctx.staff_lines as i16,
        stem_len(half_ln, stem_down, role, ctx),
        false,
    )
}

/// Vertical position of augmentation dots: `GetLineAugDotPos` for a note on a
/// line, else level with the note.
fn y_move_dots(half_ln: i16, role: VoiceRole, stem_down: bool) -> u8 {
    match (half_ln % 2 == 0, role) {
        (false, _) => 2,
        (true, _) => line_dot_pos(role, stem_down),
    }
}

/// `voiceTab[voice].voiceRole = role`
pub(crate) fn set_voice_role(score: &mut InterpretedScore, voice: i8, role: u8) {
    let raw = score.score_header_raw.as_mut();
    let at = VOICE_TAB_OFFSET + 2 * voice.max(0) as usize + 1;
    if let Some(entry) = raw.and_then(|h| h.get_mut(at)) {
        *entry = role << 5 | *entry & 0x1f;
    }
}

/// `GetLineAugDotPos`: above the line, but below for a lower voice.
pub(super) fn line_dot_pos(role: VoiceRole, stem_down: bool) -> u8 {
    match role {
        VoiceRole::Upper | VoiceRole::Lower if stem_down => 3,
        _ => 1,
    }
}

/// Place `note` at `half_ln` from the top of the staff, and set everything that
/// follows from that: position, pitch, accidental, stem, dots, MIDI number. Also
/// keeps later notes in the measure sounding the same (`InsNoteFixAccs`).
pub(super) fn set_pitch(
    score: &mut InterpretedScore,
    sync: Link,
    note: &mut ANote,
    half_ln: i16,
    accident: u8,
) {
    let staffn = note.header.staffn;
    let ctx = get_context_at(score, sync, staffn);
    let role = voice_role(score, note.voice, staffn);
    let below_mid_c = half_ln - clef_middle_c_half_ln(ctx.clef_type as u8);

    note.yd = qd2d(2 * half_ln, &ctx);
    note.yqpit = (2 * below_mid_c) as i8;
    note.accident = accident;
    note.acc_soft = false;
    let acc = ins_note_fix_accs(score, sync, staffn, below_mid_c, accident);
    let octave = ottava_offset(score, sync, staffn);
    note.note_num = pitch_to_midi(octave - below_mid_c, acc).clamp(0, 127) as u8;
    let drum = (staffn, note.yqpit, note.head_shape);
    note.note_num = drums::drum_of(score, sync, drum, None).unwrap_or(note.note_num);
    note.ystem = note_ystem(note, role, &ctx);
    note.y_move_dots = y_move_dots(half_ln, role, note.ystem > note.yd);
}

/// MIDI number of a note at `half_ln` on a staff, if it is entered before the object
/// `at`, or if that `is_there` already, in it.
pub(super) fn pitch_at(score: &InterpretedScore, at: Link, is_there: bool, note: &NewNote) -> i16 {
    let ctx = get_context_at(score, at, note.staffn);
    let below_mid_c = note.half_ln - clef_middle_c_half_ln(ctx.clef_type as u8);
    let drum = (
        note.staffn,
        (2 * below_mid_c) as i8,
        HeadShape::NormalVis as u8,
    );
    if let Some(drum) = drums::drum_of(score, at, drum, None) {
        return drum as i16;
    }
    let acc = match note.accident {
        0 => acc_before(score, at, note.staffn, below_mid_c),
        accident => accident,
    };
    let ottava = spans::spans_at(score, at, note.voice, note.staffn, is_there).ottava;
    let octave = match ottava.and_then(|l| score.get(l)).map(|o| &o.data) {
        Some(ObjData::Ottava(o)) => NOTE_OFFSET.get((o.oct_sign_type as usize).wrapping_sub(1)),
        _ => None,
    };
    let octave = octave.copied().unwrap_or(0);
    pitch_to_midi(octave - below_mid_c, acc).clamp(0, 127)
}

/// Half-lines added by an octave sign that covers `sync` on this staff.
pub(crate) fn ottava_offset(score: &InterpretedScore, sync: Link, staffn: i8) -> i16 {
    let mut cur = sync;
    while let Some(obj) = score.get(cur) {
        if let ObjData::Ottava(o) = &obj.data {
            if o.ext_header.staffn == staffn {
                let subs = score.ottavas.get(&obj.header.first_sub_obj);
                let covers = subs.is_some_and(|v| v.iter().any(|s| s.op_sync == sync));
                let offset = NOTE_OFFSET.get((o.oct_sign_type as usize).wrapping_sub(1));
                return offset.filter(|_| covers).copied().unwrap_or(0);
            }
        }
        cur = obj.header.left;
    }
    0
}

/// `CalcPlayDur`.
pub(super) fn calc_play_dur(
    score: &InterpretedScore,
    sync: Link,
    staffn: i8,
    l_dur: i8,
    ndots: u8,
) -> i16 {
    if l_dur <= WHOLEMR_L_DUR {
        let (num, denom) = time_sig_at(score, sync, staffn).unwrap_or((4, 4));
        (time_sig_dur(num, denom) * -(l_dur as i32)) as i16
    } else {
        (LEGATO_PCT * simple_l_dur(l_dur, ndots) / 100) as i16
    }
}

/// Horizontal position of augmentation dots, allowing for wide noteheads.
pub(super) fn x_move_dots(l_dur: i8) -> u8 {
    match l_dur {
        BREVE_L_DUR => 5,
        WHOLE_L_DUR => 4,
        _ => 3,
    }
}

/// `SetupNote`: a plain new note or rest for `sync`.
pub(super) fn setup_note(score: &mut InterpretedScore, sync: Link, new: &NewNote) -> ANote {
    let ctx = get_context_at(score, sync, new.staffn);
    let role = voice_role(score, new.voice, new.staffn);
    let mut note = ANote {
        header: SubObjHeader {
            next: NILINK,
            staffn: new.staffn,
            sub_type: new.l_dur,
            selected: false,
            visible: true,
            soft: false,
        },
        in_chord: false,
        rest: new.rest,
        unpitched: false,
        beamed: false,
        other_stem_side: false,
        yqpit: -1,
        xd: 0,
        yd: 0,
        ystem: 0,
        play_time_delta: 0,
        play_dur: calc_play_dur(score, sync, new.staffn, new.l_dur, new.ndots),
        p_time: 0,
        note_num: 0,
        on_velocity: dynamic_to_velocity(ctx.dynamic_type),
        off_velocity: NOTEOFF_VELOCITY,
        tied_l: false,
        tied_r: false,
        x_move_dots: x_move_dots(new.l_dur),
        y_move_dots: 2,
        ndots: new.ndots,
        voice: new.voice,
        rsp_ignore: 0,
        accident: 0,
        acc_soft: false,
        courtesy_acc: 0,
        xmove_acc: DFLT_XMOVEACC as u8,
        play_as_cue: false,
        micropitch: 0,
        merged: 0,
        double_dur: 0,
        head_shape: 1, // NORMAL_VIS
        first_mod: NILINK,
        slurred_l: false,
        slurred_r: false,
        in_tuplet: false,
        in_ottava: false,
        small: false,
        temp_flag: 0,
        art_harmonic: 0,
        user_id: 0,
        nh_segment: [0; 6],
        reserved_n: 0,
    };
    if new.rest {
        // GetRestMultivoiceRole: centered, or moved out of the other voice's way.
        let middle = ctx.staff_lines as i16 - 1;
        let half_ln = match role {
            VoiceRole::Single => middle,
            VoiceRole::Lower => middle + REST_MV_OFFSET,
            VoiceRole::Upper => middle - REST_MV_OFFSET,
        };
        note.yd = qd2d(2 * half_ln, &ctx);
        note.y_move_dots = y_move_dots(new.half_ln, role, role == VoiceRole::Lower);
    } else {
        set_pitch(score, sync, &mut note, new.half_ln, new.accident);
    }
    note
}

/// `ArrangeNCAccs`: accidental x offsets for a chord, in order from the main note
/// to the stem end. Each entry is the `yqpit` of a note with an accidental.
fn arrange_accs(accs: &[Option<i8>], stem_down: bool) -> Vec<u8> {
    const HACC_STEP: i16 = 4; // config.hAccStep
    const SEVENTH: i16 = 12; // 6 * QD_SECOND
    let positions: Vec<i16> = accs.iter().flatten().map(|&q| q as i16).collect();
    let close = positions.windows(2).any(|w| (w[0] - w[1]).abs() < SEVENTH);
    let max_step = positions.len() as i16 / 2;
    let even_up = positions.len().is_multiple_of(2) && !stem_down;
    let mid = max_step - even_up as i16;
    let mut so_far = 0;
    accs.iter()
        .map(|acc| {
            let step = if close {
                max_step - (mid - so_far as i16).abs()
            } else {
                0
            };
            so_far += acc.is_some() as i32;
            (DFLT_XMOVEACC + HACC_STEP * step).clamp(0, 31) as u8
        })
        .collect()
}

/// Fix stems, notehead sides and accidental positions for one voice of a sync:
/// `FixSyncForChord` if it has more than one note, else `FixSyncNote`.
pub(crate) fn fix_sync_voice(score: &mut InterpretedScore, sync: Link, voice: i8) {
    fix_sync_voice_as(score, sync, voice, None);
}

/// The same, with stems as for this role instead of the voice's own, if one is given.
pub(super) fn fix_sync_voice_as(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
    role: Option<VoiceRole>,
) {
    let Some(key) = score.get(sync).map(|o| o.header.first_sub_obj) else {
        return;
    };
    let notes = score.notes.get(&key).map_or(&[][..], |v| &v[..]);
    let mut members: Vec<usize> = (0..notes.len())
        .filter(|&i| notes[i].voice == voice && !notes[i].rest)
        .collect();
    let Some(&first) = members.first() else {
        return;
    };
    let staffn = notes[first].header.staffn;
    let ctx = get_context_at(score, sync, staffn);
    let role = role.unwrap_or_else(|| voice_role(score, voice, staffn));
    let Some(notes) = score.notes.get_mut(&key) else {
        return;
    };

    if members.len() == 1 {
        let note = &mut notes[first];
        note.in_chord = false;
        note.other_stem_side = false;
        note.xmove_acc = DFLT_XMOVEACC as u8;
        note.ystem = note_ystem(note, role, &ctx);
        return;
    }

    // NormalStemUpDown. yd increases going down.
    members.sort_by_key(|&i| notes[i].yd);
    let (high, low) = (members[0], members[members.len() - 1]);
    let mid = ctx.staff_height / 2;
    let stem_down = match role {
        VoiceRole::Single => notes[low].yd - mid <= mid - notes[high].yd,
        VoiceRole::Upper => false,
        VoiceRole::Lower => true,
    };

    // GetNCYStem: the stem ends where it would for the note nearest that end. The
    // stem belongs to the note at the other end, the "main note".
    let (near_end, main) = if stem_down { (low, high) } else { (high, low) };
    let ystem = calc_ystem(
        notes[near_end].yd,
        nflags(notes[near_end].header.sub_type),
        stem_down,
        ctx.staff_height,
        ctx.staff_lines as i16,
        stem_len(staff_half_ln(&notes[near_end], &ctx), stem_down, role, &ctx),
        false,
    );
    arrange_chord(notes, members, stem_down, main, ystem, &ctx);
}

/// Stem lengths, notehead sides and accidental positions of a chord. `members` are
/// its notes from the top down.
pub(super) fn arrange_chord(
    notes: &mut [ANote],
    mut members: Vec<usize>,
    stem_down: bool,
    main: usize,
    ystem: Ddist,
    ctx: &Context,
) {
    let first = members[0];
    let xd = members
        .iter()
        .find(|&&i| notes[i].ystem != notes[i].yd)
        .map_or(notes[first].xd, |&i| notes[i].xd);

    // ArrangeChordNotes works from the main note towards the stem end.
    if !stem_down {
        members.reverse();
    }
    let yds: Vec<Ddist> = members.iter().map(|&i| notes[i].yd).collect();
    let accs: Vec<Option<i8>> = members
        .iter()
        .map(|&i| (notes[i].accident != 0).then_some(notes[i].yqpit))
        .collect();
    let sides = arrange_chord_notes(&yds, stem_down, qd2d(2, ctx));
    let acc_x = arrange_accs(&accs, stem_down);
    for (k, &i) in members.iter().enumerate() {
        let note = &mut notes[i];
        note.in_chord = true;
        note.other_stem_side = sides[k];
        note.xmove_acc = acc_x[k];
        note.ystem = if i == main { ystem } else { note.yd };
        note.xd = xd;
    }
}

/// `FixAugDotPos`: put the dots of one voice of a sync where they go.
pub(super) fn fix_dots(score: &mut InterpretedScore, sync: Link, voice: i8) {
    fix_dots_as(score, sync, voice, None);
}

/// The same, as for this role instead of the voice's own, if one is given.
pub(super) fn fix_dots_as(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
    role: Option<VoiceRole>,
) {
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get(&key).into_iter().flatten();
    let ours = notes.filter(|n| n.voice == voice);
    let Some(main) = ours
        .clone()
        .find(|n| n.ystem != n.yd)
        .or(ours.clone().next())
    else {
        return;
    };
    let (staffn, stem_down) = (main.header.staffn, main.ystem > main.yd);
    let ctx = get_context_at(score, sync, staffn);
    let role = role.unwrap_or_else(|| voice_role(score, voice, staffn));
    for n in score.notes.get_mut(&key).into_iter().flatten() {
        if n.voice == voice && !n.rest {
            n.y_move_dots = y_move_dots(staff_half_ln(n, &ctx), role, stem_down);
        }
    }
}

/// `FixSyncInBeamset`: end the stem of one voice of a beamed sync at `ystem`. Unless
/// `stem_down` says so, which of a chord's notes has it depends on where that is.
pub(super) fn set_beamed_ystem(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
    ystem: Ddist,
    stem_down: Option<bool>,
) {
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get(&key).map_or(&[][..], |v| &v[..]);
    let in_voice = |i: &usize| notes[*i].voice == voice;
    let mut members: Vec<usize> = (0..notes.len()).filter(in_voice).collect();
    members.sort_by_key(|&i| notes[i].yd);
    let stemmed = members.iter().find(|&&i| notes[i].ystem != notes[i].yd);
    let Some(&old_main) = stemmed.or(members.first()) else {
        return;
    };
    let stem_down = stem_down.unwrap_or(notes[old_main].yd < ystem);
    let ctx = get_context_at(score, sync, notes[old_main].header.staffn);
    let Some(notes) = score.notes.get_mut(&key) else {
        return;
    };
    if members.len() == 1 {
        notes[old_main].ystem = ystem;
        return;
    }
    let main = if stem_down {
        members[0]
    } else {
        members[members.len() - 1]
    };
    arrange_chord(notes, members, stem_down, main, ystem, &ctx);
}

/// `FixWholeRests`: whole rests are whole-measure rests exactly when their voice
/// has nothing else in the measure.
pub(super) fn fix_whole_rests(score: &mut InterpretedScore, link: Link) {
    let Some(measure) = measure_of(score, link) else {
        return;
    };
    let end = end_meas_search(score, measure);
    let mut in_voice = std::collections::HashMap::<i8, usize>::new();
    let mut keys = Vec::new();
    let mut cur = measure;
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        if matches!(obj.data, ObjData::Sync(_)) {
            let key = obj.header.first_sub_obj;
            let voices: std::collections::HashSet<i8> = score
                .notes
                .get(&key)
                .map_or_else(Default::default, |v| v.iter().map(|n| n.voice).collect());
            for v in voices {
                *in_voice.entry(v).or_default() += 1;
            }
            keys.push(key);
        }
        cur = obj.header.right;
    }
    for key in keys {
        for note in score.notes.get_mut(&key).into_iter().flatten() {
            if !note.rest || !matches!(note.header.sub_type, WHOLEMR_L_DUR | WHOLE_L_DUR) {
                continue;
            }
            let alone = in_voice.get(&note.voice) == Some(&1);
            if !alone && note.header.sub_type == WHOLEMR_L_DUR {
                note.xd = 0; // no longer centered
            }
            note.header.sub_type = if alone { WHOLEMR_L_DUR } else { WHOLE_L_DUR };
        }
    }
}

/// The notes of each sync by their key, and when it begins, in ticks from the beginning
pub(crate) fn times_of(score: &InterpretedScore) -> Vec<(Link, i32)> {
    let mut measure = 0;
    let mut syncs = Vec::new();
    for o in score.walk() {
        match &o.data {
            ObjData::Measure(m) => measure = m.l_time_stamp,
            ObjData::Sync(s) => {
                syncs.push((o.header.first_sub_obj, measure + s.time_stamp as i32));
            }
            _ => {}
        }
    }
    syncs
}

/// Give notes the colours of their graphs, by when they start, their staff and MIDI number.
pub(super) fn set_segments(
    score: &mut InterpretedScore,
    segments: &std::collections::HashMap<(i32, i8, u8), [u8; 6]>,
) {
    for (key, time) in times_of(score) {
        for n in score.notes.get_mut(&key).into_iter().flatten() {
            if let Some(s) = segments.get(&(time, n.header.staffn, n.note_num)) {
                n.nh_segment = *s;
            }
        }
    }
}
