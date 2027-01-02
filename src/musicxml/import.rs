//! Import MusicXML: a file as a score that can be edited like any other.
//!
//! First this works out what is in the file: how long the measures are, which voices there
//! are, and what is where (`Music::read`). The notes, rests, clefs and signatures become a
//! Notelist, which is opened as such (`Music::notelist`), since that is how OG makes scores
//! of other things. What Notelists have no room for is put in with the operations of the
//! editor (`Music::add_graces` and `Music::add_marks`).
//!
//! Some decisions come from Geoff Chirgwin's xml2nl of 2007: a chord on two staves needs two
//! voices, and staves are counted through all parts.

use super::xml::El;
use crate::basic_types::{Ddist, Link, Rect, NILINK};
use crate::chord_frame::ChordFrame;
use crate::defs::*;
use crate::draw::draw_beam::{FEATHER_LEFT, FEATHER_RIGHT};
use crate::draw::draw_object::ENDING_LABELS;
use crate::draw::draw_pedal::PedalLook;
use crate::draw::draw_tab::LINES_APART;
use crate::draw::line_look::LineLook;
use crate::duration::simple_l_dur;
use crate::edit::marks::HairpinEnd;
use crate::edit::master::{Master, STAFF_SIZES};
use crate::edit::signs;
use crate::edit::texts::{style, NewEnding, NewTempo, NewText, TextPlace};
use crate::edit::tuplets::{self, gcd, Fancy};
use crate::edit::{
    barlines, beaming, clipboard, grace, marks, master, notes, ottavas, settings, slurs, spans,
    tab, texts, NewNote, NoteRef,
};
use crate::harp::{self, HarpPedals};
use crate::midi::performance::set_transposed;
use crate::midi::repeats;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::notelist::parser::{Notelist, NotelistRecord};
use crate::obj_types::{
    ArpeggioType, ConnectType, GraphicType, HeadShape, SUBITO_AFTER, SUBITO_BEFORE,
};
use crate::objects::VoiceRole;
use crate::ornaments::*;
use crate::pitch_utils::{clef_middle_c_half_ln, pitch_to_midi, qd2half_ln};
use crate::render::text_width::text_width;
use crate::tablature::{note_name, Rhythm, Tuning, TUNINGS};
use crate::tremolo_pairs;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Ticks of a quarter note in scores
const QUARTER: f64 = 480.0;
/// Times this near to each other are the same: durations in tuplets don't come out even.
const NEAR: i32 = 3;
/// `MAXSTAVES`
const MAX_STAVES: usize = 64;
/// The most voices a part can have
const MAX_PART_VOICES: i8 = 31;

#[derive(Debug, Default)]
struct Part {
    name: String,
    short_name: String,
    /// The first of its staves in the score, and how many there are
    first: i8,
    staves: i8,
    /// In semitones, and the letter that a C sounds as
    transpose: Option<(i8, char)>,
    channel: Option<u8>,
    program: Option<u8>,
    /// The MIDI numbers of its drums, by the IDs of instruments
    drums: HashMap<String, u8>,
}

#[derive(Debug, Clone, Default)]
struct Ending {
    label: String,
    closed: bool,
}

#[derive(Debug, Default)]
struct Bar {
    start: i32,
    len: i32,
    /// Of the time signature
    nominal: i32,
    repeat_left: bool,
    /// Barline type of its right end
    right: u8,
    /// Another kind, which Notelists haven't got
    look: Option<i8>,
    ending_starts: Option<Ending>,
    /// How often the repeat at its end is played, if that is more than twice
    plays: Option<u8>,
    ending_stops: Option<Ending>,
    /// When notes or rests begin, from its start
    times: BTreeSet<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TupletStart {
    bracket: bool,
    num_vis: bool,
    denom_vis: bool,
    above: Option<bool>,
    /// How many in the time of how many, if it says so itself
    ratio: Option<(u8, u8)>,
}

#[derive(Debug, Clone, Default)]
struct Note {
    bar: usize,
    /// From the start of its bar
    time: i32,
    dur: i32,
    staffn: i8,
    part: usize,
    /// As the file has it, and then as the part has it
    xml_voice: String,
    voice: i8,
    /// Not the first of its chord
    chord: bool,
    grace: bool,
    rest: bool,
    /// Lasts as long as the measure
    whole: bool,
    hidden: bool,
    /// Half-lines above middle C, and semitones above the letter there
    place: i16,
    alter: i8,
    /// On a staff with a percussion clef: `place` is what it would be with a treble clef.
    unpitched: bool,
    /// What it sounds like, if that isn't what it is written as: a drum
    sound: Option<u8>,
    /// Pedals and levers that are down for it alone
    changes: Vec<String>,
    /// On tablature, the string counted from the highest, or 0
    string: u8,
    /// If the file says that it has a stem. Only tablature needs this.
    stem_up: Option<bool>,
    accident: u8,
    courtesy: bool,
    l_dur: i8,
    dots: u8,
    small: bool,
    head: u8,
    /// A character of SMuFL for it
    character: Option<u32>,
    /// Strokes of a tremolo to the next note, and whether it is either of the two
    strokes: u8,
    in_pair: bool,
    tied_l: bool,
    tied_r: bool,
    /// Actual and normal notes
    ratio: Option<(u8, u8)>,
    tuplet_starts: Option<TupletStart>,
    tuplet_stops: bool,
    /// One inside that
    inner_starts: Option<TupletStart>,
    inner_stops: bool,
    /// Which of those it is in, and its numbers
    inner: Option<(usize, Fancy)>,
    in_tuplet: bool,
    /// By level
    beams: Vec<String>,
    /// `feather` of the beam
    fan: u8,
    /// Whether each starts or stops, and its number
    slurs: Vec<(bool, String)>,
    /// A hammer-on or pull-off to the next note
    letter: Option<u8>,
    /// Lines to other notes: whether they start here, and their numbers
    glissandi: Vec<(bool, String, LineLook)>,
    /// Codes, with their data
    mods: Vec<(u8, i8)>,
    lyrics: Vec<(i16, String)>,
    /// An arpeggio sign or a bracket
    arpeggio: Option<ArpeggioType>,
}

#[derive(Debug, Clone)]
enum MarkKind {
    /// `None` is one that can't be had here.
    Frame(Option<ChordFrame>),
    Text(GraphicType, String, Look),
    Tempo(NewTempo),
    /// Its type, and where *subito* is
    Dynamic(u8, u8),
    /// A hairpin of a kind of dynamic, or its end
    Wedge(Option<u8>, String),
    /// An octave sign of a type, or its end
    Shift(Option<u8>, String),
    /// How it looks from where it goes down, or `None` where it goes up
    Pedal(Option<PedalLook>),
    /// A MIDI program, from 1
    Patch(u8),
    Harp(HarpPedals),
    /// Pedals and levers of a steel guitar: `A down, E up`
    Levers(String),
    /// A dotted or double line in a measure
    Line(i8),
    /// A line above, below or through the staff, and whether OG has such a line, or its end
    Stroke(Option<Option<LineLook>>, String),
}

/// What a text looks like, as far as the file says
#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    font: Option<String>,
    size: Option<f32>,
    bold: bool,
    italic: bool,
    enclosure: u8,
    music: bool,
}

#[derive(Debug, Clone)]
struct Mark {
    bar: usize,
    time: i32,
    staffn: i8,
    /// Half-lines below the top of the staff
    half_ln: Option<i16>,
    above: Option<bool>,
    /// How far to the right of its usual place, in heights of a staff
    right: f32,
    kind: MarkKind,
}

#[derive(Debug, Clone, PartialEq)]
enum Sign {
    Clef(u8),
    /// Sharps, or flats if less than 0
    Key(i8),
    /// Numerator, denominator, `TimeSigType` and the groups of beats, which are one if it isn't
    /// additive
    Time(i8, i8, i8, Vec<i32>),
}

/// A text on the first page: where it is as a part of the page, from the left and the top
#[derive(Debug, Clone)]
struct Credit {
    text: String,
    x: Option<f32>,
    y: Option<f32>,
    /// -1 for left, 0 for the middle, and 1 for right
    justify: i8,
    /// How much of its height is below `y`
    below: f32,
    look: Look,
}

/// What is in a MusicXML file
#[derive(Debug, Default)]
pub(crate) struct Music {
    parts: Vec<Part>,
    bars: Vec<Bar>,
    notes: Vec<Note>,
    marks: Vec<Mark>,
    /// Bar, time in it, and staff
    signs: Vec<(usize, i32, i8, Sign)>,
    credits: Vec<Credit>,
    first_number: i32,
    /// OG's `numberMeas`: 0 for none, -1 for one on each system, 1 for all
    numbering: Option<i8>,
    transposed: bool,
    has_beams: bool,
    page: Page,
    /// Staves with a clef for tablature
    tabs: BTreeSet<i8>,
    /// Those that show the notes of others, with these. They have none themselves then.
    follows: BTreeMap<i8, i8>,
    /// Where the first stem on each is, if any is up or down
    tab_stems: BTreeMap<i8, bool>,
    /// How many lines staves have, and their tunings as `Tuning` has them, if the file says.
    /// Staves of notation can have them too.
    tunings: BTreeMap<i8, (usize, Option<String>)>,
    /// What their pedals and levers do, as a tuning has it
    levers: BTreeMap<i8, String>,
}

fn parsed<T: std::str::FromStr>(text: Option<&str>) -> Option<T> {
    text?.trim().parse().ok()
}

/// From the lowest of five lines to the middle one, in half-lines
pub(super) const ONE_LINE_UP: i16 = 4;

/// Of a measure while it is read
struct Reading {
    part: usize,
    bar: usize,
    /// Ticks for each of the file's divisions
    scale: f64,
    now: f64,
    longest: f64,
    /// When the last note began, for the rest of its chord
    last: f64,
}

/// How the file's pages look, in points
#[derive(Debug, Default)]
struct Page {
    /// Width and height
    paper: Option<(f32, f32)>,
    /// Left, top, right, and bottom
    margins: Option<[f32; 4]>,
    /// Height of a staff of five lines
    staff: Option<f32>,
    /// First and last staves, the symbol, and whether barlines connect them
    groups: Vec<(i8, i8, u8, bool)>,
    /// From the bottom of the staff above to the top of each staff, in heights of a staff
    distances: BTreeMap<i8, Vec<f32>>,
    /// The same for staves of which that isn't said
    distance: Option<f32>,
    /// Staves whose number of lines is given, and whether they have just one, all the time
    one_line: BTreeMap<i8, bool>,
    /// Staves that are smaller or larger than others, in percent
    sizes: BTreeMap<i8, f32>,
}

impl Page {
    fn has_one_line(&self, staffn: i8) -> bool {
        self.one_line.get(&staffn) == Some(&true)
    }
}

impl Music {
    /// Read the contents of a file.
    pub(crate) fn read(bytes: &[u8]) -> Result<Self, String> {
        let root = super::file::read(bytes)?;
        let mut new = Self {
            first_number: 1,
            ..Self::default()
        };
        new.read_parts(&root)?;
        let mut open_numbers = HashMap::new();
        for (i, part) in root.all("part").enumerate().take(new.parts.len()) {
            new.read_part(i, part, &mut open_numbers);
        }
        if new.bars.is_empty() {
            return Err("There are no measures in it.".into());
        }
        new.time_bars();
        new.follow_notation();
        new.write_plays();
        new.give_accidentals(&root);
        new.number_voices();
        new.find_inner_tuplets();
        new.join_tuplets();
        new.fill_gaps();
        for n in new.notes.iter().filter(|n| !n.grace) {
            new.bars[n.bar].times.insert(n.time);
        }
        new.words_after_dynamics();
        new.find_techniques();
        new.read_page(&root);
        new.read_credits(&root);
        Ok(new)
    }

    // === Parts ===

    fn read_parts(&mut self, root: &El) -> Result<(), String> {
        let empty = super::xml::el("part-list");
        let list = root.first("part-list").unwrap_or(&empty);
        let mut first = 1usize;
        for part in root.all("part") {
            let info = list
                .all("score-part")
                .find(|p| p.get("id") == part.get("id"));
            let staves = part.all("measure").flat_map(|m| m.all("attributes"));
            let staves = staves.filter_map(|a| parsed::<usize>(a.text_of("staves")));
            let staves = staves.max().unwrap_or(1).clamp(1, 8);
            if first + staves - 1 > MAX_STAVES {
                return Err("It has more than 64 staves, the most that a score can have.".into());
            }
            let text = |name: &str| {
                let text = info.and_then(|i| i.text_of(name)).unwrap_or_default();
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            };
            let midi = info.and_then(|i| i.first("midi-instrument"));
            let all = info.into_iter().flat_map(|i| i.all("midi-instrument"));
            let drums = all.filter_map(|m| {
                let key =
                    parsed::<u8>(m.text_of("midi-unpitched")).filter(|k| (1..=128).contains(k))?;
                Some((m.get("id")?.to_owned(), key - 1))
            });
            let drums: HashMap<String, u8> = drums.collect();
            // The channel for drums, if the file says nothing else
            let has = |name| {
                let mut found = Vec::new();
                part.find(name, &mut found);
                !found.is_empty()
            };
            let is_kit = !drums.is_empty() || has("unpitched") && !has("pitch");
            let usual = is_kit.then_some(10);
            self.parts.push(Part {
                name: text("part-name"),
                short_name: text("part-abbreviation"),
                first: first as i8,
                staves: staves as i8,
                channel: midi
                    .and_then(|m| parsed(m.text_of("midi-channel")))
                    .or(usual),
                program: midi.and_then(|m| parsed(m.text_of("midi-program"))),
                drums,
                ..Part::default()
            });
            first += staves;
        }
        self.read_groups(list, root);
        match self.parts.is_empty() {
            true => Err("There are no parts in it.".into()),
            false => Ok(()),
        }
    }

    fn read_groups(&mut self, list: &El, root: &El) {
        let ids: Vec<_> = root.all("part").map(|p| p.get("id")).collect();
        // Number, first part in it, symbol, whether barlines go through, and name
        let mut open: Vec<(&str, Option<usize>, u8, bool, String)> = Vec::new();
        let mut last = None;
        let mut groups = Vec::new();
        for e in list.inside() {
            let number = e.get("number").unwrap_or("1");
            if e.is("score-part") {
                last = ids.iter().position(|id| *id == e.get("id"));
                let Some(i) = last.filter(|i| *i < self.parts.len()) else {
                    continue;
                };
                for group in &mut open {
                    group.1 = group.1.or(Some(i));
                }
                // "1 2" and the like only say something with the group's name.
                let is_number = |name: &str| !name.chars().any(char::is_alphabetic);
                let name = open
                    .iter()
                    .rev()
                    .map(|g| &g.4)
                    .find(|name| !is_number(name));
                let part = &mut self.parts[i];
                if let Some(name) = name.filter(|_| is_number(&part.name)) {
                    part.name = format!("{name} {}", part.name).trim().to_owned();
                }
            } else if e.is("part-group") && e.get("type") == Some("start") {
                let symbol = match e.text_of("group-symbol").map(str::trim) {
                    Some("brace") => ConnectType::ConnectCurly,
                    Some("bracket" | "square") => ConnectType::ConnectBracket,
                    _ => ConnectType::ConnectLine,
                };
                let bars = e.text_of("group-barline").is_none_or(|b| b.trim() != "no");
                let name = e.text_of("group-name").unwrap_or_default();
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                open.push((number, None, symbol as u8, bars, name));
            } else if e.is("part-group") {
                let Some(at) = open.iter().rposition(|g| g.0 == number) else {
                    continue;
                };
                let (_, first, symbol, bars, _) = open.remove(at);
                let Some((a, b)) = first.zip(last).filter(|(a, b)| a < b) else {
                    continue;
                };
                let Some(z) = self.parts.get(b) else { continue };
                if symbol != ConnectType::ConnectLine as u8 {
                    groups.push((self.parts[a].first, z.first + z.staves - 1, symbol, bars));
                }
            }
        }
        // OG has no groups in groups: the largest stay.
        groups.sort_by_key(|g| g.0 - g.1);
        for g in groups {
            if self.page.groups.iter().all(|o| g.1 < o.0 || g.0 > o.1) {
                self.page.groups.push(g);
            }
        }
    }

    fn read_part(&mut self, part: usize, xml: &El, slurs: &mut HashMap<String, usize>) {
        slurs.clear();
        let mut at = Reading {
            part,
            bar: 0,
            scale: QUARTER,
            now: 0.0,
            longest: 0.0,
            last: 0.0,
        };
        let mut nominal = 4 * QUARTER as i32;
        let mut style = 0i32;
        // Staves on which measures are like the one before
        let mut repeating: BTreeSet<i8> = BTreeSet::new();
        for (i, measure) in xml.all("measure").enumerate() {
            if self.bars.len() <= i {
                self.bars.push(Bar {
                    right: BAR_SINGLE,
                    ..Bar::default()
                });
                if i == 0 {
                    // "X1" and the like are for measures that don't count.
                    let number = parsed(measure.get("number"));
                    self.first_number = number.filter(|n| (0..=4000).contains(n)).unwrap_or(1);
                }
            }
            (at.bar, at.now, at.longest, at.last) = (i, 0.0, 0.0, 0.0);
            for e in measure.inside() {
                match e.name() {
                    "note" => self.read_note(&mut at, e),
                    "backup" | "forward" => {
                        let by: f64 = parsed(e.text_of("duration")).unwrap_or(0.0);
                        let by = if e.is("backup") { -by } else { by };
                        at.now = (at.now + by * at.scale).max(0.0);
                        at.longest = at.longest.max(at.now);
                    }
                    "attributes" => {
                        if let Some(new) = self.read_attributes(&mut at, e) {
                            nominal = new;
                        }
                        let multiple = e.all("measure-style");
                        let multiple = multiple.filter_map(|m| parsed(m.text_of("multiple-rest")));
                        style = multiple.last().unwrap_or(style);
                        for m in e.all("measure-style") {
                            let Some(repeat) = m.first("measure-repeat") else {
                                continue;
                            };
                            let (first, staves) = (self.parts[part].first, self.parts[part].staves);
                            let only = parsed::<i8>(m.get("number")).map(|n| first + n - 1);
                            let ours =
                                (first..first + staves).filter(|s| only.is_none_or(|o| o == *s));
                            // Two measures again, or four, are written out.
                            let one = repeat.text().trim() == "1";
                            let starts = repeat.get("type") == Some("start") && one;
                            for staffn in ours {
                                repeating.remove(&staffn);
                                if starts {
                                    repeating.insert(staffn);
                                }
                            }
                        }
                    }
                    "direction" => self.read_direction(&at, e),
                    "harmony" => self.read_harmony(&at, e),
                    "barline" => self.read_barline(&at, e),
                    "print" => {
                        if at.part == 0 && self.numbering.is_none() {
                            self.numbering = match e.text_of("measure-numbering").map(str::trim) {
                                Some("none") => Some(0),
                                Some("system") => Some(-1),
                                Some("measure") => Some(1),
                                _ => None,
                            };
                        }
                        let part = &self.parts[at.part];
                        for layout in e.all("staff-layout") {
                            let number = parsed::<i8>(layout.get("number")).unwrap_or(1);
                            let staffn = part.first + number.clamp(1, part.staves) - 1;
                            if let Some(d) = parsed::<f32>(layout.text_of("staff-distance")) {
                                let all = self.page.distances.entry(staffn).or_default();
                                all.push(d / 40.0);
                            }
                        }
                    }
                    "sound" => {
                        let offset = parsed::<f64>(e.text_of("offset")).unwrap_or(0.0);
                        let at = Reading {
                            now: (at.now + offset * at.scale).max(0.0),
                            ..at
                        };
                        if let Some(tempo) = sound_tempo(e) {
                            self.add_mark(&at, 1, None, None, MarkKind::Tempo(tempo));
                        }
                        self.read_program(&at, e);
                    }
                    _ => {}
                }
            }
            for &staffn in &repeating {
                self.repeat_measure(&at, staffn);
            }
            let bar = &mut self.bars[i];
            bar.len = bar.len.max(at.longest.round() as i32);
            bar.nominal = nominal;
        }
    }

