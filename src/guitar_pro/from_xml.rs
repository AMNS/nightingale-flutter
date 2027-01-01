//! A score as a `Song`, from the MusicXML that it is exported as, which has all that a Guitar Pro file
//! can have. It is only for our own MusicXML: others can say the same in other ways.

use super::song::*;
use super::to_xml::spell_key;
use crate::musicxml::xml::El;
use crate::noteheads::RHYTHM_SMUFL;
use crate::ornaments::*;
use std::collections::{BTreeMap, HashMap};

/// Times closer than this are the same, in quarter notes.
const NEAR: f64 = 0.002;
/// What a version 7 track can have
const MOST_VOICES: usize = 4;
const MOST_STAVES: usize = 2;
/// Marks that are texts in a score
const WAYS: [&str; 7] = [
    "D.C.", "D.S.", "Fine", "To Coda", "al Coda", "al Fine", "Coda",
];

fn number<T: std::str::FromStr>(text: Option<&str>) -> Option<T> {
    text?.trim().parse().ok()
}

/// Something at a time in a measure that isn't a note
enum Mark {
    Text(String),
    Dynamic(u8),
    Hairpin(Option<bool>),
    Ottava(i8),
    Chord(Chord),
}

/// A staff of a part, while it is read
#[derive(Default)]
struct Line {
    is_tab: bool,
    staff: Staff,
    clef: Clef,
    /// By measure and voice, when each beat starts
    bars: Vec<BTreeMap<u32, Vec<(f64, Beat)>>>,
    marks: Vec<Vec<(f64, Mark)>>,
    /// Whether pedals and levers change its strings, which Guitar Pro has none of
    has_levers: bool,
}

pub(super) fn from_xml(root: &El) -> Song {
    let mut song = Song {
        title: root
            .text_of("movement-title")
            .unwrap_or_default()
            .to_owned(),
        ..Song::default()
    };
    // Texts at the top say who wrote it, on the left for words and on the right for music.
    let width: f64 = root
        .first("defaults")
        .and_then(|d| number(d.first("page-layout")?.text_of("page-width")))
        .unwrap_or(1500.0);
    for words in root.all("credit").filter_map(|c| c.first("credit-words")) {
        let text = words.text().trim();
        let x: f64 = number(words.get("default-x")).unwrap_or(0.0);
        let to = match x / width {
            _ if text == song.title => continue,
            x if x > 0.6 => &mut song.music,
            x if x < 0.25 => &mut song.words,
            _ => &mut song.subtitle,
        };
        if to.is_empty() {
            *to = text.replace('\n', " ");
        }
    }
    let list = root.first("part-list");
    let mut parts: Vec<(Track, Vec<Line>)> = Vec::new();
    for (i, part) in root.all("part").enumerate() {
        let info = list.into_iter().flat_map(|l| l.all("score-part"));
        let info = { info }.find(|p| p.get("id") == part.get("id"));
        let name = |of: &str| {
            let name = info.and_then(|i| i.text_of(of)).unwrap_or_default();
            name.trim().to_owned()
        };
        let midi = info.and_then(|i| i.first("midi-instrument"));
        let program: u8 = midi
            .and_then(|m| number(m.text_of("midi-program")))
            .unwrap_or(1);
        let channel = midi.and_then(|m| number(m.text_of("midi-channel")));
        let mut reader = Reader {
            song: &mut song,
            is_first: i == 0,
            divisions: 1.0,
            lines: Vec::new(),
            is_drums: channel == Some(10),
            transpose: 0,
            drums: midi_drums(info),
            programs: Vec::new(),
        };
        for (i, measure) in part.all("measure").enumerate() {
            reader.measure(i, measure);
        }
        let mut track = Track {
            name: name("part-name"),
            short_name: name("part-abbreviation"),
            program: program.saturating_sub(1).min(127),
            channel: channel.unwrap_or(1),
            is_drums: reader.is_drums,
            ..Track::default()
        };
        for (bar, at, program) in reader.programs {
            track.change(bar, at, program);
        }
        let mut lines = reader.lines;
        // Tablature that was added below a staff is a part of its own, but the same instrument.
        let above = parts.last_mut().and_then(|p| p.1.last_mut());
        let is_linked = above.is_some_and(|a| lines.len() == 1 && is_tab_of(a, &lines[0]));
        match parts.last_mut().filter(|_| is_linked) {
            Some(before) => before.1.append(&mut lines),
            None => parts.push((track, lines)),
        }
    }
    for (track, lines) in parts {
        // A part can have more staves than a track.
        for (n, staves) in finish(lines).chunks(MOST_STAVES).enumerate() {
            let mut track = track.clone();
            if n > 0 {
                track.name += &format!(" {}", n + 1);
            }
            track.staves = staves.to_vec();
            song.tracks.push(track);
        }
    }
    count_endings(&mut song.bars);
    let first = song.bars.first().map(|b| b.time);
    let longest = song.tracks.iter().flat_map(|t| &t.staves);
    let longest = longest
        .filter_map(|s| s.bars.first())
        .flat_map(|b| &b.voices);
    let longest = longest.map(|v| v.iter().map(Beat::length).sum::<f64>());
    let longest = longest.fold(0.0, f64::max);
    if let Some((num, denom)) = first {
        song.has_pickup = longest > NEAR && longest < 4.0 * num as f64 / denom as f64 - NEAR;
    }
    song
}

