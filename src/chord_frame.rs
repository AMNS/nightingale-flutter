//! Chord frames: pictures of a guitar's strings and frets, and where the fingers go.
//!
//! OG's are characters of a font, Seville, one for each chord (`ChordFrameDialog`), and
//! `InsertGraphic` says that they "are compatible with possible extensions to multiple
//! characters". That is what these are: the text of the GRAPHIC says what each string does,
//! from the lowest on.
//!
//! - `x32010`: a fret for each string, `0` if it is open and `x` if it isn't played
//! - `x 10 12 12 11 10`: with spaces, for frets with two digits
//! - `133211 b1`: a barre over the strings from the first to the last that is at fret 1

use std::fmt;

/// There are pictures for this many strings.
pub const STRINGS: std::ops::RangeInclusive<usize> = 3..=6;
/// How many frets are shown
pub const FRETS: u8 = 4;
/// As many as guitars have
const HIGHEST: u8 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordFrame {
    /// The fret of each string, from the lowest on: 0 is open, `None` isn't played.
    pub strings: Vec<Option<u8>>,
    /// The frets with a barre
    pub barres: Vec<u8>,
}

impl ChordFrame {
    /// Read a text like `x32010`, or say what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, String> {
        const FORM: &str = "A chord frame is a fret for each string, from the lowest on, 0 if it \
                            is open, and x if it isn't played, such as x32010 or \
                            x 10 12 12 11 10. A barre goes after that, such as 133211 b1.";
        let form = || FORM.to_string();
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        let is_barre = |w: &&String| w.starts_with('b');
        let count = words.iter().take_while(|w| !is_barre(w)).count();
        let (strings, barres) = words.split_at(count);
        let string = |s: &str| match s {
            "x" => Ok(None),
            s => s.parse::<u8>().map(Some).map_err(|_| form()),
        };
        let strings: Vec<Option<u8>> = match strings {
            [one] => one
                .chars()
                .map(|c| string(&c.to_string()))
                .collect::<Result<_, _>>(),
            several => several.iter().map(|s| string(s)).collect::<Result<_, _>>(),
        }?;
        let barres = barres.iter().map(|b| b[1..].parse().map_err(|_| form()));
        let mut barres: Vec<u8> = barres.collect::<Result<_, _>>()?;
        barres.sort_unstable();
        barres.dedup();
        let frame = Self { strings, barres };
        if !STRINGS.contains(&frame.strings.len()) {
            return Err(form());
        }
        let used = || frame.strings.iter().flatten();
        if used().next().is_none() {
            return Err("A chord frame has to have a string that is played.".into());
        }
        if used().any(|f| *f > HIGHEST) {
            return Err(format!("There are no frets above {HIGHEST}."));
        }
        if used().any(|f| *f >= frame.first_fret() + FRETS) {
            return Err(format!("A chord frame has room for {FRETS} frets only."));
        }
        for &fret in &frame.barres {
            if fret == 0 || frame.barre(fret).is_none() {
                return Err(format!(
                    "A barre at fret {fret} needs two strings there, and none between them \
                     that is open or at a lower fret."
                ));
            }
        }
        Ok(frame)
    }

    /// The highest fret that is shown: 1, unless the chord doesn't fit there.
    pub fn first_fret(&self) -> u8 {
        let fingers = || self.strings.iter().flatten().filter(|f| **f > 0);
        match fingers().max() {
            Some(most) if *most > FRETS => fingers().min().copied().unwrap_or(1),
            _ => 1,
        }
    }

    /// The first and the last string of a barre, counting from 0. `None` if there can't be one.
    pub fn barre(&self, fret: u8) -> Option<(usize, usize)> {
        let here = |s: &Option<u8>| *s == Some(fret);
        let first = self.strings.iter().position(here)?;
        let last = self.strings.iter().rposition(here)?;
        let between = &self.strings[first..=last];
        let free = between.iter().flatten().all(|f| *f >= fret);
        (first < last && free).then_some((first, last))
    }
}

impl fmt::Display for ChordFrame {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let far = self.strings.iter().flatten().any(|f| *f > 9);
        for (i, string) in self.strings.iter().enumerate() {
            if far && i > 0 {
                write!(f, " ")?;
            }
            match string {
                Some(fret) => write!(f, "{fret}")?,
                None => write!(f, "x")?,
            }
        }
        self.barres.iter().try_for_each(|b| write!(f, " b{b}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_and_back() {
        for (text, first) in [
            ("x32010", 1),
            ("133211 b1", 1),
            ("x02220", 1),
            ("0003", 1),
            ("577655 b5", 5),
            ("x 10 12 12 11 10 b10", 10),
            ("x35553 b3", 3),
            // Open strings are at no fret.
            ("0x7650", 5),
        ] {
            let frame = ChordFrame::parse(text).unwrap();
            assert_eq!(frame.to_string(), text);
            assert_eq!(frame.first_fret(), first, "{text}");
        }
        let same = ChordFrame::parse(" X  3 2 0 1 0 ").unwrap();
        assert_eq!(same.to_string(), "x32010");
        assert_eq!(
            ChordFrame::parse("133211 b1").unwrap().barre(1),
            Some((0, 5))
        );
        assert_eq!(
            ChordFrame::parse("x35553 b3").unwrap().barre(3),
            Some((1, 5))
        );
    }

    #[test]
    fn what_is_no_chord_frame() {
        for text in [
            "",
            "A",
            "32",
            "0232100",
            "xxxxxx",
            "x3201é",
            "x32010 b",
            "x32010 é1",
            // Too far apart, or too high
            "150000",
            "25 25 25",
            // No barre is possible.
            "x32010 b0",
            "x32010 b3",
            "x32010 b2",
            "101xxx b1",
        ] {
            assert!(ChordFrame::parse(text).is_err(), "{text}");
        }
    }
}
