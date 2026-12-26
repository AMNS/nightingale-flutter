//! Plays a [`Performance`], or single notes, as samples for the speakers.

use super::performance::{
    Control, FeedbackNote, Performance, PlayedNote, Sound, FEEDBACK_VELOCITY,
};
use super::synth::{Sounds, Synth};

/// The synthesizer's channel for what is entered with the mouse or a keyboard, which no part
/// has
const OWN: u8 = 0;

#[derive(Debug, Clone, Copy)]
struct Event {
    ms: f64,
    what: What,
}

/// What happens. Those that come first go first at the same time: a note ends before others
/// start.
#[derive(Debug, Clone, Copy)]
enum What {
    End { channel: u8, key: u8 },
    Control { channel: u8, control: Control },
    Start { channel: u8, key: u8, velocity: u8 },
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
    Feedback(Option<FeedbackNote>),
    /// A key of a MIDI keyboard was pressed this hard, or let go: `MIDI Thru`.
    Thru(u8, Option<u8>),
    /// `AllNotesOff`, and stop playing.
    Stop,
}

impl Request {
    /// As numbers, for a browser's worker to have. See `from_numbers`.
    pub fn to_numbers(&self) -> Vec<f64> {
        let sound = |s: Sound| match s {
            Sound::Patch(patch) => patch as f64,
            Sound::Drums => -1.0,
        };
        match self {
            Self::Play(sequence) => {
                let event = |e: &Event| {
                    let (kind, channel, one, two) = match e.what {
                        What::End { channel, key } => (0, channel, key as f64, 0),
                        What::Start {
                            channel,
                            key,
                            velocity,
                        } => (1, channel, key as f64, velocity),
                        What::Control { channel, control } => match control {
                            Control::Pedal(down) => (2, channel, down as u8 as f64, 0),
                            Control::Pan(to) => (3, channel, to as f64, 0),
                            Control::Patch(patch) => (4, channel, patch as f64, 0),
                            Control::Drums => (5, channel, 0.0, 0),
                        },
                    };
                    [e.ms, kind as f64, channel as f64, one, two as f64]
                };
                let events = sequence.events.iter().flat_map(event);
                std::iter::once(0.0).chain(events).collect()
            }
            Self::Feedback(None) => vec![1.0],
            Self::Feedback(Some(note)) => vec![1.0, note.key as f64, sound(note.sound)],
            Self::Thru(key, None) => vec![2.0, *key as f64],
            Self::Thru(key, Some(velocity)) => vec![2.0, *key as f64, *velocity as f64],
            Self::Stop => vec![3.0],
        }
    }

    pub fn from_numbers(numbers: &[f64]) -> Option<Self> {
        let (kind, rest) = numbers.split_first()?;
        Some(match (*kind as u8, rest) {
            (0, events) => {
                let event = |n: &[f64; 5]| {
                    let (channel, one) = (n[2] as u8, n[3] as u8);
                    let control = |control| What::Control { channel, control };
                    let what = match n[1] as u8 {
                        0 => What::End { channel, key: one },
                        1 => What::Start {
                            channel,
                            key: one,
                            velocity: n[4] as u8,
                        },
                        2 => control(Control::Pedal(one != 0)),
                        3 => control(Control::Pan(one)),
                        4 => control(Control::Patch(one)),
                        _ => control(Control::Drums),
                    };
                    Event { ms: n[0], what }
                };
                let events = events.as_chunks::<5>().0.iter().map(event).collect();
                Self::Play(Sequence { events })
            }
            (1, []) => Self::Feedback(None),
            (1, [key, sound]) => Self::Feedback(Some(FeedbackNote {
                key: *key as u8,
                sound: match *sound < 0.0 {
                    true => Sound::Drums,
                    false => Sound::Patch(*sound as u8),
                },
            })),
            (2, [key]) => Self::Thru(*key as u8, None),
            (2, [key, velocity]) => Self::Thru(*key as u8, Some(*velocity as u8)),
            (3, _) => Self::Stop,
            _ => return None,
        })
    }
}

/// Notes in the order to play them.
#[derive(Debug, Default)]
pub struct Sequence {
    events: Vec<Event>,
}

