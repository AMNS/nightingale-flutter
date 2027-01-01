//! How the pitch of a note moves while it is played: bends, slides, falls and the like. The
//! original has none of them.

use crate::ornaments::*;

/// What moves the pitch of a note, or nothing. Each is a modifier's code and its `data`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Glide {
    bend: Option<(u8, i8)>,
    /// A fall or doit, after the note
    away: Option<(u8, i8)>,
    /// A scoop or plop, before it
    into: Option<u8>,
    vibrato: bool,
    /// The vibrato bar
    bar: Option<(u8, i8)>,
    /// How many semitones to the note that it slides to
    slide: i8,
}

/// In milliseconds: how long a finger takes to get there, and when vibrato begins
const MOVE: f64 = 150.0;
/// The same for a slide to another note: some for any, and more for a larger leap, by the square root of its
/// semitones
const SLIDE: f64 = 140.0;
const SLIDE_LEAP: f64 = 40.0;
/// Notes longer than a second have slides that are a little slower, by this power of their length.
const SLIDE_LONGER: f64 = 0.1;
/// It never takes more than this part of the note.
const SLIDE_MOST: f64 = 0.5;
const SCOOP: f64 = 90.0;
const VIBRATO_AFTER: f64 = 120.0;
/// Of vibrato: times a second, and semitones to each side
const VIBRATO_RATE: f64 = 5.5;
const VIBRATO_DEPTH: f64 = 0.25;

impl Glide {
    /// Of modifiers, by their codes and `data`
    pub(super) fn of(mods: impl IntoIterator<Item = (u8, i8)>, slide: i8) -> Self {
        let mut new = Self {
            slide,
            ..Self::default()
        };
        for (code, data) in mods {
            match code {
                code if is_bend(code) => new.bend = Some((code, data)),
                code @ (MOD_FALL | MOD_DOIT) => new.away = Some((code, data)),
                code @ (MOD_SCOOP | MOD_PLOP) => new.into = Some(code),
                code if is_bar(code) => new.bar = Some((code, data)),
                MOD_WAVY => new.vibrato = true,
                _ => {}
            }
        }
        new
    }

