//! Notes that signs stand for: trills, mordents, turns, tremolos and arpeggios. OG plays only the
//! notes that are written.

use super::glide::Glide;
use super::performance::{has_pitches, PlayedNote, QUARTER};
use super::swell::Swell;
use crate::basic_types::Link;
use crate::context::get_context_at;
use crate::defs::QTR_L_DUR;
use crate::edit::transpose_key::sharps_of;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, ArpeggioType, GraphicType};
use crate::ornaments::{
    mordent_waves, trill_accidental, MOD_INV_MORDENT, MOD_INV_TURN, MOD_LONG_INVMORDENT,
    MOD_MORDENT, MOD_TREMOLO1, MOD_TREMOLO6, MOD_TRILL,
};
use crate::time_stamps::calc_note_l_dur;
use crate::tremolo_pairs;
use std::collections::HashMap;

const MOD_TURN: u8 = 19;
/// The notes of the longest mordents, down and up. Each wave after the first has two.
const DOWN: [i8; 38] = back_and_forth(-1);
const UP: [i8; 38] = back_and_forth(1);

const fn back_and_forth(step: i8) -> [i8; 38] {
    let mut all = [0; 38];
    let mut i = 1;
    while i < all.len() {
        all[i] = step;
        i += 2;
    }
    all
}

