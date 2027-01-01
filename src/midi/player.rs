//! Plays a [`Performance`], or single notes, as samples for the speakers.

use super::export::MidiEvent;
use super::performance::{
    Control, FeedbackNote, Performance, PlayedNote, Sound, FEEDBACK_VELOCITY,
};
use super::swell::{can_swell, Swell};
use super::synth::{Sounds, Synth, BEND_RANGE};
use std::collections::HashMap;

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
    End {
        channel: u8,
        key: u8,
    },
    Control {
        channel: u8,
        control: Control,
    },
    /// Cents
    Bend {
        channel: u8,
        to: i16,
    },
    /// How loud a channel is, up to 127
    Loudness {
        channel: u8,
        to: u8,
    },
    Start {
        channel: u8,
        key: u8,
        velocity: u8,
    },
}

impl What {
    fn rank(&self) -> u8 {
        match self {
            Self::End { .. } => 0,
            Self::Control { .. } | Self::Bend { .. } | Self::Loudness { .. } => 1,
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
                        What::Bend { channel, to } => (6, channel, to as f64, 0),
                        What::Loudness { channel, to } => (7, channel, to as f64, 0),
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
                        6 => What::Bend {
                            channel,
                            to: n[3] as i16,
                        },
                        7 => What::Loudness { channel, to: one },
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
        Self::with_channels(performance, usize::MAX)
    }

    /// The same, but with at most this many channels for notes that need one of their own. Those
    /// that get none don't change while they sound.
    pub(super) fn with_channels(performance: &Performance, most: usize) -> Self {
        let (placed, own) = own_channels(performance, most);
        let struck = placed.iter().filter(|p| !p.goes_on);
        let struck = struck.map(|p| PlayedNote {
            end: p.until,
            ..p.note
        });
        let mut all = Self::new(&struck.collect::<Vec<_>>());
        let of_own = placed.iter().filter(|p| own.contains(&p.note.part));
        all.events.extend(of_own.clone().flat_map(glide_events));
        let notes: Vec<PlayedNote> = of_own.map(|p| p.note).collect();
        all.events.extend(notes.iter().flat_map(swell_events));
        all.events.extend(own_controls(performance, &notes));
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

    /// What is to be in a MIDI file: when, on which of our channels, and what for one of MIDI's
    pub(super) fn for_file(&self) -> Vec<(f64, u8, MidiEvent)> {
        let events = self.events.iter().map(|e| {
            let (channel, event) = match e.what {
                What::End { channel, key } => {
                    let event = MidiEvent::NoteOff {
                        channel: 0,
                        note: key,
                    };
                    (channel, event)
                }
                What::Start {
                    channel,
                    key,
                    velocity,
                } => {
                    let event = MidiEvent::NoteOn {
                        channel: 0,
                        note: key,
                        velocity,
                    };
                    (channel, event)
                }
                What::Control { channel, control } => {
                    let event = MidiEvent::Control {
                        channel: 0,
                        control,
                    };
                    (channel, event)
                }
                What::Bend { channel, to } => {
                    let to = to as i32 * 8192 / (100 * BEND_RANGE as i32);
                    let event = MidiEvent::Bend {
                        channel: 0,
                        to: to as i16,
                    };
                    (channel, event)
                }
                What::Loudness { channel, to } => (channel, MidiEvent::Loudness { channel: 0, to }),
            };
            (e.ms, channel, event)
        });
        events.collect()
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

/// A note of a performance on its channel
#[derive(Debug, Clone, Copy)]
struct Placed {
    note: PlayedNote,
    /// Another has slid to it, and it is that one which is heard, this many semitones from its own pitch.
    goes_on: bool,
    from_pitch: i16,
    /// When what is struck ends: after the last of the notes that it slides to
    until: f64,
}

/// The notes of a performance, but those whose pitch or loudness changes have channels of their
/// own, so that others don't change with them. These channels are the other result. Notes of a
/// chord that swell together share one.
fn own_channels(performance: &Performance, most: usize) -> (Vec<Placed>, Vec<u8>) {
    /// How long a note can be heard after it ends, in milliseconds
    const TAIL: f64 = 500.0;
    let mut notes = performance.notes.clone();
    for n in notes.iter_mut().filter(|n| !n.swell.is_none()) {
        let of_part = performance.controls.iter().filter(|c| c.part == n.part);
        let mut sound = of_part.filter(|c| c.start <= n.start && !is_pedal_or_pan(&c.control));
        let can = sound.next_back().is_some_and(|c| match c.control {
            Control::Patch(patch) => can_swell(patch),
            _ => false,
        });
        match can {
            // Its channel is softer than that when it begins.
            true => n.velocity = n.swell.loudest(),
            false => n.swell = Swell::default(),
        }
    }
    let parts = notes.iter().map(|n| n.part);
    let parts = parts.chain(performance.controls.iter().map(|c| c.part));
    let first_own = parts.max().unwrap_or(0).saturating_add(1);
    // Drums have no pitch that could move.
    let drums = |part: u8| {
        let of_part = performance.controls.iter().filter(|c| c.part == part);
        { of_part }.any(|c| c.control == Control::Drums)
    };
    // When each is free again
    let mut free: Vec<f64> = Vec::new();
    // The last note that swells in each part, and its channel
    let mut swelling: HashMap<u8, (PlayedNote, u8)> = HashMap::new();
    // Those that slide: when they end, their part and where they go, and the one that is struck
    let mut sliding: Vec<(f64, u8, i16, usize)> = Vec::new();
    let mut placed: Vec<Placed> = Vec::with_capacity(notes.len());
    for n in &mut notes {
        let new = |note: PlayedNote| Placed {
            note,
            goes_on: false,
            from_pitch: 0,
            until: note.end,
        };
        let goes_to = |n: &PlayedNote| n.key as i16 + n.glide.slides() as i16;
        let is_it = |s: &&(f64, u8, i16, usize)| {
            (s.0 - n.start).abs() < 1.0 && (s.1, s.2) == (n.part, n.key as i16)
        };
        if let Some(&(.., first)) = sliding.iter().find(is_it).filter(|_| n.slid) {
            let struck: Placed = placed[first];
            let from_pitch = n.key as i16 - struck.note.key as i16;
            // A channel can't bend farther.
            let farthest = from_pitch
                .abs()
                .max((goes_to(n) - struck.note.key as i16).abs());
            if farthest < BEND_RANGE as i16 {
                let part = n.part;
                n.part = struck.note.part;
                placed[first].until = n.end;
                free[(n.part - first_own) as usize] = n.end + TAIL;
                if n.glide.slides() != 0 {
                    sliding.push((n.end, part, goes_to(n), first));
                }
                placed.push(Placed {
                    goes_on: true,
                    from_pitch,
                    ..new(*n)
                });
                continue;
            }
        }
        if n.glide.is_none() && n.swell.is_none() || drums(n.part) {
            placed.push(new(*n));
            continue;
        }
        let part = n.part;
        if let Some((other, channel)) = swelling.get(&part) {
            let is_same = (other.start, other.end, other.swell) == (n.start, n.end, n.swell);
            if is_same && n.glide.is_none() {
                n.part = *channel;
                placed.push(new(*n));
                continue;
            }
        }
        let at = free.iter().position(|until| *until <= n.start);
        let at = at.unwrap_or(free.len());
        if at >= most {
            if !n.swell.is_none() {
                n.velocity = n.swell.at(0.0).round() as u8;
            }
            (n.glide, n.swell) = Default::default();
            placed.push(new(*n));
            continue;
        }
        let Ok(channel) = u8::try_from(first_own as usize + at) else {
            placed.push(new(*n));
            continue;
        };
        let until = n.end + TAIL;
        match free.get_mut(at) {
            Some(f) => *f = until,
            None => free.push(until),
        }
        if n.glide.is_none() {
            swelling.insert(part, (*n, channel));
        }
        n.part = channel;
        if n.glide.slides() != 0 {
            sliding.push((n.end, part, goes_to(n), placed.len()));
        }
        placed.push(new(*n));
    }
    let own = (0..free.len()).map(|i| first_own + i as u8).collect();
    (placed, own)
}

/// How the pitch of a note moves on its channel
fn glide_events(placed: &Placed) -> Vec<Event> {
    /// Milliseconds between changes
    const STEP: f64 = 8.0;
    let n = &placed.note;
    let length = (n.end - n.start).max(1.0);
    let steps = (length / STEP).ceil() as usize;
    let mut events: Vec<Event> = Vec::new();
    let mut last = None;
    for i in 0..=steps {
        let ms = (i as f64 * STEP).min(length);
        let to = placed.from_pitch as f64 + n.glide.at(ms, length);
        let to = (100.0 * to).round() as i16;
        if last != Some(to) {
            last = Some(to);
            let what = What::Bend {
                channel: n.part,
                to,
            };
            events.push(Event {
                ms: n.start + ms,
                what,
            });
        }
    }
    events
}

/// How loud the channel of a note is while it is held. This starts at the most for one that stays
/// as it is, since another can have had the channel before.
fn swell_events(n: &PlayedNote) -> Vec<Event> {
    /// Milliseconds between changes
    const STEP: f64 = 20.0;
    const MOST: f64 = 127.0;
    let event = |ms: f64, to: u8| Event {
        ms,
        what: What::Loudness {
            channel: n.part,
            to,
        },
    };
    if n.swell.is_none() {
        return vec![event(n.start, MOST as u8)];
    }
    let length = (n.end - n.start).max(1.0);
    let mut events: Vec<Event> = Vec::new();
    let mut last = None;
    for i in 0..=(length / STEP) as usize {
        let ms = i as f64 * STEP;
        // Both velocity and this are squared to be loudness.
        let to = MOST * n.swell.at(ms / length) / n.swell.loudest() as f64;
        let to = to.round().clamp(1.0, MOST) as u8;
        if last != Some(to) {
            last = Some(to);
            events.push(event(n.start + ms, to));
        }
    }
    events
}

fn is_pedal_or_pan(control: &Control) -> bool {
    matches!(control, Control::Pedal(_) | Control::Pan(_))
}

/// Notes on channels of their own sound like the others of their parts.
fn own_controls(performance: &Performance, own: &[PlayedNote]) -> Vec<Event> {
    let mut events = Vec::new();
    for n in own {
        let was = |o: &&PlayedNote| (o.start, o.end, o.key) == (n.start, n.end, n.key);
        let was = { performance.notes.iter() }.find(|o| was(o) && o.glide == n.glide);
        let Some(part) = was.map(|o| o.part) else {
            continue;
        };
        let of_part = performance.controls.iter().filter(|c| c.part == part);
        let before = of_part.clone().filter(|c| c.start <= n.start);
        let is = |kind: fn(&Control) -> bool| before.clone().rfind(move |c| kind(&c.control));
        let now = [
            is(|c| matches!(c, Control::Patch(_))),
            is(|c| matches!(c, Control::Pan(_))),
            is(|c| matches!(c, Control::Pedal(_))),
        ];
        let now = now.into_iter().flatten().map(|c| (n.start, c.control));
        // The pedal goes up during it, or later.
        let up = of_part.filter(|c| c.start > n.start && c.control == Control::Pedal(false));
        let up = up.take(1).map(|c| (c.start, c.control));
        events.extend(now.chain(up).map(|(ms, control)| Event {
            ms,
            what: What::Control {
                channel: n.part,
                control,
            },
        }));
    }
    events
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
                What::Bend { channel, to } => self.synth.bend(channel, to),
                What::Loudness { channel, to } => self.synth.loudness(channel, to),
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
            glide: Default::default(),
            swell: Default::default(),
            slid: false,
            early: 0.0,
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
