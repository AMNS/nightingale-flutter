//! Import MIDI File (OG CFilesEditor/MIDIFOpen.cp): a Standard MIDI File as a score, with one
//! part of one staff for each track, and one voice on it. The notes are moved to a grid, and
//! written with the values and ties that their places in the measure call for.
//!
//! The result is a Notelist, which is opened like any other.

use crate::edit::form::{Answers, Form};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

/// Ticks of a quarter note in scores
const QUARTER: i32 = 480;
const WHOLE: i32 = 4 * QUARTER;
/// The shortest note there is, a 128th
const SHORTEST: i32 = 15;
/// Notelist codes of clefs
const TREBLE_CLEF: u8 = 3;
const BASS_CLEF: u8 = 10;
const PERC_CLEF: u8 = 12;
const MIDDLE_C: u64 = 60;
/// `MAXSTAVES`
const MAX_TRACKS: usize = 64;

/// Grids to choose from: how much of a whole note each step is
const GRIDS: [(&str, i32); 5] = [
    ("Quarter notes", 4),
    ("Eighth notes", 8),
    ("16th notes", 16),
    ("32nd notes", 32),
    ("No quantization", 128),
];
/// To begin with
const USUAL_GRID: usize = 2;

/// Codes of accidentals
const FLAT: u8 = 2;
const NATURAL: u8 = 3;
const SHARP: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Note {
    /// In ticks of a score
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) key: u8,
    pub(crate) velocity: u8,
}

/// What was recorded for one staff.
#[derive(Debug, Clone, Default)]
pub(crate) struct Recorded {
    /// In order
    pub(crate) notes: Vec<Note>,
    /// Code of its clef
    pub(crate) clef: u8,
    /// Whether black keys are flats
    pub(crate) flats: bool,
}

/// The choices of the Transcribe Recording dialog: which of the grids, and whether to look
/// for triplets
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Quantum {
    pub(crate) grid: usize,
    pub(crate) triplets: bool,
}

/// What the grids are called
pub(crate) fn grid_names() -> Vec<String> {
    GRIDS.iter().map(|g| g.0.to_string()).collect()
}

/// `Time2LDurQuantum` for all of them: the coarsest grid that they fit, "*3" if it takes
/// triplets, or "(none)"
fn grid_of(times: impl Iterator<Item = f64>) -> String {
    const NAMES: [&str; 8] = [
        "wholes", "halves", "quarters", "eighths", "16ths", "32nds", "64ths", "128ths",
    ];
    let mut finest = 0;
    let mut triplets = false;
    for time in times {
        // The coarsest that this one fits, and whether it's one of triplets
        let fits = |thirds: bool| {
            (0..NAMES.len()).find(|&i| {
                let grid = 4.0 * QUARTER as f64 / (1 << i) as f64;
                let grid = if thirds { grid * 2.0 / 3.0 } else { grid };
                let off = time / grid;
                (off - off.round()).abs() * grid < 0.01
            })
        };
        match (fits(false), fits(true)) {
            (Some(i), _) => finest = finest.max(i),
            (None, Some(i)) => {
                finest = finest.max(i);
                triplets = true;
            }
            _ => return "(none)".into(),
        }
    }
    format!("{}{}", NAMES[finest], if triplets { "*3" } else { "" })
}

/// Recorded notes as a Notelist (`QuantAllVoices`). `times` are the time signatures: when,
/// numerator and denominator.
pub(crate) fn transcribe(
    staves: Vec<Recorded>,
    times: Vec<(f64, i32, i32)>,
    how: Quantum,
    most_bars: usize,
) -> String {
    let track = |s: Recorded| Track {
        notes: s.notes,
        written: Some((s.clef, s.flats)),
        ..Track::default()
    };
    let file = MidiFile {
        tracks: staves.into_iter().map(track).collect(),
        times,
        ..MidiFile::default()
    };
    let grid = GRIDS[how.grid.min(GRIDS.len() - 1)].1;
    file.write(WHOLE / grid, how.triplets, false, most_bars).0
}

/// What a controller does that has a symbol in a score
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Pedal(bool),
    Pan(u8),
}

#[derive(Debug, Clone, Default)]
struct Track {
    name: String,
    channel: u8,
    program: Option<u8>,
    notes: Vec<Note>,
    /// What its controllers do, and when
    controls: Vec<(f64, Control)>,
    /// Its clef, and whether black keys are flats, if that is known
    written: Option<(u8, bool)>,
}

impl Track {
    fn is_drums(&self) -> bool {
        self.channel == 10
    }
}

/// Which drums there are, by when they begin, their staff, and the pitch that they are written with
pub(crate) type Drums = HashMap<(i32, i8, u8), u8>;

/// What is in one track of a file, as “Info…” shows it (`GetTrackInfo`)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackInfo {
    pub notes: usize,
    /// Notes longer than OG can handle
    pub too_long: usize,
    /// From 1 to 16
    pub channels: Vec<u8>,
    /// The coarsest grid that all attacks fit, if there are notes and there is one
    pub grid: String,
    /// In the file's own ticks
    pub end: u64,
}