struct Reader<'a> {
    song: &'a mut Song,
    is_first: bool,
    divisions: f64,
    lines: Vec<Line>,
    is_drums: bool,
    /// Semitones from what is written to what sounds
    transpose: i16,
    /// The MIDI numbers of drums, by the IDs of instruments
    drums: HashMap<String, u8>,
    /// Changes of the program, as a track has them
    programs: Vec<(usize, f64, u8)>,
}

/// Say how often a repeat with endings is played: as often as the last of them is for.
fn count_endings(bars: &mut [Bar]) {
    let mut from = 0;
    while from < bars.len() {
        // Until the next repeat begins
        let rest = bars.iter().skip(from + 1);
        let next = { rest }.position(|b| b.repeat_starts);
        let to = next.map_or(bars.len(), |n| from + 1 + n);
        let last = bars[from..to]
            .iter()
            .map(|b| 8 - b.endings.leading_zeros() as u8);
        let last = last.max().unwrap_or(0);
        for bar in &mut bars[from..to] {
            bar.repeat_ends = bar.repeat_ends.map(|times| times.max(last));
        }
        from = to;
    }
}

fn midi_drums(info: Option<&El>) -> HashMap<String, u8> {
    let all = info.into_iter().flat_map(|i| i.all("midi-instrument"));
    let drums = all.filter_map(|m| {
        let key = number::<u8>(m.text_of("midi-unpitched")).filter(|k| (1..=128).contains(k))?;
        Some((m.get("id")?.to_owned(), key - 1))
    });
    drums.collect()
}

