//! Transposing and respelling notes and chord symbols, redundant accidentals, and notes out
//! of an instrument's range.
//!
//! Port of `Transpose`, `DTranspose`, `Respell`, `DelRedundantAccs`, `AddRedundantAccs` and
//! `CheckRange`, and the routines of Utilities/PitchUtils.cp they use.
//!
//! OG works out the pitch of a note from accidentals in its own measure, so a note that gets
//! its accidental through a tie from the measure before can be misspelled, or get the wrong
//! MIDI number. Here the note's own MIDI number decides.

use super::notes::{fix_dots, fix_sync_voice_as, ottava_offset, set_beamed_ystem};
use super::spans::{self, main_note, members, role_for_moved, slant_beam};
use super::{grace, signs, EditError, NoteRef};
use crate::accidentals::{
    acc_before, del_note_fix_accs, effective_acc, ins_note_fix_accs, keep_after_tied,
};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{AC_DBLFLAT, AC_DBLSHARP, AC_FLAT, AC_NATURAL, AC_SHARP};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, HeadShape};
use crate::objects::VoiceRole;
use crate::pitch_utils::{pitch_to_midi, qd2half_ln};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The highest MIDI note number, `MAX_NOTENUM`.
const MAX_NOTENUM: i16 = 127;

/// How to change pitches. Down is negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// `Transpose`: by an interval, given in steps and in semitones, and octaves.
    Chromatic {
        octaves: i16,
        steps: i16,
        semitones: i16,
    },
    /// `DTranspose`: by steps within the key.
    Diatonic { octaves: i16, steps: i16 },
    /// `Respell`: the same pitches another way.
    Respell,
    /// To another octave on the staff, with the same pitch: for octave signs.
    Place { up: i16 },
}

/// What could only be spelled in a simpler way than asked: triple sharps and flats.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Simplified {
    pub notes: usize,
    pub chord_symbols: usize,
}

/// A letter from C = 0 to B = 6, and its accidental.
type Spelling = (i16, i16);

/// `Pitch2PC`.
fn pitch_class((letter, acc): Spelling) -> i16 {
    (pitch_to_midi(letter, 0) + acc - AC_NATURAL as i16).rem_euclid(12)
}

/// `PCDiff`: semitones from one letter to another.
fn letter_distance(from: i16, to: i16, up: bool) -> i16 {
    let natural = AC_NATURAL as i16;
    let diff = pitch_class((to, natural)) - pitch_class((from, natural));
    match diff {
        d if d < 0 && up => d + 12,
        d if d > 0 && !up => d - 12,
        d => d,
    }
}

/// `GetTranspSpell`: the new spelling, how many half-lines up it is, and whether it was
/// simplified.
fn transposed((letter, acc): Spelling, steps: i16, semitones: i16) -> (Spelling, i16, bool) {
    let mut new = (letter + steps).rem_euclid(7);
    let acc_for = |new: i16| {
        let there = letter_distance(letter, new.rem_euclid(7), steps > 0);
        acc + semitones - there
    };
    let mut new_acc = acc_for(new);
    let ok = |acc: i16| (AC_DBLFLAT as i16..=AC_DBLSHARP as i16).contains(&acc);
    let simplified = !ok(new_acc);
    if simplified {
        new += if new_acc < 1 { -1 } else { 1 };
        new_acc = acc_for(new);
    }
    let mut up = new - letter;
    if up > 0 && steps < 0 {
        up -= 7;
    }
    if up < 0 && steps > 0 {
        up += 7;
    }
    if up == 0 && !simplified {
        up = 7 * steps.signum();
    }
    ((new.rem_euclid(7), new_acc), up, simplified)
}

/// `GetRespell`: another spelling, with a sharp if it can be, and how many half-lines up it
/// is.
fn respelled((letter, acc): Spelling) -> Option<(Spelling, i16)> {
    const SHARPS: [Spelling; 12] = {
        let (n, s) = (0, AC_SHARP as i16);
        [
            (0, n),
            (0, s),
            (1, n),
            (1, s),
            (2, n),
            (3, n),
            (3, s),
            (4, n),
            (4, s),
            (5, n),
            (5, s),
            (6, n),
        ]
    };
    const FLATS: [Spelling; 12] = {
        let (n, f) = (0, AC_FLAT as i16);
        [
            (0, n),
            (1, f),
            (1, n),
            (2, f),
            (2, n),
            (3, n),
            (4, f),
            (4, n),
            (5, f),
            (5, n),
            (6, f),
            (6, n),
        ]
    };
    let class = pitch_class((letter, acc)) as usize;
    let new = [SHARPS[class], FLATS[class]];
    let new = new.into_iter().find(|&s| s != (letter, acc))?;
    let up = match new.0 - letter {
        d if d >= 5 => d - 7,
        d if d <= -5 => d + 7,
        d => d,
    };
    (up != 0).then_some((new, up))
}

