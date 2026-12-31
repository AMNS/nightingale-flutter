//! How the loudness of a note changes while it is held: under a hairpin, or after `fp`. The
//! original has none of this.

/// How often it is known, in parts of a note
pub const PARTS: usize = 8;

/// The velocities that a note would have at its start, after each eighth of it, and at its end.
/// All are 0 if it stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swell([u8; PARTS + 1]);

impl Swell {
    /// Nothing, if the difference can hardly be heard
    pub fn of(velocities: [u8; PARTS + 1]) -> Self {
        /// In velocities
        const LEAST: u8 = 6;
        let new = Self(velocities);
        let least = velocities.iter().min().copied().unwrap_or(0);
        match new.loudest() - least >= LEAST {
            true => new,
            false => Self::default(),
        }
    }

    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    pub fn loudest(&self) -> u8 {
        self.0.iter().max().copied().unwrap_or(0)
    }

    /// The velocity at a part of the note, from 0 to 1
    pub fn at(&self, part: f64) -> f64 {
        let at = part.clamp(0.0, 1.0) * PARTS as f64;
        let i = (at as usize).min(PARTS - 1);
        let (from, to) = (self.0[i] as f64, self.0[i + 1] as f64);
        from + (at - i as f64) * (to - from)
    }
}

/// Whether an instrument of General MIDI, from 0, can change how loud a note is that it holds. A
/// piano or guitar can't, and neither can drums.
pub fn can_swell(patch: u8) -> bool {
    matches!(patch,
        // Organs, accordions and harmonica
        16..=23
        // Strings that are bowed, and choirs
        | 40..=44 | 48..=54
        // Brass, reeds and pipes
        | 56..=79
        // Synthesizers, but not all of their effects
        | 80..=95
        // Bagpipe, fiddle and shanai
        | 109..=111)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_from_one_to_the_next() {
        let swell = Swell::of([40, 50, 60, 70, 80, 70, 60, 50, 40]);
        assert_eq!(
            [0.0, 0.0625, 0.5, 1.0].map(|p| swell.at(p)),
            [40.0, 45.0, 80.0, 40.0]
        );
        assert_eq!(swell.loudest(), 80);
        assert!(Swell::of([64, 64, 65, 65, 66, 66, 67, 67, 68]).is_none());
    }
}
