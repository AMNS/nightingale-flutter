//! What tablature says about how a note is played, as far as it is heard: harmonics, muted notes,
//! hammer-ons and pull-offs, and strings that go on ringing. Notes of a staff that tablature is shown below have these too.

use crate::basic_types::Link;
use crate::edit::harmonics;
use crate::edit::slurs::{letter_of, next_in_voice};
use crate::edit::{tab, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{AModNr, ANote, HeadShape};
use crate::ornaments::{
    is_artificial, touched, MOD_CIRCLE, MOD_LAISSEZ_VIBRER, MOD_LET_RING, MOD_TAP,
};
use crate::tablature::tab_staves;
use std::collections::{HashMap, HashSet};

/// How long a muted note is, in milliseconds: a knock, and no more
pub const MUTED: f64 = 60.0;
/// How much softer a note is that a finger of the other hand makes sound
const NOT_PLUCKED: i32 = 20;
/// A whole note, in ticks
const WHOLE: i64 = 1920;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Technique {
    /// How far above the fret it sounds, in semitones
    pub up: i16,
    pub softer: i32,
    pub is_muted: bool,
    /// It says where a string is touched, and isn't heard.
    pub is_silent: bool,
}

/// The notes of a score that hammer-ons and pull-offs lead to
#[derive(Debug, Default)]
pub struct Techniques {
    has_tab: bool,
    not_plucked: HashSet<(Link, i8)>,
    /// When those stop that ring on, in ticks from the start
    rings: HashMap<NoteRef, i64>,
}

impl Techniques {
    pub fn of(score: &InterpretedScore) -> Self {
        if !crate::prefs::with(|p| p.use_modifiers) {
            return Self::default();
        }
        let rings = rings(score);
        if tab_staves(score).is_empty() {
            return Self {
                rings,
                ..Self::default()
            };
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
            rings,
        }
    }

    /// When a note stops that is `length` long, if it began at `start`
    pub fn end(&self, at: NoteRef, start: i64, length: i64) -> i64 {
        let end = start + length;
        self.rings.get(&at).map_or(end, |ring| end.max(*ring))
    }

    pub fn at(&self, score: &InterpretedScore, at: NoteRef, note: &ANote) -> Technique {
        let mods = mods_of(score, note);
        // It sounds above the note that is stopped, on any instrument.
        let artificial = mods.iter().find(|m| is_artificial(m.mod_code));
        let above = artificial.map_or(0, |m| {
            let diamond = harmonics::touched_note(score, at);
            let diamond = diamond.and_then(|d| crate::edit::note_at(score, d).ok());
            let apart = diamond.map(|d| d.note_num.saturating_sub(note.note_num));
            harmonic(apart.unwrap_or(touched(m.data)))
        });
        if harmonics::is_touch(score, at) {
            return Technique {
                is_silent: true,
                ..Technique::default()
            };
        }
        if !self.has_tab {
            return Technique {
                up: above,
                ..Technique::default()
            };
        }
        let has = |code| mods.iter().any(|m| m.mod_code == code);
        let is_harmonic = has(MOD_CIRCLE) && above == 0;
        let is_tapped = has(MOD_TAP);
        let is_x = note.head_shape == HeadShape::XShape as u8;
        // Finding out takes a while, and elsewhere an x can be a cymbal.
        let place = (is_harmonic || is_x).then(|| tab::played(score, at));
        let place = place.flatten();
        let fret = place.as_ref().and_then(|p| p.1).filter(|_| is_harmonic);
        Technique {
            up: fret.map_or(above, |f| harmonic(f) - f as i16),
            softer: match is_tapped || self.not_plucked.contains(&(at.sync, note.voice)) {
                true => NOT_PLUCKED,
                false => 0,
            },
            is_muted: is_x && place.is_some(),
            is_silent: false,
        }
    }
}

fn mods_of<'a>(score: &'a InterpretedScore, note: &ANote) -> &'a [AModNr] {
    let mods = score.modnrs.get(&note.first_mod);
    mods.filter(|_| note.first_mod != 0).map_or(&[], |m| m)
}