impl Sequence {
    pub fn new(notes: &[PlayedNote]) -> Self {
        let mut events = Vec::with_capacity(2 * notes.len());
        for n in notes {
            events.push(Event {
                ms: n.start,
                what: What::Start {
                    channel: n.part,
                    key: n.key,
                    velocity: n.velocity,
                },
            });
            events.push(Event {
                // Not before it starts
                ms: n.end.max(n.start + 1.0),
                what: What::End {
                    channel: n.part,
                    key: n.key,
                },
            });
        }
        Self { events }.sorted()
    }

    /// A performance with its instruments, pedals and pans.
    pub fn of(performance: &Performance) -> Self {
        let mut all = Self::new(&performance.notes);
        let controls = performance.controls.iter();
        all.events.extend(controls.map(|c| Event {
            ms: c.start,
            what: What::Control {
                channel: c.part,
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

pub struct Player {
    synth: Synth,
    rate: f64,
    sequence: Sequence,
    /// The next event, and how many samples have been played.
    next: usize,
    played: u64,
    playing: bool,
    /// The key that is played for what is being entered
    feedback: Option<u8>,
}

impl Player {
    pub fn new(sounds: &Sounds, sample_rate: u32) -> Result<Self, String> {
        Ok(Self {
            synth: Synth::new(sounds, sample_rate)?,
            rate: sample_rate as f64,
            sequence: Sequence::default(),
            next: 0,
            played: 0,
            playing: false,
            feedback: None,
        })
    }

    pub fn handle(&mut self, request: Request) {
        match request {
            Request::Play(sequence) => {
                self.synth.reset();
                self.sequence = sequence;
                (self.next, self.played, self.playing) = (0, 0, true);
            }
            Request::Feedback(note) => {
                if let Some(key) = self.feedback.take() {
                    self.synth.note_off(OWN, key);
                }
                if let Some(FeedbackNote { key, sound }) = note {
                    self.set_sound(OWN, sound);
                    self.synth.note_on(OWN, key, FEEDBACK_VELOCITY);
                    self.feedback = Some(key);
                }
            }
            Request::Thru(key, velocity) => {
                self.synth.note_off(OWN, key);
                if let Some(velocity) = velocity {
                    self.synth.note_on(OWN, key, velocity);
                }
            }
            Request::Stop => {
                self.synth.reset();
                (self.playing, self.feedback) = (false, None);
            }
        }
    }

    fn set_sound(&mut self, channel: u8, sound: Sound) {
        match sound {
            Sound::Patch(patch) => self.synth.patch(channel, patch),
            Sound::Drums => self.synth.drums(channel),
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
                    channel,
                    key,
                    velocity,
                } => self.synth.note_on(channel, key, velocity),
                What::End { channel, key } => self.synth.note_off(channel, key),
                What::Control { channel, control } => match control {
                    Control::Pedal(down) => self.synth.pedal(channel, down),
                    Control::Pan(to) => self.synth.pan(channel, to),
                    Control::Patch(patch) => self.set_sound(channel, Sound::Patch(patch)),
                    Control::Drums => self.set_sound(channel, Sound::Drums),
                },
            }
            self.next += 1;
        }
        self.synth.render(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_as_numbers_and_back() {
        let note = |start, key| PlayedNote {
            start,
            end: start + 10.0,
            part: 1,
            key,
            velocity: 80,
        };
        let mut sequence = Sequence::new(&[note(0.0, 60), note(2.5, 64)]);
        let controls = [
            Control::Pedal(true),
            Control::Pan(3),
            Control::Patch(40),
            Control::Drums,
        ];
        sequence.events.extend(controls.map(|control| Event {
            ms: 20.0,
            what: What::Control {
                channel: 2,
                control,
            },
        }));
        let feedback = |sound| Request::Feedback(Some(FeedbackNote { key: 60, sound }));
        for request in [
            Request::Play(sequence),
            Request::Play(Sequence::default()),
            Request::Feedback(None),
            feedback(Sound::Patch(0)),
            feedback(Sound::Drums),
            Request::Thru(60, None),
            Request::Thru(60, Some(100)),
            Request::Stop,
        ] {
            let back = Request::from_numbers(&request.to_numbers()).unwrap();
            assert_eq!(format!("{back:?}"), format!("{request:?}"));
        }
        assert!(Request::from_numbers(&[]).is_none());
    }
}
