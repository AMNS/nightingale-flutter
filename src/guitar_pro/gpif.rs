//! Versions 6 and later: the XML file `score.gpif`. Measures, voices, beats, rhythms and notes are in
//! lists of their own, and are known by their numbers there.

use super::song::*;
use crate::musicxml::file::decode;
use crate::musicxml::xml::{parse, El};
use std::collections::HashMap;

/// Elements of a list by their numbers
type List<'a> = HashMap<&'a str, &'a El>;

fn list<'a>(root: &'a El, all: &str, one: &'a str) -> List<'a> {
    let inside = root.first(all).into_iter().flat_map(|l| l.all(one));
    inside.filter_map(|e| Some((e.get("id")?, e))).collect()
}

fn words<'a>(e: &'a El, name: &str) -> impl Iterator<Item = &'a str> {
    e.text_of(name).unwrap_or_default().split_whitespace()
}

fn number<T: std::str::FromStr>(text: Option<&str>) -> Option<T> {
    text?.trim().parse().ok()
}

/// `<Property name="…">`
fn property<'a>(e: &'a El, name: &str) -> Option<&'a El> {
    let all = e.first("Properties")?.all("Property");
    { all }.find(|p| p.get("name") == Some(name))
}

/// The text in what a property has
fn value<'a>(e: &'a El, name: &str, kind: &str) -> Option<&'a str> {
    property(e, name)?.text_of(kind).map(str::trim)
}

fn is_on(e: &El, name: &str) -> bool {
    property(e, name).is_some_and(|p| p.has("Enable"))
}

pub(super) fn read(bytes: &[u8]) -> Result<Song, String> {
    let root = parse(&decode(bytes)).map_err(|e| format!("It isn't proper XML. {e}"))?;
    if !root.is("GPIF") {
        return Err("It isn't a Guitar Pro score.".into());
    }
    let info = |name| {
        let info = root.first("Score").and_then(|s| s.text_of(name));
        info.unwrap_or_default().trim().to_owned()
    };
    let mut song = Song {
        title: info("Title"),
        subtitle: info("SubTitle"),
        artist: info("Artist"),
        words: info("Words"),
        music: info("Music"),
        copyright: info("Copyright"),
        ..Song::default()
    };
    let both = info("WordsAndMusic");
    if song.words.is_empty() && song.music.is_empty() && !both.is_empty() {
        (song.words, song.music) = (both.clone(), both);
    }
    let bars: Vec<&El> = root
        .first("MasterBars")
        .into_iter()
        .flat_map(|b| b.all("MasterBar"))
        .collect();
    song.bars = bars.iter().map(|b| bar(b)).collect();
    add_tempos(&root, &mut song);
    song.has_pickup = root
        .first("MasterTrack")
        .is_some_and(|m| m.has("Anacrusis"));

    let tracks = list(&root, "Tracks", "Track");
    let order = root.first("MasterTrack").map(|m| words(m, "Tracks"));
    let mut lyrics = Vec::new();
    for track in order.into_iter().flatten().filter_map(|id| tracks.get(id)) {
        song.tracks.push(self::track(track));
        lyrics.push(track.first("Lyrics"));
    }
    let lists = Lists {
        bars: list(&root, "Bars", "Bar"),
        voices: list(&root, "Voices", "Voice"),
        beats: list(&root, "Beats", "Beat"),
        rhythms: list(&root, "Rhythms", "Rhythm"),
        notes: list(&root, "Notes", "Note"),
    };
    for bar in bars {
        // Those of all staves, one after another
        let mut ids = words(bar, "Bars");
        for track in &mut song.tracks {
            let drums = track.is_drums.then(|| track.drums.clone());
            for staff in &mut track.staves {
                let found = ids.next().and_then(|id| lists.bars.get(id));
                let new = found.map(|b| lists.bar(b, staff, drums.as_deref()));
                staff.bars.push(new.unwrap_or_default());
            }
        }
    }
    song.join_ties();
    for (track, lyrics) in song.tracks.iter_mut().zip(lyrics) {
        let mut beats = track.staves.iter().flat_map(|s| &s.bars);
        let has_own = beats.any(|b| b.voices.iter().flatten().any(|b| !b.lyrics.is_empty()));
        let lines = lyrics.into_iter().flat_map(|l| l.all("Line"));
        for (i, line) in lines.enumerate().filter(|_| !has_own) {
            let text = line.text_of("Text").unwrap_or_default();
            if !text.trim().is_empty() {
                let from = number(line.text_of("Offset")).unwrap_or(0);
                track.sing(i, from, text);
            }
        }
    }
    Ok(song)
}