impl Reader<'_> {
    fn measure(&mut self, i: usize, xml: &El) {
        if self.song.bars.len() <= i {
            let before = self.song.bars.last();
            let new = Bar {
                time: before.map_or((4, 4), |b| b.time),
                key: before.map_or(0, |b| b.key),
                is_minor: before.is_some_and(|b| b.is_minor),
                swing: before.map_or(Swing::None, |b| b.swing),
                ..Bar::default()
            };
            self.song.bars.push(new);
        }
        let mut now = 0.0;
        // When the last note began, which those of its chord do too
        let mut last = 0.0;
        for e in xml.inside() {
            let duration = number::<f64>(e.text_of("duration")).unwrap_or(0.0) / self.divisions;
            match e.name() {
                "attributes" => self.attributes(i, e),
                "note" => {
                    self.fill(i);
                    let start = if e.has("chord") { last } else { now };
                    self.note(start, e);
                    if !e.has("chord") {
                        last = now;
                        now += duration;
                    }
                }
                "backup" => now -= duration,
                "forward" => now += duration,
                "direction" | "harmony" => {
                    self.fill(i);
                    let offset = number::<f64>(e.text_of("offset")).unwrap_or(0.0);
                    let at = now + offset / self.divisions;
                    match e.is("direction") {
                        true => self.direction(i, at, e),
                        false => self.mark(e, at, Mark::Chord(chord(e))),
                    }
                }
                "barline" => self.barline(i, e),
                "sound" => {
                    let offset = number::<f64>(e.text_of("offset")).unwrap_or(0.0);
                    self.program(i, now + offset / self.divisions, e);
                }
                _ => {}
            }
        }
        self.fill(i);
    }

    /// Have room for a measure on each staff.
    fn fill(&mut self, i: usize) {
        if self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        for line in &mut self.lines {
            line.bars
                .resize_with(line.bars.len().max(i + 1), BTreeMap::new);
            line.marks
                .resize_with(line.marks.len().max(i + 1), Vec::new);
            if line.staff.bars.len() <= i {
                line.staff.bars.push(StaffBar {
                    clef: line.clef,
                    voices: Vec::new(),
                });
            }
        }
    }

    fn line(&mut self, xml: &El) -> &mut Line {
        let staff = number::<usize>(xml.text_of("staff")).unwrap_or(1);
        let at = (staff.max(1) - 1).min(self.lines.len() - 1);
        &mut self.lines[at]
    }

    fn mark(&mut self, xml: &El, at: f64, mark: Mark) {
        let line = self.line(xml);
        if let Some(marks) = line.marks.last_mut() {
            marks.push((at, mark));
        }
    }

    fn attributes(&mut self, i: usize, xml: &El) {
        if let Some(divisions) = number::<f64>(xml.text_of("divisions")).filter(|d| *d > 0.0) {
            self.divisions = divisions;
        }
        let staves = number::<usize>(xml.text_of("staves")).unwrap_or(1);
        self.lines
            .resize_with(self.lines.len().max(staves), Line::default);
        let bar = &mut self.song.bars[i];
        if self.is_first {
            if let Some(key) = xml.first("key") {
                bar.key = number(key.text_of("fifths")).unwrap_or(0);
                bar.is_minor = key.text_of("mode") == Some("minor");
            }
            if let Some(time) = xml.first("time") {
                let of = |name| number(time.text_of(name)).unwrap_or(4u8).max(1);
                bar.time = (of("beats"), of("beat-type"));
            }
        }
        if let Some(t) = xml.first("transpose") {
            let chromatic: i16 = number(t.text_of("chromatic")).unwrap_or(0);
            let octaves: i16 = number(t.text_of("octave-change")).unwrap_or(0);
            self.transpose = chromatic + 12 * octaves;
        }
        for clef in xml.all("clef") {
            let at = number::<usize>(clef.get("number")).unwrap_or(1).max(1) - 1;
            let Some(line) = self.lines.get_mut(at) else {
                continue;
            };
            let on = clef.text_of("line").unwrap_or_default();
            line.clef = match (clef.text_of("sign").unwrap_or_default(), on) {
                ("TAB", _) => {
                    line.is_tab = true;
                    continue;
                }
                ("percussion", _) => {
                    self.is_drums = true;
                    Clef::Neutral
                }
                ("F", _) => Clef::Bass,
                ("C", "4") => Clef::Tenor,
                ("C", _) => Clef::Alto,
                _ => Clef::Treble,
            };
            // Only the first says it, since a track has one for all measures.
            if i == 0 {
                line.staff.octave = number(clef.text_of("clef-octave-change")).unwrap_or(0);
            }
            if let Some(bar) = line.staff.bars.get_mut(i) {
                bar.clef = line.clef;
            }
        }
        for details in xml.all("staff-details") {
            let at = number::<usize>(details.get("number")).unwrap_or(1).max(1) - 1;
            let Some(line) = self.lines.get_mut(at) else {
                continue;
            };
            let mut strings: Vec<u8> = Vec::new();
            for tuning in details.all("staff-tuning") {
                let of = |name: &str| tuning.text_of(&format!("tuning-{name}"));
                let step = of("step")
                    .and_then(|s| s.trim().chars().next())
                    .unwrap_or('C');
                let alter = number(of("alter")).unwrap_or(0);
                strings.push(spell_key(step, alter, number(of("octave")).unwrap_or(4)));
            }
            if !strings.is_empty() && line.staff.strings.is_empty() {
                strings.reverse();
                line.staff.strings = strings;
                line.staff.capo = number(details.text_of("capo")).unwrap_or(0);
            }
        }
    }

    fn barline(&mut self, i: usize, xml: &El) {
        if !self.is_first {
            return;
        }
        let bar = &mut self.song.bars[i];
        bar.is_double |= xml.text_of("bar-style") == Some("light-light");
        if let Some(repeat) = xml.first("repeat") {
            match repeat.get("direction") {
                Some("forward") => bar.repeat_starts = true,
                _ => bar.repeat_ends = Some(number(repeat.get("times")).unwrap_or(2)),
            }
        }
        for ending in xml.all("ending").filter(|e| e.get("type") == Some("start")) {
            let numbers = ending.get("number").unwrap_or_default();
            for n in numbers.split(',').filter_map(|n| number::<u32>(Some(n))) {
                if (1..=8).contains(&n) {
                    bar.endings |= 1 << (n - 1);
                }
            }
        }
    }

    /// Another program, if a `sound` has one
    fn program(&mut self, i: usize, at: f64, xml: &El) {
        let midi = xml.first("midi-instrument");
        let program = midi.and_then(|m| number::<u8>(m.text_of("midi-program")));
        if let Some(program) = program.filter(|p| (1..=128).contains(p)) {
            self.programs.push((i, at, program - 1));
        }
    }

    fn direction(&mut self, i: usize, at: f64, xml: &El) {
        if let Some(sound) = xml.first("sound") {
            self.program(i, at, sound);
        }
        let types: Vec<&El> = xml.all("direction-type").flat_map(|t| t.inside()).collect();
        let tempo = xml
            .first("sound")
            .and_then(|s| number::<f64>(s.get("tempo")));
        let texts = types.iter().filter(|t| t.is("words"));
        let texts: Vec<&str> = texts.map(|t| t.text().trim()).collect();
        if let Some(tempo) = tempo {
            let bar = &mut self.song.bars[i];
            let length = 4.0 * bar.time.0 as f64 / bar.time.1 as f64;
            if self.is_first {
                bar.tempos.push(TempoMark {
                    at: (at / length).clamp(0.0, 1.0),
                    tempo,
                    text: texts.join(" "),
                    is_shown: true,
                });
            }
            return;
        }
        for t in types {
            let bar = &mut self.song.bars[i];
            match t.name() {
                "words" => {
                    let text = t.text().trim();
                    // The repeat sign says that too.
                    if crate::midi::repeats::times_of(text).is_some() {
                        continue;
                    }
                    if let Some(jump) = WAYS.iter().find(|w| text.starts_with(**w)) {
                        if *jump == "Fine" {
                            bar.targets.push("Fine");
                        } else if let Some(known) = super::JUMPS.iter().find(|j| **j == text) {
                            bar.jumps.push(known);
                        }
                        continue;
                    }
                    if !text.is_empty() {
                        self.mark(xml, at, Mark::Text(text.to_owned()));
                    }
                }
                "other-direction" if t.text().starts_with("TAB:") && t.text().contains('=') => {
                    self.line(xml).has_levers = true;
                }
                "rehearsal" => bar.section = t.text().trim().to_owned(),
                "segno" => bar.targets.push("Segno"),
                "coda" => {
                    // At the end of a measure it is where to jump from.
                    let length = 4.0 * bar.time.0 as f64 / bar.time.1 as f64;
                    match at > length / 2.0 {
                        true => bar.jumps.push("To Coda"),
                        false => bar.targets.push("Coda"),
                    }
                }
                "dynamics" => {
                    let names = ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"];
                    let name = t.inside().first().map_or("", |d| d.name());
                    let level = match name {
                        "pppp" => Some(0),
                        "ffff" => Some(7),
                        name => names.iter().position(|n| *n == name),
                    };
                    if let Some(level) = level {
                        self.mark(xml, at, Mark::Dynamic(level as u8 + 1));
                    }
                }
                "wedge" => {
                    let opens = match t.get("type") {
                        Some("crescendo") => Some(true),
                        Some("diminuendo") => Some(false),
                        _ => None,
                    };
                    self.mark(xml, at, Mark::Hairpin(opens));
                }
                "octave-shift" => {
                    let octaves = if t.get("size") == Some("15") { 2 } else { 1 };
                    let ottava = match t.get("type") {
                        Some("down") => octaves,
                        Some("up") => -octaves,
                        _ => 0,
                    };
                    self.mark(xml, at, Mark::Ottava(ottava));
                }
                _ => {}
            }
        }
    }

    fn note(&mut self, start: f64, xml: &El) {
        let voice = number::<u32>(xml.text_of("voice")).unwrap_or(1);
        let (is_drums, transpose) = (self.is_drums, self.transpose);
        let instrument = xml.first("instrument").and_then(|i| i.get("id"));
        let known = instrument.and_then(|id| self.drums.get(id)).copied();
        let line = self.line(xml);
        let (is_tab, strings) = (line.is_tab, line.staff.strings.len());
        let open = line.staff.strings.clone();
        let (has_levers, capo) = (line.has_levers, line.staff.capo);
        let Some(bar) = line.bars.last_mut() else {
            return;
        };
        let beats = bar.entry(voice).or_default();
        if !xml.has("chord") || beats.is_empty() {
            beats.push((start, beat(xml)));
        }
        let Some((_, beat)) = beats.last_mut() else {
            return;
        };
        if xml.has("rest") {
            return;
        }
        let mut note = Note::default();
        let head = xml.first("notehead");
        beat.is_slashed |= head.is_some_and(|h| h.get("smufl") == Some(RHYTHM_SMUFL));
        if let Some(pitch) = xml.first("pitch").or(xml.first("unpitched")) {
            let of = |name: &str| {
                let shown = format!("display-{name}");
                pitch.text_of(name).or(pitch.text_of(&shown))
            };
            let step = of("step")
                .and_then(|s| s.trim().chars().next())
                .unwrap_or('C');
            let alter: i8 = number(of("alter")).unwrap_or(0);
            let octave: i16 = number(of("octave")).unwrap_or(4);
            note.key = Some(match is_drums {
                true if known.is_some() => known.unwrap_or_default(),
                true => {
                    let shape = head.map_or("normal", |h| h.text().trim());
                    crate::drums::drum_at(step, octave as i8, shape)
                }
                false => (spell_key(step, alter, octave) as i16 + transpose).clamp(0, 127) as u8,
            });
            note.spelling = (transpose % 12 == 0).then_some((step, alter));
        }
        note.is_dead = !is_drums && head.is_some_and(|h| h.text().trim() == "x");
        note.is_ghost = head.is_some_and(|h| h.get("parentheses") == Some("yes"));
        for how in xml.all("play").flat_map(|p| p.inside()) {
            note.palm_mute |= how.is("mute") && how.text() == "palm";
            note.let_ring |= how.is("other-play") && how.get("type") == Some(LET_RING);
        }
        for notations in xml.all("notations") {
            read_notations(beat, &mut note, notations);
        }
        if !is_tab || note.string as usize > strings {
            note.string = 0;
        }
        // The fret that sounds as the one does with its pedals
        let open = open.get((note.string as usize).wrapping_sub(1));
        if let (true, Some(open), Some(key)) = (has_levers, open, note.key) {
            let fret = key.checked_sub(open.saturating_add(capo));
            note.fret = fret
                .filter(|_| note.harmonic.is_none())
                .unwrap_or(note.fret);
        }
        beat.notes.push(note);
        for (i, lyric) in xml.all("lyric").enumerate() {
            let text = lyric.text_of("text").unwrap_or_default();
            let goes_on = matches!(lyric.text_of("syllabic"), Some("begin" | "middle"));
            beat.lyrics
                .resize(beat.lyrics.len().max(i + 1), String::new());
            beat.lyrics[i] = format!("{text}{}", if goes_on { "-" } else { "" });
        }
    }
}