/// What is in a MIDI file
#[derive(Debug, Clone, Default)]
pub struct MidiFile {
    tracks: Vec<Track>,
    /// Time, numerator and denominator
    times: Vec<(f64, i32, i32)>,
    /// Time, and how many sharps, or flats if negative
    keys: Vec<(f64, i32)>,
    /// Time, and quarter notes per minute
    tempi: Vec<(f64, f64)>,
    /// For each quarter note in the file
    ticks: u32,
    /// All tracks in the file, also those without notes
    infos: Vec<TrackInfo>,
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn number(&mut self, bytes: usize) -> Option<usize> {
        let all = self.take(bytes)?;
        Some(all.iter().fold(0, |n, &b| n << 8 | b as usize))
    }

    fn variable(&mut self) -> Option<u32> {
        let mut n = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            n = n << 7 | (b & 0x7F) as u32;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }
}

/// Whether these are the contents of a MIDI file
pub fn is_midi(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MThd")
}

impl MidiFile {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        const BAD: &str = "This isn't a MIDI file that can be read.";
        let mut all = Bytes(bytes);
        if all.take(4) != Some(b"MThd") {
            return Err(BAD.into());
        }
        let length = all.number(4).ok_or(BAD)?;
        let mut header = Bytes(all.take(length).ok_or(BAD)?);
        let format = header.number(2).ok_or(BAD)?;
        let _tracks = header.number(2).ok_or(BAD)?;
        let division = header.number(2).ok_or(BAD)?;
        if division & 0x8000 != 0 || division == 0 {
            return Err("This MIDI file has its times in frames of film, not in beats.".into());
        }
        if format > 1 {
            return Err("This MIDI file holds separate patterns, not a piece.".into());
        }
        let scale = QUARTER as f64 / division as f64;
        let mut file = Self {
            ticks: division as u32,
            ..Self::default()
        };
        while let Some(kind) = all.take(4) {
            let Some(length) = all.number(4) else { break };
            // The last one may be cut short.
            let length = length.min(all.0.len());
            let chunk = all.take(length).ok_or(BAD)?;
            if kind == b"MTrk" {
                file.read_track(chunk, scale);
            }
        }
        if file.tracks.is_empty() {
            return Err("This MIDI file has no notes.".into());
        }
        file.times.sort_by(|a, b| a.0.total_cmp(&b.0));
        file.keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        file.tempi.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(file)
    }

    /// Notes of different channels go to different parts, which matters for files that have
    /// all in one track.
    fn read_track(&mut self, bytes: &[u8], scale: f64) {
        let mut bytes = Bytes(bytes);
        let mut ticks = 0u64;
        let mut status = 0;
        let mut name = String::new();
        let mut channels: BTreeMap<u8, Track> = BTreeMap::new();
        let mut on: Vec<(u8, u8, f64, u8)> = Vec::new();
        // What is damaged ends the track.
        while let Some(delta) = bytes.variable() {
            ticks += delta as u64;
            let now = ticks as f64 * scale;
            let Some(&next) = bytes.0.first() else { break };
            if next & 0x80 != 0 {
                status = next;
                bytes.byte();
            }
            let channel = status & 0x0F;
            let data = match status & 0xF0 {
                0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => bytes.take(2),
                0xC0 | 0xD0 => bytes.take(1),
                0xF0 if status == 0xFF => {
                    let (kind, length) = (bytes.byte(), bytes.variable());
                    let Some(data) = length.and_then(|n| bytes.take(n as usize)) else {
                        break;
                    };
                    self.read_meta(kind.unwrap_or(0), data, now, &mut name);
                    status = 0;
                    continue;
                }
                0xF0 => {
                    let length = bytes.variable();
                    if length.and_then(|n| bytes.take(n as usize)).is_none() {
                        break;
                    }
                    status = 0;
                    continue;
                }
                _ => break,
            };
            let Some(data) = data else { break };
            match status & 0xF0 {
                0x90 | 0x80 => {
                    let key = data[0] & 0x7F;
                    // A note on again ends the one before.
                    if let Some(i) = on.iter().position(|n| (n.0, n.1) == (channel, key)) {
                        let (_, _, start, velocity) = on.remove(i);
                        let track = channels.entry(channel).or_default();
                        track.notes.push(Note {
                            start,
                            end: now,
                            key,
                            velocity,
                        });
                    }
                    if status & 0xF0 == 0x90 && data[1] > 0 {
                        on.push((channel, key, now, data[1] & 0x7F));
                    }
                }
                0xB0 => {
                    let new = match data[0] {
                        64 => Control::Pedal(data[1] > 63),
                        10 => Control::Pan(data[1] & 0x7F),
                        _ => continue,
                    };
                    let track = channels.entry(channel).or_default();
                    let same_kind = |c: &Control| {
                        matches!(c, Control::Pedal(_)) == matches!(new, Control::Pedal(_))
                    };
                    let last = track.controls.iter().rev().map(|c| c.1).find(same_kind);
                    // Pedals begin up.
                    if last.unwrap_or(Control::Pedal(false)) != new {
                        track.controls.push((now, new));
                    }
                }
                0xC0 => {
                    let track = channels.entry(channel).or_default();
                    track.program.get_or_insert(data[0] & 0x7F);
                }
                _ => {}
            }
        }
        let end = ticks as f64 * scale;
        for (channel, key, start, velocity) in on {
            let track = channels.entry(channel).or_default();
            track.notes.push(Note {
                start,
                end,
                key,
                velocity,
            });
        }
        channels.retain(|_, t| !t.notes.is_empty());
        let notes: Vec<&Note> = channels.values().flat_map(|t| &t.notes).collect();
        self.infos.push(TrackInfo {
            notes: notes.len(),
            too_long: notes.iter().filter(|n| n.end - n.start > 65535.0).count(),
            channels: channels.keys().map(|c| c + 1).collect(),
            grid: match notes.is_empty() {
                true => String::new(),
                false => grid_of(notes.iter().map(|n| n.start)),
            },
            end: ticks,
        });
        drop(notes);
        let several = channels.len() > 1;
        for (channel, mut track) in channels {
            track.channel = channel + 1;
            track.name = match several {
                true => format!("{name} {}", channel + 1).trim().into(),
                false => name.clone(),
            };
            track.notes.sort_by(|a, b| a.start.total_cmp(&b.start));
            self.tracks.push(track);
        }
    }

    fn read_meta(&mut self, kind: u8, data: &[u8], now: f64, name: &mut String) {
        match (kind, data) {
            (0x03, _) if name.is_empty() => {
                let text = String::from_utf8_lossy(data);
                *name = text.trim().trim_end_matches('\0').to_string();
            }
            (0x51, [a, b, c]) => {
                let micro = (*a as u32) << 16 | (*b as u32) << 8 | *c as u32;
                if micro > 0 {
                    self.tempi.push((now, 60_000_000.0 / micro as f64));
                }
            }
            (0x58, [num, power, ..]) if (1..=99).contains(num) && *power <= 6 => {
                self.times.push((now, *num as i32, 1 << power));
            }
            (0x59, [sharps, ..]) => {
                let sharps = *sharps as i8 as i32;
                if sharps.abs() <= 7 {
                    self.keys.push((now, sharps));
                }
            }
            _ => {}
        }
    }

    fn count(&self) -> usize {
        self.tracks.iter().map(|t| t.notes.len()).sum()
    }

    /// `MFInfoDialog`: what the whole file has, the heads of the table, and its rows. All but
    /// the first have their columns between tabs.
    pub fn info(&self) -> Vec<String> {
        let end = self.infos.iter().map(|t| t.end).max().unwrap_or(0);
        let mut lines = vec![
            format!(
                "{} ticks per quarter. Approx. {} quarters.",
                self.ticks,
                end / self.ticks.max(1) as u64
            ),
            "Track\tNotes\tToo long\tGrid\tEnd\tChannels with notes".to_owned(),
        ];
        lines.extend(self.infos.iter().zip(1..).map(|(t, n)| {
            let channels: Vec<_> = t.channels.iter().map(|c| c.to_string()).collect();
            let too_long = match t.notes {
                0 => String::new(),
                _ => t.too_long.to_string(),
            };
            format!(
                "{n}\t{}\t{too_long}\t{}\t{}\t{}",
                t.notes,
                t.grid,
                t.end,
                channels.join(" ")
            )
        }));
        lines
    }

    /// `TranscribeMIDI` dialog. `name` is the file's.
    pub fn form(&self, name: &str) -> Form {
        Form::new("Import MIDI File")
            .note(format!(
                "MIDI file \u{201c}{name}\u{201d} contains {} notes in {} tracks.",
                self.count(),
                self.tracks.len()
            ))
            .menu("Quantize to", grid_names(), USUAL_GRID)
            .check("Recognize triplets", true)
            .check("Guess beams by beat", false)
            .check("Add clef changes", true)
            .number("Transcribe only the first", 999, 1, 999)
            .after("bars.")
    }

    /// The names, channels and patches of the parts, in order
    pub fn parts(&self) -> impl Iterator<Item = (&str, u8, Option<u8>)> {
        let tracks = self.tracks.iter().take(MAX_TRACKS);
        tracks.map(|t| (t.name.as_str(), t.channel, t.program))
    }

    /// What the controllers of each part do that has a symbol, and when, in ticks
    pub fn controls(&self) -> impl Iterator<Item = &[(f64, Control)]> {
        let tracks = self.tracks.iter().take(MAX_TRACKS);
        tracks.map(|t| t.controls.as_slice())
    }

    /// `MIDNight2Night`: the file as a Notelist, with the answers to the form, and whether to
    /// beam it
    pub(crate) fn to_notelist(&self, asked: &mut Answers) -> (String, Drums, bool) {
        let grid = GRIDS[asked.choice().min(GRIDS.len() - 1)].1;
        let triplets = asked.is_on();
        let beams = asked.is_on();
        let clefs = asked.is_on();
        let bars = asked.number().max(1) as usize;
        let (text, drums) = self.write(WHOLE / grid, triplets, clefs, bars);
        (text, drums, beams)
    }
}

