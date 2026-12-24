//! A small synthesizer with one sound, something like a piano: OG's default is the
//! system's piano. It needs no files.

use std::f64::consts::TAU;

const PARTIALS: usize = 10;
const MAX_VOICES: usize = 64;
/// How long a note takes to die away once it is let go, in seconds.
const RELEASE: f64 = 0.07;
/// Below this a note can't be heard.
const SILENCE: f64 = 1e-4;
const LOUDNESS: f64 = 0.22;
/// Those of MIDI, and one more
const CHANNELS: usize = 17;

/// A sine wave that dies away: each sample is `a` times the last less `b` times the one
/// before that.
#[derive(Debug, Clone, Copy, Default)]
struct Partial {
    a: f64,
    b: f64,
    last: f64,
    before: f64,
}

#[derive(Debug, Clone)]
struct Voice {
    id: u32,
    partials: [Partial; PARTIALS],
    /// How loud the slowest partial still is, and what that is multiplied by for each
    /// sample.
    level: f64,
    decay: f64,
    /// Whether the key is down
    held: bool,
    channel: u8,
    /// 1 until let go.
    release: f64,
}

#[derive(Debug)]
pub struct Synth {
    rate: f64,
    voices: Vec<Voice>,
    release: f64,
    /// Those whose pedal is down
    pedals: [bool; CHANNELS],
    /// How loud each is at the left and right
    sides: [[f64; 2]; CHANNELS],
}

/// Cycles per second of a MIDI note.
pub fn frequency(key: u8) -> f64 {
    440.0 * 2f64.powf((key as f64 - 69.0) / 12.0)
}

/// What to multiply by for each sample to fall by 60 dB in `seconds`.
fn decay(seconds: f64, rate: f64) -> f64 {
    0.001f64.powf(1.0 / (seconds * rate))
}

impl Synth {
    pub fn new(sample_rate: u32) -> Self {
        let rate = sample_rate.max(1) as f64;
        Self {
            rate,
            // There is no time to ask for memory while playing.
            voices: Vec::with_capacity(MAX_VOICES),
            release: decay(RELEASE, rate),
            pedals: [false; CHANNELS],
            sides: [[1.0; 2]; CHANNELS],
        }
    }

    /// Start a note. `id` is to stop it by.
    pub fn note_on(&mut self, id: u32, channel: u8, key: u8, velocity: u8) {
        if self.voices.len() == MAX_VOICES {
            let level = |v: &Voice| v.level * v.release;
            let quietest = (0..MAX_VOICES)
                .min_by(|&a, &b| level(&self.voices[a]).total_cmp(&level(&self.voices[b])));
            self.voices.swap_remove(quietest.unwrap_or(0));
        }
        let base = frequency(key);
        let hard = velocity.min(127) as f64 / 127.0;
        // Low notes last longer than high ones, and high partials are the first to go.
        let lasts = 12.0 * 2f64.powf(-(key as f64 - 48.0) / 20.0);
        let lasts = lasts.clamp(0.6, 20.0);
        let mut partials = [Partial::default(); PARTIALS];
        for (i, p) in partials.iter_mut().enumerate() {
            let k = i as f64 + 1.0;
            let f = k * base;
            if f > 0.45 * self.rate {
                break;
            }
            // A harder stroke is brighter.
            let size = LOUDNESS * hard.powf(1.5) * k.powf(-2.2 + 0.9 * hard);
            let r = decay(lasts / (1.0 + 0.35 * (k - 1.0)), self.rate);
            let w = TAU * f / self.rate;
            *p = Partial {
                a: 2.0 * r * w.cos(),
                b: r * r,
                last: 0.0,
                // So that it starts at 0, going up.
                before: -size * w.sin() / r,
            };
        }
        self.voices.push(Voice {
            id,
            partials,
            level: LOUDNESS * hard.powf(1.5),
            decay: decay(lasts, self.rate),
            held: true,
            channel: channel.min(CHANNELS as u8 - 1),
            release: 1.0,
        });
    }

    pub fn note_off(&mut self, id: u32) {
        let voices = self.voices.iter_mut();
        voices.filter(|v| v.id == id).for_each(|v| v.held = false);
    }

    /// The sustain pedal of a channel: until it is up again, notes that end sound on.
    pub fn pedal(&mut self, channel: u8, down: bool) {
        if let Some(pedal) = self.pedals.get_mut(channel as usize) {
            *pedal = down;
        }
    }

    /// Where a channel is heard, from 0 for the left over 64 to 127
    pub fn pan(&mut self, channel: u8, to: u8) {
        let angle = (to as f64 / 64.0).min(2.0) * TAU / 8.0;
        if let Some(sides) = self.sides.get_mut(channel as usize) {
            // The same loudness everywhere, and 1 in the middle
            *sides = [angle.cos(), angle.sin()].map(|s| s.max(0.0) * 2f64.sqrt());
        }
    }