fn beat(xml: &El) -> Beat {
    let types = [
        "breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th",
    ];
    let kind = xml.text_of("type").unwrap_or("whole");
    let mut new = Beat {
        value: types.iter().position(|t| *t == kind).unwrap_or(1) as i8 - 1,
        dots: xml.all("dot").count().min(2) as u8,
        is_grace: xml.has("grace"),
        ..Beat::default()
    };
    if let Some(t) = xml.first("time-modification") {
        let of = |name| number::<u8>(t.text_of(name)).filter(|n| *n > 0);
        if let (Some(actual), Some(normal)) = (of("actual-notes"), of("normal-notes")) {
            new.tuplet = (actual, normal);
        }
    }
    // This one is as long as its measure, which `fill_gaps` sees to.
    let is_whole = xml.first("rest").and_then(|r| r.get("measure")) == Some("yes");
    new.is_empty = is_whole || xml.get("print-object") == Some("no") && xml.has("rest");
    new
}

fn read_notations(beat: &mut Beat, note: &mut Note, xml: &El) {
    for e in xml.inside() {
        let starts = e.get("type") == Some("start");
        match e.name() {
            "tied" => match e.get("type") {
                Some("start") => note.ties = true,
                Some("stop") => note.is_tied = true,
                Some("let-ring") => note.let_ring = true,
                _ => {}
            },
            "slide" | "glissando" => note.slide.to_next |= starts,
            "arpeggiate" => {
                beat.stroke = Some(Stroke {
                    goes_up: e.get("direction") == Some("down"),
                    is_brush: false,
                });
            }
            "ornaments" | "technical" | "articulations" => {
                for mark in e.inside() {
                    read_mark(beat, note, mark);
                }
            }
            _ => {}
        }
    }
}