/// The letter of a note, from C = 0.
fn letter_of(note: &ANote) -> i16 {
    (-qd2half_ln(note.yqpit)).rem_euclid(7)
}

fn notes_at(score: &InterpretedScore, link: Link) -> Option<&Vec<ANote>> {
    let key = grace::key_of(score, link);
    if grace::is_grace(score, link) {
        score.grnotes.get(&key)
    } else {
        score.notes.get(&key)
    }
}

fn note_mut(score: &mut InterpretedScore, at: NoteRef) -> Option<&mut ANote> {
    let key = grace::key_of(score, at.sync);
    let all = if grace::is_grace(score, at.sync) {
        score.grnotes.get_mut(&key)
    } else {
        score.notes.get_mut(&key)
    };
    all?.get_mut(at.index)
}

fn note(score: &InterpretedScore, at: NoteRef) -> Option<&ANote> {
    notes_at(score, at.sync)?.get(at.index)
}

/// The notes among these, by sync and in the order of the score.
fn in_order(score: &InterpretedScore, notes: &[NoteRef]) -> Vec<NoteRef> {
    let mut by_sync = BTreeMap::<Link, BTreeSet<usize>>::new();
    for at in notes {
        if note(score, *at).is_some_and(|n| !n.rest) {
            by_sync.entry(at.sync).or_default().insert(at.index);
        }
    }
    let syncs = score.walk().filter_map(|o| {
        let indices = by_sync.get(&o.index)?;
        Some(indices.iter().map(move |&index| NoteRef {
            sync: o.index,
            index,
        }))
    });
    syncs.flatten().collect()
}

/// `EffectiveAcc`, also for notes that are tied to one in the measure before.
pub(crate) fn sounding_acc(score: &InterpretedScore, at: NoteRef) -> u8 {
    let Some(n) = note(score, at) else {
        return AC_NATURAL;
    };
    let mut usual = effective_acc(score, at.sync, n);
    if n.accident == 0 {
        // A unison in another voice can have the accidental for both.
        let same = |o: &&ANote| {
            let place = o.header.staffn == n.header.staffn && o.yqpit == n.yqpit;
            place && !o.rest && o.accident != 0 && o.note_num == n.note_num
        };
        let other = notes_at(score, at.sync).and_then(|all| all.iter().find(same));
        usual = other.map_or(usual, |o| o.accident);
    }
    if !n.tied_l || n.accident != 0 {
        return usual;
    }
    let octave = ottava_offset(score, at.sync, n.header.staffn);
    let pitch = |acc| pitch_to_midi(octave - qd2half_ln(n.yqpit), acc);
    let mut all = AC_DBLFLAT..=AC_DBLSHARP;
    all.find(|&a| pitch(a) == n.note_num as i16)
        .unwrap_or(usual)
}

fn is_slash(note: &ANote) -> bool {
    note.head_shape == HeadShape::SlashShape as u8
}

