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
    held: bool,
    /// 1 until let go.
    release: f64,
}

#[derive(Debug)]
pub struct Synth {
    rate: f64,
    voices: Vec<Voice>,
    release: f64,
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
        }
    }

    /// Start a note. `id` is to stop it by.
    pub fn note_on(&mut self, id: u32, key: u8, velocity: u8) {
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
            release: 1.0,
        });
    }

    pub fn note_off(&mut self, id: u32) {
        let voices = self.voices.iter_mut();
        voices.filter(|v| v.id == id).for_each(|v| v.held = false);
    }

    pub fn all_off(&mut self) {
        self.voices.iter_mut().for_each(|v| v.held = false);
    }

    pub fn is_silent(&self) -> bool {
        self.voices.is_empty()
    }

    /// Add up the next samples of all notes, from -1 to 1.
    pub fn render(&mut self, out: &mut [f32]) {
        for sample in out.iter_mut() {
            let mut sum = 0.0;
            for v in &mut self.voices {
                let mut voice = 0.0;
                for p in &mut v.partials {
                    let next = p.a * p.last - p.b * p.before;
                    (p.before, p.last) = (p.last, next);
                    voice += next;
                }
                if !v.held {
                    v.release *= self.release;
                }
                v.level *= v.decay;
                sum += voice * v.release;
            }
            // Many loud notes at once are squeezed, not cut off.
            *sample = sum.tanh() as f32;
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

    #[test]
    fn every_key_sounds_at_its_pitch() {
        for key in 21..=108 {
            let mut synth = Synth::new(RATE);
            synth.note_on(0, key, 80);
            let mut samples = vec![0.0; RATE as usize / 2];
            synth.render(&mut samples);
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
        synth.note_on(7, 60, 127);
        let mut samples = vec![0.0; 4800];
        synth.render(&mut samples);
        assert!(samples[0].abs() < 0.05);
        let jump = samples.windows(2).map(|w| (w[1] - w[0]).abs());
        assert!(jump.fold(0.0, f32::max) < 0.1);
        synth.note_off(7);
        synth.render(&mut vec![0.0; RATE as usize / 5]);
        assert!(synth.is_silent());
    }

    #[test]
    fn too_many_notes_are_not_too_loud() {
        let mut synth = Synth::new(RATE);
        for id in 0..200 {
            synth.note_on(id, 30 + (id % 70) as u8, 127);
        }
        let mut samples = vec![0.0; 9600];
        synth.render(&mut samples);
        assert!(samples.iter().all(|s| s.abs() <= 1.0 && s.is_finite()));
        assert_eq!(synth.voices.len(), MAX_VOICES);
    }
}
