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
/// The same for a slide to another note: some for any, and more for each semitone
const SLIDE: f64 = 250.0;
const SLIDE_EACH: f64 = 60.0;
/// A long note has a longer slide: this part of it, up to a time. No slide takes more than the last one.
const SLIDE_OF_LONG: f64 = 0.4;
const SLIDE_LONGEST: f64 = 1000.0;
const SLIDE_MOST: f64 = 0.75;
/// The part of a slide in which it gets going. Then the pitch goes in a straight line.
const SLIDE_BEGINS: f64 = 0.3;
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
            // It takes what it needs of the note that it leaves, and is there just when that ends.
            let far = self.slide.unsigned_abs() as f64;
            let of_long = (SLIDE_OF_LONG * length).min(SLIDE_LONGEST);
            let takes = (SLIDE + SLIDE_EACH * far).max(of_long);
            let takes = takes.min(SLIDE_MOST * length).max(0.001);
            let t = ((ms - (length - takes)) / takes).clamp(0.0, 1.0);
            let part = match t < SLIDE_BEGINS {
                true => t * t / (2.0 * SLIDE_BEGINS),
                false => t - SLIDE_BEGINS / 2.0,
            };
            let part = part / (1.0 - SLIDE_BEGINS / 2.0);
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

    /// A slide begins gradually, goes in a straight line, and is there when the note ends, never past it.
    #[test]
    fn slides_are_straight_and_on_time() {
        // How long the slide is, by the length of the note and how far it goes
        for (length, slide, takes) in [
            (1000.0, 2, 400.0),
            (1000.0, -5, 550.0),
            (1000.0, 12, 750.0),
            (500.0, 2, 370.0),
            (200.0, 2, 150.0),
            (2000.0, 2, 800.0),
            (8000.0, 2, 1000.0),
        ] {
            let what = format!("{length} {slide}");
            let way = (slide as f64).signum();
            let off = |ms: f64| way * Glide::of([], slide).at(ms, length);
            let far = way * slide as f64;
            let begins = length - takes;
            assert_eq!(off(begins - 1.0), 0.0, "{what}");
            assert!(off(begins + 2.0) > 0.0, "{what}");
            assert!((off(length) - far).abs() < 1e-9, "{what}");
            assert!(off(length + 50.0) <= off(length), "{what}");
            let at: Vec<f64> = (0..=100)
                .map(|i| off(begins + takes * i as f64 / 100.0))
                .collect();
            let steps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
            // Never back, and never faster than in its straight part
            assert!(steps.iter().all(|s| *s > 0.0), "{what}");
            assert!(steps.windows(2).all(|w| w[1] > w[0] - 1e-9), "{what}");
            let even = steps[30];
            assert!(
                steps[30..].iter().all(|s| (s - even).abs() < 1e-9),
                "{what}"
            );
            assert!(steps[0] < 0.1 * even, "{what}");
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