/// Transpose or respell notes, grace notes and chord symbols. With `slashes`, also notes that
/// look like chord slashes.
pub fn change_pitches(
    score: &mut InterpretedScore,
    notes: &[NoteRef],
    chord_symbols: &[Link],
    change: Change,
    slashes: bool,
) -> Result<Simplified, EditError> {
    let mut notes = in_order(score, notes);
    notes.retain(|&at| {
        slashes || change == Change::Respell || !note(score, at).is_some_and(is_slash)
    });
    if let Change::Chromatic {
        octaves,
        steps,
        semitones,
    } = change
    {
        let is_double_sharp =
            |&at: &NoteRef| note(score, at).is_some_and(|n| n.accident == AC_DBLSHARP);
        if steps == 0 && semitones == 1 && notes.iter().any(is_double_sharp) {
            return Err(EditError::CantSharpen);
        }
        let by = semitones + 12 * octaves;
        let fits = |&at: &NoteRef| {
            let now = note(score, at).map_or(60, |n| n.note_num as i16);
            (1..=MAX_NOTENUM).contains(&(now + by))
        };
        if !notes.iter().all(fits) {
            return Err(EditError::PitchRange);
        }
    }

    let mut simplified = Simplified::default();
    let is_bare = |at: &&NoteRef| note(score, **at).is_some_and(|n| n.accident == 0);
    let bare: HashSet<NoteRef> = notes.iter().filter(is_bare).copied().collect();
    let stems = Stems::before(score, &notes);
    // What each note sounds like now. Changing one never changes how those after it sound.
    let accs: Vec<u8> = notes.iter().map(|&at| sounding_acc(score, at)).collect();
    let all: Vec<(NoteRef, u8)> = notes.iter().copied().zip(accs).collect();
    for chord in all.chunk_by(|a, b| a.0.sync == b.0.sync) {
        // All leave their places before any takes a new one, which could be where another
        // was. OG does this note by note, which can change how later notes sound.
        for &(at, _) in chord {
            if let Some(n) = note(score, at).filter(|n| moves(n, change)) {
                let (staffn, pos, acc) = (n.header.staffn, qd2half_ln(n.yqpit), n.accident);
                del_note_fix_accs(score, at.sync, staffn, pos, acc);
            }
        }
        for &(at, acc) in chord {
            if !change_note(score, at, acc, change)? {
                simplified.notes += 1;
            }
        }
    }
    // For octave signs, only what was put there just now
    let new_only = matches!(change, Change::Place { .. });
    notes.retain(|at| !new_only || bare.contains(at));
    remove_accidentals(score, &notes, true);
    stems.fix(score);

    for &link in chord_symbols {
        let key = grace::key_of(score, link);
        let Some(text) = score.graphic_strings.get(&key) else {
            continue;
        };
        let (text, ok) = change_chord_symbol(text, change);
        simplified.chord_symbols += !ok as usize;
        super::texts::set_text(score, link, &text)?;
    }
    Ok(simplified)
}

/// Whether a note is one that goes to another place. Only notes with accidentals are respelled.
fn moves(note: &ANote, change: Change) -> bool {
    let spelling = (letter_of(note), note.accident as i16);
    let written = note.accident != 0 && note.accident != AC_NATURAL;
    change != Change::Respell || written && respelled(spelling).is_some()
}

