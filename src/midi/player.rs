//! Plays a [`Performance`], or single notes, as samples for the speakers.

use super::performance::{Control, Performance, PlayedNote, FEEDBACK_VELOCITY};
use super::synth::Synth;

/// What the note that is being entered is called in the synthesizer.
const FEEDBACK: u32 = u32::MAX;
/// And the notes of a MIDI keyboard: this, plus the key.
const THRU: u32 = u32::MAX - 128;
/// The synthesizer's channel for both, which no part has
const OWN: u8 = 16;

#[derive(Debug, Clone, Copy)]
struct Event {
    ms: f64,
    what: What,
}

/// What happens. Those that come first go first at the same time: a note ends before others
/// start.
#[derive(Debug, Clone, Copy)]
enum What {
    End {
        note: u32,
    },
    Control {
        channel: u8,
        control: Control,
    },
    Start {
        note: u32,
        channel: u8,
        key: u8,
        velocity: u8,
    },
}

impl What {
    fn rank(&self) -> u8 {
        match self {
            Self::End { .. } => 0,
            Self::Control { .. } => 1,
            Self::Start { .. } => 2,
        }
    }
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
            events.push(Event {
                ms: n.start,
                what: What::Start {
                    note,
                    channel: n.channel,
                    key: n.key,
                    velocity: n.velocity,
                },
            });
            events.push(Event {
                // Not before it starts
                ms: n.end.max(n.start + 1.0),
                what: What::End { note },
            });
        }
        Self { events }.sorted()
    }

    /// A performance with its pedals and pans. There is only one sound, so it takes no notice
    /// of patches.
    pub fn of(performance: &Performance) -> Self {
        let mut all = Self::new(&performance.notes);
        let controls = performance.controls.iter();
        all.events.extend(controls.map(|c| Event {
            ms: c.start,
            what: What::Control {
                channel: c.channel,
                control: c.control,
            },
        }));
        all.sorted()
    }

    /// Whether there is no note
    pub fn is_empty(&self) -> bool {
        let mut events = self.events.iter();
        !events.any(|e| matches!(e.what, What::Start { .. }))
    }

    fn sorted(mut self) -> Self {
        self.events.sort_by(|a, b| {
            let order = a.what.rank().cmp(&b.what.rank());
            a.ms.total_cmp(&b.ms).then(order)
        });
        self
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
                self.synth.reset();
                self.sequence = sequence;
                (self.next, self.played, self.playing) = (0, 0, true);
            }
            Request::Feedback(key) => {
                self.synth.note_off(FEEDBACK);
                if let Some(key) = key {
                    self.synth.note_on(FEEDBACK, OWN, key, FEEDBACK_VELOCITY);
                }
            }
            Request::Thru(key, velocity) => {
                let note = THRU + (key & 127) as u32;
                self.synth.note_off(note);
                if let Some(velocity) = velocity {
                    self.synth.note_on(note, OWN, key, velocity);
                }
            }
            Request::Stop => {
                self.synth.all_off();
                self.synth.reset();
                self.playing = false;
            }
        }
    }

    /// Milliseconds since the first note, or `None` when all have ended.
    pub fn position(&self) -> Option<f64> {
        let position = self.played as f64 * 1000.0 / self.rate;
        self.playing.then_some(position)
    }

    pub fn is_silent(&self) -> bool {
        !self.playing && self.synth.is_silent()
    }

    /// The next samples, left and right.
    pub fn render(&mut self, mut out: &mut [[f32; 2]]) {
        while self.playing && !out.is_empty() {
            let Some(event) = self.sequence.events.get(self.next) else {
                self.playing = false;
                self.synth.reset();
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
            match event.what {
                What::Start {
                    note,
                    channel,
                    key,
                    velocity,
                } => self.synth.note_on(note, channel, key, velocity),
                What::End { note } => self.synth.note_off(note),
                What::Control { channel, control } => match control {
                    Control::Pedal(down) => self.synth.pedal(channel, down),
                    Control::Pan(to) => self.synth.pan(channel, to),
                    Control::Patch(_) => {}
                },
            }
            self.next += 1;
        }
        self.synth.render(out);
    }
}
