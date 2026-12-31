//! The sounds: General MIDI instruments from a SoundFont, played by `rustysynth`. OG has those
//! of the system's synthesizer, `DLSSynth`.

use rustysynth_ext::{SoundFont, Synthesizer, SynthesizerSettings};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// The furthest that the pitch of a channel can move, in semitones
pub const BEND_RANGE: u8 = 24;
/// The name of the file with the sounds
pub const FILE: &str = "FluidR3Mono_GM.sf3";

/// That of MIDI for drums, from 0
const DRUMS: usize = 9;
/// How many channels a synthesizer has for others
const OTHERS: usize = 15;
const VOICES: usize = 128;
const LOUDNESS: f32 = 1.1;
/// Below this nothing can be heard.
const SILENCE: f32 = 1e-4;

/// What the instruments sound like. Reading this takes a second, and copies are free.
#[derive(Clone)]
pub struct Sounds(Arc<SoundFont>);

impl std::fmt::Debug for Sounds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sounds({} instruments)", self.0.get_presets().len())
    }
}

impl Sounds {
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::read(&crate::files::read(path).map_err(|e| e.to_string())?)
    }

    /// From what is in the file
    pub fn read(mut file: &[u8]) -> Result<Self, String> {
        let font = SoundFont::new(&mut file);
        font.map(|f| Self(Arc::new(f))).map_err(|e| e.to_string())
    }
}

/// Any number of channels, each with an instrument
pub struct Synth {
    sounds: Sounds,
    settings: SynthesizerSettings,
    /// Each has the channels of MIDI.
    players: Vec<Synthesizer>,
    /// Channels that have drums
    drums: Vec<u8>,
    /// How many notes there are on a key. It ends with the last.
    held: HashMap<(u8, u8), u32>,
    sides: [Vec<f32>; 2],
    /// Whether nothing was to be heard lately
    quiet: bool,
}

impl Synth {
    pub fn new(sounds: &Sounds, sample_rate: u32) -> Result<Self, String> {
        let mut settings = SynthesizerSettings::new(sample_rate as i32);
        settings.maximum_polyphony = VOICES;
        let mut new = Self {
            sounds: sounds.clone(),
            settings,
            players: Vec::new(),
            drums: Vec::new(),
            held: HashMap::new(),
            sides: [Vec::new(), Vec::new()],
            quiet: true,
        };
        new.need(0)?;
        Ok(new)
    }

    /// Have at least as many synthesizers as this channel needs.
    fn need(&mut self, channel: u8) -> Result<(), String> {
        while self.players.len() <= channel as usize / OTHERS {
            let mut player =
                Synthesizer::new(&self.sounds.0, &self.settings).map_err(|e| e.to_string())?;
            player.set_master_volume(LOUDNESS);
            self.players.push(player);
        }
        Ok(())
    }

    /// The synthesizer of a channel, and the channel there
    fn place(&mut self, channel: u8) -> Option<(&mut Synthesizer, i32)> {
        self.need(channel).ok()?;
        let of_it = channel as usize % OTHERS;
        let there = match self.drums.contains(&channel) {
            true => DRUMS,
            false => of_it + (of_it >= DRUMS) as usize,
        };
        Some((&mut self.players[channel as usize / OTHERS], there as i32))
    }

    fn send(&mut self, channel: u8, command: i32, data: [i32; 2]) {
        if let Some((player, there)) = self.place(channel) {
            player.process_midi_message(there, command, data[0], data[1]);
        }
    }

    /// Give a channel an instrument, from 0.
    pub fn patch(&mut self, channel: u8, patch: u8) {
        self.drums.retain(|c| *c != channel);
        self.send(channel, 0xc0, [patch as i32, 0]);
    }

    /// Give a channel drums, which are one to a key.
    pub fn drums(&mut self, channel: u8) {
        if !self.drums.contains(&channel) {
            self.drums.push(channel);
        }
    }

    pub fn note_on(&mut self, channel: u8, key: u8, velocity: u8) {
        *self.held.entry((channel, key)).or_default() += 1;
        self.quiet = false;
        if let Some((player, there)) = self.place(channel) {
            player.note_on(there, key as i32, velocity as i32);
        }
    }