/// `TranspNote`, `DTranspNote` or `RespellNote`. Returns whether it could be spelled as asked.
fn change_note(
    score: &mut InterpretedScore,
    at: NoteRef,
    acc: u8,
    change: Change,
) -> Result<bool, EditError> {
    let Some(old) = note(score, at).cloned() else {
        return Ok(true);
    };
    let (staffn, pos) = (old.header.staffn, qd2half_ln(old.yqpit));
    // Drums aren't in a key. But they can be moved to where others are.
    let is_drum = crate::drums::is_kit(score, at.sync, staffn);
    if is_drum && matches!(change, Change::Chromatic { .. } | Change::Respell) {
        return Ok(true);
    }
    let spelling = (letter_of(&old), acc as i16);
    let mut spelled = true;
    let (up, new_acc) = match change {
        Change::Chromatic {
            octaves,
            steps,
            semitones,
        } => {
            let (new, up, simplified) = transposed(spelling, steps, semitones);
            spelled = !simplified;
            (up + 7 * octaves, new.1 as u8)
        }
        Change::Diatonic { octaves, steps } => (steps + 7 * octaves, old.accident),
        Change::Place { up } => (up, old.accident),
        Change::Respell => {
            let Some((new, up)) = respelled(spelling).filter(|_| moves(&old, change)) else {
                return Ok(true);
            };
            // A natural too, in case a note before has an accidental there.
            let acc = if new.1 == 0 { AC_NATURAL as i16 } else { new.1 };
            (up, acc as u8)
        }
    };

    let ctx = get_context_at(score, at.sync, staffn);
    let new_pos = pos - up;
    let mut new_acc = new_acc;
    let mut shown = matches!(change, Change::Chromatic { .. });
    if matches!(change, Change::Place { .. }) && old.accident == 0 && !old.tied_l {
        // Another accidental would apply there.
        if acc_before(score, at.sync, staffn, new_pos) != acc {
            (new_acc, shown) = (acc, true);
        }
    }
    let note_num = match change {
        Change::Chromatic {
            octaves, semitones, ..
        } => old.note_num as i16 + semitones + 12 * octaves,
        Change::Respell | Change::Place { .. } => old.note_num as i16,
        Change::Diatonic { .. } => {
            let tied = old.tied_l && old.accident == 0;
            let from = tied.then(|| tied_from(score, at, 2 * new_pos)).flatten();
            from.map_or_else(
                || {
                    let now = match new_acc {
                        0 => acc_before(score, at.sync, staffn, new_pos),
                        acc => acc,
                    };
                    old.note_num as i16 + pitch_to_midi(-new_pos, now) - pitch_to_midi(-pos, acc)
                },
                |n| n as i16,
            )
        }
    };
    if !(1..=MAX_NOTENUM).contains(&note_num) {
        return Err(EditError::PitchRange);
    }
    let yqpit = i8::try_from(2 * new_pos).map_err(|_| EditError::PitchRange)?;
    // halfLn2d
    let spaces = 2 * (ctx.staff_lines as i32 - 1).max(1);
    let moved = (up as i32 * ctx.staff_height as i32 / spaces) as Ddist;
    if let Some(n) = note_mut(score, at) {
        n.yqpit = yqpit;
        n.yd -= moved;
        n.ystem -= moved;
        n.note_num = note_num as u8;
        if n.accident == 0 && shown {
            n.acc_soft = true;
        }
        n.accident = new_acc;
    }
    if old.first_mod != NILINK && !grace::is_grace(score, at.sync) {
        // `config.moveModNRs` is on in Nightingale 5.6.
        signs::move_mods(score, old.first_mod, -up);
    }
    ins_note_fix_accs(score, at.sync, staffn, new_pos, new_acc);
    if is_drum {
        crate::drums::settle(score, &[at]);
    }
    Ok(spelled)
}

/// The MIDI number of the note at `yqpit` that this one is tied to, if there is one.
fn tied_from(score: &InterpretedScore, at: NoteRef, yqpit: i16) -> Option<u8> {
    let voice = note(score, at)?.voice;
    let mut cur = score.get(at.sync)?.header.left;
    loop {
        let obj = score.get(cur)?;
        let notes = spans::voice_notes(score, cur, voice);
        if !notes.is_empty() {
            let mut tied = notes.iter().filter(|n| n.tied_r && !n.rest);
            return tied.find(|n| n.yqpit as i16 == yqpit).map(|n| n.note_num);
        }
        cur = obj.header.left;
    }
}

/// `TranspChordSym`, `DTranspChordSym` or `RespellChordSym`: change the pitches that a chord
/// symbol names with the letters A to G.
fn change_chord_symbol(text: &str, change: Change) -> (String, bool) {
    /// `SonataAcc`, read as Mac Roman.
    const ACCS: [char; 5] = ['\u{222b}', 'b', 'n', '#', '\u{2039}'];
    let natural = AC_NATURAL as i16;
    if matches!(change, Change::Place { .. }) {
        return (text.to_owned(), true);
    }
    let mut new = String::new();
    let mut spelled = true;
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if !('A'..='G').contains(&c) {
            new.push(c);
            continue;
        }
        let letter = (c as i16 - 'C' as i16).rem_euclid(7);
        let name = |letter: i16| (b'A' + (letter + 2).rem_euclid(7) as u8) as char;
        if let Change::Diatonic { steps, .. } = change {
            new.push(name(letter + steps));
            continue;
        }
        let found = rest.peek().and_then(|c| ACCS.iter().position(|a| a == c));
        if found.is_some() {
            rest.next();
        }
        let acc = found.map_or(natural, |i| i as i16 + 1);
        let (to, acc) = match change {
            Change::Chromatic {
                steps, semitones, ..
            } => {
                let (to, _, simplified) = transposed((letter, acc), steps, semitones);
                spelled &= !simplified;
                to
            }
            // OG gives up on the whole symbol if any letter has no accidental.
            _ if acc == natural => (letter, natural),
            _ => respelled((letter, acc)).map_or((letter, acc), |r| r.0),
        };
        new.push(name(to));
        if acc != natural && acc != 0 {
            new.push(ACCS[acc as usize - 1]);
        }
    }
    (new, spelled)
}