// ── Measures ────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
struct Bar {
    start: i32,
    num: i32,
    denom: i32,
    sharps: i32,
}

impl Bar {
    fn length(&self) -> i32 {
        self.num * WHOLE / self.denom
    }

    fn end(&self) -> i32 {
        self.start + self.length()
    }

    /// 6/8 and the like
    fn is_compound(&self) -> bool {
        self.denom >= 8 && self.num % 3 == 0 && self.num > 3
    }

    fn beat(&self) -> i32 {
        match self.is_compound() {
            true => 3 * WHOLE / self.denom,
            false => WHOLE / self.denom,
        }
    }
}

/// A note, chord or rest, between two times
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    start: i32,
    end: i32,
    /// Empty for a rest
    keys: Vec<(u8, u8)>,
    tied_left: bool,
    tied_right: bool,
}

/// One as it is written: its value, and what tuplet it is in, if any
#[derive(Debug, Clone, PartialEq)]
struct Written {
    piece: Piece,
    dur: i8,
    dots: u8,
    tuplet: Option<i32>,
}

/// A value for a length, if there is one: 2 is a whole note, 3 a half and so on.
fn value(length: i32) -> Option<(i8, u8)> {
    (0..8).find_map(|i| {
        let plain = WHOLE >> i;
        if length == plain {
            Some((2 + i as i8, 0))
        } else if length * 2 == plain * 3 && plain > SHORTEST {
            Some((2 + i as i8, 1))
        } else {
            None
        }
    })
}