fn bar(e: &El) -> Bar {
    let mut new = Bar::default();
    if let Some((num, denom)) = e.text_of("Time").and_then(|t| t.split_once('/')) {
        let (num, denom) = (number(Some(num)), number(Some(denom)));
        new.time = (num.unwrap_or(4).clamp(1, 99), denom.unwrap_or(4).max(1));
    }
    if let Some(key) = e.first("Key") {
        let count: i8 = number(key.text_of("AccidentalCount")).unwrap_or(0);
        new.key = count.clamp(-7, 7);
        new.is_minor = key.text_of("Mode").map(str::trim) == Some("Minor");
    }
    if let Some(repeat) = e.first("Repeat") {
        new.repeat_starts = repeat.get("start") == Some("true");
        let count = number::<u8>(repeat.get("count")).unwrap_or(2);
        new.repeat_ends = (repeat.get("end") == Some("true")).then_some(count.max(2));
    }
    for n in words(e, "AlternateEndings") {
        if let Some(n) = number::<u32>(Some(n)).filter(|n| (1..=8).contains(n)) {
            new.endings |= 1 << (n - 1);
        }
    }
    if let Some(section) = e.first("Section") {
        let part = |name| section.text_of(name).unwrap_or_default().trim();
        new.section = format!("{} {}", part("Letter"), part("Text"))
            .trim()
            .to_owned();
    }
    new.is_double = e.has("DoubleBar");
    new.swing = match e.text_of("TripletFeel").map(str::trim) {
        Some("Triplet8th") => Swing::Eighths,
        Some("Triplet16th") => Swing::Sixteenths,
        _ => Swing::None,
    };
    for d in e.first("Directions").iter().flat_map(|d| d.inside()) {
        match d.name() {
            "Target" => new.targets.extend(target(d.text().trim())),
            "Jump" => new.jumps.extend(jump(d.text().trim())),
            _ => {}
        }
    }
    let fermatas = e
        .first("Fermatas")
        .into_iter()
        .flat_map(|f| f.all("Fermata"));
    new.fermatas = fermatas
        .filter_map(|f| {
            // In quarter notes, as a fraction
            let (n, d) = f.text_of("Offset")?.split_once('/')?;
            let (n, d): (f64, f64) = (number(Some(n))?, number(Some(d))?);
            (d > 0.0).then_some(n / d)
        })
        .collect();
    new
}

fn target(name: &str) -> Option<&'static str> {
    Some(match name {
        "Coda" => "Coda",
        "DoubleCoda" => "Double Coda",
        "Segno" => "Segno",
        "SegnoSegno" => "Segno Segno",
        "Fine" => "Fine",
        _ => return None,
    })
}

fn jump(name: &str) -> Option<&'static str> {
    Some(match name {
        "DaCapo" => "D.C.",
        "DaCapoAlCoda" => "D.C. al Coda",
        "DaCapoAlDoubleCoda" => "D.C. al Double Coda",
        "DaCapoAlFine" => "D.C. al Fine",
        "DaSegno" => "D.S.",
        "DaSegnoAlCoda" => "D.S. al Coda",
        "DaSegnoAlDoubleCoda" => "D.S. al Double Coda",
        "DaSegnoAlFine" => "D.S. al Fine",
        "DaSegnoSegno" => "D.S.S.",
        "DaSegnoSegnoAlCoda" => "D.S.S. al Coda",
        "DaSegnoSegnoAlDoubleCoda" => "D.S.S. al Double Coda",
        "DaSegnoSegnoAlFine" => "D.S.S. al Fine",
        "DaCoda" => "To Coda",
        "DaDoubleCoda" => "To Double Coda",
        _ => return None,
    })
}