/// How the stems of notes were before their pitches changed.
struct Stems {
    /// Of each voice of each sync, and the direction to keep, if any.
    voices: Vec<(Link, i8, Option<VoiceRole>)>,
    beams: Vec<Beam>,
}

struct Beam {
    link: Link,
    role: Option<VoiceRole>,
    /// Where its stems end, for a beam that is moved as it is.
    ends: Option<Vec<(Link, Ddist, Ddist)>>,
    voice: i8,
}

impl Stems {
    fn before(score: &InterpretedScore, notes: &[NoteRef]) -> Self {
        let mut voices: Vec<(Link, i8, Option<VoiceRole>)> = Vec::new();
        for &at in notes {
            let Some(n) = note(score, at) else { continue };
            let voice = n.voice;
            if voices
                .iter()
                .rev()
                .take(16)
                .any(|v| (v.0, v.1) == (at.sync, voice))
            {
                continue;
            }
            // Chord slashes have no stems, and don't get any.
            let mut ours = notes_at(score, at.sync).into_iter().flatten();
            let ours = ours.by_ref().filter(|n| n.voice == voice);
            let stemless = |n: &ANote| is_slash(n) && n.ystem == n.yd;
            if ours.into_iter().all(stemless) {
                continue;
            }
            let shared = !n.beamed && is_shared(score, at.sync, n.header.staffn, voice);
            let role = main_note(score, at.sync, voice)
                .filter(|_| shared)
                .map(|n| {
                    if n.ystem > n.yd {
                        VoiceRole::Lower
                    } else {
                        VoiceRole::Upper
                    }
                });
            voices.push((at.sync, voice, role));
        }
        let changed: HashSet<(Link, i8)> = voices.iter().map(|v| (v.0, v.1)).collect();
        let mut beams = Vec::new();
        for obj in score.walk() {
            let ObjData::BeamSet(b) = &obj.data else {
                continue;
            };
            let subs = score.notebeams.get(&obj.header.first_sub_obj);
            let syncs = subs.into_iter().flatten().map(|s| s.bp_sync);
            let syncs: Vec<Link> = syncs.collect();
            if !syncs.iter().any(|&s| changed.contains(&(s, b.voice))) {
                continue;
            }
            let as_it_is = b.grace != 0;
            let ends = syncs.iter().filter_map(|&s| {
                let notes = notes_at(score, s)?.iter().filter(|n| n.voice == b.voice);
                let main = notes.clone().find(|n| n.ystem != n.yd);
                main.or(notes.clone().next()).map(|n| (s, n.yd, n.ystem))
            });
            beams.push(Beam {
                link: obj.index,
                role: role_for_moved(score, obj.index),
                ends: as_it_is.then(|| ends.collect()),
                voice: b.voice,
            });
        }
        Stems { voices, beams }
    }

    /// `FixVoiceForPitchChange` and `FixBeamsInVoice`. The beams don't have to be made again
    /// for this. Beams of grace notes are moved as they are.
    fn fix(self, score: &mut InterpretedScore) {
        for (sync, voice, role) in self.voices {
            if grace::is_grace(score, sync) {
                grace::fix_grace_voice(score, sync, voice);
            } else {
                fix_sync_voice_as(score, sync, voice, role);
                fix_dots(score, sync, voice);
            }
        }
        for beam in self.beams {
            let Some(ends) = beam.ends else {
                debug_assert!(!members(score, beam.link).is_empty());
                slant_beam(score, beam.link, beam.role);
                continue;
            };
            let main_yd = |score: &InterpretedScore, sync: Link| {
                let mut notes = notes_at(score, sync).into_iter().flatten();
                let mut ours: Vec<&ANote> = Vec::new();
                ours.extend(notes.by_ref().filter(|n| n.voice == beam.voice));
                let main = ours.iter().find(|n| n.ystem != n.yd).or(ours.first());
                main.map(|n| n.yd as i32)
            };
            let moved = ends
                .iter()
                .filter_map(|&(s, yd, _)| Some(main_yd(score, s)? - yd as i32));
            let moved = moved.sum::<i32>() / ends.len().max(1) as i32;
            for (sync, _, ystem) in ends {
                let ystem = (ystem as i32 + moved) as Ddist;
                if grace::is_grace(score, sync) {
                    grace::arrange(score, sync, beam.voice, ystem);
                } else {
                    set_beamed_ystem(score, sync, beam.voice, ystem, None);
                }
            }
        }
    }
}