fn read_mark(beat: &mut Beat, note: &mut Note, mark: &El) {
    let text = mark.text().trim();
    match mark.name() {
        "trill-mark" => note.trill = true,
        "turn" => note.ornament = Some(Ornament::Turn),
        "inverted-turn" => note.ornament = Some(Ornament::InvertedTurn),
        "mordent" => note.ornament = Some(Ornament::LowerMordent),
        "inverted-mordent" => note.ornament = Some(Ornament::UpperMordent),
        "wavy-line" => note.vibrato = true,
        "tremolo" => beat.tremolo = text.parse().unwrap_or(3).clamp(1, 3),
        "string" => note.string = text.parse().unwrap_or(0),
        "fret" => note.fret = text.parse().unwrap_or(0),
        "hammer-on" | "pull-off" => note.hammer |= mark.get("type") == Some("start"),
        "up-bow" => beat.pick_up = Some(true),
        "down-bow" => beat.pick_up = Some(false),
        "tap" => beat.hit = Some(Hit::Tap),
        "fingering" => note.left_finger = text.parse().ok().filter(|f| *f <= 4),
        "pluck" => {
            let finger = PLUCKS.iter().position(|p| p.0 == text);
            note.right_finger = finger.map(|f| f as u8);
        }
        "harmonic" => {
            note.harmonic = Some(match mark.has("artificial") {
                true => Harmonic {
                    kind: HarmonicKind::Artificial,
                    up: 12.0,
                },
                // Where the string is touched is the fret itself.
                false => Harmonic {
                    kind: HarmonicKind::Natural,
                    up: 0.0,
                },
            })
        }
        "golpe" => beat.golpe = Some(false),
        "other-technical" => match text {
            "fade in" => beat.fade = Some(Fade::In),
            "fade out" => beat.fade = Some(Fade::Out),
            "volume swell" => beat.fade = Some(Fade::Swell),
            "wah open" => beat.wah = Some(true),
            "wah closed" => beat.wah = Some(false),
            "slap" => beat.hit = Some(Hit::Slap),
            "pop" => beat.hit = Some(Hit::Pop),
            text => {
                let Some((how, up)) = text.split_once(' ') else {
                    return;
                };
                let kind = match how {
                    "A.H." | "H.H." => HarmonicKind::Artificial,
                    "P.H." => HarmonicKind::Pinch,
                    "T.H." => HarmonicKind::Tapped,
                    _ => return,
                };
                let up = up.parse().unwrap_or(12.0);
                note.harmonic = Some(Harmonic { kind, up });
            }
        },
        "bend" => {
            // Two quarter tones for each semitone
            let by = 2.0 * number::<f32>(mark.text_of("bend-alter")).unwrap_or(0.0);
            if let Some(how) = mark.text_of("with-bar") {
                beat.bar = match how {
                    "dip" => vec![(0.0, 0.0), (50.0, by), (100.0, 0.0)],
                    _ => vec![(0.0, 0.0), (100.0, by)],
                };
            } else if mark.has("release") {
                let from = note.bend.last().map_or(0.0, |p| p.1);
                let first = note.bend.first().map_or(0.0, |p| p.1);
                note.bend = vec![(0.0, first), (50.0, from), (100.0, from + by)];
            } else {
                let start = if mark.has("pre-bend") { by } else { 0.0 };
                note.bend = vec![(0.0, start), (100.0, by)];
            }
        }
        "accent" => note.accent = true,
        "strong-accent" => note.heavy_accent = true,
        "staccato" | "staccatissimo" => note.staccato = true,
        "tenuto" => note.tenuto = true,
        "scoop" => note.slide.from_below = true,
        "plop" => note.slide.from_above = true,
        "falloff" => note.slide.out_down = true,
        "doit" => note.slide.out_up = true,
        _ => {}
    }
}