/// Where to break what goes from `a` to `b` in a measure, if it can't be one note there
fn break_at(bar: &Bar, a: i32, b: i32, rest: bool) -> Option<i32> {
    let length = b - a;
    let whole_bar = a == 0 && b == bar.length();
    let beat = bar.beat();
    let next_beat = (a / beat + 1) * beat;
    if value(length).is_some() && whole_bar {
        return None;
    }
    if bar.is_compound() {
        if a % beat == 0 && length % beat == 0 && value(length).is_some() {
            return None;
        }
        if b > next_beat {
            // As many whole beats as one note can have
            let beats = (a % beat == 0)
                .then(|| (b / beat) * beat)
                .filter(|&m| m > a && m < b);
            return Some(beats.unwrap_or(next_beat));
        }
        if value(length).is_some() {
            return None;
        }
        let unit = beat / 3;
        return Some(match (a / unit + 1) * unit {
            at if at < b => at,
            _ => a + largest(length),
        });
    }
    if let Some((dur, dots)) = value(length) {
        let plain = WHOLE >> (dur - 2);
        let half = 2 * WHOLE / 4;
        let crosses_middle = bar.num % 2 == 0 && bar.length() == 2 * half && a < half && b > half;
        let aligned = a % plain == 0 || !rest && dots == 1 && b % (2 * plain) == 0;
        // A quarter, a half and a quarter
        if !rest && (a, b, bar.length()) == (QUARTER, 3 * QUARTER, WHOLE) {
            return None;
        }
        // Syncopation, as an eighth, a quarter and an eighth
        let offbeat = !rest && dots == 0 && a % (plain / 2).max(1) == 0;
        let starts_middle = a % half == 0 || !crosses_middle;
        if (aligned || offbeat) && (starts_middle || a % plain == 0 && plain > half) {
            return None;
        }
        if aligned && !rest && a % beat == 0 && !crosses_middle {
            return None;
        }
    }
    // At the strongest place inside
    let mut unit = WHOLE;
    while unit >= SHORTEST {
        let at = (a / unit + 1) * unit;
        if at < b {
            return Some(at);
        }
        unit /= 2;
    }
    Some(a + largest(length)).filter(|&m| m < b)
}

/// The longest plain value that isn't longer
fn largest(length: i32) -> i32 {
    let all = (0..8).map(|i| WHOLE >> i);
    all.into_iter().find(|&l| l <= length).unwrap_or(length)
}

fn write_plain(bar: &Bar, piece: Piece, out: &mut Vec<Written>) {
    let (a, b) = (piece.start - bar.start, piece.end - bar.start);
    let rest = piece.keys.is_empty();
    if let Some(at) = break_at(bar, a, b, rest).filter(|&m| m > a && m < b) {
        let (first, second) = cut(piece, bar.start + at);
        write_plain(bar, first, out);
        write_plain(bar, second, out);
        return;
    }
    let (dur, dots) = value(b - a).unwrap_or((9, 0));
    out.push(Written {
        piece,
        dur,
        dots,
        tuplet: None,
    });
}

fn cut(piece: Piece, at: i32) -> (Piece, Piece) {
    let sounds = !piece.keys.is_empty();
    let second = Piece {
        start: at,
        tied_left: sounds,
        ..piece.clone()
    };
    let first = Piece {
        end: at,
        tied_right: sounds,
        ..piece
    };
    (first, second)
}

