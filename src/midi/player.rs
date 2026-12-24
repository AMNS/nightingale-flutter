//! Plays a [`Performance`], or single notes, as samples for the speakers.

use super::performance::{PlayedNote, FEEDBACK_VELOCITY};
use super::synth::Synth;

/// What the note that is being entered is called in the synthesizer.
const FEEDBACK: u32 = u32::MAX;
/// And the notes of a MIDI keyboard: this, plus the key.
const THRU: u32 = u32::MAX - 128;

#[derive(Debug, Clone, Copy)]
struct Event {
    ms: f64,
    note: u32,
    /// Key and velocity, or `None` for its end.
    start: Option<(u8, u8)>,
}

/// Something for the player to do.
#[derive(Debug)]
pub enum Request {
    Play(Sequence),
    /// Play this key until told otherwise, in place of the last one asked for.
    Feedback(Option<u8>),
    /// A key of a MIDI keyboard was pressed this hard, or let go: `MIDI Thru`.
    Thru(u8, Option<u8>),
    /// `AllNotesOff`, and stop playing.
    Stop,
}

/// Notes in the order to play them.
#[derive(Debug, Default)]
pub struct Sequence {
    events: Vec<Event>,
}

impl Sequence {
    pub fn new(notes: &[PlayedNote]) -> Self {
        let mut events = Vec::with_capacity(2 * notes.len());
        for (i, n) in notes.iter().enumerate() {
            let note = i as u32;
            let start = Some((n.key, n.velocity));
            events.push(Event {
                ms: n.start,
                note,
                start,
            });
            events.push(Event {
                // Not before it starts
                ms: n.end.max(n.start + 1.0),
                note,
                start: None,
            });
        }
        // A note ends before others start at the same time.
        events.sort_by(|a, b| {
            a.ms.total_cmp(&b.ms)
                .then(a.start.is_some().cmp(&b.start.is_some()))
        });
        Self { events }
    }
}

#[derive(Debug)]
pub struct Player {
    synth: Synth,
    rate: f64,
    sequence: Sequence,
    /// The next event, and how many samples have been played.
    next: usize,
    played: u64,
    playing: bool,
}

impl Player {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            synth: Synth::new(sample_rate),
            rate: sample_rate as f64,
            sequence: Sequence::default(),
            next: 0,
            played: 0,
            playing: false,
        }
    }

    pub fn handle(&mut self, request: Request) {
        match request {
            Request::Play(sequence) => {
                self.synth.all_off();
                self.sequence = sequence;
                (self.next, self.played, self.playing) = (0, 0, true);
            }
            Request::Feedback(key) => {
                self.synth.note_off(FEEDBACK);
                if let Some(key) = key {
                    self.synth.note_on(FEEDBACK, key, FEEDBACK_VELOCITY);
                }
            }
            Request::Thru(key, velocity) => {
                let note = THRU + (key & 127) as u32;
                self.synth.note_off(note);
                if let Some(velocity) = velocity {
                    self.synth.note_on(note, key, velocity);
                }
            }
            Request::Stop => {
                self.synth.all_off();
                self.playing = false;
            }
        }
    }

    /// Milliseconds since the first note, or `None` when all have ended.
    pub fn position(&self) -> Option<f64> {
        self.playing
            .then(|| self.played as f64 * 1000.0 / self.rate)
    }

    pub fn is_silent(&self) -> bool {
        !self.playing && self.synth.is_silent()
    }

    /// The next samples.
    pub fn render(&mut self, mut out: &mut [f32]) {
        while self.playing && !out.is_empty() {
            let Some(event) = self.sequence.events.get(self.next) else {
                self.playing = false;
                break;
            };
            let at = (event.ms * self.rate / 1000.0).round() as u64;
            let wait = at.saturating_sub(self.played).min(out.len() as u64);
            if wait > 0 {
                let (now, later) = out.split_at_mut(wait as usize);
                self.synth.render(now);
                self.played += wait;
                out = later;
                continue;
            }
            match event.start {
                Some((key, velocity)) => self.synth.note_on(event.note, key, velocity),
                None => self.synth.note_off(event.note),
            }
            self.next += 1;
        }
        self.synth.render(out);
    }
}
