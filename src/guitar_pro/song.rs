//! What a Guitar Pro file says, whatever its version: the little of it that a score has.

use std::collections::HashMap;

/// A piece of music with a staff or more for each instrument
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub words: String,
    pub music: String,
    pub copyright: String,
    /// Whether the first measure is shorter than the others
    pub has_pickup: bool,
    pub bars: Vec<Bar>,
    pub tracks: Vec<Track>,
}

/// What is the same for all instruments in a measure
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub time: (u8, u8),
    /// Sharps, or flats below 0
    pub key: i8,
    pub is_minor: bool,
    pub repeat_starts: bool,
    /// How often it is played, if it is repeated from here
    pub repeat_ends: Option<u8>,
    /// A bit for each time that it is for
    pub endings: u8,
    pub section: String,
    pub is_double: bool,
    pub swing: Swing,
    /// Coda and the like
    pub targets: Vec<&'static str>,
    /// D.C. and the like
    pub jumps: Vec<&'static str>,
    pub tempos: Vec<TempoMark>,
    /// Where all pause, in quarter notes from its start
    pub fermatas: Vec<f64>,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            time: (4, 4),
            key: 0,
            is_minor: false,
            repeat_starts: false,
            repeat_ends: None,
            endings: 0,
            section: String::new(),
            is_double: false,
            swing: Swing::None,
            targets: Vec::new(),
            jumps: Vec::new(),
            tempos: Vec::new(),
            fermatas: Vec::new(),
        }
    }
}