/// What fills a beat of triplets, 3 in the time of 2, or 6 in the time of 4 if there is
/// anything shorter
fn write_triplets(beat: i32, pieces: Vec<Piece>, out: &mut Vec<Written>) {
    let long = QUARTER / 3;
    let six = pieces.iter().any(|p| (p.end - beat) % long != 0);
    // As written, a triplet's notes are half as long again.
    for mut piece in pieces {
        loop {
            let length = (piece.end - piece.start) * 3 / 2;
            if let Some((dur, dots)) = value(length) {
                out.push(Written {
                    piece,
                    dur,
                    dots,
                    tuplet: Some(if six { 6 } else { 3 }),
                });
                break;
            }
            let (first, second) = {
                let at = piece.start + largest(length) * 2 / 3;
                cut(piece, at)
            };
            let length = (first.end - first.start) * 3 / 2;
            let (dur, dots) = value(length).unwrap_or((5, 0));
            out.push(Written {
                piece: first,
                dur,
                dots,
                tuplet: Some(if six { 6 } else { 3 }),
            });
            piece = second;
        }
    }
}

// ── Quantizing ──────────────────────────────────────────────────

fn nearest(time: f64, from: i32, step: i32) -> i32 {
    from + ((time - from as f64) / step as f64).round() as i32 * step
}

/// The quarter notes that are triplets: their starts, and how long each step is there
fn triplet_beats(notes: &[Note], bars: &[Bar], grid: i32) -> BTreeMap<i32, i32> {
    let mut found = BTreeMap::new();
    let step = if grid < QUARTER / 2 {
        QUARTER / 6
    } else {
        QUARTER / 3
    };
    for bar in bars.iter().filter(|b| !b.is_compound()) {
        let mut beat = bar.start;
        while beat + QUARTER <= bar.end() {
            let (from, to) = (beat as f64, (beat + QUARTER) as f64);
            let first = notes.partition_point(|n| n.start < from - step as f64 / 2.0);
            let here = notes[first..].iter().take_while(|n| n.start < to);
            let (mut plain, mut triplet, mut inside) = (0.0, 0.0, 0);
            for n in here {
                plain += (n.start - nearest(n.start, beat, grid) as f64).abs();
                let at = nearest(n.start, beat, step);
                triplet += (n.start - at as f64).abs();
                inside += ((at - beat) % (QUARTER / 2) != 0) as i32;
            }
            if inside > 0 && triplet < plain * 0.7 {
                // Sixths only where there is something between the thirds
                let here = notes[first..].iter().take_while(|n| n.start < to);
                let third = QUARTER / 3;
                let thirds = here.map(|n| (n.start - nearest(n.start, beat, third) as f64).abs());
                let sixths = thirds.fold(0.0, f64::max) > step as f64 / 2.0;
                found.insert(beat, if sixths { step } else { third });
            }
            beat += QUARTER;
        }
    }
    found
}