fn chord(xml: &El) -> Chord {
    let mut new = Chord::default();
    let sign = |alter: Option<&str>| match number::<i32>(alter) {
        Some(n) if n > 0 => "#",
        Some(n) if n < 0 => "b",
        _ => "",
    };
    if let Some(root) = xml.first("root") {
        new.name = root
            .text_of("root-step")
            .unwrap_or_default()
            .trim()
            .to_owned();
        new.name += sign(root.text_of("root-alter"));
        let kind = xml.first("kind").and_then(|k| k.get("text"));
        new.name += kind.unwrap_or_default();
        if let Some(bass) = xml.first("bass") {
            let step = bass.text_of("bass-step").unwrap_or_default().trim();
            new.name += &format!("/{step}{}", sign(bass.text_of("bass-alter")));
        }
    }
    if let Some(frame) = xml.first("frame") {
        let strings = number::<usize>(frame.text_of("frame-strings"))
            .unwrap_or(6)
            .min(12);
        new.first_fret = number(frame.text_of("first-fret")).unwrap_or(1);
        new.frets = vec![None; strings];
        for note in frame.all("frame-note") {
            let string = number::<usize>(note.text_of("string")).unwrap_or(0);
            if let Some(at) = string.checked_sub(1).and_then(|s| new.frets.get_mut(s)) {
                *at = number(note.text_of("fret"));
            }
        }
    }
    new
}

