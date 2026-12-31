//! What tablature says about how a note is played, as far as it is heard: harmonics, muted notes,
//! hammer-ons and pull-offs. Notes of a staff that tablature is shown below have these too.

use crate::basic_types::Link;
use crate::edit::slurs::{letter_of, next_in_voice};
use crate::edit::{tab, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, HeadShape};
use crate::ornaments::MOD_CIRCLE;
use crate::tablature::tab_staves;
use std::collections::HashSet;

/// How long a muted note is, in milliseconds: a knock, and no more
pub const MUTED: f64 = 60.0;
/// How much softer a note is that a finger of the other hand makes sound
const NOT_PLUCKED: i32 = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Technique {
    /// How far above the fret it sounds, in semitones
    pub up: i16,
    pub softer: i32,
    pub is_muted: bool,
}

/// The notes of a score that hammer-ons and pull-offs lead to
#[derive(Debug, Default)]
pub struct Techniques {
    has_tab: bool,
    not_plucked: HashSet<(Link, i8)>,
}

impl Techniques {
    pub fn of(score: &InterpretedScore) -> Self {
        if tab_staves(score).is_empty() || !crate::prefs::with(|p| p.use_modifiers) {
            return Self::default();
        }
        let is_sync = |link| matches!(score.get(link).map(|o| &o.data), Some(ObjData::Sync(_)));
        let mut not_plucked = HashSet::new();
        for obj in score.walk() {
            let ObjData::Slur(s) = &obj.data else {
                continue;
            };
            let sub = score.slurs.get(&obj.header.first_sub_obj);
            if sub.and_then(|s| s.first()).and_then(letter_of).is_none() {
                continue;
            }
            // In another system there is a second one, which has only an end.
            if is_sync(s.last_sync_l) {
                not_plucked.insert((s.last_sync_l, s.voice));
            }
            let mut at = s.first_sync_l;
            while is_sync(at) && at != s.last_sync_l {
                let Some(next) = next_in_voice(score, at, s.voice) else {
                    break;
                };
                not_plucked.insert((next, s.voice));
                if !is_sync(s.last_sync_l) {
                    break;
                }
                at = next;
            }
        }
        Self {
            has_tab: true,
            not_plucked,
        }
    }

    pub fn at(&self, score: &InterpretedScore, at: NoteRef, note: &ANote) -> Technique {
        if !self.has_tab {
            return Technique::default();
        }
        let mods = score.modnrs.get(&note.first_mod);
        let mods = mods.filter(|_| note.first_mod != 0).into_iter().flatten();
        let is_harmonic = mods.into_iter().any(|m| m.mod_code == MOD_CIRCLE);
        let is_x = note.head_shape == HeadShape::XShape as u8;
        // Finding out takes a while, and elsewhere an x can be a cymbal.
        let place = (is_harmonic || is_x).then(|| tab::played(score, at));
        let place = place.flatten();
        let fret = place.as_ref().and_then(|p| p.1).filter(|_| is_harmonic);
        Technique {
            up: fret.map_or(0, |f| harmonic(f) - f as i16),
            softer: match self.not_plucked.contains(&(at.sync, note.voice)) {
                true => NOT_PLUCKED,
                false => 0,
            },
            is_muted: is_x && place.is_some(),
        }
    }
}

/// How far above the open string a harmonic sounds, in semitones, by the fret where the string is
/// touched. Where there is none, it is as if the string were stopped.
fn harmonic(fret: u8) -> i16 {
    match fret {
        // A half of the string, a third, a quarter, a fifth and a sixth
        12 => 12,
        7 | 19 => 19,
        5 | 24 => 24,
        4 | 9 | 16 => 28,
        3 => 31,
        _ => fret as i16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::marks::add_modifier;
    use crate::edit::record_tests::four_notes;
    use crate::edit::slurs::{letter_slur, HAMMER};
    use crate::midi::performance::{perform, PlayedNote};
    use crate::tablature::{Place, Tuning};

    /// Four quarter notes on the 6th string of a guitar, E2, at these frets
    fn guitar(frets: [u8; 4]) -> (InterpretedScore, Vec<NoteRef>) {
        let tuning = Tuning::parse("TAB E2 A2 D3 G3 B3 E4").unwrap();
        let mut score = tab::make_tab(four_notes().score(), 1, &tuning).unwrap();
        let syncs = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Sync(_)))
            .map(|o| o.index);
        let notes: Vec<_> = syncs.map(|sync| NoteRef { sync, index: 0 }).collect();
        for (&note, fret) in notes.iter().zip(frets) {
            tab::set_place(&mut score, note, Place { string: 6, fret }).unwrap();
        }
        (score, notes)
    }

    fn played(score: &InterpretedScore) -> Vec<PlayedNote> {
        let start = score.walk().next().unwrap().index;
        perform(score, start, None, None).notes
    }

    #[test]
    fn harmonics_sound_higher_than_their_fret() {
        let (mut score, notes) = guitar([12, 7, 5, 1]);
        for &note in &notes[..3] {
            add_modifier(&mut score, note, MOD_CIRCLE, None).unwrap();
        }
        let keys: Vec<_> = played(&score).iter().map(|n| n.key).collect();
        // E3, B3, E4, and the last as it is stopped
        assert_eq!(keys, [52, 59, 64, 41]);
    }

    #[test]
    fn muted_notes_are_short_and_others_softer() {
        let (mut score, notes) = guitar([3, 3, 5, 3]);
        let plain = played(&score);
        letter_slur(&mut score, notes[1], notes[2].sync, HAMMER).unwrap();
        let key = score.get(notes[3].sync).unwrap().header.first_sub_obj;
        score.notes.get_mut(&key).unwrap()[0].head_shape = HeadShape::XShape as u8;
        let new = played(&score);
        assert_eq!(new[..2], plain[..2]);
        let softer = PlayedNote {
            velocity: plain[2].velocity - NOT_PLUCKED as u8,
            ..plain[2]
        };
        assert_eq!(new[2], softer);
        let short = PlayedNote {
            end: plain[3].start + MUTED,
            ..plain[3]
        };
        assert_eq!(new[3], short);
    }
}