fn add_tempos(root: &El, song: &mut Song) {
    let all = root
        .first("MasterTrack")
        .and_then(|m| m.first("Automations"));
    for a in all.into_iter().flat_map(|a| a.all("Automation")) {
        if a.text_of("Type").map(str::trim) != Some("Tempo") {
            continue;
        }
        let mut value = words(a, "Value");
        let Some(tempo) = number::<f64>(value.next()).filter(|t| *t > 0.0) else {
            continue;
        };
        // How long a beat is, in quarter notes
        let beat = match value.next() {
            Some("1") => 0.5,
            Some("3") => 1.5,
            Some("4") => 2.0,
            Some("5") => 3.0,
            _ => 1.0,
        };
        let bar = number::<usize>(a.text_of("Bar")).and_then(|b| song.bars.get_mut(b));
        if let Some(bar) = bar {
            bar.tempos.push(TempoMark {
                at: number(a.text_of("Position")).unwrap_or(0.0),
                tempo: tempo * beat,
                text: a.text_of("Text").unwrap_or_default().trim().to_owned(),
                is_shown: a.text_of("Visible").map(str::trim) != Some("false"),
            });
        }
    }
}

fn track(e: &El) -> Track {
    let text = |name| e.text_of(name).unwrap_or_default().trim().to_owned();
    // Of the sound that it begins with, or from version 6
    let changes = e.first("Automations").into_iter();
    let changes = changes.flat_map(|a| a.all("Automation"));
    let mut changes = changes.filter(|a| a.text_of("Type").map(str::trim) == Some("Sound"));
    let begins = changes.next().and_then(|a| a.text_of("Value"));
    let begins = begins.unwrap_or_default();
    let sounds: Vec<&El> = e
        .first("Sounds")
        .into_iter()
        .flat_map(|s| s.all("Sound"))
        .collect();
    let find = |value: &str| {
        let is_it = |s: &&&El| {
            let part = |name| s.text_of(name).unwrap_or_default().trim();
            value.trim() == format!("{};{};{}", part("Path"), part("Name"), part("Role"))
        };
        sounds.iter().find(is_it).copied()
    };
    let sound = find(begins).or(sounds.first().copied());
    let midi = sound.and_then(|s| s.first("MIDI"));
    let old = e.first("GeneralMidi");
    let program = midi.or(old).and_then(|m| number(m.text_of("Program")));
    let set = e.first("InstrumentSet");
    let kind = set.and_then(|s| s.text_of("Type")).unwrap_or_default();
    let is_table = old.is_some_and(|o| o.get("table") == Some("Percussion"));
    let connection = e.first("MidiConnection").or(old);
    let channel = connection.and_then(|c| number::<u8>(c.text_of("PrimaryChannel")));
    let is_drums = is_table || kind.trim() == "drumKit" || channel == Some(9) && set.is_none();
    let octave = e
        .first("Transpose")
        .and_then(|t| number(t.text_of("Octave")));
    // Version 6 says how much in semitones.
    let sounding = e.first("PartSounding");
    let sounding = sounding.and_then(|p| number::<i32>(p.text_of("TranspositionPitch")));
    let octave: i8 = octave.unwrap_or((sounding.unwrap_or(0) / 12) as i8);

    let mut new = Track {
        name: text("Name"),
        short_name: text("ShortName"),
        program: program.unwrap_or(0u8).min(127),
        channel: channel.map_or(1, |c| c % 16 + 1),
        is_drums,
        drums: drums(set.or_else(|| e.first("NotationPatch"))),
        staves: Vec::new(),
        hides_tab: false,
        changes: Vec::new(),
    };
    for a in changes.filter(|_| !is_drums) {
        let midi = a
            .text_of("Value")
            .and_then(find)
            .and_then(|s| s.first("MIDI"));
        let program = midi.and_then(|m| number(m.text_of("Program")));
        let bar = number(a.text_of("Bar"));
        if let (Some(bar), Some(program)) = (bar, program) {
            new.change(bar, number(a.text_of("Position")).unwrap_or(0.0), program);
        }
    }
    let staves = e.first("Staves").into_iter().flat_map(|s| s.all("Staff"));
    let mut staves: Vec<&El> = staves.collect();
    if staves.is_empty() {
        // Version 6 has them as one with its instrument: "gs" is for grand staff.
        let instrument = e.first("Instrument").and_then(|i| i.get("ref"));
        let is_grand = instrument.is_some_and(|i| i.ends_with("-gs"));
        staves = vec![e; if is_grand { 2 } else { 1 }];
    }
    for e in staves {
        let pitches = property(e, "Tuning").map(|t| words(t, "Pitches"));
        let pitches = pitches
            .into_iter()
            .flatten()
            .filter_map(|p| number(Some(p)));
        let mut strings: Vec<u8> = pitches.collect();
        strings.reverse();
        // One for each line, if there are none
        if is_drums || strings.iter().all(|s| *s == 0) {
            strings.clear();
        }
        let capo: u8 = number(value(e, "CapoFret", "Fret")).unwrap_or(0);
        new.staves.push(Staff {
            chords: chords(e, strings.len()),
            strings,
            capo: capo.min(24),
            octave,
            bars: Vec::new(),
        });
    }
    new
}