/// `IsNeighborhoodMultiVoice`, for a note that isn't beamed: whether there is another voice
/// on its staff in this sync, the ones next to it on the staff, or the ones next to it in its
/// voice.
fn is_shared(score: &InterpretedScore, sync: Link, staffn: i8, voice: i8) -> bool {
    let voices = |link: Link| -> Vec<(i8, i8)> {
        let is_sync = matches!(score.get(link).map(|o| &o.data), Some(ObjData::Sync(_)));
        let notes = notes_at(score, link).filter(|_| is_sync);
        let notes = notes.into_iter().flatten();
        notes.map(|n| (n.voice, n.header.staffn)).collect()
    };
    let shared = |all: &[(i8, i8)]| {
        let mut here = all.iter().filter(|v| v.1 == staffn).map(|v| v.0);
        let first = here.next();
        here.any(|v| Some(v) != first)
    };
    if shared(&voices(sync)) {
        return true;
    }
    [true, false].into_iter().any(|to_right| {
        let (mut on_staff, mut in_voice) = (false, false);
        let mut cur = sync;
        while let Some(header) = score.get(cur).map(|o| &o.header) {
            cur = if to_right { header.right } else { header.left };
            let all = voices(cur);
            let next_on_staff = !on_staff && all.iter().any(|v| v.1 == staffn);
            let next_in_voice = !in_voice && all.iter().any(|v| v.0 == voice);
            if (next_on_staff || next_in_voice) && shared(&all) {
                return true;
            }
            on_staff |= next_on_staff;
            in_voice |= next_in_voice;
            if on_staff && in_voice {
                break;
            }
        }
        false
    })
}

/// `ArrangeSyncAccs`, for the voices of these notes.
fn arrange_accidentals(score: &mut InterpretedScore, notes: &[NoteRef]) {
    let mut done = HashSet::new();
    for &at in notes {
        let Some(n) = note(score, at) else { continue };
        let voice = n.voice;
        if !done.insert((at.sync, voice)) {
            continue;
        }
        let mut ours = notes_at(score, at.sync).into_iter().flatten();
        let mut ours: Vec<&ANote> = ours.by_ref().filter(|n| n.voice == voice).collect();
        ours.sort_by_key(|n| n.ystem == n.yd);
        let Some(ystem) = ours.first().map(|n| n.ystem) else {
            continue;
        };
        if grace::is_grace(score, at.sync) {
            grace::arrange(score, at.sync, voice, ystem);
        } else {
            set_beamed_ystem(score, at.sync, voice, ystem, None);
        }
    }
}

/// `DelRedundantAccs`: take away accidentals that say what is so without them, or with
/// `only_soft` those of them that the program put there. Returns whether there were any.
pub fn delete_redundant(score: &mut InterpretedScore, notes: &[NoteRef], only_soft: bool) -> bool {
    let notes = in_order(score, notes);
    let changed = remove_accidentals(score, &notes, only_soft);
    arrange_accidentals(score, &changed);
    !changed.is_empty()
}

fn remove_accidentals(
    score: &mut InterpretedScore,
    notes: &[NoteRef],
    only_soft: bool,
) -> Vec<NoteRef> {
    let mut changed = Vec::new();
    for &at in notes {
        let Some(n) = note(score, at) else { continue };
        if n.accident == 0 || only_soft && !n.acc_soft {
            continue;
        }
        let (staffn, pos, acc) = (n.header.staffn, qd2half_ln(n.yqpit), n.accident);
        let (num, tied) = (n.note_num, n.tied_l);
        let same = tied && tied_from(score, at, n.yqpit as i16) == Some(num);
        if same {
            // Notes after it need the accidental now. OG leaves them without.
            del_note_fix_accs(score, at.sync, staffn, pos, acc);
        } else if acc != acc_before(score, at.sync, staffn, pos) {
            continue;
        }
        if let Some(n) = note_mut(score, at) {
            n.accident = 0;
        }
        changed.push(at);
    }
    changed
}