/// The staves as a track has them. Tablature that shows the same as the notation above it is one with it,
/// and has its marks.
fn finish(lines: Vec<Line>) -> Vec<Staff> {
    let mut new: Vec<Staff> = Vec::new();
    let mut lines = lines.into_iter().peekable();
    while let Some(line) = lines.next() {
        let below = lines
            .next_if(|below| !line.is_tab && below.is_tab && is_same(&keys(&line), &keys(below)));
        new.push(match below {
            Some(tab) => join(line, tab),
            None => close(line),
        });
    }
    new
}

/// Whether a line is tablature with what is on the one above it
fn is_tab_of(above: &Line, below: &Line) -> bool {
    !above.is_tab && below.is_tab && is_same(&keys(above), &keys(below))
}

/// A measure, a time in it, and what is played then
type Played = (usize, f64, Vec<Option<u8>>);

fn is_same(a: &[Played], b: &[Played]) -> bool {
    let near = |a: &Played, b: &Played| a.0 == b.0 && (a.1 - b.1).abs() < 10.0 * NEAR && a.2 == b.2;
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b))
}

fn keys(line: &Line) -> Vec<Played> {
    let mut all = Vec::new();
    for (i, bar) in line.bars.iter().enumerate() {
        for (at, beat) in bar.values().flatten() {
            let mut keys: Vec<_> = beat.notes.iter().map(|n| n.key).collect();
            keys.sort_unstable();
            if !keys.is_empty() {
                all.push((i, *at, keys));
            }
        }
    }
    // Those at the same time are in an order that voices have no part in. No note value ends up right
    // between two of these numbers.
    let order = |p: &Played| (p.0, (p.1 * 101.3).round() as i64, p.2.clone());
    all.sort_by_cached_key(order);
    all
}