/// What each kind of sound of a drum kit has as its MIDI number
fn drums(set: Option<&El>) -> Vec<u8> {
    let elements = set.and_then(|s| s.first("Elements"));
    let elements = elements.into_iter().flat_map(|e| e.all("Element"));
    let all = elements.flat_map(|e| e.first("Articulations"));
    let all = all.flat_map(|a| a.all("Articulation"));
    all.map(|a| number(a.text_of("OutputMidiNumber")).unwrap_or(0))
        .collect()
}

/// The chords of a staff, by the numbers that beats have
fn chords(e: &El, strings: usize) -> Vec<Chord> {
    let all = property(e, "DiagramCollection").or_else(|| property(e, "ChordCollection"));
    let all = all.and_then(|c| c.first("Items"));
    let mut new = Vec::new();
    for item in all.into_iter().flat_map(|i| i.all("Item")) {
        let index: usize = number(item.get("id")).unwrap_or(new.len()).min(10_000);
        let mut chord = Chord {
            name: item.get("name").unwrap_or_default().trim().to_owned(),
            ..Chord::default()
        };
        if let Some(d) = item.first("Diagram") {
            chord.frets = vec![None; strings];
            let base: u8 = number(d.get("baseFret")).unwrap_or(0).min(99);
            chord.first_fret = base + 1;
            for f in d.all("Fret") {
                let string = number::<usize>(f.get("string"));
                let string = string.and_then(|s| strings.checked_sub(s + 1));
                if let Some(at) = string.and_then(|s| chord.frets.get_mut(s)) {
                    let fret = number::<u8>(f.get("fret")).filter(|f| *f < 100);
                    // The others are counted from the base.
                    *at = fret.map(|f| if f > 0 { f + base } else { 0 });
                }
            }
        }
        new.resize(new.len().max(index + 1), Chord::default());
        new[index] = chord;
    }
    new
}

struct Lists<'a> {
    bars: List<'a>,
    voices: List<'a>,
    beats: List<'a>,
    rhythms: List<'a>,
    notes: List<'a>,
}