    pub fn note_off(&mut self, channel: u8, key: u8) {
        if let Some(count) = self.held.get_mut(&(channel, key)) {
            *count -= 1;
            if *count == 0 {
                self.held.remove(&(channel, key));
                if let Some((player, there)) = self.place(channel) {
                    player.note_off(there, key as i32);
                }
            }
        }
    }

    /// The sustain pedal of a channel: until it is up again, notes that end sound on.
    pub fn pedal(&mut self, channel: u8, down: bool) {
        self.send(channel, 0xb0, [0x40, if down { 127 } else { 0 }]);
    }

    /// Where a channel is heard, from 0 for the left over 64 to 127
    pub fn pan(&mut self, channel: u8, to: u8) {
        self.send(channel, 0xb0, [0x0a, to as i32]);
    }

    /// How loud all notes of a channel are, up to 127: MIDI's expression
    pub fn loudness(&mut self, channel: u8, to: u8) {
        self.send(channel, 0xb0, [0x0b, to as i32]);
    }

    /// Move the pitch of all notes of a channel, in cents: hundredths of a semitone.
    pub fn bend(&mut self, channel: u8, cents: i16) {
        const RANGE: i32 = BEND_RANGE as i32;
        // Registered parameter 0 is the range.
        for (controller, to) in [(0x65, 0), (0x64, 0), (0x06, RANGE), (0x26, 0)] {
            self.send(channel, 0xb0, [controller, to]);
        }
        let to = 8192 + cents as i32 * 8192 / (100 * RANGE);
        let to = to.clamp(0, 0x3fff);
        self.send(channel, 0xe0, [to & 0x7f, to >> 7]);
    }

    /// `ResetMIDISustain` and `ResetMIDIPan`, and end all notes.
    pub fn reset(&mut self) {
        self.held.clear();
        for player in &mut self.players {
            player.note_off_all(false);
            player.reset_all_controllers();
            for channel in 0..16 {
                player.process_midi_message(channel, 0xb0, 0x0a, 64);
            }
        }
    }

    pub fn is_silent(&self) -> bool {
        self.quiet && self.held.is_empty()
    }

    /// The next samples, left and right, from -1 to 1. `out` is overwritten.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        out.fill([0.0; 2]);
        if self.is_silent() {
            return;
        }
        for side in &mut self.sides {
            side.resize(side.len().max(out.len()), 0.0);
        }
        let [left, right] = &mut self.sides;
        let (left, right) = (&mut left[..out.len()], &mut right[..out.len()]);
        for player in &mut self.players {
            player.render(left, right);
            for ((out, l), r) in out.iter_mut().zip(&*left).zip(&*right) {
                out[0] += l;
                out[1] += r;
            }
        }
        let mut loudest = 0f32;
        for sample in out.iter_mut() {
            loudest = loudest.max(sample[0].abs()).max(sample[1].abs());
            // Many loud notes at once are squeezed, not cut off.
            *sample = sample.map(squeeze);
        }
        // A few samples can be near 0 in the middle of a note.
        self.quiet = loudest < SILENCE && out.len() >= 32;
    }
}

