//! When grace notes are played: just before the beat of the notes that they are for, in the time of
//! what is before them. OG leaves them out.

use super::performance::PlayedNote;
use crate::obj_types::ANote;
use std::collections::HashMap;

/// How long each is, in milliseconds, if there is time for that
const GRACE: f64 = 90.0;
/// With less time before the beat than this for each, they are on it.
const LEAST: f64 = 25.0;

/// Grace notes that wait for the next note or rest of their voice, and what was played before
#[derive(Debug, Default)]
pub struct Graces<'a> {
    /// By voice, those of each grace sync
    waiting: HashMap<i8, Vec<Vec<&'a ANote>>>,
    /// By voice, when its last notes began, and which they are
    last: HashMap<i8, (f64, Vec<usize>)>,
}

/// When the grace notes of a voice are played
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Before {
    pub start: f64,
    pub each: f64,
}

impl<'a> Graces<'a> {
    pub fn wait(&mut self, notes: &'a [ANote]) {
        let mut here = HashMap::<i8, Vec<&ANote>>::new();
        for note in notes.iter().filter(|n| n.on_velocity > 0) {
            here.entry(note.voice).or_default().push(note);
        }
        for (voice, notes) in here {
            self.waiting.entry(voice).or_default().push(notes);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Where playing starts, those before that aren't wanted.
    pub fn forget(&mut self) {
        self.waiting.clear();
    }

    /// Those of a voice that comes now, one after the other
    pub fn take(&mut self, voice: i8) -> Vec<Vec<&'a ANote>> {
        self.waiting.remove(&voice).unwrap_or_default()
    }

    /// When to play this many before a time, or from it on if there is no time before it. `length`
    /// is how long the main note is.
    pub fn times(&self, voice: i8, count: usize, main: f64, length: f64) -> Before {
        let before = self.last.get(&voice).map_or(0.0, |l| main - l.0);
        let each = GRACE.min(before / 2.0 / count as f64);
        if each >= LEAST {
            let start = main - each * count as f64;
            return Before { start, each };
        }
        let each = GRACE.min(length / 2.0 / count as f64);
        Before { start: main, each }
    }

    /// End the last notes of a voice when its grace notes start.
    pub fn make_room(&self, voice: i8, start: f64, main: f64, notes: &mut [PlayedNote]) {
        for i in self.last.get(&voice).into_iter().flat_map(|l| &l.1) {
            if let Some(n) = notes.get_mut(*i).filter(|n| n.start < start) {
                if n.end > start && n.end <= main + 1.0 {
                    n.end = start;
                }
            }
        }
    }

    pub fn played(&mut self, voice: i8, start: f64, notes: impl IntoIterator<Item = usize>) {
        self.last
            .insert(voice, (start, notes.into_iter().collect()));
    }
}