/// One voice of a track: notes and rests from beginning to end, without gaps
fn quantize(notes: &[Note], end: i32, grid: i32, triplets: &BTreeMap<i32, i32>) -> Vec<Piece> {
    let place = |time: f64| -> i32 {
        let after = triplets.range(..=time as i32).next_back();
        let near = match after {
            Some((&beat, &step)) if time < (beat + QUARTER) as f64 => (beat, step),
            _ => (0, grid),
        };
        nearest(time, near.0, near.1)
    };
    let step_at = |time: i32| {
        let after = triplets.range(..=time).next_back();
        let step = after.filter(|(&beat, _)| time < beat + QUARTER);
        step.map_or(grid, |(_, &step)| step)
    };
    // Those that begin together are a chord.
    let mut starts: BTreeMap<i32, Vec<Note>> = BTreeMap::new();
    for n in notes {
        let at = place(n.start);
        if at < end {
            let chord = starts.entry(at).or_default();
            if !chord.iter().any(|c| c.key == n.key) {
                chord.push(*n);
            }
        }
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut now = 0;
    let times: Vec<i32> = starts.keys().copied().collect();
    let rest = |start, end| Piece {
        start,
        end,
        keys: Vec::new(),
        tied_left: false,
        tied_right: false,
    };
    for (i, (start, chord)) in starts.into_iter().enumerate() {
        let next = times.get(i + 1).copied().unwrap_or(end);
        if start > now {
            pieces.push(rest(now, start));
        }
        // It ends when the longest does, or when the next begins. A short gap is just how it
        // is played.
        let longest = chord.iter().map(|n| n.end - n.start).fold(0.0, f64::max);
        let step = step_at(start);
        let gap = (next - start) as f64 - longest;
        let stop = if gap < step as f64 || gap < 0.3 * (next - start) as f64 {
            next
        } else {
            place(start as f64 + longest).clamp(start + step, next.max(start + step))
        };
        let stop = stop.min(next);
        let mut keys: Vec<(u8, u8)> = chord.iter().map(|n| (n.key, n.velocity)).collect();
        keys.sort_unstable();
        pieces.push(Piece {
            start,
            end: stop,
            keys,
            tied_left: false,
            tied_right: false,
        });
        now = stop;
    }
    if now < end {
        pieces.push(rest(now, end));
    }
    pieces
}

/// The pieces of one measure, as they are written
fn write_bar(bar: &Bar, pieces: &[Piece], triplets: &BTreeMap<i32, i32>) -> Vec<Written> {
    if pieces.iter().all(|p| p.keys.is_empty()) {
        // A whole-measure rest
        let start = bar.start;
        return vec![Written {
            piece: Piece {
                start,
                end: bar.end(),
                keys: Vec::new(),
                tied_left: false,
                tied_right: false,
            },
            dur: -1,
            dots: 0,
            tuplet: None,
        }];
    }
    let mut out = Vec::new();
    let mut left: Vec<Piece> = pieces.to_vec();
    left.reverse();
    let next_triplet = |from: i32| triplets.range(from..bar.end()).next().map(|t| *t.0);
    while let Some(piece) = left.pop() {
        let beat = triplets.range(..=piece.start).next_back().map(|t| *t.0);
        let beat = beat.filter(|&b| piece.start < b + QUARTER);
        // Only if something begins or ends inside of it
        let divided = |beat: i32, first: &Piece, left: &[Piece]| {
            let inside = |t: i32| t > beat && t < beat + QUARTER;
            inside(first.start) || inside(first.end) || left.iter().any(|p| inside(p.start))
        };
        if let Some(beat) = beat.filter(|&b| divided(b, &piece, &left)) {
            let end = beat + QUARTER;
            let mut group = vec![piece];
            while group.last().is_some_and(|p| p.end < end) {
                let Some(next) = left.pop() else { break };
                group.push(next);
            }
            if group.last().is_some_and(|p| p.end > end) {
                if let Some(last) = group.pop() {
                    let (first, second) = cut(last, end);
                    group.push(first);
                    left.push(second);
                }
            }
            write_triplets(beat, group, &mut out);
            continue;
        }
        // Up to the next triplets, if this goes into them
        let into = next_triplet(piece.start).filter(|&t| t > piece.start && t < piece.end);
        let into = into.filter(|&t| divided(t, &piece, &left));
        match into {
            Some(at) => {
                let (first, second) = cut(piece, at);
                write_plain(bar, first, &mut out);
                left.push(second);
            }
            None => write_plain(bar, piece, &mut out),
        }
    }
    out
}

// ── Spelling ────────────────────────────────────────────────────

/// The letter of a note, from C = 0, and its accidental
fn spell(key: u8, sharps: i32) -> (i32, u8) {
    const LETTERS: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let pc = key as i32 % 12;
    // Those of the key first
    for (letter, natural) in (0..).zip(LETTERS) {
        let acc = in_key(letter, sharps);
        let by = acc as i32 - NATURAL as i32;
        if (natural + by).rem_euclid(12) == pc {
            return (letter, acc);
        }
    }
    if let Some(letter) = LETTERS.iter().position(|&n| n == pc) {
        return (letter as i32, NATURAL);
    }
    // Without a key, the ones that are most used
    let flat = match sharps {
        0 => matches!(pc, 3 | 10),
        n => n < 0,
    };
    let letter = |pc: i32| LETTERS.iter().position(|&n| n == pc).unwrap_or(0) as i32;
    match flat {
        true => (letter(pc + 1), FLAT),
        false => (letter(pc - 1), SHARP),
    }
}

/// `MIDI2HalfLn`: only black keys have accidentals
fn spell_plainly(key: u8, flats: bool) -> (i32, u8) {
    const LETTERS: [i32; 12] = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6];
    let class = key as usize % 12;
    match (matches!(class, 1 | 3 | 6 | 8 | 10), flats) {
        (true, true) => (LETTERS[class] + 1, FLAT),
        (true, false) => (LETTERS[class], SHARP),
        _ => (LETTERS[class], NATURAL),
    }
}

/// What a key signature makes of a letter
fn in_key(letter: i32, sharps: i32) -> u8 {
    // F C G D A E B
    const ORDER: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    let place = ORDER.iter().position(|&l| l == letter).unwrap_or(0) as i32;
    if place < sharps {
        SHARP
    } else if 6 - place < -sharps {
        FLAT
    } else {
        NATURAL
    }
}

// ── The Notelist ────────────────────────────────────────────────

impl MidiFile {
    fn bars(&self, end: f64, most: usize) -> Vec<Bar> {
        let mut bars: Vec<Bar> = Vec::new();
        let mut start = 0;
        while bars.is_empty() || (start as f64) < end - 1.0 && bars.len() < most {
            // A change inside a measure is in effect from the next one on.
            let soon = start as f64 + 1.0;
            let time = self.times.iter().rfind(|t| t.0 <= soon);
            let (_, num, denom) = time.copied().unwrap_or((0.0, 4, 4));
            let key = self.keys.iter().rfind(|k| k.0 <= soon);
            let bar = Bar {
                start,
                num,
                denom,
                sharps: key.map_or(0, |k| k.1),
            };
            start = bar.end();
            bars.push(bar);
        }
        bars
    }

    #[cfg(test)]
    fn transcribe(
        &self,
        grid: i32,
        find_triplets: bool,
        change_clefs: bool,
        most: usize,
    ) -> String {
        self.write(grid, find_triplets, change_clefs, most).0
    }