    /// `ResetMIDISustain` and `ResetMIDIPan`
    pub fn reset(&mut self) {
        self.pedals = [false; CHANNELS];
        self.sides = [[1.0; 2]; CHANNELS];
    }

    pub fn all_off(&mut self) {
        self.voices.iter_mut().for_each(|v| v.held = false);
    }

    pub fn is_silent(&self) -> bool {
        self.voices.is_empty()
    }

    /// Add up the next samples of all notes, left and right, from -1 to 1.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        for sample in out.iter_mut() {
            let mut sum = [0.0; 2];
            for v in &mut self.voices {
                let mut voice = 0.0;
                for p in &mut v.partials {
                    let next = p.a * p.last - p.b * p.before;
                    (p.before, p.last) = (p.last, next);
                    voice += next;
                }
                if !v.held && !self.pedals[v.channel as usize] {
                    v.release *= self.release;
                }
                v.level *= v.decay;
                let sides = self.sides[v.channel as usize];
                sum[0] += voice * v.release * sides[0];
                sum[1] += voice * v.release * sides[1];
            }
            // Many loud notes at once are squeezed, not cut off.
            *sample = sum.map(|s| s.tanh() as f32);
        }
        self.voices.retain(|v| v.level * v.release > SILENCE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// How much of this frequency there is.
    fn strength(samples: &[f32], frequency: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in samples.iter().enumerate() {
            let n = i as f64 / samples.len() as f64;
            // Hann window
            let s = *s as f64 * (0.5 - 0.5 * (TAU * n).cos());
            let (sin, cos) = (TAU * frequency * i as f64 / RATE as f64).sin_cos();
            re += s * cos;
            im += s * sin;
        }
        re.hypot(im)
    }

    /// The next samples of the left side
    fn left(synth: &mut Synth, count: usize) -> Vec<f32> {
        let mut both = vec![[0.0; 2]; count];
        synth.render(&mut both);
        both.iter().map(|s| s[0]).collect()
    }

    /// With the pedal down a note sounds on, on its channel, and it is on the side it is
    /// panned to.
    #[test]
    fn pedal_and_pan() {
        let mut synth = Synth::new(RATE);
        synth.pedal(3, true);
        synth.pan(3, 127);
        synth.note_on(1, 3, 60, 80);
        synth.note_on(2, 4, 60, 80);
        synth.note_off(1);
        synth.note_off(2);
        let mut both = vec![[0.0; 2]; RATE as usize / 2];
        synth.render(&mut both);
        assert_eq!(synth.voices.len(), 1);
        synth.render(&mut both);
        let loudest = |side: usize| both.iter().map(|s| s[side].abs()).fold(0.0, f32::max);
        assert!(loudest(1) > 0.01 && loudest(0) < 0.05 * loudest(1));
        synth.pedal(3, false);
        synth.render(&mut both);
        assert!(synth.is_silent());
    }

    #[test]
    fn every_key_sounds_at_its_pitch() {
        for key in 21..=108 {
            let mut synth = Synth::new(RATE);
            synth.note_on(0, 0, key, 80);
            let samples = left(&mut synth, RATE as usize / 2);
            // Within 5 cents on the piano's lowest keys, where half a second has only a
            // few cycles, and everywhere else.
            let cents = |c: i32| strength(&samples, frequency(key) * 2f64.powf(c as f64 / 1200.0));
            let best = (-60..=60)
                .step_by(5)
                .max_by(|a, b| cents(*a).total_cmp(&cents(*b)));
            assert!(best.unwrap().abs() <= 5, "key {key}: {best:?} cents off");
        }
    }

    #[test]
    fn a_note_starts_without_a_click_and_ends_when_let_go() {
        let mut synth = Synth::new(RATE);
        synth.note_on(7, 0, 60, 127);
        let samples = left(&mut synth, 4800);
        assert!(samples[0].abs() < 0.05);
        let jump = samples.windows(2).map(|w| (w[1] - w[0]).abs());
        assert!(jump.fold(0.0, f32::max) < 0.1);
        synth.note_off(7);
        left(&mut synth, RATE as usize / 5);
        assert!(synth.is_silent());
    }

    #[test]
    fn too_many_notes_are_not_too_loud() {
        let mut synth = Synth::new(RATE);
        for id in 0..200 {
            synth.note_on(id, 0, 30 + (id % 70) as u8, 127);
        }
        let samples = left(&mut synth, 9600);
        assert!(samples.iter().all(|s| s.abs() <= 1.0 && s.is_finite()));
        assert_eq!(synth.voices.len(), MAX_VOICES);
    }
}