impl Lists<'_> {
    fn bar(&self, e: &El, staff: &Staff, drums: Option<&[u8]>) -> StaffBar {
        let clef = match e.text_of("Clef").map(str::trim) {
            Some("F4") => Clef::Bass,
            Some("C3") => Clef::Alto,
            Some("C4") => Clef::Tenor,
            Some("Neutral") => Clef::Neutral,
            _ => Clef::Treble,
        };
        let ottava = octaves(e.text_of("Ottavia"));
        let voice = |id: &str| {
            let beats = self.voices.get(id).map(|v| words(v, "Beats"));
            let beats = beats.into_iter().flatten();
            let beats = beats.filter_map(|id| self.beats.get(id));
            let beat = |b: &&El| {
                let mut new = self.beat(b, staff, drums);
                if new.ottava == 0 {
                    new.ottava = ottava;
                }
                new
            };
            beats.map(beat).collect::<Vec<_>>()
        };
        let mut voices: Vec<Vec<Beat>> = words(e, "Voices").map(voice).collect();
        while voices.last().is_some_and(Vec::is_empty) {
            voices.pop();
        }
        StaffBar { clef, voices }
    }

    fn beat(&self, e: &El, staff: &Staff, drums: Option<&[u8]>) -> Beat {
        let mut new = Beat {
            is_empty: e.has("PlaceHolder"),
            is_grace: e.has("GraceNotes"),
            text: e.text_of("FreeText").unwrap_or_default().trim().to_owned(),
            chord: number(e.text_of("Chord")),
            ottava: octaves(e.text_of("Ottavia")),
            ..Beat::default()
        };
        let rhythm = e.first("Rhythm").and_then(|r| r.get("ref"));
        if let Some(r) = rhythm.and_then(|r| self.rhythms.get(r)) {
            let values = [
                "Whole", "Half", "Quarter", "Eighth", "16th", "32nd", "64th", "128th",
            ];
            let value = r.text_of("NoteValue").unwrap_or("Quarter").trim();
            // Longer ones are written as breves.
            let found = values.iter().position(|v| *v == value);
            new.value = found.map_or(-1, |v| v as i8);
            let dots = r
                .first("AugmentationDot")
                .and_then(|d| number(d.get("count")));
            new.dots = dots.unwrap_or(0u8).min(3);
            for t in r.all("PrimaryTuplet") {
                let (num, den) = (number(t.get("num")), number(t.get("den")));
                if let (Some(num @ 1..), Some(den @ 1..)) = (num, den) {
                    new.tuplet = (num, den);
                }
            }
        }
        let dynamics = ["PPP", "PP", "P", "MP", "MF", "F", "FF", "FFF"];
        let dynamic = e.text_of("Dynamic").unwrap_or_default().trim();
        new.dynamic = dynamics
            .iter()
            .position(|d| *d == dynamic)
            .map_or(0, |d| d as u8 + 1);
        new.hairpin = match e.text_of("Hairpin").map(str::trim) {
            Some("Crescendo") => Some(true),
            Some("Decrescendo") => Some(false),
            _ => None,
        };
        let is_up = |d: &str| d.trim() == "Up";
        let brush = value(e, "Brush", "Direction").map(|d| (d, true));
        let arpeggio = e.text_of("Arpeggio").map(|d| (d, false));
        new.stroke = brush.or(arpeggio).map(|(d, is_brush)| Stroke {
            goes_up: is_up(d),
            is_brush,
        });
        new.pick_up = value(e, "PickStroke", "Direction").map(is_up);
        new.vibrato = property(e, "VibratoWTremBar").is_some();
        new.hit = match () {
            _ if is_on(e, "Slapped") => Some(Hit::Slap),
            _ if is_on(e, "Popped") => Some(Hit::Pop),
            _ => None,
        };
        new.fade = match e.text_of("Fadding").map(str::trim) {
            Some("FadeIn") => Some(Fade::In),
            Some("FadeOut") => Some(Fade::Out),
            Some("VolumeSwell") => Some(Fade::Swell),
            _ => None,
        };
        new.wah = match e.text_of("Wah").map(str::trim) {
            Some("Open") => Some(true),
            Some("Closed") => Some(false),
            _ => None,
        };
        new.golpe = e.text_of("Golpe").map(|g| g.trim() == "Thumb");
        new.is_slashed = e.has("Slashed");
        new.is_rasgueado = property(e, "Rasgueado").is_some();
        new.tremolo = match e.text_of("Tremolo").map(str::trim) {
            Some("1/2") => 1,
            Some("1/4") => 2,
            Some("1/8") => 3,
            _ => 0,
        };
        if let Some(l) = e.first("Lyrics") {
            new.lyrics = l.all("Line").map(|l| l.text().trim().to_owned()).collect();
            while new.lyrics.last().is_some_and(String::is_empty) {
                new.lyrics.pop();
            }
        }
        let bar = |name: &str| match e.first("Whammy") {
            Some(w) => number::<f32>(w.get(name)),
            // Version 6 has properties for it.
            None => {
                let mut letters = name.chars();
                let first = letters.next()?.to_ascii_uppercase();
                number(value(
                    e,
                    &format!("WhammyBar{first}{}", letters.as_str()),
                    "Float",
                ))
            }
        };
        if e.has("Whammy") || is_on(e, "WhammyBar") {
            new.bar = points(bar);
        }
        for id in words(e, "Notes") {
            let Some(e) = self.notes.get(id) else {
                continue;
            };
            new.notes.push(note(e, staff, drums));
            if is_on(e, "Tapped") {
                new.hit = Some(Hit::Tap);
            }
        }
        // Rests come in many ways, and one that is only a place for something isn't one.
        new.is_empty &= new.notes.is_empty();
        new
    }
}