    fn write(
        &self,
        grid: i32,
        find_triplets: bool,
        change_clefs: bool,
        most: usize,
    ) -> (String, Drums) {
        let mut drums = Drums::new();
        let tracks: Vec<&Track> = self.tracks.iter().take(MAX_TRACKS).collect();
        // Until the last note has begun: in a file, how long it sounds matters less.
        let all = tracks
            .iter()
            .flat_map(|t| t.notes.iter().map(|n| (t.written.is_some(), n)));
        let end = all.map(|(recorded, n)| {
            let begun = nearest(n.start, 0, grid) as f64 + grid as f64;
            match recorded {
                true => begun.max(nearest(n.end, 0, grid) as f64),
                false => begun,
            }
        });
        let bars = self.bars(end.fold(0.0, f64::max), most);
        let end = bars.last().map_or(0, Bar::end);

        // For each measure and staff, what is there
        let mut written: Vec<Vec<Vec<Written>>> = vec![Vec::new(); bars.len()];
        for track in &tracks {
            let triplets = match find_triplets {
                true => triplet_beats(&track.notes, &bars, grid),
                false => BTreeMap::new(),
            };
            let mut pieces = match track.is_drums() {
                true => quantize(&until_beats(&track.notes), end, grid, &triplets),
                false => quantize(&track.notes, end, grid, &triplets),
            };
            pieces.reverse();
            for (bar, written) in bars.iter().zip(&mut written) {
                let mut here = Vec::new();
                while let Some(piece) = pieces.pop() {
                    if piece.end <= bar.end() {
                        let done = piece.end == bar.end();
                        here.push(piece);
                        if done {
                            break;
                        }
                    } else {
                        let (first, second) = cut(piece, bar.end());
                        here.push(first);
                        pieces.push(second);
                        break;
                    }
                }
                written.push(write_bar(bar, &here, &triplets));
            }
        }

        let mut out = String::new();
        let staves = "1 ".repeat(tracks.len());
        let _ = writeln!(
            out,
            "%%Notelist-V2 file='Untitled'  partstaves={staves}0 startmeas=1"
        );
        // `ChangeClefs`
        let new_clef = |staff: &[Written], now: u8| {
            let keys = staff.iter().flat_map(|w| w.piece.keys.iter());
            let keys: Vec<u64> = keys.map(|k| k.0 as u64).collect();
            let average = keys.iter().sum::<u64>().checked_div(keys.len() as u64)?;
            match now {
                BASS_CLEF if average > MIDDLE_C + 4 => Some(TREBLE_CLEF),
                TREBLE_CLEF if average < MIDDLE_C - 3 => Some(BASS_CLEF),
                _ => None,
            }
        };
        let mut clefs = Vec::new();
        for (staff, track) in tracks.iter().enumerate() {
            let sum: u64 = track.notes.iter().map(|n| n.key as u64).sum();
            let average = sum / track.notes.len().max(1) as u64;
            let clef = if average < 56 { BASS_CLEF } else { TREBLE_CLEF };
            let mut clef = track.written.map_or(clef, |w| w.0);
            if track.is_drums() {
                clef = PERC_CLEF;
            } else if change_clefs {
                clef = new_clef(&written[0][staff], clef).unwrap_or(clef);
            }
            let _ = writeln!(out, "C stf={} type={clef}", staff + 1);
            clefs.push(clef);
        }
        let mut before: Option<Bar> = None;
        let mut tempi = self.tempi.clone();
        // Some programs write one for every little change.
        const MOST_TEMPI: usize = 24;
        if tempi.len() > MOST_TEMPI {
            tempi.truncate(1);
        }
        tempi.reverse();
        let mut tempo = 0;
        for (i, (bar, staves)) in bars.iter().zip(&written).enumerate() {
            for staffn in 1..=tracks.len() {
                if before.is_none_or(|b| b.sharps != bar.sharps) {
                    let sign = if bar.sharps < 0 { " b" } else { " #" };
                    let sign = if bar.sharps == 0 { "" } else { sign };
                    let _ = writeln!(out, "K stf={staffn} KS={}{sign}", bar.sharps.abs());
                }
            }
            for staffn in 1..=tracks.len() {
                if before.is_none_or(|b| (b.num, b.denom) != (bar.num, bar.denom)) {
                    let _ = writeln!(out, "T stf={staffn} num={} denom={}", bar.num, bar.denom);
                }
            }
            before = Some(*bar);
            // Every time at which anything begins
            let mut syncs: BTreeMap<i32, Vec<(usize, usize)>> = BTreeMap::new();
            for (staff, all) in staves.iter().enumerate() {
                for (i, w) in all.iter().enumerate() {
                    syncs.entry(w.piece.start).or_default().push((staff, i));
                }
            }
            let mut shown: Vec<BTreeMap<(i32, i32), u8>> = vec![BTreeMap::new(); staves.len()];
            for (time, here) in syncs {
                while let Some(&(at, bpm)) = tempi.last().filter(|t| t.0 < time as f64 + 1.0) {
                    tempi.pop();
                    let new = bpm.round() as i32;
                    let is_last = !tempi.last().is_some_and(|t| t.0 < time as f64 + 1.0);
                    if is_last && new != tempo && at >= 0.0 {
                        let _ = writeln!(out, "M stf=1 '' q={new}");
                        tempo = new;
                    }
                }
                for &(staff, i) in &here {
                    let all = &staves[staff];
                    let w = &all[i];
                    let Some(n) = w.tuplet else { continue };
                    // The first of its tuplet: all of a beat are together.
                    let beat = |w: &Written| (w.piece.start - bar.start) / QUARTER;
                    let begins =
                        i == 0 || all[i - 1].tuplet.is_none() || beat(&all[i - 1]) != beat(w);
                    if begins {
                        let denom = n * 2 / 3;
                        let _ = writeln!(
                            out,
                            "P v=1 npt={} num={n} denom={denom} appear=101",
                            staff + 1
                        );
                    }
                }
                for (staff, i) in here {
                    let w = &staves[staff][i];
                    if tracks[staff].is_drums() {
                        write_drums(&mut out, staff + 1, w, &mut drums);
                        continue;
                    }
                    let flats = tracks[staff].written.map(|w| w.1);
                    write_note(&mut out, staff + 1, w, bar, flats, &mut shown[staff]);
                }
            }
            // A new clef goes before the barline.
            for (staff, next) in written.get(i + 1).into_iter().flatten().enumerate() {
                if let Some(clef) = new_clef(next, clefs[staff]).filter(|_| change_clefs) {
                    let _ = writeln!(out, "C stf={} type={clef}", staff + 1);
                    clefs[staff] = clef;
                }
            }
            let last = bar.end() == end;
            let _ = writeln!(out, "/ t={} type={}", bar.end(), if last { 3 } else { 1 });
        }
        (out, drums)
    }
}