/// When the strings that ring on stop. That is at the end of the notes that say "let ring", or a whole
/// note after one with a tie to nothing, and before the string is needed again.
fn rings(score: &InterpretedScore) -> HashMap<NoteRef, i64> {
    let has = |n: &ANote, code| mods_of(score, n).iter().any(|m| m.mod_code == code);
    let wanted = |n: &ANote| has(n, MOD_LET_RING) || has(n, MOD_LAISSEZ_VIBRER);
    let mut all = score.notes.values().flatten();
    if !all.any(wanted) {
        return HashMap::new();
    }
    let mut syncs: Vec<(i64, Link, &[ANote])> = Vec::new();
    let mut measure = 0;
    for obj in score.walk() {
        match &obj.data {
            ObjData::Measure(m) => measure = m.l_time_stamp.max(0) as i64,
            ObjData::Sync(s) => syncs.push((
                measure + s.time_stamp as i64,
                obj.index,
                crate::edit::place::notes_of(score, obj.index),
            )),
            _ => {}
        }
    }
    let string = |sync, index| tab::played(score, NoteRef { sync, index }).map(|p| p.0);
    let mut result = HashMap::new();
    for (i, &(start, sync, notes)) in syncs.iter().enumerate() {
        for (index, note) in notes
            .iter()
            .enumerate()
            .filter(|(_, n)| wanted(n) && !n.rest)
        {
            let later = &syncs[i + 1..];
            let in_voice = |notes: &&[ANote]| notes.iter().any(|n| n.voice == note.voice);
            let mut end = start + WHOLE;
            if has(note, MOD_LET_RING) {
                let rings = |all: &[ANote]| {
                    let mut ours = all.iter().filter(|n| n.voice == note.voice);
                    ours.any(|n| has(n, MOD_LET_RING))
                };
                let mut of_voice = later.iter().filter(|s| in_voice(&s.2)).peekable();
                while of_voice.next_if(|s| rings(s.2)).is_some() {}
                // The last ones are as long as they are.
                let last = later.iter().map(|s| s.0).next_back().unwrap_or(start);
                end = of_voice.next().map_or(last, |s| s.0);
            }
            let ours = string(sync, index);
            let taken = later
                .iter()
                .take_while(|s| s.0 < end)
                .find(|(_, sync, all)| {
                    let here = all.iter().enumerate();
                    let mut here = here.filter(|(_, n)| {
                        n.header.staffn == note.header.staffn && !n.rest && !n.tied_l
                    });
                    here.any(|(j, n)| match ours {
                        Some(_) => string(*sync, j) == ours,
                        None => n.note_num == note.note_num,
                    })
                });
            end = taken.map_or(end, |s| s.0);
            result.insert(NoteRef { sync, index }, end);
        }
    }
    result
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
    use crate::ornaments::{MOD_ARTIFICIAL, MOD_GHOST, MOD_PALM_MUTE};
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

    /// Strings ring on to the end of the notes that say so, or until they are needed.
    #[test]
    fn strings_ring_on() {
        // The 3rd is on the string of the 1st.
        let (mut score, notes) = guitar([3, 7, 5, 3]);
        tab::set_string(&mut score, notes[1], 5).unwrap();
        let plain = played(&score);
        for &note in &notes[..3] {
            add_modifier(&mut score, note, MOD_LET_RING, None).unwrap();
        }
        let ends: Vec<_> = played(&score).iter().map(|n| n.end).collect();
        let starts: Vec<_> = plain.iter().map(|n| n.start).collect();
        assert_eq!(ends[..2], [starts[2], starts[3]]);
        assert_eq!(ends[2..], [starts[3], plain[3].end]);
    }

    #[test]
    fn stopped_and_touched() {
        let (mut score, notes) = guitar([3, 3, 3, 3]);
        let plain = played(&score);
        add_modifier(&mut score, notes[0], MOD_ARTIFICIAL, None).unwrap();
        add_modifier(&mut score, notes[1], MOD_PALM_MUTE, None).unwrap();
        add_modifier(&mut score, notes[2], MOD_GHOST, None).unwrap();
        let new = played(&score);
        assert_eq!(new[0].key, plain[0].key + 12);
        assert!(new[1].end - new[1].start < (plain[1].end - plain[1].start) / 2.0);
        assert!(new[2].velocity < plain[2].velocity);
        assert_eq!(new[3], plain[3]);
    }
}