fn join(notation: Line, mut tab: Line) -> Staff {
    for (mine, other) in tab.bars.iter_mut().zip(&notation.bars) {
        let mut lyrics = other.values().flatten().filter(|b| !b.1.lyrics.is_empty());
        if let Some(first) = mine.values_mut().next() {
            for (at, beat) in first.iter_mut().filter(|b| !b.1.is_grace) {
                let same = lyrics.clone().find(|l| (l.0 - *at).abs() < NEAR);
                beat.lyrics = same.map(|l| l.1.lyrics.clone()).unwrap_or_default();
            }
        }
        lyrics.next();
        // Rests are only seen on the notation.
        for (voice, beats) in mine.values_mut().zip(other.values()) {
            if voice.iter().all(|b| b.1.notes.is_empty()) {
                *voice = beats.clone();
            }
        }
    }
    for (mine, other) in tab.marks.iter_mut().zip(notation.marks) {
        mine.extend(other);
    }
    tab.staff.octave = notation.staff.octave;
    for (mine, other) in tab.staff.bars.iter_mut().zip(&notation.staff.bars) {
        mine.clef = other.clef;
    }
    close(tab)
}

/// Put the marks of a staff on its beats, and fill its voices.
fn close(line: Line) -> Staff {
    let mut staff = line.staff;
    let (mut dynamic, mut hairpin, mut ottava) = (5, None, 0);
    let mut chords: HashMap<(String, Vec<Option<u8>>), usize> = HashMap::new();
    for ((bar, marks), new) in line.bars.into_iter().zip(line.marks).zip(&mut staff.bars) {
        let mut marks = marks;
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut marks = marks.into_iter().peekable();
        let mut voices: Vec<Vec<(f64, Beat)>> = bar.into_values().take(MOST_VOICES).collect();
        for beats in &mut voices {
            fill_gaps(beats);
        }
        // Marks are for the first voice, and dynamics for all.
        let mut levels = Vec::new();
        for (at, beat) in voices.first_mut().into_iter().flatten() {
            if beat.is_grace {
                (beat.dynamic, beat.ottava) = (dynamic, ottava);
                continue;
            }
            while let Some((_, mark)) = marks.next_if(|m| m.0 < *at + beat.length() - NEAR) {
                match mark {
                    Mark::Text(text) => {
                        if !beat.text.is_empty() {
                            beat.text.push(' ');
                        }
                        beat.text += &text;
                    }
                    Mark::Dynamic(level) => dynamic = level,
                    Mark::Hairpin(opens) => hairpin = opens,
                    Mark::Ottava(octaves) => ottava = octaves,
                    Mark::Chord(chord) => {
                        let key = (chord.name.clone(), chord.frets.clone());
                        let next = staff.chords.len();
                        let index = *chords.entry(key).or_insert(next);
                        if index == next {
                            staff.chords.push(chord);
                        }
                        beat.chord = Some(index);
                    }
                }
            }
            (beat.dynamic, beat.hairpin, beat.ottava) = (dynamic, hairpin, ottava);
            levels.push((*at, dynamic));
        }
        for (_, mark) in marks {
            match mark {
                Mark::Hairpin(opens) => hairpin = opens,
                Mark::Ottava(octaves) => ottava = octaves,
                Mark::Dynamic(level) => dynamic = level,
                _ => {}
            }
        }
        for (at, beat) in voices.iter_mut().skip(1).flatten() {
            let level = levels.iter().rfind(|l| l.0 <= *at + NEAR);
            beat.dynamic = level.map_or(dynamic, |l| l.1);
        }
        let only = |beats: Vec<(f64, Beat)>| beats.into_iter().map(|b| b.1).collect();
        new.voices = voices.into_iter().map(only).collect();
    }
    staff
}

/// Rests where a voice has nothing, since all of it must be there. Whole measures of rest are empty.
fn fill_gaps(beats: &mut Vec<(f64, Beat)>) {
    if beats.iter().all(|b| b.1.is_empty) {
        beats.clear();
        return;
    }
    let mut new: Vec<(f64, Beat)> = Vec::new();
    let mut now = 0.0;
    for (at, mut beat) in std::mem::take(beats) {
        while at - now > NEAR {
            let value = (0..=7).find(|v| 4.0 / 2f64.powi(*v) <= at - now + NEAR);
            let Some(value) = value else { break };
            let rest = Beat {
                value: value as i8,
                ..Beat::default()
            };
            new.push((now, rest));
            now += 4.0 / 2f64.powi(value);
        }
        beat.is_empty = false;
        now = at + beat.length();
        new.push((at, beat));
    }
    *beats = new;
}