    /// How many semitones it is to the note that it slides to, or 0
    pub(super) fn slides(&self) -> i8 {
        self.slide
    }

    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// How many semitones a note is off its pitch, at a time since it began, if it lasts for
    /// `length`. Both are in milliseconds.
    pub(super) fn at(&self, ms: f64, length: f64) -> f64 {
        // How far something is that begins at one time and takes another
        let after = |start: f64, takes: f64| {
            let t = ((ms - start) / takes.max(0.001)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // In a short note there is less time for each.
        let quick = MOVE.min(length / 4.0);
        let mut off = 0.0;
        if let Some((code, quarters)) = self.bend {
            let up = after(quick / 2.0, quick);
            let back = 1.0 - after(length * 0.55, quick);
            off += quarters as f64 / 2.0
                * match code {
                    MOD_BEND => up,
                    MOD_BEND_RELEASE => up * back,
                    MOD_PREBEND_RELEASE => back,
                    _ => 1.0,
                };
        }
        if let Some((code, how_far)) = self.away {
            let takes = (2.0 * MOVE).min(length / 2.0);
            let semitones = [3.0, 5.0, 8.0][how_far.clamp(0, 2) as usize];
            let way = if code == MOD_FALL { -1.0 } else { 1.0 };
            off += way * semitones * after(length - takes, takes);
        }
        if let Some(code) = self.into {
            let way = if code == MOD_SCOOP { -1.0 } else { 1.0 };
            off += way * 2.0 * (1.0 - after(0.0, SCOOP.min(length / 3.0)));
        }
        if self.slide != 0 {
            // In a straight line, and there just when the note ends
            let far = self.slide.unsigned_abs() as f64;
            let takes =
                (SLIDE + SLIDE_LEAP * far.sqrt()) * (length / 1000.0).max(1.0).powf(SLIDE_LONGER);
            let takes = takes.min(SLIDE_MOST * length);
            let part = ((ms - (length - takes)) / takes.max(0.001)).clamp(0.0, 1.0);
            off += self.slide as f64 * part;
        }
        if let Some((code, quarters)) = self.bar {
            let down = match code {
                // Slowly, to the end of the note
                MOD_BAR_DIVE => after(length * 0.25, length * 0.7),
                _ => after(length * 0.3, quick) * (1.0 - after(length * 0.3 + quick, quick)),
            };
            off -= quarters as f64 / 2.0 * down;
        }
        if self.vibrato {
            let turns = (ms - VIBRATO_AFTER).max(0.0) / 1000.0 * VIBRATO_RATE;
            off += VIBRATO_DEPTH * (turns * std::f64::consts::TAU).sin();
        }
        off
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glide(code: u8, data: i8) -> Glide {
        Glide::of([(code, data)], 0)
    }

    /// At the start, a third of the way, and the end of a second
    fn heard(glide: Glide) -> [f64; 3] {
        [0.0, 400.0, 1000.0].map(|ms| (glide.at(ms, 1000.0) * 100.0).round() / 100.0)
    }

    #[test]
    fn where_the_pitch_goes() {
        assert_eq!(heard(glide(MOD_BEND, 4)), [0.0, 2.0, 2.0]);
        assert_eq!(heard(glide(MOD_BEND, 1)), [0.0, 0.5, 0.5]);
        assert_eq!(heard(glide(MOD_BEND_RELEASE, 4)), [0.0, 2.0, 0.0]);
        assert_eq!(heard(glide(MOD_PREBEND, 2)), [1.0, 1.0, 1.0]);
        assert_eq!(heard(glide(MOD_PREBEND_RELEASE, 2)), [1.0, 1.0, 0.0]);
        let dive = heard(glide(MOD_BAR_DIVE, 4));
        assert_eq!((dive[0], dive[2]), (0.0, -2.0));
        assert!(-2.0 < dive[1] && dive[1] < 0.0);
        let dip = glide(MOD_BAR_DIP, 2);
        assert_eq!((dip.at(450.0, 1000.0), dip.at(1000.0, 1000.0)), (-1.0, 0.0));
        assert_eq!(heard(glide(MOD_FALL, 0)), [0.0, 0.0, -3.0]);
        assert_eq!(heard(glide(MOD_DOIT, 2)), [0.0, 0.0, 8.0]);
        assert_eq!(heard(glide(MOD_SCOOP, 0)), [-2.0, 0.0, 0.0]);
        assert_eq!(heard(glide(MOD_PLOP, 0)), [2.0, 0.0, 0.0]);
        assert_eq!(heard(Glide::of([], -5)), [0.0, 0.0, -5.0]);
        assert!(glide(11, 0).is_none());
        let shaken = glide(MOD_WAVY, 0);
        let most = (0..1000).map(|ms| shaken.at(ms as f64, 1000.0).abs());
        assert!((most.fold(0.0, f64::max) - VIBRATO_DEPTH).abs() < 0.01);
    }

    /// A slide goes in a straight line, and is there when the note ends, never past it.
    #[test]
    fn slides_are_straight_and_on_time() {
        // How long the slide is, by the length of the note and how far it goes
        for (length, slide, takes) in [
            (1000.0, 1, 180.0),
            (1000.0, 4, 220.0),
            (1000.0, -9, 260.0),
            (1000.0, 16, 300.0),
            (1_024_000.0, 4, 440.0),
            (500.0, 4, 220.0),
            (200.0, 2, 100.0),
        ] {
            let what = format!("{length} {slide}");
            let far = (slide as f64).abs();
            let off = |ms: f64| (slide as f64).signum() * Glide::of([], slide).at(ms, length);
            assert!(
                off(length - takes).abs() < 1e-9 && off(length - takes + 1.0) > 0.0,
                "{what}"
            );
            for i in 0..=20 {
                let part = i as f64 / 20.0;
                let now = off(length - takes + part * takes);
                assert!((now - part * far).abs() < 1e-9, "{what} {part}");
            }
            assert_eq!(off(length + 50.0), far, "{what}");
        }
    }

    /// Also in notes that are over at once
    #[test]
    fn short_notes_get_there_too() {
        for length in [1.0, 20.0, 80.0] {
            assert!((glide(MOD_BEND, 4).at(length, length) - 2.0).abs() < 0.01);
            assert!((glide(MOD_BEND_RELEASE, 4).at(length, length)).abs() < 0.01);
            assert!((Glide::of([], 7).at(length, length) - 7.0).abs() < 0.01);
        }
    }
}