/// Drums as long as there is room before the next one, but no longer than their beat: in files they
/// are often as short as can be, and that means nothing.
fn until_beats(notes: &[Note]) -> Vec<Note> {
    let near = |n: &Note| (n.start + SHORTEST as f64) as i32;
    let long = |n: &Note| {
        let beat = (near(n).div_euclid(QUARTER) + 1) * QUARTER;
        Note {
            end: beat as f64,
            ..*n
        }
    };
    notes.iter().map(long).collect()
}

/// The place of a rest, note or chord in time and on a staff
fn place_of(staffn: usize, w: &Written) -> String {
    format!(
        "t={} v=1 npt={staffn} stf={staffn} dur={} dots={}",
        w.piece.start, w.dur, w.dots
    )
}

/// They are written with the pitches that notes have there. `drums` gets what they are.
fn write_drums(out: &mut String, staffn: usize, w: &Written, drums: &mut Drums) {
    let place = place_of(staffn, w);
    let tuplet = if w.tuplet.is_some() { 'T' } else { '.' };
    // Drums aren't held.
    if w.piece.keys.is_empty() || w.piece.tied_left {
        let _ = writeln!(out, "R {place} .....{tuplet} appear=1");
        return;
    }
    let play = (w.piece.end - w.piece.start) * 95 / 100;
    let mut all: BTreeMap<u8, (u8, u8, u8)> = BTreeMap::new();
    for &(key, velocity) in &w.piece.keys {
        let (pitch, head) = crate::drums::place_and_head(key);
        // Only one of them can be at a place.
        all.entry(pitch).or_insert((key, velocity, head));
    }
    let chord = all.len() > 1;
    for (i, (pitch, (key, velocity, head))) in all.into_iter().rev().enumerate() {
        let main = match (chord, i) {
            (false, _) => '.',
            (true, 0) => '+',
            _ => '-',
        };
        let _ = writeln!(
            out,
            "N {place} nn={pitch} acc=0 eAcc={NATURAL} pDur={play} vel={velocity} {main}....{tuplet} \
             appear={head}",
        );
        drums.insert((w.piece.start, staffn as i8, pitch), key);
    }
}

fn write_note(
    out: &mut String,
    staffn: usize,
    w: &Written,
    bar: &Bar,
    flats: Option<bool>,
    shown: &mut BTreeMap<(i32, i32), u8>,
) {
    let place = place_of(staffn, w);
    let tuplet = if w.tuplet.is_some() { 'T' } else { '.' };
    if w.piece.keys.is_empty() {
        let _ = writeln!(out, "R {place} .....{tuplet} appear=1");
        return;
    }
    let play = (w.piece.end - w.piece.start) * 95 / 100;
    let chord = w.piece.keys.len() > 1;
    // The stem is with the note that is farthest from the middle line; either end will do.
    for (i, &(key, velocity)) in w.piece.keys.iter().rev().enumerate() {
        let (letter, acc) = match flats {
            None => spell(key, bar.sharps),
            Some(flats) => spell_plainly(key, flats),
        };
        let octave = (key as i32 - (acc as i32 - NATURAL as i32)).div_euclid(12);
        let now = shown.get(&(letter, octave)).copied();
        let now = now.unwrap_or_else(|| in_key(letter, bar.sharps));
        // Tied notes have it from before.
        let show = acc != now && !w.piece.tied_left;
        if show {
            shown.insert((letter, octave), acc);
        }
        let main = match (chord, i) {
            (false, _) => '.',
            (true, 0) => '+',
            _ => '-',
        };
        let tie = |on: bool, c: char| if on { c } else { '.' };
        let _ = writeln!(
            out,
            "N {place} nn={key} acc={} eAcc={acc} pDur={play} vel={velocity} {main}{}{}..{tuplet} \
             appear=1",
            if show { acc } else { 0 },
            tie(w.piece.tied_left, ')'),
            tie(w.piece.tied_right, '('),
        );
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