/// `AddRedundantAccs`: show the accidental of every note, with `naturals` also those.
/// Returns whether any was added.
pub fn add_redundant(score: &mut InterpretedScore, notes: &[NoteRef], naturals: bool) -> bool {
    let notes = in_order(score, notes);
    let mut changed = Vec::new();
    let accs: Vec<u8> = notes.iter().map(|&at| sounding_acc(score, at)).collect();
    for (at, acc) in notes.into_iter().zip(accs) {
        if note(score, at).is_none_or(|n| n.accident != 0) || acc == AC_NATURAL && !naturals {
            continue;
        }
        let Some(n) = note_mut(score, at) else {
            continue;
        };
        n.accident = acc;
        let (staffn, pos) = (n.header.staffn, qd2half_ln(n.yqpit));
        let before = acc_before(score, at.sync, staffn, pos);
        if acc != before {
            // It had this by a tie.
            keep_after_tied(score, at.sync, staffn, pos, before);
        }
        changed.push(at);
    }
    arrange_accidentals(score, &changed);
    !changed.is_empty()
}

/// `CheckRange`: the notes that are too high or low for the instrument of their part.
pub fn out_of_range(score: &InterpretedScore) -> Vec<NoteRef> {
    /// `transposed` in the bit field at 268 of the score header
    const TRANSPOSED: (usize, u8) = (268, 0x04);
    let raw = score.score_header_raw.as_deref().unwrap_or(&[]);
    let transposed = raw.get(TRANSPOSED.0).is_some_and(|b| b & TRANSPOSED.1 != 0);
    let mut found = Vec::new();
    for obj in score.walk() {
        let ObjData::Sync(_) = obj.data else { continue };
        let notes = score.notes.get(&obj.header.first_sub_obj);
        for (index, n) in notes.into_iter().flatten().enumerate() {
            let staffn = n.header.staffn;
            let mut parts = score.part_infos.iter();
            let part = parts.find(|p| (p.first_staff..=p.last_staff).contains(&staffn));
            let Some(part) = part.filter(|_| !n.rest) else {
                continue;
            };
            let mut written = n.note_num as i16;
            if !transposed {
                written -= part.transpose as i16;
            }
            if !(part.lo_key_num..=part.hi_key_num).contains(&written) {
                found.push(NoteRef {
                    sync: obj.index,
                    index,
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: i16 = AC_NATURAL as i16;
    const S: i16 = AC_SHARP as i16;
    const F: i16 = AC_FLAT as i16;

    #[test]
    fn intervals_are_spelled_by_their_steps() {
        // C up a major third, and down
        assert_eq!(transposed((0, N), 2, 4), ((2, N), 2, false));
        assert_eq!(transposed((0, N), -2, -4), ((5, F), -2, false));
        // F# up a perfect fourth, Bb down a minor second
        assert_eq!(transposed((3, S), 3, 5), ((6, N), 3, false));
        assert_eq!(transposed((6, F), -1, -1), ((5, N), -1, false));
        // An augmented unison
        assert_eq!(transposed((4, N), 0, 1), ((4, S), 0, false));
        // B## up an augmented second would need a triple sharp and more.
        let ((letter, acc), _, simplified) = transposed((6, S + 1), 1, 3);
        assert!(simplified && letter == 1 && (1..=5).contains(&acc));
    }

    #[test]
    fn sharps_become_flats_and_back() {
        assert_eq!(respelled((0, S)), Some(((1, F), 1)));
        assert_eq!(respelled((1, F)), Some(((0, S), -1)));
        assert_eq!(respelled((6, S)), Some(((0, 0), 1)));
        assert_eq!(respelled((0, F)), Some(((6, 0), -1)));
    }

    #[test]
    fn chord_symbols_change_with_the_notes() {
        let up = |octaves, steps, semitones| Change::Chromatic {
            octaves,
            steps,
            semitones,
        };
        let new = |text, change| change_chord_symbol(text, change).0;
        assert_eq!(new("Bbm7/F", up(0, 1, 2)), "Cm7/G");
        assert_eq!(new("C", up(1, 1, 1)), "Db");
        assert_eq!(new("F#7", up(0, -2, -3)), "D#7");
        assert_eq!(
            new(
                "Am/C",
                Change::Diatonic {
                    octaves: 0,
                    steps: -1
                }
            ),
            "Gm/B"
        );
        assert_eq!(new("C#m/G#", Change::Respell), "Dbm/Ab");
        assert_eq!(new("Bb/C", Change::Respell), "A#/C");
    }
}