/// Which short notes are played unevenly
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Swing {
    #[default]
    None,
    Eighths,
    Sixteenths,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TempoMark {
    /// Where in its measure, from 0 to 1
    pub at: f64,
    /// In quarter notes a minute
    pub tempo: f64,
    pub text: String,
    pub is_shown: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub name: String,
    pub short_name: String,
    /// From 0
    pub program: u8,
    /// Other programs later on: in which bar, after how many quarter notes there, and from 0
    pub changes: Vec<(usize, f64, u8)>,
    /// From 1
    pub channel: u8,
    pub is_drums: bool,
    /// The MIDI numbers of its drums, if notes say which of these they are
    pub drums: Vec<u8>,
    pub staves: Vec<Staff>,
    /// Whether it is only shown as notation, though it has strings
    pub hides_tab: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Staff {
    /// What the open strings sound like, from the highest. Pianos have none.
    pub strings: Vec<u8>,
    pub capo: u8,
    /// How many octaves notes sound above where they are written
    pub octave: i8,
    pub bars: Vec<StaffBar>,
    pub chords: Vec<Chord>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StaffBar {
    pub clef: Clef,
    pub voices: Vec<Vec<Beat>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Clef {
    #[default]
    Treble,
    Bass,
    Alto,
    Tenor,
    Neutral,
}

/// A chord with its diagram: for each string, from the highest, the fret, or `None` if it isn't
/// played
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chord {
    pub name: String,
    pub first_fret: u8,
    pub frets: Vec<Option<u8>>,
}

/// Notes at one time, or a rest if there are none
#[derive(Debug, Clone, PartialEq)]
pub struct Beat {
    /// 0 for a whole note, 1 for a half note, and so on. -1 is a breve.
    pub value: i8,
    pub dots: u8,
    /// Actual and normal notes
    pub tuplet: (u8, u8),
    pub notes: Vec<Note>,
    /// There is nothing, not even a rest.
    pub is_empty: bool,
    /// If it is before a beat, and takes no time
    pub is_grace: bool,
    pub text: String,
    /// By its index in those of the staff
    pub chord: Option<usize>,
    /// 1 for ppp to 8 for fff, or 0 if it isn't said
    pub dynamic: u8,
    /// Whether a hairpin above it opens
    pub hairpin: Option<bool>,
    pub stroke: Option<Stroke>,
    /// Whether the pick goes up
    pub pick_up: Option<bool>,
    pub hit: Option<Hit>,
    pub fade: Option<Fade>,
    /// Whether a wah pedal is opened or closed
    pub wah: Option<bool>,
    /// A tap on the body of the guitar, and whether the thumb does it
    pub golpe: Option<bool>,
    pub is_rasgueado: bool,
    /// Written as a slash, whatever its notes are
    pub is_slashed: bool,
    /// Of the vibrato bar: where in percent of the beat, and quarter tones
    pub bar: Vec<(f32, f32)>,
    /// Strokes through the stem
    pub tremolo: u8,
    pub vibrato: bool,
    /// By line
    pub lyrics: Vec<String>,
    /// Octaves that it sounds higher than it is written
    pub ottava: i8,
}

impl Default for Beat {
    fn default() -> Self {
        Self {
            value: 2,
            dots: 0,
            tuplet: (1, 1),
            notes: Vec::new(),
            is_empty: false,
            is_grace: false,
            text: String::new(),
            chord: None,
            dynamic: 0,
            hairpin: None,
            stroke: None,
            pick_up: None,
            hit: None,
            fade: None,
            wah: None,
            golpe: None,
            is_rasgueado: false,
            is_slashed: false,
            bar: Vec::new(),
            tremolo: 0,
            vibrato: false,
            lyrics: Vec::new(),
            ottava: 0,
        }
    }
}

impl Beat {
    /// As it is written, in quarter notes
    pub fn written(&self) -> f64 {
        let plain = 4.0 / 2f64.powi(self.value as i32);
        plain * (2.0 - 0.5f64.powi(self.dots as i32))
    }

    /// How long it lasts, in quarter notes
    pub fn length(&self) -> f64 {
        match self.is_grace {
            true => 0.0,
            false => self.written() * self.tuplet.1 as f64 / self.tuplet.0.max(1) as f64,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fade {
    In,
    Out,
    /// In and out again
    Swell,
}

/// How a chord is broken
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stroke {
    pub goes_up: bool,
    /// A brush is one movement of the hand.
    pub is_brush: bool,
}

/// What the right hand does to a string besides plucking it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tap,
    Slap,
    Pop,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    /// From 1 for the highest, or 0 if there are no strings
    pub string: u8,
    pub fret: u8,
    /// What it sounds like if that isn't the string's doing
    pub key: Option<u8>,
    /// The letter and accidental that it is written with
    pub spelling: Option<(char, i8)>,
    pub is_tied: bool,
    /// Tied to the next
    pub ties: bool,
    pub is_dead: bool,
    pub is_ghost: bool,
    pub accent: bool,
    pub heavy_accent: bool,
    pub staccato: bool,
    pub tenuto: bool,
    pub palm_mute: bool,
    pub let_ring: bool,
    /// A hammer-on or pull-off to the next note on the string
    pub hammer: bool,
    pub slide: Slides,
    pub vibrato: bool,
    pub harmonic: Option<Harmonic>,
    /// Where in percent of the note, and quarter tones
    pub bend: Vec<(f32, f32)>,
    pub trill: bool,
    pub ornament: Option<Ornament>,
    /// 0 for the thumb to 4
    pub left_finger: Option<u8>,
    pub right_finger: Option<u8>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Slides {
    /// To the next note on the string
    pub to_next: bool,
    pub out_down: bool,
    pub out_up: bool,
    pub from_below: bool,
    pub from_above: bool,
}

impl Slides {
    /// As versions 5 and later have them
    pub fn from_bits(bits: u32) -> Self {
        Self {
            to_next: bits & 3 != 0,
            out_down: bits & 4 != 0,
            out_up: bits & 8 != 0,
            from_below: bits & 16 != 0,
            from_above: bits & 32 != 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Harmonic {
    pub kind: HarmonicKind,
    /// Frets above the note where the string is touched
    pub up: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarmonicKind {
    Natural,
    Artificial,
    Pinch,
    Tapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ornament {
    Turn,
    InvertedTurn,
    /// With the note above, and with the one below
    UpperMordent,
    LowerMordent,
}

impl Song {
    /// How long a measure is, in quarter notes
    pub(super) fn length(&self, i: usize) -> f64 {
        let (num, denom) = self.bars[i].time;
        let full = 4.0 * num as f64 / denom as f64;
        if i > 0 || !self.has_pickup {
            return full;
        }
        let bars = self.tracks.iter().flat_map(|t| &t.staves);
        let voices = bars.filter_map(|s| s.bars.first()).flat_map(|b| &b.voices);
        // Rests alone are there to fill it.
        let voices = voices.filter(|v| v.iter().any(|b| !b.notes.is_empty()));
        let lengths = voices.map(|v| v.iter().map(Beat::length).sum::<f64>());
        let longest = lengths.fold(0.0, f64::max);
        if longest > 0.0 {
            longest.min(full)
        } else {
            full
        }
    }

    /// Find what notes are tied from, and give them its fret. Files say little more than that they
    /// are tied. One that doesn't come right before isn't one that a score can be tied to.
    pub(super) fn join_ties(&mut self) {
        for staff in self.tracks.iter_mut().flat_map(|t| &mut t.staves) {
            let voices = staff.bars.iter().map(|b| b.voices.len()).max();
            for voice in 0..voices.unwrap_or(0) {
                let mut last: HashMap<u8, u8> = HashMap::new();
                let mut before: Vec<&mut Note> = Vec::new();
                for bar in &mut staff.bars {
                    let Some(beats) = bar.voices.get_mut(voice) else {
                        continue;
                    };
                    take_graces(beats);
                    for beat in beats.iter_mut().filter(|b| !b.is_grace && !b.is_empty) {
                        for note in beat.notes.iter_mut().filter(|n| n.is_tied) {
                            let from = before.iter_mut().find(|n| match note.string {
                                0 => n.key == note.key,
                                string => n.string == string,
                            });
                            note.is_tied = from.is_some();
                            match from {
                                Some(from) => {
                                    from.ties = true;
                                    note.fret = from.fret;
                                    note.is_dead = from.is_dead;
                                }
                                None if note.fret == 0 => {
                                    note.fret = last.get(&note.string).copied().unwrap_or(0);
                                }
                                None => {}
                            }
                        }
                        last.extend(beat.notes.iter().map(|n| (n.string, n.fret)));
                        before = beat.notes.iter_mut().collect();
                    }
                }
            }
        }
    }
}

/// A note that is tied to a grace note is one with it: it is how a quick bend before it is written.
fn take_graces(beats: &mut Vec<Beat>) {
    for i in 1..beats.len() {
        let (before, main) = beats.split_at_mut(i);
        let (Some(grace), Some(main)) = (before.last_mut(), main.first_mut()) else {
            continue;
        };
        if !grace.is_grace || main.is_grace {
            continue;
        }
        grace.notes.retain(|g| {
            let tied = main.notes.iter_mut();
            let Some(note) = { tied }.find(|n| n.is_tied && n.string > 0 && n.string == g.string)
            else {
                return true;
            };
            (note.is_tied, note.fret) = (false, g.fret);
            if note.bend.is_empty() {
                note.bend = g.bend.clone();
            }
            false
        });
    }
    beats.retain(|b| !b.is_grace || !b.notes.is_empty());
}

impl Track {
    /// Put a line of lyrics on the notes of the first voice, from a measure on. Syllables have spaces
    /// or hyphens between them, a `+` is for a space in one, and what is in brackets is a comment.
    pub(super) fn sing(&mut self, line: usize, first_bar: usize, text: &str) {
        let mut is_comment = false;
        let text: String = text
            .chars()
            .filter(|c| {
                is_comment |= *c == '[';
                let keep = !is_comment;
                is_comment &= *c != ']';
                keep
            })
            .collect();
        // One with nothing after a hyphen still goes on.
        let words = text.split([' ', '\n', '\r', '\t']);
        let mut syllables = words.flat_map(|word| {
            let mut parts: Vec<String> = word.split_inclusive('-').map(str::to_owned).collect();
            // Each space more leaves a note out.
            if parts.is_empty() {
                parts.push(String::new());
            }
            parts
        });
        let bars = self.staves.first_mut().map(|s| &mut s.bars);
        let bars = bars.into_iter().flatten().skip(first_bar);
        let beats = bars.flat_map(|b| b.voices.first_mut()).flatten();
        for beat in beats.filter(|b| !b.notes.is_empty() && !b.is_grace) {
            // Nobody sings again what is tied.
            if beat.notes.iter().all(|n| n.is_tied) {
                continue;
            }
            let Some(syllable) = syllables.next() else {
                break;
            };
            beat.lyrics
                .resize(beat.lyrics.len().max(line + 1), String::new());
            beat.lyrics[line] = syllable.replace('+', " ");
        }
    }
}

impl Track {
    /// Have another program from here on, if it isn't what there is already. Bars go forward.
    pub fn change(&mut self, bar: usize, at: f64, program: u8) {
        let now = self.changes.last().map_or(self.program, |c| c.2);
        if program != now && program < 128 {
            self.changes.push((bar, at.max(0.0), program));
        }
    }
}