/// How long the notes of an ornament are, in milliseconds, unless there is no time for that
const NOTE: f64 = 80.0;
/// From one note of an arpeggio to the next
const ARPEGGIO: f64 = 40.0;
/// Tremolos are no faster than 32nds: more slashes than that say only that it is fast.
const FASTEST: i64 = QUARTER / 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ornament {
    Trill,
    /// Steps up and down of notes before the main one
    Figure(&'static [i8]),
    /// The same note again and again, this many ticks apart
    Tremolo(i64),
}

impl Ornament {
    /// `chord` are the codes of modifiers in a note's chord, and `own` those of the note. `waves`
    /// is how long a mordent is.
    fn of(l_dur: i8, own: &[u8], chord: &[u8], waves: i8) -> Option<Self> {
        let notes = (2 * (waves as usize).max(2) - 2).min(UP.len());
        let slashes = chord
            .iter()
            .find(|c| (MOD_TREMOLO1..=MOD_TREMOLO6).contains(c));
        if let Some(code) = slashes {
            let slashes = code - MOD_TREMOLO1 + 1;
            let flags = (l_dur - QTR_L_DUR).max(0) as u8;
            let apart = QUARTER >> (slashes + flags).min(10);
            return Some(Self::Tremolo(apart.max(FASTEST)));
        }
        own.iter().find_map(|code| match *code {
            MOD_TRILL => Some(Self::Trill),
            MOD_MORDENT => Some(Self::Figure(&DOWN[..notes])),
            MOD_INV_MORDENT | MOD_LONG_INVMORDENT => Some(Self::Figure(&UP[..notes])),
            MOD_TURN => Some(Self::Figure(&[1, 0, -1])),
            MOD_INV_TURN => Some(Self::Figure(&[-1, 0, 1])),
            _ => None,
        })
    }

    /// The notes to play for one that is `ticks` long. `next` are the notes above and below it, in
    /// semitones from it.
    fn play(self, note: PlayedNote, ticks: i64, next: (i8, i8)) -> Vec<PlayedNote> {
        let length = note.end - note.start;
        // The notes of a trill or tremolo follow a hairpin on any instrument.
        let velocity = |start: f64| match note.swell.is_none() {
            true => note.velocity,
            false => note.swell.at((start - note.start) / length).round() as u8,
        };
        let is_long = |start: f64, end: f64| end - start > length / 2.0;
        let at = |step: i8, start: f64, end: f64| PlayedNote {
            velocity: velocity(start),
            // Only the main note of a mordent or turn is long enough to have its own.
            swell: match is_long(start, end) {
                true => note.swell,
                false => Swell::default(),
            },
            key: match step {
                1 => note.key.saturating_add_signed(next.0).min(127),
                -1 => note.key.saturating_add_signed(-next.1),
                _ => note.key,
            },
            start,
            end,
            // A wavy line after a trill's sign is part of that, and no vibrato.
            glide: Glide::default(),
            ..note
        };
        match self {
            Self::Trill => {
                // It ends on the main note.
                let count = ((length / NOTE) as usize).max(4) / 2 * 2 - 1;
                let each = length / count as f64;
                let time = |i: usize| note.start + i as f64 * each;
                let all = (0..count).map(|i| at((i % 2) as i8, time(i), time(i + 1)));
                all.collect()
            }
            Self::Figure(steps) => {
                let each = NOTE.min(length / (steps.len() + 1) as f64);
                let time = |i: usize| note.start + i as f64 * each;
                let all = steps.iter().enumerate();
                let mut all: Vec<_> = all.map(|(i, s)| at(*s, time(i), time(i + 1))).collect();
                all.push(at(0, time(steps.len()), note.end));
                all
            }
            Self::Tremolo(apart) => {
                // The note ends a little before the next one, but these keep the beat.
                let count = (ticks + apart - 1) / apart.max(1);
                let each = length * apart as f64 / ticks.max(1) as f64;
                let time = |i: i64| note.start + each * i as f64;
                let all = (0..count.max(1)).map(|i| at(0, time(i), time(i + 1).min(note.end)));
                all.collect()
            }
        }
    }
}

/// The signs of a score that aren't modifiers
#[derive(Debug, Default)]
pub struct Ornaments {
    are_played: bool,
    /// Chords with an arpeggio sign, by their syncs and voices. The kind that says not to isn't here.
    arpeggios: HashMap<(Link, i8), ArpeggioType>,
}

impl Ornaments {
    pub fn of(score: &InterpretedScore) -> Self {
        if !crate::prefs::with(|p| p.expression) {
            return Self::default();
        }
        let all = score.walk().filter_map(|o| match &o.data {
            ObjData::Graphic(g) if g.graphic_type == GraphicType::GrArpeggio as i8 => {
                let kind = ArpeggioType::of(g.info2);
                (kind != ArpeggioType::NonArp).then_some(((g.first_obj, g.voice), kind))
            }
            _ => None,
        });
        Self {
            are_played: true,
            arpeggios: all.collect(),
        }
    }

    /// Codes of the modifiers of a note
    fn codes(score: &InterpretedScore, note: &ANote) -> Vec<u8> {
        let mods = score.modnrs.get(&note.first_mod);
        let mods = mods.filter(|_| note.first_mod != 0).into_iter().flatten();
        mods.map(|m| m.mod_code).collect()
    }

    /// What to play for the notes of a sync, which go with how many ticks they are long
    pub fn play(
        &self,
        score: &InterpretedScore,
        sync: Link,
        notes: Vec<(&ANote, i64, PlayedNote)>,
    ) -> Vec<PlayedNote> {
        if !self.are_played {
            return notes.into_iter().map(|n| n.2).collect();
        }
        let codes: Vec<_> = notes.iter().map(|n| Self::codes(score, n.0)).collect();
        let mut result = Vec::new();
        for (i, &(note, ticks, mut played)) in notes.iter().enumerate() {
            let chord = notes.iter().zip(&codes);
            let chord = chord.filter(|(n, _)| n.0.voice == note.voice);
            if let Some(kind) = self.arpeggios.get(&(sync, note.voice)) {
                let is_before = |key: u8| match kind {
                    ArpeggioType::Down => key > played.key,
                    _ => key < played.key,
                };
                let below = chord.clone().filter(|(n, _)| is_before(n.2.key)).count();
                let count = chord.clone().count().max(1);
                let apart = ARPEGGIO.min((played.end - played.start) / (2 * count) as f64);
                played.start += below as f64 * apart;
            }
            if let Some(pair) = tremolo_pairs::of_note(score, sync, note) {
                let apart = (QUARTER >> pair.strokes).max(FASTEST);
                // Most notes end a little before the next one, and `ticks` is until then.
                let each = (played.end - played.start) * apart as f64 / ticks.max(1) as f64;
                let count = 2 * (calc_note_l_dur(score, note, sync) as i64 / apart).max(1);
                result.extend(alternating(played, each, count, sync == pair.second));
                continue;
            }
            let chord: Vec<u8> = chord.flat_map(|(_, c)| c).copied().collect();
            let mods = score.modnrs.get(&note.first_mod).into_iter().flatten();
            let waves = mods.clone().find_map(|m| mordent_waves(m.mod_code, m.data));
            let kind = note.header.sub_type;
            let ornament = Ornament::of(kind, &codes[i], &chord, waves.unwrap_or(2));
            // On drums, the next note is something else.
            let ornament = ornament.filter(|o| {
                matches!(o, Ornament::Tremolo(_)) || has_pitches(score, note.header.staffn)
            });
            match ornament {
                Some(ornament) => {
                    let ctx = get_context_at(score, sync, note.header.staffn);
                    let mut next = neighbors(note.note_num, sharps_of(&ctx.ks_info));
                    let mut accidental = mods.filter_map(|m| trill_accidental(m.mod_code, m.data));
                    match accidental.next() {
                        Some(2) => next.0 = 1,
                        Some(4) => next.0 = 2,
                        // Another than the key has
                        Some(_) => next.0 = 3 - next.0,
                        None => {}
                    }
                    result.extend(ornament.play(played, ticks, next));
                }
                None => result.push(played),
            }
        }
        result
    }
}

/// What one of the two notes of a tremolo plays: every other of the short notes that go on for as long as both
fn alternating(note: PlayedNote, each: f64, count: i64, is_second: bool) -> Vec<PlayedNote> {
    let start = match is_second {
        true => note.start - each * (count / 2) as f64,
        false => note.start,
    };
    let ours = (0..count).filter(|i| (i % 2 == 1) == is_second);
    let all = ours.map(|i| PlayedNote {
        start: start + each * i as f64,
        end: start + each * (i + 1) as f64,
        glide: Glide::default(),
        swell: Swell::default(),
        ..note
    });
    all.collect()
}

/// How many semitones it is from a note to those above and below it, in a key with this many sharps,
/// or flats if that is negative
fn neighbors(key: u8, sharps: i8) -> (i8, i8) {
    let is_in_key = |key: i32| {
        let from_tonic = (key - 7 * sharps as i32).rem_euclid(12);
        [0, 2, 4, 5, 7, 9, 11].contains(&from_tonic)
    };
    let to = |way: i32| (1..=2).find(|d| is_in_key(key as i32 + way * *d));
    let (up, down) = (to(1).unwrap_or(2), to(-1).unwrap_or(2));
    (up as i8, down as i8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(ornament: Ornament, length: f64, ticks: i64) -> Vec<(u8, f64, f64)> {
        let note = PlayedNote {
            start: 1000.0,
            end: 1000.0 + length,
            key: 64,
            velocity: 80,
            glide: Default::default(),
            swell: Default::default(),
            slid: false,
            early: 0.0,
            part: 1,
        };
        // E in C major: F is above it and D below.
        let all = ornament.play(note, ticks, neighbors(64, 0)).into_iter();
        all.map(|n| (n.key, n.start - 1000.0, n.end - 1000.0))
            .collect()
    }

    #[test]
    fn neighbors_are_in_the_key() {
        assert_eq!(neighbors(64, 0), (1, 2));
        // F# in G major, and a note that isn't in the key
        assert_eq!(neighbors(66, 1), (1, 2));
        assert_eq!(neighbors(61, 0), (1, 1));
        // E flat with three flats
        assert_eq!(neighbors(63, -3), (2, 1));
    }

    #[test]
    fn ornaments_are_notes() {
        let trill = played(Ornament::Trill, 600.0, 480);
        assert_eq!(trill.len(), 5);
        assert_eq!(
            trill.iter().map(|n| n.0).collect::<Vec<_>>(),
            [64, 65, 64, 65, 64]
        );
        assert_eq!((trill[0].1, trill[4].2), (0.0, 600.0));
        let mordent = Ornament::Figure(&[0, -1]);
        assert_eq!(
            played(mordent, 600.0, 480),
            [(64, 0.0, 80.0), (62, 80.0, 160.0), (64, 160.0, 600.0)]
        );
        // On a short note
        let short = played(mordent, 90.0, 60);
        assert_eq!(short, [(64, 0.0, 30.0), (62, 30.0, 60.0), (64, 60.0, 90.0)]);
        let tremolo = played(Ornament::Tremolo(QUARTER / 4), 600.0, 480);
        assert_eq!(tremolo.len(), 4);
        assert_eq!(tremolo[1], (64, 150.0, 300.0));
    }

    #[test]
    fn slashes_count_with_flags() {
        let of = |l_dur, code| Ornament::of(l_dur, &[], &[code], 2);
        // One on a quarter is eighths, and on an eighth 16ths.
        assert_eq!(of(QTR_L_DUR, 24), Some(Ornament::Tremolo(240)));
        assert_eq!(
            of(crate::defs::EIGHTH_L_DUR, 24),
            Some(Ornament::Tremolo(120))
        );
        assert_eq!(of(crate::defs::HALF_L_DUR, 26), Some(Ornament::Tremolo(60)));
        assert_eq!(of(QTR_L_DUR, 29), Some(Ornament::Tremolo(60)));
    }
}