    /// What the file has here is what is to be played again. We have a rest that says so.
    fn repeat_measure(&mut self, at: &Reading, staffn: i8) {
        let last = self.notes.iter().rev().find(|n| n.staffn == staffn);
        let voice = last.map_or_else(|| staffn.to_string(), |n| n.xml_voice.clone());
        self.notes.retain(|n| (n.bar, n.staffn) != (at.bar, staffn));
        self.notes.push(Note {
            bar: at.bar,
            dur: at.longest.round() as i32,
            staffn,
            part: at.part,
            xml_voice: voice,
            rest: true,
            whole: true,
            l_dur: WHOLE_L_DUR,
            head: HeadShape::NormalVis as u8,
            character: Some(crate::repeat_measures::SIGN),
            ..Note::default()
        });
    }

    /// Returns how long measures are now, if that is new.
    fn read_attributes(&mut self, at: &mut Reading, xml: &El) -> Option<i32> {
        if let Some(divisions) = parsed::<f64>(xml.text_of("divisions")).filter(|d| *d > 0.0) {
            at.scale = QUARTER / divisions;
        }
        let part = &self.parts[at.part];
        let (first, staves) = (part.first, part.staves);
        let staves_of = |e: &El| match parsed::<i8>(e.get("number")) {
            Some(n) => first + n.clamp(1, staves) - 1..=first + n.clamp(1, staves) - 1,
            None => first..=first + staves - 1,
        };
        let now = at.now.round() as i32;
        for key in xml.all("key") {
            // One with other sharps or flats has no place in OG's dialog, but can be read:
            // it becomes the usual one with as many.
            let sharps = parsed::<i32>(key.text_of("fifths")).unwrap_or_else(|| {
                let alters = key
                    .all("key-alter")
                    .filter_map(|a| parsed::<f32>(Some(a.text())));
                alters.map(|a| a.signum() as i32).sum()
            });
            for staffn in staves_of(key) {
                let sign = Sign::Key(sharps.clamp(-7, 7) as i8);
                self.signs.push((at.bar, now, staffn, sign));
            }
        }
        let mut nominal = None;
        for time in xml.all("time").filter(|t| !t.has("senza-misura")) {
            let sum = |text: Option<&str>| -> Option<i32> {
                text?.split('+').map(|n| parsed::<i32>(Some(n))).sum()
            };
            let beats = time.all("beats").filter_map(|b| sum(Some(b.text())));
            let units = time
                .all("beat-type")
                .filter_map(|b| parsed::<i32>(Some(b.text())));
            let all: Vec<(i32, i32)> = beats.zip(units).collect();
            // 3/8 + 2/4 is 7/8.
            let Some(denom) = all.iter().map(|t| t.1).max().filter(|d| *d > 0) else {
                continue;
            };
            let num: i32 = all.iter().map(|(n, d)| n * denom / d.max(&1)).sum();
            // Of 3/8 + 2/4, 3+4 is what there can be here.
            let beats = time.all("beats").zip(&all).map(|(b, (_, d))| {
                let groups = crate::meter::parse(b.text().trim())?;
                Some(groups.iter().map(|g| g * denom / d.max(&1)).collect())
            });
            let groups: Option<Vec<Vec<i32>>> = beats.collect();
            let groups = groups.map_or(vec![num], |g| g.concat());
            if !(1..=99).contains(&num) || denom > 64 || !(denom as u32).is_power_of_two() {
                continue;
            }
            let kind = match time.get("symbol") {
                Some("common") => C_TIME,
                Some("cut") => CUT_TIME,
                Some("single-number") => N_ONLY,
                _ => N_OVER_D,
            };
            for staffn in staves_of(time) {
                let sign = Sign::Time(num as i8, denom as i8, kind, groups.clone());
                self.signs.push((at.bar, now, staffn, sign));
            }
            nominal = Some(num * 4 * QUARTER as i32 / denom);
        }
        for clef in xml.all("clef") {
            let staffn = first
                + parsed::<i8>(clef.get("number"))
                    .unwrap_or(1)
                    .clamp(1, staves)
                - 1;
            let Some(kind) = clef_type(clef) else {
                continue;
            };
            if clef.text_of("sign").is_some_and(|s| s.trim() == "TAB") {
                self.tabs.insert(staffn);
            }
            // In a chord or before a backup it is still for the staff's time now.
            self.signs.push((at.bar, now, staffn, Sign::Clef(kind)));
        }
        for details in xml.all("staff-details") {
            for staffn in staves_of(details) {
                // A score has one tuning, so it is the first.
                let lines = parsed(details.text_of("staff-lines")).unwrap_or(0);
                let of_staff = self.tunings.entry(staffn).or_default();
                if of_staff.0 == 0 {
                    of_staff.0 = lines;
                }
                if of_staff.1.is_none() {
                    of_staff.1 = tab_tuning(details);
                }
            }
            let size = parsed::<f32>(details.text_of("staff-size"));
            if let Some(size) = size.filter(|s| (10.0..400.0).contains(s) && at.bar == 0) {
                for staffn in staves_of(details) {
                    self.page.sizes.insert(staffn, size);
                }
            }
            if let Some(lines) = parsed::<i32>(details.text_of("staff-lines")) {
                let from_start = at.bar == 0;
                for staffn in staves_of(details) {
                    let one = self.page.one_line.entry(staffn).or_insert(from_start);
                    *one &= lines == 1;
                }
            }
        }
        let own = xml.first("transpose");
        let later = xml
            .first("for-part")
            .and_then(|f| f.first("part-transpose"));
        if let Some(t) = own.or(later) {
            let number = |name| parsed::<f32>(t.text_of(name)).unwrap_or(0.0) as i32;
            let semitones = number("chromatic") + 12 * number("octave-change");
            let letters = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];
            let letter = letters[number("diatonic").rem_euclid(7) as usize];
            if (-60..=60).contains(&semitones) && self.parts[at.part].transpose.is_none() {
                self.parts[at.part].transpose = Some((semitones as i8, letter));
                self.transposed |= own.is_some() && semitones != 0;
            }
        }
        nominal
    }

    // === Notes ===

    fn read_note(&mut self, at: &mut Reading, xml: &El) {
        let is_grace = xml.has("grace");
        let chord = xml.has("chord");
        let dur = parsed::<f64>(xml.text_of("duration")).unwrap_or(0.0) * at.scale;
        let begins = if chord { at.last } else { at.now };
        if !chord && !is_grace {
            at.last = at.now;
            at.now += dur;
            at.longest = at.longest.max(at.now);
        }
        // Notes for playing only
        let is_untold = !xml.has("type") && !xml.has("rest");
        if xml.get("print-object") == Some("no") && (xml.has("cue") || is_untold) {
            return;
        }
        let part = &self.parts[at.part];
        let staff = parsed::<i8>(xml.text_of("staff")).unwrap_or(1);
        let mut note = Note {
            bar: at.bar,
            time: begins.round() as i32,
            dur: ((begins + dur).round() - begins.round()) as i32,
            staffn: part.first + staff.clamp(1, part.staves) - 1,
            part: at.part,
            xml_voice: xml.text_of("voice").unwrap_or("1").trim().to_owned(),
            chord,
            grace: is_grace,
            hidden: xml.get("print-object") == Some("no"),
            head: HeadShape::NormalVis as u8,
            small: xml.has("cue")
                || xml
                    .first("type")
                    .is_some_and(|t| t.get("size") == Some("cue")),
            ..Note::default()
        };
        if let Some(rest) = xml.first("rest") {
            note.rest = true;
            note.whole = rest.get("measure") == Some("yes") || !xml.has("type") && begins == 0.0;
        } else {
            let (pitch, step, octave) = match xml.first("pitch") {
                Some(p) => (p, "step", "octave"),
                None => match xml.first("unpitched") {
                    Some(p) => (p, "display-step", "display-octave"),
                    None => return,
                },
            };
            note.unpitched = pitch.is("unpitched");
            let instrument = xml.first("instrument").and_then(|i| i.get("id"));
            let sound = instrument.and_then(|id| part.drums.get(id)).copied();
            // One drum needs no ID.
            let only = part.drums.values().next().filter(|_| part.drums.len() == 1);
            note.sound = sound.or(only.copied()).filter(|_| note.unpitched);
            let letter = pitch.text_of(step).and_then(|s| s.trim().chars().next());
            let letter = letter.and_then(|c| "CDEFGAB".find(c)).unwrap_or(6) as i16;
            let octave = parsed::<i16>(pitch.text_of(octave))
                .unwrap_or(4)
                .clamp(-1, 9);
            note.place = 7 * (octave - 4) + letter;
            // Quarter tones become the nearest that there is.
            let alter = parsed::<f32>(pitch.text_of("alter")).unwrap_or(0.0);
            note.alter = alter.round().clamp(-2.0, 2.0) as i8;
        }
        if let Some(accidental) = xml.first("accidental") {
            note.accident = match accidental.text().trim() {
                "flat-flat" => AC_DBLFLAT,
                "flat" | "natural-flat" => AC_FLAT,
                "natural" => AC_NATURAL,
                "sharp" | "natural-sharp" => AC_SHARP,
                "double-sharp" | "sharp-sharp" => AC_DBLSHARP,
                _ => 0,
            };
            let yes = |name| accidental.get(name) == Some("yes");
            note.courtesy = yes("parentheses") || yes("bracket");
        }
        if let Some(t) = xml.first("time-modification").filter(|_| !is_grace) {
            let number = |name| parsed::<u8>(t.text_of(name)).filter(|n| *n > 0);
            let ratio = number("actual-notes").zip(number("normal-notes"));
            note.ratio = ratio.filter(|(a, b)| a != b);
        }
        let types = [
            "breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th",
        ];
        let kind = xml.text_of("type").map(str::trim);
        match types.iter().position(|t| Some(*t) == kind) {
            Some(i) => {
                note.l_dur = i as i8 + 1;
                note.dots = xml.all("dot").count().min(3) as u8;
            }
            None if is_grace => note.l_dur = EIGHTH_L_DUR,
            None => {
                let (actual, normal) = note.ratio.unwrap_or((1, 1));
                (note.l_dur, note.dots) = nearest_value(dur * actual as f64 / normal as f64);
            }
        }
        let ornaments = xml.all("notations").flat_map(|n| n.all("ornaments"));
        let tremolo = ornaments.flat_map(|o| o.all("tremolo"));
        let tremolo = { tremolo }.find(|t| matches!(t.get("type"), Some("start" | "stop")));
        // Only the first note of a chord has the sign.
        let goes_on = chord && self.notes.last().is_some_and(|n| n.in_pair);
        // It is written twice as long as it is, and the file says so as if it were a tuplet.
        let ratio = note.ratio.filter(|r| r.0 % 2 == 0 && !is_grace);
        if let Some((actual, normal)) = ratio.filter(|_| tremolo.is_some() || goes_on) {
            note.ratio = Some((actual / 2, normal)).filter(|(a, b)| a != b);
            note.l_dur += 1;
            note.in_pair = true;
            if let Some(t) = tremolo.filter(|t| t.get("type") == Some("start")) {
                note.strokes = parsed::<u8>(Some(t.text())).unwrap_or(3).clamp(1, 5);
            }
        }
        note.stem_up = match xml.text_of("stem").map(str::trim) {
            Some("up") => Some(true),
            Some("down") => Some(false),
            _ => None,
        };
        let ties = xml.all("tie");
        for tie in ties {
            match tie.get("type") {
                Some("start") => note.tied_r = true,
                Some("stop") => note.tied_l = true,
                _ => {}
            }
        }
        for beam in xml.all("beam") {
            let level = parsed::<usize>(beam.get("number")).unwrap_or(1).clamp(1, 8);
            note.beams
                .resize(note.beams.len().max(level), String::new());
            note.beams[level - 1] = beam.text().trim().to_owned();
            match beam.get("fan") {
                Some("accel") => note.fan = FEATHER_LEFT,
                Some("rit") => note.fan = FEATHER_RIGHT,
                _ => {}
            }
            self.has_beams = true;
        }
        if let Some(head) = xml.first("notehead") {
            let filled = match head.get("filled") {
                Some(filled) => filled == "yes",
                None => note.l_dur > HALF_L_DUR,
            };
            note.head = match head.text().trim() {
                "none" => HeadShape::NoVis,
                "x" => HeadShape::XShape,
                "square" | "rectangle" if filled => HeadShape::SquareFShape,
                "square" | "rectangle" => HeadShape::SquareHShape,
                "diamond" if filled => HeadShape::DiamondFShape,
                "diamond" => HeadShape::DiamondHShape,
                "slash" => HeadShape::SlashShape,
                "normal" if head.get("filled") == Some("no") => HeadShape::HalfnoteShape,
                _ => HeadShape::NormalVis,
            } as u8;
            let name = head.text().trim();
            if let Some(ours) = crate::noteheads::by_name(name) {
                note.head = ours.like as u8;
                note.character = Some(ours.glyph(note.l_dur));
            } else if let Some(smufl) = head.get("smufl").filter(|_| name == "other") {
                note.character = crate::smufl::find(smufl);
            }
        }
        for notations in xml.all("notations") {
            read_notations(&mut note, notations);
        }
        let head = xml.first("notehead");
        if head.is_some_and(|h| h.get("parentheses") == Some("yes")) {
            note.mods.push((MOD_GHOST, 0));
        }
        for how in xml.all("play").flat_map(|p| p.inside()) {
            let is_palm = how.is("mute") && how.text().trim() == "palm";
            let is_ring = how.is("other-play") && how.get("type") == Some(LET_RING);
            if is_palm {
                note.mods.push((MOD_PALM_MUTE, 0));
            }
            if is_ring {
                note.mods.retain(|m| m.0 != MOD_LAISSEZ_VIBRER);
                note.mods.push((MOD_LET_RING, 0));
            }
        }
        for (i, lyric) in xml.all("lyric").enumerate() {
            // Such as "part1verse2"
            let number = lyric.get("number").unwrap_or_default();
            let digits = number.len() - number.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            let verse = parsed::<i16>(number.get(number.len() - digits..));
            let verse = verse.unwrap_or(i as i16 + 1).clamp(1, 12);
            // With elisions there are more than one.
            let words = lyric
                .inside()
                .iter()
                .filter(|e| e.is("text") || e.is("elision"));
            let mut text: String = words.map(|e| e.text()).collect();
            let syllabic = lyric
                .all("syllabic")
                .last()
                .map_or("single", |s| s.text().trim());
            if matches!(syllabic, "begin" | "middle") {
                text.push('-');
            }
            if !text.trim().is_empty() {
                note.lyrics.push((verse, text.trim().to_owned()));
            }
        }
        self.notes.push(note);
    }

    // === Marks ===

    fn add_mark(
        &mut self,
        at: &Reading,
        staff: i8,
        half_ln: Option<i16>,
        above: Option<bool>,
        kind: MarkKind,
    ) {
        let part = &self.parts[at.part];
        self.marks.push(Mark {
            bar: at.bar,
            time: at.now.round() as i32,
            staffn: part.first + staff.clamp(1, part.staves) - 1,
            half_ln,
            above,
            right: 0.0,
            kind,
        });
    }

    /// Another instrument from here on
    fn read_program(&mut self, at: &Reading, xml: &El) {
        let midi = xml.first("midi-instrument");
        let program = midi.and_then(|m| parsed::<u8>(m.text_of("midi-program")));
        if let Some(program) = program.filter(|p| (1..=128).contains(p)) {
            self.add_mark(at, 1, None, None, MarkKind::Patch(program));
        }
    }

    /// `relative-x` of what was just added
    fn move_marks(&mut self, first: usize, xml: &El) {
        let right = parsed::<f32>(xml.get("relative-x")).unwrap_or(0.0) / 40.0;
        for m in &mut self.marks[first..] {
            m.right = right.clamp(-3.0, 3.0);
        }
    }

    fn read_direction(&mut self, at: &Reading, xml: &El) {
        let offset = parsed::<f64>(xml.text_of("offset")).unwrap_or(0.0) * at.scale;
        let at = Reading {
            now: (at.now + offset).max(0.0),
            ..*at
        };
        let staff = parsed::<i8>(xml.text_of("staff")).unwrap_or(1);
        let above = xml.get("placement").map(|p| p == "above");
        let sound = xml.first("sound").and_then(sound_tempo);
        if let Some(sound) = xml.first("sound") {
            self.read_program(&at, sound);
        }
        let types = xml.all("direction-type").flat_map(|t| t.inside());
        let types: Vec<&El> = types.collect();
        // The words of a tempo mark are one with it.
        let metronome = types
            .iter()
            .find(|t| t.is("metronome") && t.has("beat-unit"));
        let words: Vec<&El> = types.iter().filter(|t| t.is("words")).copied().collect();
        let is_tempo = metronome.is_some() || sound.is_some();
        if is_tempo {
            let text: Vec<&str> = words.iter().map(|w| w.text().trim()).collect();
            let mut tempo = match (metronome, sound) {
                (Some(m), _) => metronome_mark(m),
                (None, Some(sound)) => sound,
                (None, None) => return,
            };
            tempo.text = text.join(" ").trim().to_owned();
            let shown = metronome.or(words.first());
            let half_ln = shown.and_then(|w| half_line(w));
            self.add_mark(&at, staff, half_ln, above, MarkKind::Tempo(tempo));
        }
        // "sub. p" and "p sub." are one marking each.
        let is_dynamic = |t: &&El| t.is("dynamics");
        let is_subito = |t: &&El| {
            t.is("words")
                && matches!(
                    t.text().trim(),
                    "sub." | "sub" | "subito" | "Sub." | "Subito"
                )
        };
        let place = |is: &dyn Fn(&&El) -> bool| types.iter().position(is);
        let subito = match (place(&is_subito), place(&is_dynamic)) {
            (Some(word), Some(sign)) if word < sign => SUBITO_BEFORE,
            (Some(_), Some(_)) => SUBITO_AFTER,
            _ => 0,
        };
        for t in types {
            if subito != 0 && is_subito(&t) {
                continue;
            }
            let number = t.get("number").unwrap_or("1").to_owned();
            let half_ln = half_line(t);
            let first = self.marks.len();
            let kind = match t.name() {
                "words" if !is_tempo => {
                    let text = t.text().trim().to_owned();
                    MarkKind::Text(GraphicType::GrString, text, look(t))
                }
                "rehearsal" => {
                    let text = t.text().trim().to_owned();
                    MarkKind::Text(GraphicType::GrRehearsal, text, look(t))
                }
                "segno" | "coda" => {
                    let sign = if t.is("segno") { "%" } else { "\u{fb01}" };
                    let music = Look {
                        music: true,
                        ..Look::default()
                    };
                    MarkKind::Text(GraphicType::GrString, sign.into(), music)
                }
                "dynamics" => {
                    for d in t.inside() {
                        let kind = match dynamic_type(d) {
                            Some(kind) => MarkKind::Dynamic(kind, subito),
                            None => {
                                let name = if d.is("other-dynamics") {
                                    d.text()
                                } else {
                                    d.name()
                                };
                                let italic = Look {
                                    italic: true,
                                    bold: true,
                                    ..Look::default()
                                };
                                let name = name.trim().to_owned();
                                MarkKind::Text(GraphicType::GrString, name, italic)
                            }
                        };
                        self.add_mark(&at, staff, half_ln, above, kind);
                    }
                    self.move_marks(first, t);
                    continue;
                }
                "other-direction" => match tab_words(t) {
                    // What the pedals are is known from the start, and when they move from there.
                    Some(names) if names.contains('=') => {
                        let part = &self.parts[at.part];
                        let staffn = part.first + staff.clamp(1, part.staves) - 1;
                        self.levers.insert(staffn, names.to_owned());
                        continue;
                    }
                    Some(moves) => MarkKind::Levers(moves.to_owned()),
                    None => continue,
                },
                "harp-pedals" => {
                    let mut pedals = HarpPedals::default();
                    for one in t.all("pedal-tuning") {
                        let step = one.text_of("pedal-step").unwrap_or_default().trim();
                        let at = harp::PEDALS.iter().position(|p| step == p.to_string());
                        let alter = parsed::<f32>(one.text_of("pedal-alter"));
                        if let Some((at, alter)) = at.zip(alter) {
                            pedals.0[at] = alter.round().clamp(-1.0, 1.0) as i8;
                        }
                    }
                    MarkKind::Harp(pedals)
                }
                "wedge" => match t.get("type") {
                    Some("crescendo") => MarkKind::Wedge(Some(CRESC_DYNAM), number),
                    Some("diminuendo") => MarkKind::Wedge(Some(DIM_DYNAM), number),
                    Some("stop") => MarkKind::Wedge(None, number),
                    _ => continue,
                },
                "octave-shift" => {
                    let size = parsed::<u8>(t.get("size")).unwrap_or(8);
                    let kind = match size {
                        8 => 1,
                        15 => 2,
                        _ => 3,
                    };
                    match t.get("type") {
                        Some("down") => MarkKind::Shift(Some(kind), number),
                        Some("up") => MarkKind::Shift(Some(kind + 3), number),
                        Some("stop") => MarkKind::Shift(None, number),
                        _ => continue,
                    }
                }
                "bracket" | "dashes" => match t.get("type") {
                    Some("start") => {
                        let hooks = t.get("line-end").is_some_and(|e| e != "none");
                        let usual = if t.is("dashes") { "dashed" } else { "solid" };
                        let look = LineLook::by_name(t.get("line-type").unwrap_or(usual));
                        let look = look.filter(|_| !hooks);
                        MarkKind::Stroke(Some(look), format!("{} {number}", t.name()))
                    }
                    Some("stop") => MarkKind::Stroke(None, format!("{} {number}", t.name())),
                    _ => continue,
                },
                "pedal" => {
                    // Without a word about signs there are some only if there is no line.
                    let look = match (t.get("line"), t.get("sign")) {
                        (Some("yes"), Some("yes")) => PedalLook::SignAndLine,
                        (Some("yes"), _) => PedalLook::Line,
                        _ => PedalLook::Signs,
                    };
                    match t.get("type") {
                        Some("start") => MarkKind::Pedal(Some(look)),
                        Some("stop") => MarkKind::Pedal(None),
                        Some("change") => {
                            self.add_mark(&at, staff, half_ln, above, MarkKind::Pedal(None));
                            MarkKind::Pedal(Some(look))
                        }
                        _ => continue,
                    }
                }
                _ => continue,
            };
            self.add_mark(&at, staff, half_ln, above, kind);
            self.move_marks(first, t);
        }
    }

    fn read_harmony(&mut self, at: &Reading, xml: &El) {
        let offset = parsed::<f64>(xml.text_of("offset")).unwrap_or(0.0) * at.scale;
        let at = Reading {
            now: (at.now + offset).max(0.0),
            ..*at
        };
        /// Where a frame is put, and how high it is with what is above it, in half-lines
        const USUAL: i16 = -6;
        const HEIGHT: i16 = 10;
        let staff = parsed::<i8>(xml.text_of("staff")).unwrap_or(1);
        let mut half_ln = half_line(xml);
        if let Some(found) = xml.first("frame") {
            // One of seven strings, say, can't come along.
            let frame = super::harmony::read_frame(found);
            let bottom = half_line(found).unwrap_or(USUAL);
            let kind = MarkKind::Frame(frame);
            self.add_mark(&at, staff, Some(bottom), Some(true), kind);
            half_ln = half_ln.or(Some(bottom - HEIGHT));
        }
        if super::harmony::is_silent(xml) {
            return;
        }
        let Some(symbol) = super::harmony::symbol(xml) else {
            return;
        };
        let kind = MarkKind::Text(GraphicType::GrChordSym, symbol, Look::default());
        self.add_mark(&at, staff, half_ln, Some(true), kind);
    }

    fn read_barline(&mut self, at: &Reading, xml: &El) {
        let place = xml.get("location").unwrap_or("right");
        let style = xml.text_of("bar-style").unwrap_or_default().trim();
        if place == "middle" {
            let kind = match style {
                "light-light" | "light-heavy" => 9,
                _ => 8,
            };
            self.add_mark(at, 1, None, None, MarkKind::Line(kind));
            return;
        }
        let bar = &mut self.bars[at.bar];
        let repeat = xml.first("repeat").and_then(|r| r.get("direction"));
        match repeat {
            Some("forward") => bar.repeat_left = true,
            Some("backward") => {
                bar.right = BAR_RPT_R;
                let times = xml.first("repeat").and_then(|r| r.get("times"));
                bar.plays = parsed::<u8>(times).filter(|t| *t > 2);
            }
            _ if place == "right" && bar.right != BAR_RPT_R => match style {
                "light-light" => bar.right = BAR_DOUBLE,
                "light-heavy" | "heavy-heavy" => bar.right = BAR_FINALDBL,
                "dotted" => bar.look = Some(barlines::BAR_DOTTED),
                "dashed" => bar.look = Some(barlines::BAR_DASHED),
                _ => {}
            },
            _ => {}
        }
        for ending in xml.all("ending") {
            let label = match ending.text().trim() {
                "" => ending.get("number").unwrap_or_default(),
                text => text,
            };
            let new = Ending {
                label: label.to_owned(),
                closed: ending.get("type") == Some("stop"),
            };
            match ending.get("type") {
                Some("start") => bar.ending_starts = Some(new),
                _ => bar.ending_stops = Some(new),
            }
        }
    }

    // === Working it out ===

    fn time_bars(&mut self) {
        let mut start = 0;
        for (i, bar) in self.bars.iter_mut().enumerate() {
            if bar.len <= 0 {
                bar.len = bar.nominal.max(1);
            }
            bar.start = start;
            start += bar.len;
            for n in self.notes.iter_mut().filter(|n| n.bar == i && n.rest) {
                // Some programs write it as a whole rest that lasts for the measure.
                let lasts = (n.dur - bar.len).abs() <= NEAR && n.time <= NEAR;
                n.whole |= lasts && n.l_dur == WHOLE_L_DUR && n.dots == 0;
                if n.whole {
                    (n.time, n.dur) = (0, bar.len);
                }
            }
        }
    }

    /// Say how often repeats are played that are more than twice, in a text over them if there is none.
    /// That is what a score has for it.
    fn write_plays(&mut self) {
        let mut from = 0;
        for (i, bar) in self.bars.iter().enumerate() {
            if bar.repeat_left {
                from = i;
            }
            let start = from;
            if bar.right == BAR_RPT_R {
                from = i + 1;
            }
            let Some(plays) = bar.plays else { continue };
            let says_so = |m: &Mark| {
                let is_here = (start..=i).contains(&m.bar) || m.bar == i + 1 && m.time == 0;
                is_here
                    && matches!(&m.kind, MarkKind::Text(_, t, _) if repeats::times_of(t).is_some())
            };
            // Endings say it themselves.
            let has_ending = bar.ending_starts.is_some() || bar.ending_stops.is_some();
            if has_ending || self.marks.iter().any(says_so) {
                continue;
            }
            self.marks.push(Mark {
                bar: i,
                time: bar.times.last().copied().unwrap_or(0),
                staffn: 1,
                half_ln: None,
                above: Some(true),
                right: 0.0,
                kind: MarkKind::Text(GraphicType::GrString, format!("{plays}x"), Look::default()),
            });
        }
    }

    /// Where tablature has the same notes as a staff of notation above it, let it show those.
    /// Only the strings are its own.
    fn follow_notation(&mut self) {
        for n in &self.notes {
            if let Some(up) = n.stem_up.filter(|_| self.tabs.contains(&n.staffn)) {
                self.tab_stems.entry(n.staffn).or_insert(up);
            }
        }
        for &tab in &self.tabs {
            let on = |staffn: i8| {
                let all = self.notes.iter().enumerate();
                let all = all.filter(|(_, n)| n.staffn == staffn && !n.rest);
                let mut all: Vec<_> = all
                    .map(|(i, n)| {
                        let up = self.parts[n.part].transpose.map_or(0, |t| t.0 as i16);
                        let sounds = pitch_to_midi(n.place, 0) + n.alter as i16 + up;
                        ((n.bar, n.time, n.grace, sounds, n.dur, n.tied_l), i)
                    })
                    .collect();
                all.sort_unstable();
                all
            };
            let ours = on(tab);
            let mut above = (1..tab).rev().filter(|s| !self.tabs.contains(s));
            let same = |s: &i8| on(*s).iter().map(|n| n.0).eq(ours.iter().map(|n| n.0));
            let from = above.find(same).filter(|_| !ours.is_empty());
            let Some(from) = from else { continue };
            let theirs = on(from);
            for ((_, to), (_, own)) in theirs.into_iter().zip(ours) {
                self.notes[to].string = self.notes[own].string;
                self.notes[to].changes = self.notes[own].changes.clone();
                let own: Vec<_> = self.notes[own].mods.clone();
                for m in own {
                    if !self.notes[to].mods.contains(&m) {
                        self.notes[to].mods.push(m);
                    }
                }
            }
            self.notes.retain(|n| n.staffn != tab);
            self.follows.insert(tab, from);
        }
    }

    /// Files that say no accidentals at all leave it to who reads them.
    fn give_accidentals(&mut self, root: &El) {
        let mut said = root.all("part").flat_map(|p| p.all("measure"));
        if said.any(|m| m.all("note").any(|n| n.has("accidental"))) {
            return;
        }
        const SHARPS: [i16; 7] = [3, 0, 4, 1, 5, 2, 6];
        let mut keys: HashMap<i8, i8> = HashMap::new();
        let mut order: Vec<usize> = (0..self.notes.len()).collect();
        order.sort_by_key(|&i| (self.notes[i].bar, self.notes[i].time));
        // What is in effect in the bar, by staff and place
        let mut now: HashMap<(i8, i16), i8> = HashMap::new();
        let mut bar = usize::MAX;
        for i in order {
            let n = &self.notes[i];
            if n.bar != bar {
                bar = n.bar;
                now.clear();
                for (b, _, staffn, sign) in &self.signs {
                    if let (true, Sign::Key(sharps)) = (*b <= bar, sign) {
                        keys.insert(*staffn, *sharps);
                    }
                }
            }
            if n.rest || n.unpitched {
                continue;
            }
            let sharps = keys.get(&n.staffn).copied().unwrap_or(0);
            let letter = n.place.rem_euclid(7);
            let place = SHARPS.iter().position(|l| *l == letter).unwrap_or(0) as i8;
            let of_key = match sharps {
                s if s > place => 1,
                s if -s > 6 - place => -1,
                _ => 0,
            };
            let shown = now.entry((n.staffn, n.place)).or_insert(of_key);
            if *shown != n.alter && !n.tied_l {
                *shown = n.alter;
                self.notes[i].accident = (n.alter + AC_NATURAL as i8) as u8;
            }
        }
    }

    /// Give voices the numbers they have in OG: those on a part's first staves first. OG has
    /// one voice on one staff at a time, and one thing after the other in it.
    fn number_voices(&mut self) {
        for part in 0..self.parts.len() {
            let (first, staves) = (self.parts[part].first, self.parts[part].staves);
            let ours: Vec<usize> = (0..self.notes.len())
                .filter(|&i| self.notes[i].part == part)
                .collect();
            // Some programs use the same number on each staff.
            let mut apart: BTreeSet<String> = BTreeSet::new();
            // Of the notes of a voice in a bar: the staff, the start, and the end
            type Times = Vec<(i8, i32, i32)>;
            let mut ends: HashMap<(usize, &str), Times> = HashMap::new();
            for &i in &ours {
                let n = &self.notes[i];
                if n.grace || n.chord {
                    continue;
                }
                let others = ends.entry((n.bar, &n.xml_voice)).or_default();
                let (from, to) = (n.time, n.time + n.dur - NEAR);
                if (others.iter()).any(|(s, a, b)| *s != n.staffn && *a < to && from < *b) {
                    apart.insert(n.xml_voice.clone());
                }
                others.push((n.staffn, from, to));
            }
            // The voice, its staff if that matters, and how many of it overlap here
            type Key = (String, i8, u8);
            let mut keys: Vec<(usize, Key)> = Vec::new();
            let mut busy: HashMap<(usize, String, i8, u8), i32> = HashMap::new();
            let mut last: Option<(Key, i8)> = None;
            for &i in &ours {
                let n = &self.notes[i];
                let staff = if apart.contains(&n.xml_voice) {
                    n.staffn
                } else {
                    0
                };
                let key = match &last {
                    // A chord on two staves
                    Some((key, staffn)) if n.chord && *staffn == n.staffn => key.clone(),
                    Some((key, _)) if n.chord => (key.0.clone(), 100 + n.staffn, key.2),
                    _ => {
                        let mut lane = 0;
                        let end = |busy: &HashMap<_, i32>, lane| {
                            let at = (n.bar, n.xml_voice.clone(), staff, lane);
                            busy.get(&at).copied().unwrap_or(0)
                        };
                        while !n.grace && end(&busy, lane) > n.time + NEAR && lane < 20 {
                            lane += 1;
                        }
                        if !n.grace {
                            let at = (n.bar, n.xml_voice.clone(), staff, lane);
                            busy.insert(at, n.time + n.dur);
                        }
                        (n.xml_voice.clone(), staff, lane)
                    }
                };
                if !n.chord {
                    last = Some((key.clone(), n.staffn));
                }
                keys.push((i, key));
            }
            // Which staff each is on most, and its number
            let mut on: BTreeMap<&Key, BTreeMap<i8, usize>> = BTreeMap::new();
            for (i, key) in &keys {
                *(on.entry(key).or_default().entry(self.notes[*i].staffn)).or_default() += 1;
            }
            let home = |staves: &BTreeMap<i8, usize>| {
                let most = staves.iter().max_by_key(|(s, n)| (**n, -**s));
                most.map_or(first, |(s, _)| *s)
            };
            let number = |k: &Key| k.0.parse::<u32>().unwrap_or(u32::MAX);
            let mut all: Vec<(&Key, i8)> = on.iter().map(|(k, s)| (*k, home(s))).collect();
            all.sort_by_key(|(k, s)| (k.2, k.1 >= 100, number(k), *k, *s));
            let mut numbers: HashMap<Key, i8> = HashMap::new();
            let mut taken = BTreeSet::new();
            for (key, staffn) in all {
                let of_staff = staffn - first + 1;
                let voice = match taken.contains(&of_staff) {
                    false => of_staff,
                    true => (staves + 1..MAX_PART_VOICES)
                        .find(|v| !taken.contains(v))
                        .unwrap_or(MAX_PART_VOICES),
                };
                taken.insert(voice);
                numbers.insert(key.clone(), voice);
            }
            for (i, key) in keys {
                self.notes[i].voice = numbers[&key];
                // What is on the other staff of a chord is one of its own.
                let is_first = key.1 >= 100;
                if is_first {
                    let before = self.notes[..i].iter().rev();
                    let mut before = before.take_while(|n| n.chord || !is_first);
                    let same = before.any(|n| n.voice == self.notes[i].voice);
                    self.notes[i].chord = same;
                }
            }
        }
    }

    /// The notes of a voice in each bar, by when they begin
    fn chords(&self) -> BTreeMap<(usize, i8, usize), BTreeMap<i32, Vec<usize>>> {
        let mut chords: BTreeMap<_, BTreeMap<i32, Vec<usize>>> = BTreeMap::new();
        for (i, n) in self.notes.iter().enumerate().filter(|(_, n)| !n.grace) {
            let voice = chords.entry((n.part, n.voice, n.bar)).or_default();
            voice.entry(n.time).or_default().push(i);
        }
        chords
    }

    /// Find tuplets that are inside another, and have their notes say only how long they are in
    /// that.
    fn find_inner_tuplets(&mut self) {
        let mut number = 0;
        for (_, chords) in self.chords() {
            let all: Vec<&Vec<usize>> = chords.values().collect();
            let any =
                |ids: &[usize], is: fn(&Note) -> bool| ids.iter().any(|i| is(&self.notes[*i]));
            // From the start of one around others to its end, and the same for those in it
            let mut runs = Vec::new();
            let (mut outer, mut inner) = (None, None);
            let mut inside = Vec::new();
            for (i, ids) in all.iter().enumerate() {
                if any(ids, |n| n.tuplet_starts.is_some()) {
                    (outer, inner) = (Some(i), None);
                    inside.clear();
                }
                if any(ids, |n| n.inner_starts.is_some()) && outer.is_some() {
                    inner = Some(i);
                }
                if any(ids, |n| n.inner_stops) {
                    inside.extend(inner.take().filter(|a| *a < i).map(|a| (a, i)));
                }
                if any(ids, |n| n.tuplet_stops) {
                    if let Some(a) = outer.take().filter(|_| !inside.is_empty()) {
                        runs.push((a, i, std::mem::take(&mut inside)));
                    }
                }
            }
            let mut found = Vec::new();
            for (a, b, inside) in runs {
                let start = all[a].iter().find_map(|i| self.notes[*i].tuplet_starts);
                let free = (a..=b).find(|i| !inside.iter().any(|(a, b)| (a..=b).contains(&i)));
                let free = free.and_then(|i| self.notes[all[i][0]].ratio);
                let Some(ratio) = start.and_then(|s| s.ratio).or(free) else {
                    continue;
                };
                for (from, to) in inside.into_iter().filter(|i| *i != (a, b)) {
                    let start = all[from].iter().find_map(|i| self.notes[*i].inner_starts);
                    // What the notes are in both, without that of the one around
                    let both = self.notes[all[from][0]].ratio.map(|(num, denom)| {
                        let (a, b) = (num as i32 * ratio.1 as i32, denom as i32 * ratio.0 as i32);
                        let by = gcd(a, b).max(1);
                        ((a / by).min(255) as u8, (b / by).min(255) as u8)
                    });
                    let Some((start, own)) = start.and_then(|s| Some((s, s.ratio.or(both)?)))
                    else {
                        continue;
                    };
                    let ids: Vec<usize> =
                        all[from..=to].iter().copied().flatten().copied().collect();
                    found.push((ids, ratio, start, own));
                }
            }
            for (ids, ratio, start, own) in found {
                let how = Fancy {
                    num: own.0,
                    denom: own.1,
                    num_vis: start.num_vis,
                    denom_vis: start.denom_vis,
                    bracket: start.bracket,
                };
                number += 1;
                for i in ids {
                    let n = &mut self.notes[i];
                    (n.ratio, n.inner) = (Some(ratio), Some((number, how)));
                }
            }
        }
    }

    /// Which notes are in a tuplet together. Not all programs say where each begins and ends.
    fn join_tuplets(&mut self) {
        for (_, chords) in self.chords() {
            let mut open: Vec<usize> = Vec::new();
            let mut ratio = None;
            let mut groups: Vec<Vec<usize>> = Vec::new();
            let close = |open: &mut Vec<usize>, groups: &mut Vec<Vec<usize>>| {
                if !open.is_empty() {
                    groups.push(std::mem::take(open));
                }
            };
            for ids in chords.values() {
                let n = &self.notes[ids[0]];
                let starts = ids.iter().any(|i| self.notes[*i].tuplet_starts.is_some());
                let stops = ids.iter().any(|i| self.notes[*i].tuplet_stops);
                if n.ratio.is_none() || n.ratio != ratio || starts {
                    close(&mut open, &mut groups);
                }
                ratio = n.ratio;
                let Some((actual, normal)) = n.ratio else {
                    continue;
                };
                open.push(ids[0]);
                let marked = open.first().is_some_and(|i| {
                    chords[&self.notes[*i].time]
                        .iter()
                        .any(|i| self.notes[*i].tuplet_starts.is_some())
                });
                let written: i32 = open.iter().map(|i| value(&self.notes[*i])).sum();
                let shortest = open
                    .iter()
                    .map(|i| value(&self.notes[*i]))
                    .min()
                    .unwrap_or(1);
                let is_full = written % (actual as i32 * shortest) == 0 && normal > 0;
                if stops || !marked && is_full {
                    close(&mut open, &mut groups);
                }
            }
            close(&mut open, &mut groups);
            for group in groups.into_iter().filter(|g| g.len() > 1) {
                for (at, first) in group.iter().enumerate() {
                    for &i in &chords[&self.notes[*first].time] {
                        self.notes[i].in_tuplet = true;
                        if at > 0 {
                            self.notes[i].tuplet_starts = None;
                        }
                    }
                }
                let first = &mut self.notes[group[0]];
                let usual = TupletStart {
                    bracket: first.beams.is_empty(),
                    num_vis: true,
                    denom_vis: false,
                    above: None,
                    ratio: None,
                };
                first.tuplet_starts.get_or_insert(usual);
            }
        }
        for n in self.notes.iter_mut().filter(|n| !n.in_tuplet) {
            n.tuplet_starts = None;
        }
    }

    /// OG works out when things are from what comes before them, so nothing can be left out
    /// before a note. There are rests that can't be seen for that.
    fn fill_gaps(&mut self) {
        let mut rests = Vec::new();
        let mut keep = vec![true; self.notes.len()];
        for (_, chords) in self.chords() {
            let hidden = |i: &usize| self.notes[*i].hidden && self.notes[*i].rest;
            if chords.values().flatten().all(hidden) {
                chords.values().flatten().for_each(|i| keep[*i] = false);
                continue;
            }
            let mut now = 0;
            for (&time, ids) in &chords {
                let like = &self.notes[ids[0]];
                let mut gap = time - now;
                while gap > NEAR {
                    let values = (WHOLE_L_DUR..=ONE28TH_L_DUR).map(|v| (v, simple_l_dur(v, 0)));
                    let fits = { values }.find(|(_, ticks)| *ticks <= gap + NEAR);
                    let Some((l_dur, ticks)) = fits else { break };
                    // The short ones first
                    gap -= ticks;
                    rests.push(Note {
                        bar: like.bar,
                        time: now + gap.max(0),
                        dur: ticks,
                        staffn: like.staffn,
                        part: like.part,
                        voice: like.voice,
                        rest: true,
                        hidden: true,
                        head: HeadShape::NoVis as u8,
                        l_dur,
                        ..Note::default()
                    });
                }
                now = time + like.dur;
            }
        }
        let mut keep = keep.into_iter();
        self.notes.retain(|_| keep.next().unwrap_or(true));
        self.notes.extend(rests);
        for (i, bar) in self.bars.iter().enumerate() {
            if !self.notes.iter().any(|n| n.bar == i && !n.grace) {
                self.notes.push(Note {
                    bar: i,
                    dur: bar.len,
                    staffn: 1,
                    voice: 1,
                    rest: true,
                    whole: true,
                    head: HeadShape::NormalVis as u8,
                    l_dur: WHOLE_L_DUR,
                    ..Note::default()
                });
            }
        }
    }

    fn read_page(&mut self, root: &El) {
        let Some(defaults) = root.first("defaults") else {
            return;
        };
        let number = |e: &El, name| parsed::<f32>(e.text_of(name)).filter(|n| *n > 0.0);
        let scaling = defaults.first("scaling");
        let scale = scaling.and_then(|s| number(s, "millimeters").zip(number(s, "tenths")));
        let Some(tenth) = scale.map(|(mm, tenths)| mm / tenths * 72.0 / 25.4) else {
            return;
        };
        self.page.staff = Some(tenth * 40.0);
        let distance = defaults.first("staff-layout");
        let distance = distance.and_then(|l| number(l, "staff-distance"));
        self.page.distance = distance.map(|d| d / 40.0);
        let Some(layout) = defaults.first("page-layout") else {
            return;
        };
        let size = number(layout, "page-width").zip(number(layout, "page-height"));
        self.page.paper = size.map(|(w, h)| (w * tenth, h * tenth));
        self.page.margins = layout.first("page-margins").map(|m| {
            ["left-margin", "top-margin", "right-margin", "bottom-margin"]
                .map(|name| number(m, name).unwrap_or(0.0) * tenth)
        });
    }

    /// Words that belong with a dynamic, such as "f marc.", are at the same note in a file. Put
    /// them after it.
    fn words_after_dynamics(&mut self) {
        let ends = self.marks.iter().filter_map(|m| {
            let MarkKind::Dynamic(kind, _) = m.kind else {
                return None;
            };
            let glyph = crate::draw::draw_object::dynamic_type_to_smufl(kind as i8)?;
            let width = crate::draw::draw_object::dynamic_width(glyph) / 4.0;
            Some((
                (m.bar, m.time, m.staffn),
                m.half_ln,
                m.above,
                m.right + width + 0.1,
            ))
        });
        let ends: Vec<_> = ends.collect();
        for m in &mut self.marks {
            if !matches!(m.kind, MarkKind::Text(GraphicType::GrString, ..)) {
                continue;
            }
            for (at, half_ln, above, end) in &ends {
                let level = match (half_ln, m.half_ln) {
                    (Some(a), Some(b)) => (a - b).abs() <= 3,
                    (None, None) => *above == m.above,
                    _ => false,
                };
                if *at == (m.bar, m.time, m.staffn) && level && m.right > end - 1.0 {
                    m.right = m.right.max(*end);
                }
            }
        }
    }

    /// How two programs give the places of credits: what to divide the page's size by, and how far
    /// up those are that are given from the first staff, as MusicXML has them all from the bottom
    /// left corner of the page.
    fn credit_places(root: &El, width: Option<f32>, height: Option<f32>) -> (f32, f32) {
        let usual = (1.0, 0.0);
        let encoding = root
            .first("identification")
            .and_then(|i| i.first("encoding"));
        let software = encoding.and_then(|e| e.text_of("software"));
        let (Some(software), Some(width), Some(height)) = (software, width, height) else {
            return usual;
        };
        let words = |page: Option<&str>| {
            let credits = root.all("credit");
            let page = page.map(str::to_owned);
            credits
                .filter(move |c| page.is_none() || c.get("page") == page.as_deref())
                .filter_map(|c| c.first("credit-words"))
        };
        let place = |w: &El, name| parsed::<f32>(w.get(name));
        if software.contains("Dorico") {
            // The units can be of another size than the page's. Those in the middle tell.
            let middle = words(None).find(|w| w.get("justify") == Some("center"));
            let middle = middle.and_then(|w| place(w, "default-x"));
            return match middle.map(|x| width / 2.0 / x) {
                Some(scale) if (1.03..4.0).contains(&scale) => (scale, 0.0),
                _ => usual,
            };
        }
        if software.contains("Sibelius") {
            // Titles are above the first staff. If the largest text is at the foot of the page,
            // that is why.
            let size = |w: &El| place(w, "font-size").unwrap_or(0.0);
            let largest = words(Some("1")).max_by(|a, b| size(a).total_cmp(&size(b)));
            let y = largest.and_then(|w| place(w, "default-y"));
            if y.is_some_and(|y| y < height / 4.0) {
                let tenths = |e: Option<&El>, name| e.and_then(|e| parsed::<f32>(e.text_of(name)));
                let layout = root.first("defaults").and_then(|d| d.first("page-layout"));
                let margins = layout.and_then(|l| l.first("page-margins"));
                let bar = root.first("part").and_then(|p| p.first("measure"));
                let system = bar.and_then(|b| b.first("print"));
                let system = system.and_then(|p| p.first("system-layout"));
                let down = tenths(margins, "top-margin").unwrap_or(0.0)
                    + tenths(system, "top-system-distance").unwrap_or(0.0);
                return (1.0, height - down);
            }
        }
        usual
    }

    fn read_credits(&mut self, root: &El) {
        let layout = root.first("defaults").and_then(|d| d.first("page-layout"));
        let size = |name| layout.and_then(|l| parsed::<f32>(l.text_of(name)));
        let (width, height) = (size("page-width"), size("page-height"));
        let (scale, up) = Self::credit_places(root, width, height);
        let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let rights = root.first("identification").into_iter();
        let rights: Vec<String> = rights
            .flat_map(|i| i.all("rights"))
            .map(|r| plain(r.text()))
            .collect();
        for credit in root.all("credit") {
            let page = parsed::<i32>(credit.get("page")).unwrap_or(1);
            let kind = credit.text_of("credit-type").unwrap_or_default().trim();
            // OG has its own page numbers.
            let is_number = |e: &El| e.text().trim_matches([' ', '-', '\n']) == "1";
            if page != 1 || kind == "page number" || credit.all("credit-words").all(is_number) {
                continue;
            }
            let mut words = credit.all("credit-words").peekable();
            let Some(&first) = words.peek() else { continue };
            let place = |name, size: Option<f32>| {
                let value = parsed::<f32>(first.get(name)).zip(size);
                let from_staff = |v, size| {
                    let is_rights = rights.contains(&plain(first.text()));
                    name == "default-y" && up > 0.0 && v < size / 4.0 && !is_rights
                };
                value.map(|(v, size)| {
                    let v = v * scale + if from_staff(v, size) { up } else { 0.0 };
                    (v / size).clamp(0.0, 1.0)
                })
            };
            let align = first.get("halign").or(first.get("justify"));
            // A string in OG has one size, so lines of other sizes are strings of their own.
            let mut texts: Vec<(String, Look, f32)> = Vec::new();
            let mut down = 0.0;
            for word in words {
                let mut look = look(word);
                look.size = look.size.or(texts.last().and_then(|t| t.1.size));
                let same_line = texts.last().is_some_and(|t| !t.0.ends_with('\n'));
                let same_size = texts.last().is_some_and(|t| t.1.size == look.size);
                let line = 1.2 * look.size.unwrap_or(12.0);
                match texts.last_mut() {
                    Some(t) if same_line || same_size => t.0.push_str(word.text()),
                    _ => texts.push((word.text().to_owned(), look, down)),
                }
                down += word.text().matches('\n').count() as f32 * line;
            }
            for (text, look, down) in texts {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    continue;
                }
                let down = self.page.paper.map_or(0.0, |p| down / p.1);
                self.credits.push(Credit {
                    text,
                    x: place("default-x", width),
                    y: place("default-y", height).map(|y| 1.0 - y + down),
                    justify: match align {
                        Some("center") => 0,
                        Some("right") => 1,
                        _ => -1,
                    },
                    below: match first.get("valign") {
                        Some("top") => 0.8,
                        Some("middle") => 0.4,
                        _ => 0.0,
                    },
                    look,
                });
            }
        }
        if !self.credits.is_empty() {
            return;
        }
        let work = root.first("work").and_then(|w| w.text_of("work-title"));
        let title = root
            .text_of("movement-title")
            .filter(|t| !t.trim().is_empty());
        let creators = root.first("identification").into_iter();
        let creators = creators.flat_map(|i| i.all("creator"));
        let composer = { creators }.find(|c| c.get("type") == Some("composer"));
        let texts = [
            (title.or(work), 0.5, 0.06, 0, 24.0),
            (composer.map(|c| c.text()), 0.92, 0.1, 1, 12.0),
        ];
        for (text, x, y, justify, size) in texts {
            let text = text.unwrap_or_default().trim();
            if !text.is_empty() {
                self.credits.push(Credit {
                    text: text.to_owned(),
                    x: Some(x),
                    y: Some(y),
                    justify,
                    below: 0.0,
                    look: Look {
                        size: Some(size),
                        ..Look::default()
                    },
                });
            }
        }
    }

    // === The Notelist ===

    pub(crate) fn notelist(&self) -> Notelist {
        let mut records = Vec::new();
        // By when they are in the whole score
        let mut signs: Vec<(i32, usize)> = (self.signs.iter().enumerate())
            .map(|(i, (bar, time, ..))| (self.bars[*bar].start + time, i))
            .collect();
        signs.sort_unstable();
        let mut signs = signs.into_iter().peekable();
        let mut notes: Vec<usize> = (0..self.notes.len())
            .filter(|&i| !self.notes[i].grace)
            .collect();
        notes.sort_by_key(|&i| {
            let n = &self.notes[i];
            (n.bar, n.time, n.staffn, n.voice)
        });
        let mut notes = notes.into_iter().peekable();
        let mut clefs: HashMap<i8, u8> = HashMap::new();
        let staves: i8 = self.parts.iter().map(|p| p.staves).sum();
        for staffn in 1..=staves {
            // Where the file doesn't say
            let here = self
                .signs
                .iter()
                .filter(|s| s.0 == 0 && s.1 == 0 && s.2 == staffn);
            let here: Vec<&Sign> = here.map(|s| &s.3).collect();
            if !here.iter().any(|s| matches!(s, Sign::Clef(_))) {
                let clef_type = TREBLE_CLEF;
                records.push(NotelistRecord::Clef {
                    staff: staffn,
                    clef_type,
                });
            }
            if !here.iter().any(|s| matches!(s, Sign::Key(_))) {
                records.push(key_record(staffn, 0));
            }
            if !here.iter().any(|s| matches!(s, Sign::Time(..))) {
                records.push(NotelistRecord::TimeSig {
                    staff: staffn,
                    numerator: 4,
                    denominator: 4,
                });
            }
        }
        for (b, bar) in self.bars.iter().enumerate() {
            while let Some(&i) = notes.peek().filter(|&&i| self.notes[i].bar == b) {
                let time = self.notes[i].time;
                while let Some((_, s)) = signs.next_if(|(t, _)| *t <= bar.start + time) {
                    let (.., staff, sign) = &self.signs[s];
                    records.push(match sign {
                        Sign::Clef(clef_type) => {
                            clefs.insert(*staff, *clef_type);
                            NotelistRecord::Clef {
                                staff: *staff,
                                clef_type: *clef_type,
                            }
                        }
                        Sign::Key(sharps) => key_record(*staff, *sharps),
                        Sign::Time(numerator, denominator, ..) => NotelistRecord::TimeSig {
                            staff: *staff,
                            numerator: *numerator,
                            denominator: *denominator,
                        },
                    });
                }
                let here = std::iter::from_fn(|| {
                    notes.next_if(|&i| (self.notes[i].bar, self.notes[i].time) == (b, time))
                });
                let here: Vec<usize> = here.collect();
                for &i in &here {
                    let n = &self.notes[i];
                    let Some((t, (num, denom))) = n.tuplet_starts.zip(n.ratio) else {
                        continue;
                    };
                    let digit = |yes| if yes { '1' } else { '0' };
                    records.push(NotelistRecord::Tuplet {
                        voice: n.voice,
                        part: n.part as i8 + 1,
                        num,
                        denom,
                        appear: [t.num_vis, t.denom_vis, t.bracket]
                            .map(digit)
                            .iter()
                            .collect(),
                    });
                }
                for i in here {
                    let clef = clefs.get(&self.notes[i].staffn).copied();
                    records.push(self.record(i, bar.start, clef.unwrap_or(TREBLE_CLEF)));
                }
            }
            let next = self.bars.get(b + 1).is_some_and(|n| n.repeat_left);
            records.push(NotelistRecord::Barline {
                time: bar.start + bar.len,
                bar_type: match (bar.right, next) {
                    (BAR_RPT_R, true) => BAR_RPT_LR,
                    (_, true) => BAR_RPT_L,
                    (right, false) => right,
                },
                number: None,
            });
        }
        let mut part_staves: Vec<u8> = self.parts.iter().map(|p| p.staves as u8).collect();
        part_staves.push(0);
        Notelist {
            version: 2,
            filename: String::new(),
            part_staves,
            start_meas: self.first_number,
            records,
        }
    }

    /// The place of a note and its MIDI number, with this clef
    fn pitch(&self, note: &Note, clef: u8) -> (i16, u8) {
        let mut place = note.place;
        if note.unpitched {
            place += clef_middle_c_half_ln(clef) - clef_middle_c_half_ln(TREBLE_CLEF);
            if self.page.has_one_line(note.staffn) {
                // Its line is E4 in the file, but the middle one of five in OG.
                place += ONE_LINE_UP;
            }
        }
        let acc = (note.alter + AC_NATURAL as i8) as u8;
        (place, pitch_to_midi(place, acc).clamp(0, 127) as u8)
    }

    fn record(&self, i: usize, bar_start: i32, clef: u8) -> NotelistRecord {
        let n = &self.notes[i];
        let sign = |yes, sign| if yes { sign } else { '.' };
        let info = [
            '.',
            sign(n.tied_l && !n.rest, ')'),
            sign(n.tied_r && !n.rest, '('),
            '.',
            '.',
            sign(n.in_tuplet, 'T'),
        ];
        let (time, stem_info) = (bar_start + n.time, info.iter().collect());
        let part = n.part as i8 + 1;
        if n.rest {
            return NotelistRecord::Rest {
                time,
                voice: n.voice,
                part,
                staff: n.staffn,
                dur: if n.whole { WHOLEMR_L_DUR } else { n.l_dur },
                dots: if n.whole { 0 } else { n.dots },
                stem_info,
                appear: 1,
                mods: Vec::new(),
            };
        }
        NotelistRecord::Note {
            time,
            voice: n.voice,
            part,
            staff: n.staffn,
            dur: n.l_dur,
            dots: n.dots,
            note_num: self.pitch(n, clef).1,
            acc: n.accident,
            effective_acc: (n.alter + AC_NATURAL as i8) as u8,
            // `config.legatoPct`
            play_dur: (n.dur * 95 / 100).max(1) as i16,
            velocity: 75,
            stem_info,
            appear: 1,
            mods: Vec::new(),
            segments: [0; 6],
        }
    }

    // === In the score ===

    /// Where things of the file are in the score
    fn places(&self, score: &InterpretedScore) -> Places {
        let mut voices: HashMap<(usize, i8), i8> = HashMap::new();
        for v in 1..=100 {
            if let Some((part, number)) = notes::part_and_voice(score, v) {
                voices.entry((part - 1, number)).or_insert(v);
            }
        }
        let mut bars: Vec<PlacedBar> = Vec::new();
        let mut system = 0;
        for obj in score.walk() {
            match obj.data {
                ObjData::System(_) => system += 1,
                ObjData::Measure(_) if barlines::is_fake(score, obj.index) => {
                    if let Some(last) = bars.last_mut() {
                        last.end = obj.index;
                    }
                }
                ObjData::Measure(_) => {
                    if let Some(last) = bars.last_mut().filter(|b| b.end == NILINK) {
                        last.end = obj.index;
                    }
                    bars.push(PlacedBar {
                        measure: obj.index,
                        end: NILINK,
                        system,
                        syncs: Vec::new(),
                    });
                }
                ObjData::Sync(_) => {
                    if let Some(bar) = bars.last_mut() {
                        bar.syncs.push(obj.index);
                    }
                }
                _ => {}
            }
        }
        Places { voices, bars }
    }

    /// The sync at a time, or else the next, or the last of the bar
    fn sync_at(&self, places: &Places, bar: usize, time: i32) -> Option<Link> {
        let syncs = &places.bars.get(bar)?.syncs;
        let times = &self.bars[bar].times;
        let i = times.iter().take_while(|t| **t + NEAR < time).count();
        syncs.get(i).or(syncs.last()).copied()
    }

    /// The last sync before a time
    fn sync_before(&self, places: &Places, bar: usize, time: i32) -> Option<Link> {
        let syncs = &places.bars.get(bar)?.syncs;
        let times = &self.bars[bar].times;
        let i = times.iter().take_while(|t| **t + NEAR < time).count();
        syncs.get(i.checked_sub(1)?).copied()
    }

    fn voice(&self, places: &Places, n: &Note) -> i8 {
        let voice = places.voices.get(&(n.part, n.voice));
        voice.copied().unwrap_or(n.voice)
    }

    /// The names and sounds of parts, and grace notes. The score has to be spaced after this.
    pub(crate) fn add_graces(&self, score: &mut InterpretedScore) {
        for infos in [&mut score.part_infos, &mut score.master_part_infos] {
            for (info, part) in infos.iter_mut().skip(1).zip(&self.parts) {
                let shorter;
                let short = match part.short_name.is_empty() {
                    true => &part.name,
                    // OG has room for 11 characters: "Cl. (B Flat) 1" is better as "Cl. 1".
                    false if part.short_name.chars().count() >= info.short_name.len() => {
                        let plain = |n: &str| {
                            Some(format!(
                                "{} {}",
                                n.split_once(" (")?.0,
                                n.rsplit_once(") ")?.1
                            ))
                        };
                        shorter = plain(&part.short_name).unwrap_or(part.short_name.clone());
                        &shorter
                    }
                    false => &part.short_name,
                };
                if !part.name.is_empty() {
                    master::set_name(&mut info.name, &part.name);
                }
                if !short.is_empty() {
                    master::set_name(&mut info.short_name, short);
                }
                if let Some((semitones, letter)) = part.transpose {
                    info.transpose = semitones;
                    info.tran_name = letter as u8;
                    let natural = pitch_to_midi("CDEFGAB".find(letter).unwrap_or(0) as i16, 0);
                    let off = (semitones as i16 - natural).rem_euclid(12);
                    info.tran_acc = match off {
                        11 => b'b',
                        1 => b'#',
                        _ => b' ',
                    };
                }
                info.channel = part.channel.filter(|c| (1..=16).contains(c)).unwrap_or(1);
                info.patch_num = part.program.filter(|p| (1..=128).contains(p)).unwrap_or(1);
            }
        }
        set_transposed(score, self.transposed);

        let places = self.places(score);
        let mut last: Option<(NoteRef, i8)> = None;
        let mut beams: BTreeMap<i8, Vec<Link>> = BTreeMap::new();
        for n in self.notes.iter().filter(|n| n.grace && !n.rest) {
            // Those after the last note of a measure go before its end.
            let after = self.bars[n.bar].times.iter().all(|t| *t + NEAR < n.time);
            let end = places
                .bars
                .get(n.bar)
                .map(|b| b.end)
                .filter(|e| *e != NILINK);
            let before = match after {
                true => end.or(self.sync_at(&places, n.bar, n.time)),
                false => self.sync_at(&places, n.bar, n.time),
            };
            let Some(before) = before else { continue };
            let voice = self.voice(&places, n);
            let clef = crate::context::get_context_at(score, before, n.staffn).clef_type as u8;
            let new = NewNote {
                staffn: n.staffn,
                voice,
                half_ln: clef_middle_c_half_ln(clef) - self.pitch(n, clef).0,
                accident: n.accident,
                l_dur: n.l_dur,
                ndots: n.dots,
                rest: false,
            };
            let made = match last.filter(|_| n.chord) {
                Some((first, _)) => grace::add(score, first.sync, new),
                None => grace::insert(score, before, &new),
            };
            let Ok(made) = made else { continue };
            if n.string > 0 {
                // Tablature that is added later shows it.
                let _ = tab::set_string(score, made, n.string);
            }
            let notes = clipboard::notes_mut(score, made.sync);
            if let Some(note) = notes.and_then(|v| v.get_mut(made.index)) {
                note.head_shape = n.head;
                note.note_num = n.sound.unwrap_or(note.note_num);
            }
            if n.chord {
                continue;
            }
            last = Some((made, voice));
            let beam = beams.entry(voice).or_default();
            match n.beams.first().map(|b| b.as_str()) {
                Some("begin") => *beam = vec![made.sync],
                Some("continue") => beam.push(made.sync),
                Some("end") => {
                    beam.push(made.sync);
                    grace::beam(score, &std::mem::take(beam), voice);
                }
                _ => {}
            }
        }
    }

    /// The score with the file's paper, margins, size of staves, and distances between them,
    /// which in OG are the same for all systems.
    pub(crate) fn set_page(&self, score: &InterpretedScore) -> Option<InterpretedScore> {
        let mut master = Master::of(score).ok()?;
        for &(first, last, symbol, bars) in &self.page.groups {
            master.selected = (first..=last).collect();
            master.group(symbol, bars);
        }
        master.selected.clear();
        let is_page =
            |(w, h): &(f32, f32)| (200.0..2000.0).contains(w) && (200.0..2000.0).contains(h);
        if let Some((w, h)) = self.page.paper.filter(is_page) {
            master.set_paper(w.round() as i16, h.round() as i16);
            let [left, top, right, bottom] = self.page.margins.unwrap_or([36.0; 4]);
            // Printers can't go to the edge.
            let left = left.clamp(18.0, w / 4.0);
            let right = right.clamp(18.0, w / 4.0);
            let top = top.clamp(18.0, h / 4.0);
            let bottom = bottom.clamp(18.0, h / 4.0);
            master.set_margins(Rect {
                top: top as i16,
                left: left as i16,
                bottom: (h - bottom) as i16,
                right: (w - right) as i16,
            });
        }
        let one_line = self.page.one_line.iter().filter(|(_, one)| **one);
        master.selected = one_line.map(|(staffn, _)| *staffn).collect();
        if !master.selected.is_empty() {
            master.set_staff_lines(1, true, true);
            master.selected.clear();
        }
        let usual = master.staff_size() as usize;
        let near = |size: f32| {
            let off = |i: &usize| ((STAFF_SIZES[*i] as f32 - size).abs() * 100.0) as i32;
            (0..STAFF_SIZES.len()).min_by_key(off).unwrap_or(usual)
        };
        let title = self.title_room(&master.score) - master.margins.top;
        let room = master.margins.bottom - master.margins.top - title.clamp(0, 127);
        let room = room as i32 * 16;
        // The first size of which a system fits on a page
        let from = self.page.staff.map_or(usual, near);
        for (size, points) in STAFF_SIZES.iter().enumerate().skip(from) {
            let mut new = master.clone();
            new.set_staff_size(size as i16, true);
            let staff = *points as f32 * 16.0;
            let (tops, height) = self.staff_places(&new, staff);
            let room = room - self.more_for_tabs(staff);
            if height <= room || size == STAFF_SIZES.len() - 1 {
                // As close as they must be if even the smallest is too tall
                let squeeze = |n: i32| match height > room {
                    true => (n as i64 * room as i64 / height as i64) as i32,
                    false => n,
                };
                new.set_places(tops.into_iter().map(squeeze).collect(), squeeze(height));
                for (staffn, percent) in &self.page.sizes {
                    let own = near(*points as f32 * percent / 100.0);
                    if own != size {
                        new.selected = [*staffn].into();
                        new.set_selected_size(own as i16);
                    }
                }
                return Some(new.apply());
            }
        }
        None
    }

    /// How much higher tablature is than the five lines that it is until it is made
    fn more_for_tabs(&self, staff: f32) -> i32 {
        let more = self.tabs.iter().filter_map(|t| {
            let lines = self.tuning(*t)?.lines() as f32;
            Some(((lines - 1.0) * LINES_APART / 4.0 - 1.0).max(0.0) * staff)
        });
        more.sum::<f32>() as i32
    }

    /// Where the staves of a system go if five lines are as high as `staff`, and its height
    fn staff_places(&self, master: &Master, staff: f32) -> (Vec<i32>, i32) {
        /// Lyrics of another verse are that much lower, in heights of a staff.
        const VERSE: f32 = 0.5;
        let (old, old_height) = master.places();
        let lyrics = |staffn: i8| {
            let own = self.notes.iter().filter(|n| n.staffn == staffn);
            let verses = own.flat_map(|n| &n.lyrics).map(|l| l.0).max();
            verses.map_or(0.0, |v| 1.1 + VERSE * v as f32)
        };
        let mut tops = vec![old[0]];
        for staffn in 2..=old.len() as i8 {
            let i = staffn as usize - 1;
            let usual = (old[i] - old[i - 1]) as f32 / staff - 1.0;
            let mut told = self
                .page
                .distances
                .get(&staffn)
                .cloned()
                .unwrap_or_default();
            told.sort_by(f32::total_cmp);
            let gap = told.get(told.len() / 2).copied().or(self.page.distance);
            let gap = gap.unwrap_or(usual);
            // In the file it is from line to line, and here from where the five would be.
            let hidden =
                [staffn - 1, staffn].map(|s| self.page.has_one_line(s) as i32 as f32 / 2.0);
            let is_told = !told.is_empty() || self.page.distance.is_some();
            let hidden = if is_told { hidden.iter().sum() } else { 0.0 };
            let gap = (gap.clamp(0.5, 6.0) - hidden)
                .max(0.0)
                .max(lyrics(staffn - 1));
            tops.push(tops[i - 1] + ((1.0 + gap) * staff) as i32);
        }
        let last = old.len() - 1;
        let below = (old_height - old[last]).max(((1.0 + lyrics(last as i8 + 1)) * staff) as i32);
        let height = tops[last] + below;
        (tops, height)
    }

    /// How much room the texts at the top of the first page need, in points
    pub(crate) fn title_room(&self, score: &InterpretedScore) -> i16 {
        let bottoms = self.credits.iter().filter_map(|c| {
            let y = c.y.filter(|y| *y < 0.35)?;
            let lines = c.text.lines().count() as f32 - 1.0;
            let size = c.look.size.unwrap_or(12.0);
            Some(y * score.page_height_pt + (c.below + 1.2 * lines) * size)
        });
        bottoms.fold(0.0, f32::max) as i16
    }

    /// Show the parts' names if there are more than one.
    pub(crate) fn show_names(&self, score: &mut InterpretedScore) {
        let named = self.parts.iter().filter(|p| !p.name.is_empty()).count();
        if self.parts.len() < 2 || named == 0 {
            return;
        }
        let (mut first, mut others) = settings::left_ends(score);
        let need = |names| (settings::name_margin(score, names).min(200.0) * 16.0) as Ddist;
        first.names = 2;
        first.indent = first.indent.max(need(2));
        if self.parts.iter().any(|p| !p.short_name.is_empty()) {
            (others.names, others.indent) = (1, need(1));
        }
        // If they can't be shown, they can still be from the menu.
        let _ = settings::set_left_ends(score, first, others);
    }

    /// Lyrics, which notes make room for. Returns how many couldn't be added.
    pub(crate) fn add_lyrics(&self, score: &mut InterpretedScore) -> usize {
        let places = self.places(score);
        let refs = self.find_notes(score, &places);
        let mut lost = 0;
        for (n, at) in self.notes.iter().zip(&refs) {
            let Some(at) = *at else { continue };
            for (verse, lyric) in &n.lyrics {
                /// Half-lines from the top of the staff
                const FIRST: i16 = 15;
                let place = TextPlace::Object {
                    link: at.sync,
                    staffn: n.staffn,
                    voice: self.voice(&places, n),
                    half_ln: FIRST + 4 * (verse - 1),
                };
                let Some(look) = style(score, FONT_R4) else {
                    continue;
                };
                let new = NewText {
                    kind: GraphicType::GrLyric,
                    text: lyric.clone(),
                    style: FONT_R4,
                    look,
                    expanded: false,
                };
                if texts::insert_text(score, place, &new).is_err() {
                    lost += 1;
                }
            }
        }
        lost
    }

    /// Everything else. Returns what couldn't be, and how many of each.
    /// "P.M." and "let ring" as texts with dashes, as many programs have them, are for all notes
    /// below the dashes. Of ties to nothing, those on tablature mean the same.
    fn find_techniques(&mut self) {
        let code_of = |text: &str| {
            let text = text.to_lowercase().replace([' ', '.'], "");
            match text.as_str() {
                "pm" | "palmmute" => Some(MOD_PALM_MUTE),
                "letring" => Some(MOD_LET_RING),
                _ => None,
            }
        };
        let mut gone = Vec::new();
        for (i, m) in self.marks.iter().enumerate() {
            let MarkKind::Text(_, text, _) = &m.kind else {
                continue;
            };
            let Some(code) = code_of(text) else { continue };
            let here = (m.bar, m.time, m.staffn);
            let mut rest = self.marks.iter().enumerate();
            let start = rest.find_map(|(j, o)| match &o.kind {
                MarkKind::Stroke(Some(_), number)
                    if (o.bar, o.time, o.staffn) == here && !gone.contains(&j) =>
                {
                    Some((j, number))
                }
                _ => None,
            });
            let Some((start, number)) = start else {
                continue;
            };
            let mut rest = self.marks.iter().enumerate();
            let end = rest.find(|(j, o)| {
                let is_end = matches!(&o.kind, MarkKind::Stroke(None, n) if n == number);
                let is_later = (o.bar, o.time) > (m.bar, m.time) || *j > start;
                is_end && is_later && o.staffn == m.staffn
            });
            let Some((end, last)) = end else { continue };
            for n in &mut self.notes {
                let at = (n.bar, n.time);
                let below =
                    at == (m.bar, m.time) || at > (m.bar, m.time) && at < (last.bar, last.time);
                if below && n.staffn == m.staffn && !n.rest && !n.mods.iter().any(|m| m.0 == code) {
                    n.mods.push((code, 0));
                }
            }
            gone.extend([i, start, end]);
        }
        let mut index = 0;
        self.marks.retain(|_| {
            index += 1;
            !gone.contains(&(index - 1))
        });
        for n in &mut self.notes {
            if self.tabs.contains(&n.staffn) && !n.mods.iter().any(|m| m.0 == MOD_LET_RING) {
                for m in n.mods.iter_mut().filter(|m| m.0 == MOD_LAISSEZ_VIBRER) {
                    m.0 = MOD_LET_RING;
                }
            }
        }
    }

    pub(crate) fn add_marks(&self, score: &mut InterpretedScore) -> BTreeMap<&'static str, usize> {
        let mut lost = BTreeMap::new();
        // Tablature first, since it changes the staves that the notes are on
        for staffn in &self.tabs {
            let tuning = self.tuning(*staffn);
            match tuning.and_then(|t| tab::make_tab(score, *staffn, &t).ok()) {
                Some(new) => {
                    *score = new;
                    if let Some(from) = self.follows.get(staffn) {
                        let _ = tab::follow(score, *from);
                    }
                }
                None => *lost.entry("tablature").or_insert(0) += 1,
            }
        }
        // They have other heights now.
        if !self.tabs.is_empty() {
            master::fit_pages(score);
        }
        let places = self.places(score);
        for (bar, placed) in self.bars.iter().zip(&places.bars) {
            let key = score
                .get(placed.end)
                .map_or(NILINK, |o| o.header.first_sub_obj);
            if let Some(look) = bar.look {
                let subs = score.measures.get_mut(&key).into_iter().flatten();
                subs.for_each(|m| barlines::set_kind(m, look));
            }
        }
        let mut lose = |what| *lost.entry(what).or_insert(0) += 1;
        let refs = self.find_notes(score, &places);
        let mut rolled = BTreeSet::new();
        self.set_looks(score, &refs);
        self.set_time_signs(score, &places);
        self.set_roles(score, &places, &refs);
        self.add_beams(score, &places, &refs);
        self.place_tuplets(score, &refs);
        self.add_inner_tuplets(score, &refs);
        self.add_slurs(score, &refs, &mut lose);
        for (n, at) in self.notes.iter().zip(&refs).filter(|(n, _)| n.strokes > 0) {
            let Some(at) = *at else { continue };
            let voice = crate::edit::note_at(score, at).map_or(0, |n| n.voice);
            match tremolo_pairs::pair_from(score, at.sync, voice) {
                Some(syncs) => tremolo_pairs::set(score, syncs, voice, n.strokes),
                None => lose("tremolos"),
            }
        }
        for (n, at) in self.notes.iter().zip(&refs) {
            let Some(at) = *at else { continue };
            if n.string > 0
                // Also on notation, for tablature that is added later
                && tab::set_string(score, at, n.string).is_err()
            {
                lose("strings");
            }
            if !n.changes.is_empty() {
                let staffn = crate::follow::tab_for(score, n.staffn);
                let tuning = staffn.and_then(|s| crate::tablature::tuning_on(score, s));
                let known = tuning.map_or(Vec::new(), |t| t.changes);
                let number = |name: &String| known.iter().position(|c| c.name == *name);
                let numbers = n.changes.iter().filter_map(number).map(|i| i as i8 + 1);
                let numbers: Vec<i8> = numbers.collect();
                if tab::set_changes(score, at, &numbers).is_err() {
                    lose("pedals and levers");
                }
            }
            if n.character.is_some() && (!n.rest || n.whole) {
                crate::noteheads::set_character(score, at, n.character);
            }
            for &(code, data) in &n.mods {
                if marks::add_with_data(score, at, code, data).is_err() {
                    lose("note modifiers");
                }
            }
            // All notes of a chord say so.
            let voice = crate::edit::note_at(score, at).map_or(0, |n| n.voice);
            let is_new = |how: &ArpeggioType| rolled.insert((at.sync, voice, *how as u8));
            if let Some(how) = n.arpeggio.filter(is_new) {
                if texts::insert_arpeggio(score, at, how).is_err() {
                    lose("arpeggio signs");
                }
            }
        }
        if let Some(every) = self.numbering {
            let old = settings::measure_numbers(score);
            // They can still be had from the menu.
            let _ = settings::set_measure_numbers(score, settings::MeasureNumbers { every, ..old });
        }
        self.add_glissandi(score, &refs, &mut lose);
        self.add_directions(score, &places, &mut lose);
        self.add_endings(score, &places, &mut lose);
        for credit in &self.credits {
            if add_credit(score, credit).is_none() {
                lose("texts");
            }
        }
        lost
    }

    /// What tuning a staff of tablature has. If the file doesn't say, it is a usual one.
    fn tuning(&self, staffn: i8) -> Option<Tuning> {
        let (lines, text) = self.tunings.get(&staffn).cloned().unwrap_or_default();
        let usual = |lines| {
            let mut all = TUNINGS.iter().filter_map(|t| Tuning::parse(t.1).ok());
            all.find(|t| t.strings() == lines)
        };
        let mut tuning = match text {
            Some(text) => Tuning::parse(&text).ok()?,
            None => usual(if lines == 0 { 6 } else { lines })?,
        };
        if let Some(levers) = self.levers.get(&staffn) {
            // One that is damaged is as if it weren't there.
            tuning = Tuning::parse(&format!("{tuning} {levers}")).unwrap_or(tuning);
        }
        tuning.follows = self.follows.contains_key(&staffn);
        tuning.rhythm = match self.tab_stems.get(&staffn) {
            Some(true) => Rhythm::Above,
            Some(false) => Rhythm::Below,
            None => Rhythm::Hidden,
        };
        Some(tuning)
    }

    /// Where each note of the file is in the score
    fn find_notes(&self, score: &InterpretedScore, places: &Places) -> Vec<Option<NoteRef>> {
        let mut taken = BTreeSet::new();
        let mut found = Vec::new();
        for n in &self.notes {
            let sync = match n.grace {
                true => None,
                false => self.sync_at(places, n.bar, n.time),
            };
            let at = sync.and_then(|sync| {
                let key = score.get(sync)?.header.first_sub_obj;
                let clef = crate::context::get_context_at(score, sync, n.staffn).clef_type as u8;
                let place = self.pitch(n, clef).0;
                let voice = self.voice(places, n);
                let mut all = score.notes.get(&key)?.iter().enumerate();
                let index = all.position(|(i, m)| {
                    let same = m.header.staffn == n.staffn && m.voice == voice && m.rest == n.rest;
                    let same = same && (n.rest || -qd2half_ln(m.yqpit) == place);
                    same && !taken.contains(&(sync, i))
                })?;
                taken.insert((sync, index));
                Some(NoteRef { sync, index })
            });
            found.push(at);
        }
        found
    }

    fn set_looks(&self, score: &mut InterpretedScore, refs: &[Option<NoteRef>]) {
        for (n, at) in self.notes.iter().zip(refs) {
            let Some(at) = at else { continue };
            let key = score
                .get(at.sync)
                .map_or(NILINK, |o| o.header.first_sub_obj);
            let note = score.notes.get_mut(&key).and_then(|v| v.get_mut(at.index));
            if let Some(note) = note {
                note.head_shape = match (n.hidden, n.rest) {
                    (true, true) => HeadShape::NoVis as u8,
                    (true, false) => HeadShape::NothingVis as u8,
                    _ => n.head,
                };
                note.small = n.small;
                // It has no drum that the file tells of. One line is for one drum, whichever it is.
                let is_drum = n.unpitched
                    && self.parts[n.part].channel == Some(10)
                    && !self.page.has_one_line(n.staffn);
                let usual = is_drum.then(|| crate::drums::usual(note.yqpit, n.head));
                note.note_num = n.sound.or(usual).unwrap_or(note.note_num);
                note.courtesy_acc = n.courtesy as u8;
            }
        }
    }

    /// C and the like
    fn set_time_signs(&self, score: &mut InterpretedScore, places: &Places) {
        let mut kinds: HashMap<i8, Vec<(i8, i8, i8)>> = HashMap::new();
        for (.., staffn, sign) in &self.signs {
            if let Sign::Time(num, denom, kind, _) = sign {
                let of_staff = kinds.entry(*staffn).or_default();
                // Notelists leave out those that change nothing.
                if of_staff.last().is_none_or(|t| (t.0, t.1) != (*num, *denom)) {
                    of_staff.push((*num, *denom, *kind));
                }
            }
        }
        let mut count: HashMap<i8, usize> = HashMap::new();
        let walk = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::TimeSig(_)));
        let keys: Vec<Link> = walk.map(|o| o.header.first_sub_obj).collect();
        for key in keys {
            for t in score.timesigs.get_mut(&key).into_iter().flatten() {
                let i = count.entry(t.header.staffn).or_default();
                let kind = kinds.get(&t.header.staffn).and_then(|k| k.get(*i));
                if let Some((_, _, kind)) =
                    kind.filter(|k| (k.0, k.1) == (t.numerator, t.denominator))
                {
                    t.header.sub_type = *kind;
                    *i += 1;
                }
            }
        }
        self.divide_beats(score, places);
        crate::notelist::editable::fill_contexts(score);
    }

    /// The groups of beats of additive meters. Where only those change, there is no time signature
    /// yet.
    fn divide_beats(&self, score: &mut InterpretedScore, places: &Places) {
        let mut last: HashMap<i8, &Sign> = HashMap::new();
        let mut new: BTreeMap<(usize, i8, &[i32]), Vec<i8>> = BTreeMap::new();
        for (bar, time, staffn, sign) in &self.signs {
            let Sign::Time(_, denom, _, groups) = sign else {
                continue;
            };
            let before = last.insert(*staffn, sign);
            let is_same = before.is_some_and(|b| b == sign);
            let none = !matches!(before, Some(Sign::Time(.., g)) if g.len() > 1);
            if *time == 0 && !is_same && !(groups.len() < 2 && none) {
                new.entry((*bar, *denom, groups)).or_default().push(*staffn);
            }
        }
        let count = crate::draw::helpers::count_staves(score);
        for ((bar, denom, groups), on) in new {
            // It is before the first barline, or after the one of its measure.
            let measure = places.bars.get(bar).map_or(NILINK, |b| b.measure);
            let mut here = NILINK;
            let mut at = NILINK;
            for o in score.walk() {
                match o.data {
                    ObjData::Measure(_) if o.index == measure => at = measure,
                    ObjData::Measure(_) if bar == 0 => break,
                    ObjData::Measure(_) | ObjData::Sync(_) if at == measure => break,
                    ObjData::TimeSig(_) if bar == 0 || at == measure => here = o.index,
                    _ => {}
                }
            }
            if here != NILINK {
                signs::divide_beats(score, here, &on, groups);
                continue;
            }
            let Some(next) = score.get(measure).map(|o| o.header.right) else {
                continue;
            };
            let place = signs::SignPlace::Before(next);
            let beats = groups.iter().sum::<i32>() as i8;
            let staves = match on.len() == count {
                true => vec![None],
                false => on.into_iter().map(Some).collect(),
            };
            for staffn in staves {
                let _ = match groups.len() {
                    1 => signs::insert_time_sig(score, place, staffn, N_OVER_D, beats, denom),
                    _ => signs::insert_additive_time_sig(score, place, staffn, groups, denom),
                };
            }
        }
    }

    /// Of three or more voices on a staff, the middle ones have stems on the side that most of
    /// them have in the file. Nightingale has them up otherwise.
    fn set_roles(&self, score: &mut InterpretedScore, places: &Places, refs: &[Option<NoteRef>]) {
        let mut voices: BTreeMap<i8, BTreeMap<i8, (i32, Vec<Link>)>> = BTreeMap::new();
        for (n, at) in self.notes.iter().zip(refs) {
            let Some(at) = at.filter(|_| !n.rest) else {
                continue;
            };
            let of_staff = voices.entry(n.staffn).or_default();
            let (up, syncs) = of_staff.entry(self.voice(places, n)).or_default();
            *up += n.stem_up.map_or(0, |up| if up { 1 } else { -1 });
            syncs.push(at.sync);
        }
        for (staffn, of_staff) in voices.into_iter().filter(|(_, v)| v.len() > 2) {
            for (voice, (up, syncs)) in of_staff {
                let is_up = notes::voice_role(score, voice, staffn) == VoiceRole::Upper;
                if up == 0 || (up > 0) == is_up {
                    continue;
                }
                // UPPER and LOWER
                notes::set_voice_role(score, voice, if up > 0 { 3 } else { 4 });
                for sync in syncs {
                    notes::fix_sync_voice(score, sync, voice);
                }
            }
        }
    }

    fn add_beams(&self, score: &mut InterpretedScore, places: &Places, refs: &[Option<NoteRef>]) {
        let mut voices: BTreeMap<i8, Vec<Link>> = BTreeMap::new();
        for (n, at) in self.notes.iter().zip(refs) {
            if let Some(at) = at {
                voices
                    .entry(self.voice(places, n))
                    .or_default()
                    .push(at.sync);
            }
        }
        for (&voice, syncs) in &voices {
            let _ = spans::unbeam_notes(score, syncs, voice);
            if !self.has_beams {
                let _ = beaming::beam_by_beat(score, syncs, voice);
            }
        }
        // Those that are open, with how the second beam goes on from each
        let mut open: HashMap<i8, Vec<(Link, String)>> = HashMap::new();
        let mut fans: HashMap<i8, u8> = HashMap::new();
        for (n, at) in self.notes.iter().zip(refs) {
            let (Some(at), Some(first)) = (at, n.beams.first()) else {
                continue;
            };
            let voice = self.voice(places, n);
            let second = n.beams.get(1).cloned().unwrap_or_default();
            let beam = open.entry(voice).or_default();
            if first == "begin" {
                beam.clear();
                fans.remove(&voice);
            }
            if n.fan != 0 {
                fans.insert(voice, n.fan);
            }
            beam.push((at.sync, second));
            if first != "end" {
                continue;
            }
            let beam = std::mem::take(beam);
            // With the rests in it
            let all = voices.get(&voice).map_or(&[][..], |v| v);
            let at =
                |b: Option<&(Link, String)>| all.iter().position(|l| Some(*l) == b.map(|b| b.0));
            let (Some(from), Some(to)) = (at(beam.first()), at(beam.last())) else {
                continue;
            };
            let syncs = all.get(from..=to).unwrap_or_default();
            let Ok(made) = spans::beam_notes(score, syncs, voice) else {
                continue;
            };
            beaming::set_feather(score, &made, fans.remove(&voice).unwrap_or(0));
            for pair in beam.windows(2) {
                if pair[0].1 == "end" && pair[1].1 == "begin" {
                    let _ = beaming::break_beam_before(score, pair[1].0, voice);
                }
            }
        }
    }

    /// Put the numbers and brackets of tuplets on the side that the file has them on, just
    /// outside of the staff and the stems, which have only now got their lengths.
    fn place_tuplets(&self, score: &mut InterpretedScore, refs: &[Option<NoteRef>]) {
        let tuplets = score.walk().filter_map(|o| match &o.data {
            ObjData::Tuplet(t) => {
                let notes = score.tuplets.get(&o.header.first_sub_obj)?;
                let syncs: Vec<Link> = notes.iter().map(|n| n.tp_sync).collect();
                Some(((*syncs.first()?, t.voice), (o.index, syncs)))
            }
            _ => None,
        });
        let tuplets: HashMap<(Link, i8), (Link, Vec<Link>)> = tuplets.collect();
        for (n, at) in self.notes.iter().zip(refs) {
            let (Some(at), Some(start)) = (*at, n.tuplet_starts) else {
                continue;
            };
            let voice = crate::edit::place::notes_of(score, at.sync).get(at.index);
            let Some(voice) = voice.map(|n| n.voice) else {
                continue;
            };
            let Some((tuplet, syncs)) = tuplets.get(&(at.sync, voice)) else {
                continue;
            };
            let staff = crate::context::get_context_at(score, at.sync, n.staffn);
            let height = staff.staff_height;
            let space = height / (staff.staff_lines as Ddist - 1).max(1);
            let (mut top, mut bottom, mut ups, mut stems) = (0, height, 0, 0);
            let (mut ends, mut beamed) = (Vec::new(), true);
            for &sync in syncs {
                let notes = crate::edit::place::notes_of(score, sync).iter();
                for n in notes.filter(|n| n.voice == voice && !n.rest) {
                    top = top.min(n.yd - space / 2).min(n.ystem);
                    bottom = bottom.max(n.yd + space / 2).max(n.ystem);
                    beamed &= n.beamed;
                    if n.ystem != n.yd {
                        ends.push(n.ystem);
                        stems += 1;
                        ups += (n.ystem < n.yd) as i32;
                    }
                }
            }
            let above = start.above.unwrap_or(2 * ups >= stems);
            if let Some(ObjData::Tuplet(t)) = score.get_mut(*tuplet).map(|o| &mut o.data) {
                // A number alone goes to the middle of the beam, which may be far from its
                // higher or lower end.
                let along = beamed && t.brack_vis == 0 && ups == if above { stems } else { 0 };
                if let (true, Some(a), Some(b)) = (along, ends.first(), ends.last()) {
                    let middle = (a + b) / 2;
                    (top, bottom) = (middle.min(0), middle.max(height));
                }
                // Half a space from the numbers, which are 1.37 spaces high and stand on y
                let y = match above {
                    true => top - space / 2,
                    false => bottom + 15 * space / 8,
                };
                (t.yd_first, t.yd_last) = (y, y);
            }
        }
    }

    /// The notes are where they belong, as the file says when each is.
    fn add_inner_tuplets(&self, score: &mut InterpretedScore, refs: &[Option<NoteRef>]) {
        let mut all: BTreeMap<usize, (Fancy, i8, Vec<Link>)> = BTreeMap::new();
        for (n, at) in self.notes.iter().zip(refs) {
            let (Some((number, how)), Some(at)) = (n.inner, *at) else {
                continue;
            };
            let note = crate::edit::place::notes_of(score, at.sync).get(at.index);
            let voice = note.map_or(NOONE, |n| n.voice);
            let (_, _, syncs) = all.entry(number).or_insert((how, voice, Vec::new()));
            if !syncs.contains(&at.sync) {
                syncs.push(at.sync);
            }
        }
        for (how, voice, syncs) in all.into_values() {
            if tuplets::put_inside(score, &syncs, voice, how) {
                crate::time_stamps::fix_time_stamps(score, syncs[0]);
            }
        }
    }

    fn add_slurs(
        &self,
        score: &mut InterpretedScore,
        refs: &[Option<NoteRef>],
        lose: &mut dyn FnMut(&'static str),
    ) {
        // Voices of a measure are one after the other in the file, so that a slur can end
        // before it begins there.
        let mut starts: HashMap<(usize, &str), Vec<usize>> = HashMap::new();
        let mut stops: HashMap<(usize, &str), Vec<usize>> = HashMap::new();
        let mut pairs = Vec::new();
        for (i, n) in self.notes.iter().enumerate() {
            for (is_start, number) in &n.slurs {
                let key = (n.part, &**number);
                let (ours, others) = match is_start {
                    true => (&mut starts, &mut stops),
                    false => (&mut stops, &mut starts),
                };
                match others.entry(key).or_default().pop() {
                    Some(other) => pairs.push(if *is_start { (i, other) } else { (other, i) }),
                    None => ours.entry(key).or_default().push(i),
                }
            }
        }
        for (from, to) in pairs {
            // Those from grace notes belong to what they are before.
            let (Some(from), Some(to)) = (refs[from], refs[to]) else {
                lose("slurs");
                continue;
            };
            if slurs::connect(score, from, to.sync, false).is_err() {
                lose("slurs");
            }
        }
        // They are slurs with letters here, also if the file has no slurs for them. One is for all
        // notes of a chord.
        let mut done = BTreeSet::new();
        for (n, at) in self.notes.iter().zip(refs) {
            let (Some(letter), Some(at)) = (n.letter, *at) else {
                continue;
            };
            let voice = crate::edit::note_at(score, at).map_or(0, |n| n.voice);
            if !done.insert((at.sync, voice)) {
                continue;
            }
            let to = slurs::next_in_voice(score, at.sync, voice);
            if to.is_none_or(|to| slurs::letter_slur(score, at, to, letter).is_err()) {
                lose("hammer-ons and pull-offs");
            }
        }
    }

    fn add_directions(
        &self,
        score: &mut InterpretedScore,
        places: &Places,
        lose: &mut dyn FnMut(&'static str),
    ) {
        /// Half-lines from the top of the staff, above and below it
        const ABOVE: i16 = -6;
        const BELOW: i16 = 14;
        for (i, m) in self.marks.iter().enumerate() {
            let Some(sync) = self.sync_at(places, m.bar, m.time) else {
                continue;
            };
            let place = |above: bool| {
                let usual = if m.above.unwrap_or(above) {
                    ABOVE
                } else {
                    BELOW
                };
                m.half_ln.unwrap_or(usual)
            };
            let height = crate::context::get_context_at(score, sync, m.staffn).staff_height;
            let right = (m.right * height as f32) as Ddist;
            let x = score.sys_rel_xd(sync) as Ddist + right;
            // What ends something, from here on
            let end_of = |is_end: &dyn Fn(&MarkKind) -> bool| {
                let mut later = self.marks.iter().enumerate();
                let ours = |o: &Mark| o.staffn == m.staffn || self.same_part(o.staffn, m.staffn);
                let end = later.find(|(j, o)| {
                    let after = (o.bar, o.time) > (m.bar, m.time) || *j > i && o.bar == m.bar;
                    after && ours(o) && is_end(&o.kind)
                });
                end.map(|(_, o)| (o.bar, o.time))
            };
            let done = match &m.kind {
                MarkKind::Dynamic(kind, subito) => {
                    let place = place(false);
                    marks::insert_dynamic(score, sync, m.staffn, *kind as i8, x, place, None)
                        .map(|link| {
                            let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
                            for d in score.dynamics.get_mut(&key).into_iter().flatten() {
                                d.d_mod_code = *subito;
                            }
                        })
                        .map_err(|_| "dynamics")
                }
                MarkKind::Wedge(Some(kind), number) => {
                    let end = end_of(&|k| matches!(k, MarkKind::Wedge(None, n) if n == number));
                    let end = end.unwrap_or((m.bar, self.bars[m.bar].len));
                    self.add_wedge(score, places, (m, *kind, place(false)), end)
                        .ok_or("hairpins")
                }
                MarkKind::Shift(Some(kind), number) => {
                    let end = end_of(&|k| matches!(k, MarkKind::Shift(None, n) if n == number));
                    let end = end.unwrap_or((m.bar, self.bars[m.bar].len));
                    let covered = self.syncs_between(places, (m.bar, m.time), end);
                    let runs = ottavas::can_cover(score, &covered, m.staffn);
                    let runs = runs.ok_or("octave signs");
                    runs.and_then(|runs| {
                        runs.iter().try_for_each(|run| {
                            let made = ottavas::create(score, run, m.staffn, *kind);
                            made.map(|_| ()).map_err(|_| "octave signs")
                        })
                    })
                }
                MarkKind::Wedge(None, _) | MarkKind::Shift(None, _) => Ok(()),
                MarkKind::Tempo(tempo) => {
                    let half_ln = m.half_ln.unwrap_or(ABOVE - 4);
                    texts::insert_tempo(score, sync, m.staffn, half_ln, tempo)
                        .map_err(|_| "tempo marks")
                }
                MarkKind::Text(_, text, _) if text.is_empty() => Ok(()),
                MarkKind::Text(kind, text, look) => {
                    let half_ln = match kind {
                        GraphicType::GrRehearsal => m.half_ln.unwrap_or(ABOVE - 6),
                        GraphicType::GrChordSym => m.half_ln.unwrap_or(ABOVE - 2),
                        _ => place(true),
                    };
                    let place = TextPlace::Object {
                        link: sync,
                        staffn: m.staffn,
                        voice: NOONE,
                        half_ln,
                    };
                    let new = new_text(score, *kind, text, look);
                    let new = new.ok_or("texts");
                    new.and_then(|new| {
                        texts::insert_text(score, place, &new).map_err(|_| "texts")?;
                        // It is right before what it belongs to.
                        let text = score.get(sync).map_or(NILINK, |o| o.header.left);
                        if let Some(o) = score.get_mut(text) {
                            o.header.xd += right;
                        }
                        Ok(())
                    })
                }
                MarkKind::Frame(frame) => {
                    let place = TextPlace::Object {
                        link: sync,
                        staffn: m.staffn,
                        voice: NOONE,
                        half_ln: place(true),
                    };
                    let new = frame.as_ref().and_then(|f| texts::chord_frame(score, f));
                    let made = new.map(|new| texts::insert_text(score, place, &new));
                    made.filter(Result::is_ok).map(|_| ()).ok_or("chord frames")
                }
                MarkKind::Pedal(down) => {
                    let place = TextPlace::Object {
                        link: sync,
                        staffn: m.staffn,
                        voice: NOONE,
                        half_ln: m.half_ln.unwrap_or(BELOW + 2),
                    };
                    let new = texts::pedal(score, down.is_some()).ok_or("pedal marks");
                    new.and_then(|new| {
                        let before: BTreeSet<Link> = score.walk().map(|o| o.index).collect();
                        let done = texts::insert_text(score, place, &new);
                        let new = score.walk().map(|o| o.index).find(|l| !before.contains(l));
                        let new = new.and_then(|l| score.get_mut(l)).map(|o| &mut o.data);
                        if let (Some(ObjData::Graphic(g)), Some(look)) = (new, down) {
                            g.info2 = *look as i16;
                        }
                        done.map_err(|_| "pedal marks")
                    })
                }
                MarkKind::Patch(program) => {
                    let new =
                        texts::patch(score, false, *program as i32).ok_or("instrument changes");
                    new.and_then(|new| {
                        let place = TextPlace::Object {
                            link: sync,
                            staffn: m.staffn,
                            voice: NOONE,
                            half_ln: ABOVE,
                        };
                        let before: BTreeSet<Link> = score.walk().map(|o| o.index).collect();
                        let done = texts::insert_text(score, place, &new);
                        // It is only for playing, as in the file.
                        let new = score.walk().map(|o| o.index).find(|l| !before.contains(l));
                        if let Some(o) = new.and_then(|l| score.get_mut(l)) {
                            o.header.visible = false;
                        }
                        done.map_err(|_| "instrument changes")
                    })
                }
                MarkKind::Harp(pedals) => harp::insert(score, sync, m.staffn, pedals, m.half_ln)
                    .map_err(|_| "harp pedals"),
                MarkKind::Levers(moves) => {
                    tab::add_moves(score, sync, m.staffn, moves).map_err(|_| "pedals and levers")
                }
                // Slides that are shown on tablature are those of the staff that it follows.
                MarkKind::Stroke(Some(Some(_)), _) if self.follows.contains_key(&m.staffn) => {
                    Ok(())
                }
                MarkKind::Stroke(Some(None), _) => Err("hooked lines"),
                MarkKind::Stroke(Some(Some(look)), number) => self
                    .add_stroke(score, places, (i, m), (number, *look), place(false))
                    .ok_or("lines"),
                MarkKind::Stroke(None, _) => Ok(()),
                MarkKind::Line(kind) => {
                    barlines::insert_pseudo_barline(score, sync, *kind).map_err(|_| "barlines")
                }
            };
            if let Err(what) = done {
                lose(what);
            }
        }
    }

    /// Whether two syncs are in one system, as the ends of lines must be
    fn same_system(&self, places: &Places, a: Link, b: Link) -> bool {
        let of = |sync: Link| {
            let mut bars = places.bars.iter();
            bars.find(|b| b.syncs.contains(&sync)).map(|b| b.system)
        };
        of(a) == of(b)
    }

    /// `glissando` and `slide`, which are lines from note to note in OG
    fn add_glissandi(
        &self,
        score: &mut InterpretedScore,
        refs: &[Option<NoteRef>],
        lose: &mut dyn FnMut(&'static str),
    ) {
        let mut open: HashMap<(usize, &str, &str), (usize, LineLook)> = HashMap::new();
        // A file has one voice after the other, and one can end in another voice.
        let mut all: Vec<_> = self.notes.iter().enumerate().collect();
        all.sort_by_key(|(_, n)| (n.bar, n.time));
        for (i, n) in all {
            // Tablature that follows a staff shows the slides of that.
            if self.follows.contains_key(&n.staffn) {
                continue;
            }
            // One can end where the next begins.
            for (_, number, _) in n.glissandi.iter().filter(|g| !g.0) {
                let own = open.remove(&(n.part, &*n.xml_voice, &**number));
                // Or one from another voice, if there is no doubt which
                let own = own.or_else(|| {
                    let mut others = open.keys().filter(|k| k.0 == n.part && k.2 == &**number);
                    let other = *others.next().filter(|_| others.next().is_none())?;
                    open.remove(&other)
                });
                let Some((from, look)) = own else {
                    continue;
                };
                let ends = refs[from].zip(refs[i]);
                let made = ends.is_some_and(|(a, b)| texts::insert_line(score, a, b, look).is_ok());
                if !made {
                    lose("glissandi");
                }
            }
            for (_, number, look) in n.glissandi.iter().filter(|g| g.0) {
                open.insert((n.part, &*n.xml_voice, &**number), (i, *look));
            }
        }
    }

    /// A line that isn't from note to note
    fn add_stroke(
        &self,
        score: &mut InterpretedScore,
        places: &Places,
        (i, m): (usize, &Mark),
        (number, look): (&str, LineLook),
        half_ln: i16,
    ) -> Option<()> {
        let is_end = |o: &&Mark| {
            let ends = matches!(&o.kind, MarkKind::Stroke(None, n) if n == number);
            ends && self.same_part(o.staffn, m.staffn) && (o.bar, o.time) >= (m.bar, m.time)
        };
        let end = self.marks[i + 1..].iter().find(is_end)?;
        let from = self.sync_at(places, m.bar, m.time)?;
        let to = self.sync_at(places, end.bar, end.time)?;
        if !self.same_system(places, from, to) {
            return None;
        }
        // After a text, it is as high as that.
        let is_text = |(_, t): &(usize, &Mark)| {
            let text = matches!(
                t.kind,
                MarkKind::Text(GraphicType::GrString, ..) | MarkKind::Tempo(_)
            );
            text && (t.bar, t.time, t.staffn) == (m.bar, m.time, m.staffn)
        };
        if look != LineLook::Solid && self.marks[..i].iter().enumerate().any(|t| is_text(&t)) {
            let texts = score.walk().filter(|o| match &o.data {
                ObjData::Graphic(g) => {
                    g.graphic_type == GraphicType::GrString as i8
                        && (g.first_obj, g.ext_header.staffn) == (from, m.staffn)
                }
                ObjData::Tempo(t) => (t.first_obj_l, t.ext_header.staffn) == (from, m.staffn),
                _ => false,
            });
            let text = texts.last().map(|o| o.index);
            // It ends before the note that it ends at, unless that is the first too.
            let covered = self.syncs_between(places, (m.bar, m.time), (end.bar, end.time));
            let last = covered.last().copied().unwrap_or(to);
            let done = text.and_then(|t| texts::line_after(score, t, last, look));
            if done.is_some() {
                return done;
            }
        }
        let ctx = crate::context::get_context_at(score, from, m.staffn);
        let d = |half_ln: i16| (half_ln as i32 * ctx.staff_height as i32 / 8) as Ddist;
        let x = |m: &Mark| (m.right * ctx.staff_height as f32) as Ddist;
        // Up to the barline if nothing comes after it
        let past = end.time > self.bars[end.bar].times.last().copied().unwrap_or(0) + NEAR;
        let beyond = if past || from == to && end.time > m.time {
            ctx.staff_height
        } else {
            0
        };
        let start = (x(m), d(half_ln));
        let stop = (x(end) + beyond, d(end.half_ln.unwrap_or(half_ln)));
        let voice = crate::edit::place::notes_of(score, from).iter();
        let voice = { voice }.find(|n| n.header.staffn == m.staffn);
        let voice = voice.map_or(NOONE, |n| n.voice);
        texts::insert_stroke(score, (m.staffn, voice), [from, to], [start, stop], look);
        Some(())
    }

    fn same_part(&self, a: i8, b: i8) -> bool {
        let of = |s: i8| self.parts.iter().position(|p| s < p.first + p.staves);
        of(a) == of(b)
    }

    /// The syncs from one time on, and before another
    fn syncs_between(&self, places: &Places, from: (usize, i32), to: (usize, i32)) -> Vec<Link> {
        let mut found = Vec::new();
        let bars = self.bars.iter().zip(&places.bars).enumerate();
        for (bar, (own, placed)) in bars.take(to.0 + 1).skip(from.0) {
            for (time, sync) in own.times.iter().zip(&placed.syncs) {
                if (bar, *time + NEAR) >= from && (bar, *time + NEAR) < to {
                    found.push(*sync);
                }
            }
        }
        found
    }

    /// OG's hairpins stay in one system, so one that doesn't becomes several.
    fn add_wedge(
        &self,
        score: &mut InterpretedScore,
        places: &Places,
        (mark, kind, half_ln): (&Mark, u8, i16),
        end: (usize, i32),
    ) -> Option<()> {
        let from = (mark.bar, mark.time);
        let covered = self.syncs_between(places, from, end);
        let system_of = |sync: Link| {
            let mut bars = places.bars.iter();
            bars.find(|b| b.syncs.contains(&sync)).map(|b| b.system)
        };
        let mut start = self.sync_at(places, mark.bar, mark.time)?;
        let mut last = start;
        let mut pieces = Vec::new();
        for sync in covered {
            if system_of(sync) != system_of(start) {
                pieces.push((start, last, true));
                start = sync;
            }
            last = sync;
        }
        // Where it ends, if that is in this system
        let stop = self.sync_at(places, end.0, end.1);
        let at_end = end.1 + NEAR >= self.bars.get(end.0)?.len;
        let stop = stop.filter(|s| !at_end && system_of(*s) == system_of(start) && *s != start);
        match stop {
            Some(stop) => pieces.push((start, stop, false)),
            None => {
                let before = self.sync_before(places, end.0, end.1).unwrap_or(last);
                let same = system_of(before) == system_of(start);
                pieces.push((start, if same { before } else { last }, true));
            }
        }
        for (first, last, to_barline) in pieces {
            let x = score.sys_rel_xd(first) as Ddist;
            let mut end_x = score.sys_rel_xd(last) as Ddist;
            if to_barline {
                // As far as it can: `insert_dynamic` stops at the barline.
                end_x = end_x.saturating_add(4000);
            }
            let end = HairpinEnd {
                sync: last,
                x: end_x,
            };
            marks::insert_dynamic(score, first, mark.staffn, kind as i8, x, half_ln, Some(end))
                .ok()?;
        }
        Some(())
    }

    fn add_endings(
        &self,
        score: &mut InterpretedScore,
        places: &Places,
        lose: &mut dyn FnMut(&'static str),
    ) {
        for (i, bar) in self.bars.iter().enumerate() {
            let Some(start) = &bar.ending_starts else {
                continue;
            };
            let mut later = self.bars.iter().enumerate().skip(i);
            let next = later
                .clone()
                .skip(1)
                .find(|(_, b)| b.ending_starts.is_some());
            let end = later.find(|(_, b)| b.ending_stops.is_some());
            let end = end.filter(|(e, _)| next.is_none_or(|(n, _)| *e < n));
            let (last, closed) = match end {
                Some((e, b)) => (e, b.ending_stops.as_ref().is_some_and(|s| s.closed)),
                None => (i, false),
            };
            let Some(first) = places.bars.get(i) else {
                continue;
            };
            // One stays in one system.
            let ours = places.bars[i..=last.min(places.bars.len() - 1)].iter();
            let ours: Vec<_> = ours.take_while(|b| b.system == first.system).collect();
            let whole = ours.len() == last - i + 1;
            let Some(end) = ours.last().filter(|b| b.end != NILINK) else {
                lose("endings");
                continue;
            };
            let digits = |s: &str| -> Vec<u8> {
                let numbers = s.split(|c: char| !c.is_ascii_digit());
                numbers.filter_map(|n| n.parse().ok()).collect()
            };
            let wanted = digits(&start.label);
            let label = ENDING_LABELS
                .iter()
                .position(|l| !wanted.is_empty() && digits(l) == wanted);
            let new = NewEnding {
                first: first.measure,
                first_x: score.sys_rel_xd(first.measure) as Ddist,
                last: end.end,
                last_x: score.sys_rel_xd(end.end) as Ddist,
                staffn: 1,
                label: label.unwrap_or(0) as u8,
                closed_left: true,
                closed_right: closed && whole,
            };
            if texts::insert_ending(score, new).is_err() {
                lose("endings");
            }
        }
    }
}

struct PlacedBar {
    measure: Link,
    /// The Measure that ends it
    end: Link,
    system: usize,
    syncs: Vec<Link>,
}

struct Places {
    /// Those of the score by part and number in it
    voices: HashMap<(usize, i8), i8>,
    bars: Vec<PlacedBar>,
}

/// How long a note is written to be
fn value(note: &Note) -> i32 {
    simple_l_dur(note.l_dur, note.dots).max(1)
}

/// The value and dots nearest to a duration
fn nearest_value(ticks: f64) -> (i8, u8) {
    let all = (BREVE_L_DUR..=ONE28TH_L_DUR).flat_map(|v| (0..=2).map(move |d| (v, d)));
    let off = |(v, d): &(i8, u8)| (simple_l_dur(*v, *d) as f64 - ticks).abs();
    let best = all.min_by(|a, b| off(a).total_cmp(&off(b)));
    best.unwrap_or((QTR_L_DUR, 0))
}

fn key_record(staff: i8, sharps: i8) -> NotelistRecord {
    NotelistRecord::KeySig {
        staff,
        n_items: sharps.unsigned_abs(),
        is_sharp: sharps > 0,
    }
}

/// The tuning and capo that a staff's details give, as a tablature text, if they give strings
fn tab_tuning(details: &El) -> Option<String> {
    // (line, MIDI number)
    let mut strings = Vec::new();
    for string in details.all("staff-tuning") {
        let line = parsed::<i32>(string.get("line"))?;
        let step = match string.text_of("tuning-step")?.trim() {
            "C" => 0,
            "D" => 2,
            "E" => 4,
            "F" => 5,
            "G" => 7,
            "A" => 9,
            "B" => 11,
            _ => return None,
        };
        let alter = parsed::<i32>(string.text_of("tuning-alter")).unwrap_or(0);
        let octave = parsed::<i32>(string.text_of("tuning-octave"))?;
        let midi = u8::try_from((octave + 1) * 12 + step + alter).ok()?;
        strings.push((line, midi));
    }
    if strings.is_empty() {
        return None;
    }
    // Lines count from the bottom one, so the lowest string comes first.
    strings.sort_by_key(|(line, _)| *line);
    let mut text = String::from("TAB");
    for (_, midi) in strings {
        text += &format!(" {}", note_name(midi));
    }
    let capo = parsed::<u8>(details.text_of("capo")).unwrap_or(0);
    if capo > 0 {
        text += &format!(" capo {capo}");
    }
    if details.get("show-frets") == Some("letters") {
        text += " letters";
    }
    Some(text)
}

fn clef_type(xml: &El) -> Option<u8> {
    let octave = parsed::<i8>(xml.text_of("clef-octave-change")).unwrap_or(0);
    let line = parsed::<i8>(xml.text_of("line"));
    Some(match xml.text_of("sign")?.trim() {
        "G" => match (line.unwrap_or(2), octave) {
            (1, _) => FRVIOLIN_CLEF,
            (_, 1..) => TREBLE8_CLEF,
            (_, ..=-1) => TRTENOR_CLEF,
            _ => TREBLE_CLEF,
        },
        "C" => match line.unwrap_or(3) {
            1 => SOPRANO_CLEF,
            2 => MZSOPRANO_CLEF,
            4 => TENOR_CLEF,
            5 => BARITONE_CLEF,
            _ => ALTO_CLEF,
        },
        "F" => match (line.unwrap_or(4), octave) {
            (3, _) => BARITONE_CLEF,
            (_, ..=-1) => BASS8B_CLEF,
            _ => BASS_CLEF,
        },
        "percussion" => PERC_CLEF,
        // Tablature is not something that OG has.
        "TAB" => TRTENOR_CLEF,
        _ => return None,
    })
}

fn dynamic_type(xml: &El) -> Option<u8> {
    let name = match xml.is("other-dynamics") {
        true => xml.text().trim(),
        false => xml.name(),
    };
    let names = [
        "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "più p", "meno p",
        "meno f", "più f", "sf", "fz", "sfz", "rf", "rfz", "fp", "sfp",
    ];
    names.iter().position(|n| *n == name).map(|i| i as u8 + 1)
}

fn read_notations(note: &mut Note, xml: &El) {
    for e in xml.inside() {
        match e.name() {
            "tied" => match e.get("type") {
                Some("start") => note.tied_r = true,
                Some("stop") => note.tied_l = true,
                Some("let-ring") => note.mods.push((MOD_LAISSEZ_VIBRER, 0)),
                _ => {}
            },
            "slur" | "glissando" | "slide" => {
                let number = e.get("number").unwrap_or("1").to_owned();
                let is_start = match e.get("type") {
                    Some("start") => true,
                    Some("stop") => false,
                    _ => continue,
                };
                if e.is("slur") {
                    note.slurs.push((is_start, number));
                    continue;
                }
                // MusicXML has glissandos as wavy lines if it doesn't say otherwise.
                let usual = match e.is("glissando") {
                    true => LineLook::Wavy,
                    false => LineLook::Solid,
                };
                let look = e.get("line-type").and_then(LineLook::by_name);
                note.glissandi
                    .push((is_start, number, look.unwrap_or(usual)));
            }
            "tuplet" => match e.get("type") {
                Some("start") => {
                    let number = |name| {
                        let own = e.first(name);
                        parsed::<u8>(own.and_then(|o| o.text_of("tuplet-number")))
                            .filter(|n| *n > 0)
                    };
                    let show = e.get("show-number").unwrap_or("actual");
                    let bracket = e.get("bracket").map(|b| b == "yes");
                    let start = Some(TupletStart {
                        bracket: bracket.unwrap_or(note.beams.is_empty()),
                        num_vis: show != "none",
                        denom_vis: show == "both",
                        above: e.get("placement").map(|p| p == "above"),
                        ratio: number("tuplet-actual").zip(number("tuplet-normal")),
                    });
                    match e.get("number").unwrap_or("1") {
                        "1" => note.tuplet_starts = start,
                        _ => note.inner_starts = start,
                    }
                }
                Some("stop") => match e.get("number").unwrap_or("1") {
                    "1" => note.tuplet_stops = true,
                    _ => note.inner_stops = true,
                },
                _ => {}
            },
            "fermata" => note.mods.push((10, 0)),
            "arpeggiate" => {
                note.arpeggio = Some(match e.get("direction") {
                    Some("up") => ArpeggioType::Up,
                    Some("down") => ArpeggioType::Down,
                    _ => ArpeggioType::Arp,
                })
            }
            "non-arpeggiate" => note.arpeggio = Some(ArpeggioType::NonArp),
            "articulations" | "ornaments" | "technical" => {
                for mark in e.inside() {
                    let starts = mark.get("type") != Some("stop");
                    match mark.name() {
                        "hammer-on" if starts => note.letter = Some(slurs::HAMMER),
                        "pull-off" if starts => note.letter = Some(slurs::PULL),
                        _ => {}
                    }
                    if let Some(names) = tab_words(mark).filter(|_| mark.is("other-technical")) {
                        note.changes = names.split(',').map(|n| n.trim().to_owned()).collect();
                        continue;
                    }
                    // A bend that is let go is another after it.
                    let is_release =
                        mark.is("bend") && mark.inside().iter().any(|e| e.is("release"));
                    match note.mods.iter_mut().rfind(|m| is_bend(m.0)) {
                        Some(m) if is_release => {
                            m.0 = match m.0 {
                                MOD_BEND => MOD_BEND_RELEASE,
                                MOD_PREBEND => MOD_PREBEND_RELEASE,
                                code => code,
                            }
                        }
                        _ if is_release => {}
                        // That of the trill before it
                        _ if mark.is("accidental-mark") => {
                            let accidental = match mark.text() {
                                "flat" => 2,
                                "natural" => 3,
                                "sharp" => 4,
                                _ => 0,
                            };
                            let trill = note.mods.iter_mut().rfind(|m| m.0 == MOD_TRILL);
                            if let Some(trill) = trill {
                                trill.1 = accidental;
                            }
                        }
                        // How the harmonic before it is done, as we write it
                        _ if mark.is("other-technical") && harmonic_kind(mark.text()).is_some() => {
                            let kind = harmonic_kind(mark.text());
                            let harmonic = note.mods.iter_mut().rfind(|m| is_artificial(m.0));
                            if let (Some(m), Some(kind)) = (harmonic, kind) {
                                *m = kind;
                            }
                        }
                        _ => note.mods.extend(mod_code(mark)),
                    }
                }
                if let Some(string) = e.first("string") {
                    note.string = parsed::<u8>(Some(string.text())).unwrap_or(0);
                }
            }
            _ => {}
        }
    }
    // OG has one sign for both.
    if let (Some(a), Some(s)) = (
        note.mods.iter().position(|m| m.0 == 13),
        note.mods.iter().position(|m| m.0 == 14),
    ) {
        note.mods.remove(a.max(s));
        note.mods.remove(a.min(s));
        note.mods.push((30, 0));
    }
}

/// An artificial harmonic as it is written, such as "P.H. 5"
fn harmonic_kind(text: &str) -> Option<(u8, i8)> {
    let (how, up) = text.trim().split_once(' ')?;
    let code = (MOD_ARTIFICIAL..=MOD_HARP).find(|c| letters(*c) == Some(how))?;
    let up = up
        .trim()
        .parse::<i8>()
        .ok()
        .filter(|n| (1..=24).contains(n))?;
    Some((code, up))
}

/// What we say of pedals and levers, which MusicXML has nothing for: `TAB: ` and then what a tuning's
/// text would have
fn tab_words(xml: &El) -> Option<&str> {
    xml.text().trim().strip_prefix("TAB:").map(str::trim)
}

/// The code of a modifier, and its data
fn mod_code(mark: &El) -> Option<(u8, i8)> {
    let how_far = match mark.get("line-length") {
        Some("medium") => 1,
        Some("long") => 2,
        _ => 0,
    };
    let code = match mark.name() {
        "falloff" => return Some((MOD_FALL, how_far)),
        "doit" => return Some((MOD_DOIT, how_far)),
        "scoop" => MOD_SCOOP,
        "plop" => MOD_PLOP,
        "wavy-line" if mark.get("type") == Some("start") => MOD_WAVY,
        "bend" if mark.first("with-bar").is_some() => {
            let alter = parsed::<f32>(mark.text_of("bend-alter"))?;
            let how = mark.text_of("with-bar").unwrap_or_default().trim();
            let code = if how == "dip" {
                MOD_BAR_DIP
            } else {
                MOD_BAR_DIVE
            };
            // Less than 0 is up.
            let data = (-2.0 * alter).round().clamp(-PULLS as f32, 127.0) as i8;
            return (data != 0).then_some((code, data));
        }
        "bend" => {
            let alter = mark.inside().iter().find(|e| e.is("bend-alter"))?;
            let alter = parsed::<f32>(Some(alter.text())).filter(|a| *a > 0.0)?;
            let before = mark.inside().iter().any(|e| e.is("pre-bend"));
            let code = if before { MOD_PREBEND } else { MOD_BEND };
            return Some((code, (2.0 * alter).round() as i8));
        }
        "trill-mark" => 11,
        "accent" => 12,
        "strong-accent" => 13,
        "staccato" => 14,
        "staccatissimo" | "spiccato" => 15,
        "tenuto" => 16,
        "detached-legato" => 16,
        "mordent" if mark.get("long") == Some("yes") => return Some((17, 3)),
        "mordent" => 17,
        "inverted-mordent" if mark.get("long") == Some("yes") => 31,
        "inverted-mordent" => 18,
        "turn" | "delayed-turn" => 19,
        "inverted-turn" | "delayed-inverted-turn" => MOD_INV_TURN,
        "snap-pizzicato" => MOD_SNAP,
        "breath-mark" => MOD_BREATH,
        "caesura" => MOD_CAESURA,
        "golpe" => MOD_GOLPE,
        "pluck" => {
            let finger = PLUCKS.iter().position(|p| p.0 == mark.text().trim())?;
            MOD_PLUCK + finger as u8
        }
        "stopped" => 20,
        "tap" => MOD_TAP,
        "other-technical" => {
            let text = mark.text().trim().to_lowercase();
            let sign = mark.get("smufl").unwrap_or_default();
            if let Some(sign) = GUITAR_SIGNS.iter().find(|s| s.smufl == sign) {
                return Some((sign.code, 0));
            }
            match text.as_str() {
                "slap" => MOD_SLAP,
                "pop" | "popped" => MOD_POP,
                _ => return None,
            }
        }
        "harmonic" if mark.first("artificial").is_some() => {
            // One note says where it is touched, and maybe others what else.
            if mark.first("touching-pitch").is_some() || mark.first("sounding-pitch").is_some() {
                return None;
            }
            return Some((MOD_ARTIFICIAL, 12));
        }
        "harmonic" | "open-string" => 21,
        "up-bow" => 22,
        "down-bow" => 23,
        "tremolo" if mark.get("type").is_none_or(|t| t == "single") => {
            let strokes = parsed::<u8>(Some(mark.text())).unwrap_or(3);
            23 + strokes.clamp(1, 6)
        }
        "fingering" => parsed::<u8>(Some(mark.text())).filter(|n| *n <= 9)?,
        _ => return None,
    };
    Some((code, 0))
}

/// `default-y` as half-lines below the top of the staff
fn half_line(xml: &El) -> Option<i16> {
    let y = parsed::<f32>(xml.get("default-y"))? + parsed(xml.get("relative-y")).unwrap_or(0.0);
    Some((-y / 5.0).round().clamp(-40.0, 40.0) as i16)
}

fn look(xml: &El) -> Look {
    let is = |attr, value| xml.get(attr) == Some(value);
    Look {
        font: xml.get("font-family").map(str::to_owned),
        size: parsed(xml.get("font-size")),
        bold: is("font-weight", "bold"),
        italic: is("font-style", "italic"),
        enclosure: match xml.get("enclosure") {
            Some("rectangle" | "square") => 1,
            Some("circle" | "oval") => 2,
            _ => 0,
        },
        music: false,
    }
}

fn sound_tempo(xml: &El) -> Option<NewTempo> {
    let quarters = parsed::<f32>(xml.get("tempo")).filter(|t| *t >= 1.0)?;
    Some(NewTempo {
        text: String::new(),
        metronome: (quarters.round() as i32).to_string(),
        beat: QTR_L_DUR,
        dotted: false,
        use_mm: true,
        show_mm: false,
        expanded: false,
    })
}

fn metronome_mark(xml: &El) -> NewTempo {
    let units = [
        "breve", "whole", "half", "quarter", "eighth", "16th", "32nd",
    ];
    let unit = xml.text_of("beat-unit").unwrap_or("quarter").trim();
    let unit = units.iter().position(|u| *u == unit).unwrap_or(3);
    // Two beat units are an equation: the second goes after the "=".
    let inside = xml.inside();
    let second = inside.iter().skip(1).position(|e| e.is("beat-unit"));
    let equated = second.and_then(|at| {
        let name = inside[at + 1].text().trim();
        let letters = ["w", "h", "q", "e", "x", "r"];
        let letter = units[1..].iter().position(|u| *u == name)?;
        let dot = inside.get(at + 2).is_some_and(|e| e.is("beat-unit-dot"));
        Some(format!("{}{}", letters[letter], if dot { "." } else { "" }))
    });
    let metronome = equated.clone().unwrap_or_else(|| {
        let number = xml.text_of("per-minute").unwrap_or_default();
        number.trim().to_owned()
    });
    NewTempo {
        text: String::new(),
        beat: unit as i8 + 1,
        // Of the first of two
        dotted: xml.inside().get(1).is_some_and(|e| e.is("beat-unit-dot")),
        use_mm: equated.is_some() || metronome.contains(|c: char| c.is_ascii_digit()),
        show_mm: !metronome.is_empty() && xml.get("print-object") != Some("no"),
        metronome,
        expanded: false,
    }
}

/// OG has fonts with these names.
fn font_name(family: Option<&str>) -> Option<&'static str> {
    let family = family?.to_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| family.contains(n));
    if is(&["helvet", "arial", "sans", "calibri", "verdana"]) {
        Some("Helvetica")
    } else if is(&["courier", "mono"]) {
        Some("Courier")
    } else {
        Some("Times")
    }
}

fn new_text(
    score: &InterpretedScore,
    kind: GraphicType,
    text: &str,
    look: &Look,
) -> Option<NewText> {
    let number = match kind {
        GraphicType::GrRehearsal => FONT_RM,
        GraphicType::GrChordSym => FONT_CS,
        _ if look.music => FONT_R3,
        _ if look.italic && !look.bold && look.size.is_none() => FONT_R2,
        _ => FONT_R1,
    };
    let mut style = style(score, number)?;
    let own = kind == GraphicType::GrString
        && (look.size.is_some() || look.bold || look.enclosure > 0 || look.font.is_some());
    if own {
        if let Some(name) = font_name(look.font.as_deref()) {
            style.font_name = name.into();
        }
        if let Some(size) = look.size {
            (style.rel_f_size, style.font_size) = (false, size.round().clamp(4.0, 127.0) as u8);
        }
        style.font_style = look.bold as i16 | (look.italic as i16) << 1;
        style.enclosure = look.enclosure;
    }
    Some(NewText {
        kind,
        text: text.to_owned(),
        style: if own { FONT_THISITEMONLY } else { number },
        look: style,
        expanded: false,
    })
}

/// Put a text on the first page.
fn add_credit(score: &mut InterpretedScore, credit: &Credit) -> Option<()> {
    let mut look = credit.look.clone();
    let size = look.size.get_or_insert(12.0).clamp(6.0, 48.0);
    let new = new_text(score, GraphicType::GrString, &credit.text, &look)?;
    let font = crate::draw::draw_object::style_font(&new.look, 0);
    let width = text_width(credit.text.lines().next()?, &font);
    let (page_width, page_height) = (score.page_width_pt, score.page_height_pt);
    let x = credit
        .x
        .unwrap_or([0.08, 0.5, 0.92][(credit.justify + 1) as usize])
        * page_width;
    let x = match credit.justify {
        0 => x - width / 2.0,
        1 => x - width,
        _ => x,
    };
    let y = credit.y.unwrap_or(0.05) * page_height + credit.below * size;
    let place = TextPlace::Page {
        page: 0,
        x: (x.max(0.0) * 16.0) as Ddist,
        y: (y.max(size) * 16.0) as Ddist,
    };
    texts::insert_text(score, place, &new).ok()
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "variant_tests.rs"]
mod variant_tests;

#[cfg(test)]
#[path = "technique_tests.rs"]
mod technique_tests;

#[cfg(test)]
#[path = "instrument_tests.rs"]
mod instrument_tests;