fn octaves(text: Option<&str>) -> i8 {
    match text.map(str::trim) {
        Some("8va") => 1,
        Some("8vb") => -1,
        Some("15ma") => 2,
        Some("15mb") => -2,
        _ => 0,
    }
}

/// How something moves: where it starts and ends, and two places in the middle at the same height
fn points(of: impl Fn(&str) -> Option<f32>) -> Vec<(f32, f32)> {
    let get = |name: &str, usual: f32| of(name).unwrap_or(usual);
    // 100 is a whole tone.
    let height = |name: &str| get(name, 0.0) / 25.0;
    let mut new = vec![(get("originOffset", 0.0), height("originValue"))];
    if of("middleValue").is_some() {
        let first = get("middleOffset1", 50.0);
        new.push((first, height("middleValue")));
        new.push((get("middleOffset2", first), height("middleValue")));
    }
    new.push((get("destinationOffset", 100.0), height("destinationValue")));
    new
}

fn note(e: &El, staff: &Staff, drums: Option<&[u8]>) -> Note {
    let number_of = |name, kind| value(e, name, kind).and_then(|v| number::<i32>(Some(v)));
    let mut new = Note {
        is_tied: e
            .first("Tie")
            .is_some_and(|t| t.get("destination") == Some("true")),
        is_ghost: e.has("AntiAccent"),
        let_ring: e.has("LetRing"),
        vibrato: e.has("Vibrato"),
        trill: e.has("Trill"),
        is_dead: is_on(e, "Muted"),
        palm_mute: is_on(e, "PalmMuted"),
        hammer: is_on(e, "HopoOrigin"),
        ..Note::default()
    };
    let accent: u32 = number(e.text_of("Accent")).unwrap_or(0);
    new.staccato = accent & 3 != 0;
    new.heavy_accent = accent & 4 != 0;
    new.accent = accent & 8 != 0;
    new.tenuto = accent & 16 != 0;
    new.ornament = match e.text_of("Ornament").map(str::trim) {
        Some("Turn") => Some(Ornament::Turn),
        Some("InvertedTurn") => Some(Ornament::InvertedTurn),
        Some("UpperMordent") => Some(Ornament::UpperMordent),
        Some("LowerMordent") => Some(Ornament::LowerMordent),
        _ => None,
    };
    let finger = |name| {
        let letter = e.text_of(name)?.trim();
        let at = ["P", "I", "M", "A", "C"].iter().position(|f| *f == letter);
        at.map(|f| f as u8)
    };
    new.left_finger = finger("LeftFingering");
    new.right_finger = finger("RightFingering");
    let slides: u32 = number_of("Slide", "Flags").unwrap_or(0).max(0) as u32;
    new.slide = Slides::from_bits(slides);
    if is_on(e, "Bended") {
        new.bend = points(|name| {
            let mut letters = name.chars();
            let first = letters.next()?.to_ascii_uppercase();
            number(value(
                e,
                &format!("Bend{first}{}", letters.as_str()),
                "Float",
            ))
        });
    }
    let any_fret = number_of("Fret", "Fret").unwrap_or(0);
    let fret = any_fret.clamp(0, 99) as u8;
    let string = number_of("String", "String").and_then(|s| usize::try_from(s).ok());
    let string = string.and_then(|s| staff.strings.len().checked_sub(s.saturating_add(1)));
    match (drums, string) {
        (Some(drums), _) => {
            let known = number::<usize>(e.text_of("InstrumentArticulation"));
            let known = known.and_then(|i| drums.get(i)).copied();
            let old = number_of("Element", "Element").zip(number_of("Variation", "Variation"));
            let old = old.and_then(|(e, v)| old_drum(e, v));
            // Some have strings, with the number as the fret.
            new.key = known.or(old).or(Some(fret)).filter(|k| *k > 0);
        }
        // Notes of pianos can be below the strings that they are said to be on.
        (None, Some(string)) if any_fret < 0 => {
            let open = staff.strings[string] as i32 + staff.capo as i32;
            new.key = Some((open + any_fret).clamp(0, 127) as u8);
        }
        (None, Some(string)) => (new.string, new.fret) = (string as u8 + 1, fret),
        (None, None) => {
            let midi = number_of("Midi", "Number");
            let tone = number_of("Tone", "Step").zip(number_of("Octave", "Number"));
            let midi = midi.or(tone.map(|(step, octave)| step + 12 * octave));
            new.key = Some(midi.unwrap_or(60).clamp(0, 127) as u8);
        }
    }
    let pitch = property(e, "ConcertPitch").and_then(|p| p.first("Pitch"));
    new.spelling = pitch.and_then(|p| {
        let letter = p.text_of("Step")?.trim().chars().next()?;
        let alter = match p.text_of("Accidental").unwrap_or_default().trim() {
            "#" => 1,
            "x" => 2,
            "b" => -1,
            "bb" => -2,
            _ => 0,
        };
        ('A'..='G').contains(&letter).then_some((letter, alter))
    });
    let kind = value(e, "HarmonicType", "HType").unwrap_or_default();
    let kind = match kind.to_lowercase().as_str() {
        "natural" => Some(HarmonicKind::Natural),
        "artificial" => Some(HarmonicKind::Artificial),
        "pinch" | "semi" | "feedback" => Some(HarmonicKind::Pinch),
        "tap" => Some(HarmonicKind::Tapped),
        _ => None,
    };
    let up = value(e, "HarmonicFret", "HFret").and_then(|f| number(Some(f)));
    new.harmonic = kind.map(|kind| Harmonic {
        kind,
        up: up.unwrap_or(12.0),
    });
    new
}

/// Drums of version 6, by their kind and which of that kind it is, as General MIDI has them
fn old_drum(element: i32, variation: i32) -> Option<u8> {
    let of_kind: &[u8] = match element {
        0 => &[35],
        1 => &[38, 37, 37],
        2 => &[56],
        3 => &[56],
        4 => &[56],
        5 => &[41],
        6 => &[43],
        7 => &[45],
        8 => &[47],
        9 => &[48],
        10 => &[42, 46, 46],
        11 => &[44],
        12 => &[57],
        13 => &[49],
        14 => &[55],
        15 => &[51, 59, 53],
        16 => &[52],
        _ => return None,
    };
    let at = usize::try_from(variation)
        .unwrap_or(0)
        .min(of_kind.len() - 1);
    Some(of_kind[at])
}