/// As it is up to 0.7, and from there on closer and closer to 1
fn squeeze(s: f32) -> f32 {
    const FROM: f32 = 0.7;
    let over = s.abs() - FROM;
    match over > 0.0 {
        true => s.signum() * (FROM + (1.0 - FROM) * (over / (1.0 - FROM)).tanh()),
        false => s,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::f64::consts::TAU;
    use std::sync::OnceLock;

    const RATE: u32 = 48_000;

    /// Those that come with the application
    pub(crate) fn sounds() -> &'static Sounds {
        static SOUNDS: OnceLock<Sounds> = OnceLock::new();
        SOUNDS.get_or_init(|| {
            let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/nightingale/assets/sounds");
            Sounds::load(&Path::new(dir).join(FILE)).unwrap()
        })
    }

    /// Cycles per second of a MIDI note
    pub(crate) fn frequency(key: u8) -> f64 {
        440.0 * 2f64.powf((key as f64 - 69.0) / 12.0)
    }

    /// How much of this frequency there is
    pub(crate) fn strength(samples: &[f32], rate: u32, frequency: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in samples.iter().enumerate() {
            let n = i as f64 / samples.len() as f64;
            // Hann window
            let s = *s as f64 * (0.5 - 0.5 * (TAU * n).cos());
            let (sin, cos) = (TAU * frequency * i as f64 / rate as f64).sin_cos();
            re += s * cos;
            im += s * sin;
        }
        re.hypot(im)
    }

    fn synth() -> Synth {
        Synth::new(sounds(), RATE).unwrap()
    }

    fn next(synth: &mut Synth, seconds: f64) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; (seconds * RATE as f64) as usize];
        synth.render(&mut out);
        out
    }

    fn left(samples: &[[f32; 2]]) -> Vec<f32> {
        samples.iter().map(|s| s[0]).collect()
    }

    fn loudness(samples: &[[f32; 2]], side: usize) -> f64 {
        let sum: f64 = samples.iter().map(|s| (s[side] as f64).powi(2)).sum();
        (sum / samples.len() as f64).sqrt()
    }

    /// A violin doesn't die away while it is held, and a piano does.
    #[test]
    fn instruments_sustain_as_they_should() {
        let later = |patch| {
            let mut synth = synth();
            synth.patch(1, patch);
            synth.note_on(1, 72, 80);
            let first = loudness(&next(&mut synth, 1.0), 0);
            next(&mut synth, 3.0);
            loudness(&next(&mut synth, 1.0), 0) / first
        };
        let (piano, violin, flute) = (later(0), later(40), later(73));
        assert!(piano < 0.3, "{piano}");
        assert!(violin > 0.6 && flute > 0.6, "{violin} {flute}");
    }

    #[test]
    fn keys_sound_at_their_pitch() {
        for (patch, keys) in [(0, 33..=96), (40, 55..=90), (56, 55..=82), (73, 60..=90)] {
            for key in keys.step_by(5) {
                let mut synth = synth();
                synth.patch(1, patch);
                synth.note_on(1, key, 80);
                next(&mut synth, 0.1);
                let samples = left(&next(&mut synth, 0.5));
                let at = |by: i32| strength(&samples, RATE, frequency((key as i32 + by) as u8));
                assert!(at(0) > 2.0 * at(1).max(at(-1)), "{patch} {key}");
            }
        }
    }

    #[test]
    fn a_note_ends_when_the_last_on_its_key_does() {
        let mut synth = synth();
        assert!(synth.is_silent());
        synth.note_on(1, 60, 80);
        synth.note_on(1, 60, 80);
        synth.note_off(1, 60);
        next(&mut synth, 0.5);
        assert!(!synth.is_silent());
        synth.note_off(1, 60);
        // The room rings on for a while.
        for _ in 0..10 {
            next(&mut synth, 1.0);
        }
        assert!(synth.is_silent());
    }

    /// With the pedal down a note sounds on, on its channel, and it is on the side that it is
    /// panned to.
    #[test]
    fn pedal_and_pan() {
        let mut synth = synth();
        synth.pan(3, 127);
        synth.pedal(3, true);
        synth.note_on(3, 60, 80);
        synth.note_off(3, 60);
        next(&mut synth, 1.0);
        let samples = next(&mut synth, 0.5);
        assert!(loudness(&samples, 1) > 5.0 * loudness(&samples, 0));
        let before = loudness(&samples, 1);
        synth.pedal(3, false);
        next(&mut synth, 1.0);
        assert!(loudness(&next(&mut synth, 0.5), 1) < before / 5.0);
    }

    /// More than MIDI has channels for
    #[test]
    fn many_parts_have_their_own_instruments() {
        let mut synth = synth();
        for channel in 0..40 {
            synth.patch(channel, 73);
        }
        synth.patch(39, 0);
        synth.drums(20);
        assert_eq!(synth.players.len(), 3);
        // The flute is still there after four seconds, and the piano and the drum are not.
        for (channel, lasts) in [(38, true), (39, false), (20, false)] {
            synth.note_on(channel, 76, 80);
            next(&mut synth, 4.0);
            let loud = loudness(&next(&mut synth, 0.5), 0);
            assert_eq!(loud > 0.01, lasts, "{channel}: {loud}");
            synth.reset();
            next(&mut synth, 4.0);
        }
    }

    #[test]
    fn too_many_notes_are_not_too_loud() {
        let mut synth = synth();
        for i in 0..200 {
            synth.note_on(i % 8, 30 + i % 70, 127);
        }
        let samples = next(&mut synth, 0.5);
        assert!(samples.iter().flatten().all(|s| s.abs() <= 1.0));
    }
}
