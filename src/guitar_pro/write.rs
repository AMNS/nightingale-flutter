//! Write a `Song` as version 7 has it, which versions 7 and 8 open: a ZIP archive with `score.gpif`
//! and some small files about how it is shown.

use super::song::*;
use super::to_xml::{key_of, spell};
use crate::drums::drum_place;
use crate::musicxml::xml::{el, text, El};
use std::collections::HashMap;

/// Tracks without strings get those of a guitar, as in Guitar Pro. Frets can be below 0 there.
const GUITAR: [u8; 6] = [64, 59, 55, 50, 45, 40];

pub(super) fn write(song: &Song) -> Vec<u8> {
    let mut score = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    gpif(song).write(&mut score, 0);
    // Other programs tell the name of a sound from numbers by this, as Guitar Pro writes it.
    let score = score
        .replace(
            &format!("<Value>{SOUNDS};"),
            &format!("<Value><![CDATA[{SOUNDS};"),
        )
        .replace(";User</Value>", ";User]]></Value>");
    // How many views there are, and in each which tracks, with notation (1) and tablature (2)
    let shown = |t: &Track| 1 + 2 * has_tab(t) as u8;
    let count = |n: usize| (n as u32).to_be_bytes();
    let mut parts = count(song.tracks.len() + 1).to_vec();
    parts.push(0);
    parts.extend(count(song.tracks.len()));
    parts.extend(song.tracks.iter().map(shown));
    for track in &song.tracks {
        parts.push(0);
        parts.extend(count(1));
        parts.push(shown(track));
    }
    parts.extend(count(0));
    // Vertical pages, and all tracks in all views
    let mut layout = vec![0, 0, 0, 4, 1, 0];
    layout.extend(vec![0xff; 2 * song.tracks.len()]);
    layout.extend(count(0));
    // One setting of how it looks, and the usual ones for the rest
    let mut style = count(1).to_vec();
    let setting = b"StandardNotation/hideDynamics";
    style.push(setting.len() as u8);
    style.extend(setting);
    style.extend([0, 0]);
    zip(&[
        ("VERSION", b"7.0"),
        ("Content/BinaryStylesheet", &style),
        ("Content/PartConfiguration", &parts),
        ("Content/LayoutConfiguration", &layout),
        ("Content/score.gpif", score.as_bytes()),
    ])
}

fn has_tab(track: &Track) -> bool {
    !track.is_drums && !track.hides_tab && track.staves.iter().any(|s| !s.strings.is_empty())
}

/// What a ZIP archive is checked with
fn crc(data: &[u8]) -> u32 {
    let one = |mut crc: u32| {
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
        crc
    };
    !data
        .iter()
        .fold(!0, |crc, b| one((crc ^ *b as u32) & 0xff) ^ (crc >> 8))
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut new = Vec::new();
    let mut directory = Vec::new();
    for (name, data) in files {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        // Version 2.0, deflated, and the first day that there is
        let mut header = vec![20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0];
        header.extend(crc(data).to_le_bytes());
        header.extend((packed.len() as u32).to_le_bytes());
        header.extend((data.len() as u32).to_le_bytes());
        header.extend((name.len() as u16).to_le_bytes());
        header.extend([0, 0]);
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&header);
        directory.extend([0; 10]);
        directory.extend((new.len() as u32).to_le_bytes());
        directory.extend(name.as_bytes());
        new.extend(b"PK\x03\x04");
        new.extend(&header);
        new.extend(name.as_bytes());
        new.extend(packed);
    }
    let (at, count) = (new.len() as u32, (files.len() as u16).to_le_bytes());
    let size = directory.len() as u32;
    new.extend(directory);
    new.extend(b"PK\x05\x06\0\0\0\0");
    new.extend([count, count].concat());
    new.extend(size.to_le_bytes());
    new.extend(at.to_le_bytes());
    new.extend([0, 0]);
    new
}

fn property(name: &str, value: El) -> El {
    el("Property").attr("name", name).with([value])
}

fn on(name: &str) -> El {
    property(name, el("Enable"))
}

fn float(value: f32) -> El {
    text("Float", format!("{value:.6}"))
}

/// Elements that others refer to by number
#[derive(Default)]
struct Lists {
    bars: Vec<El>,
    voices: Vec<El>,
    beats: Vec<El>,
    notes: Vec<El>,
    rhythms: Vec<El>,
    /// By value, dots and tuplet
    known: HashMap<(i8, u8, (u8, u8)), usize>,
    /// The staff and voice that is being written
    now: (usize, usize),
    /// Strings where a hammer-on or pull-off goes to the next note, by staff and voice
    hammered: HashMap<(usize, usize), Vec<usize>>,
}

fn add(list: &mut Vec<El>, new: El) -> usize {
    list.push(new);
    list.len() - 1
}

fn numbers(all: impl IntoIterator<Item = usize>) -> String {
    let all: Vec<String> = all.into_iter().map(|n| n.to_string()).collect();
    all.join(" ")
}

/// What is above or below the music is in HTML. Guitar Pro puts the title and so on in it, which
/// aren't on the page without this.
fn html(lines: impl IntoIterator<Item = (&'static str, u8, String)>) -> String {
    let line = |(align, size, line)| {
        format!(
            "<p align=\"{align}\" style=\"margin:0px;\"><span style=\"font-family:'Times New Roman'; \
             font-size:{size}pt;\">{line}</span></p>"
        )
    };
    let lines: String = lines.into_iter().map(line).collect();
    format!("<html><body>{lines}</body></html>")
}

fn first_header(song: &Song) -> String {
    let own = |text: &str| {
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        // One of these would be taken for a field.
        text.replace('%', "&#37;")
    };
    let mut lines = vec![("center", 35, "%TITLE%".to_owned())];
    if !song.subtitle.is_empty() {
        lines.push(("center", 16, "%SUBTITLE%".to_owned()));
    }
    if !song.artist.is_empty() {
        lines.push(("center", 16, "%ARTIST%".to_owned()));
    }
    let names = [&song.words, &song.music].into_iter();
    let names = names.filter(|n| !n.is_empty());
    lines.extend(names.map(|n| ("right", 12, own(n))));
    html(lines)
}

fn page_number() -> String {
    html([("right", 12, "Page %page%/%pages%".to_owned())])
}

fn gpif(song: &Song) -> El {
    let mut root = el("GPIF");
    root.push(text("GPVersion", "7"));
    root.push(text("GPRevision", "12020"));
    root.push(el("Encoding").with([text("EncodingDescription", "GP7")]));
    root.push(el("Score").with([
        text("Title", &song.title),
        text("SubTitle", &song.subtitle),
        text("Artist", &song.artist),
        el("Album"),
        text("Words", &song.words),
        text("Music", &song.music),
        el("WordsAndMusic"),
        text("Copyright", &song.copyright),
        el("Tabber"),
        el("Instructions"),
        el("Notices"),
        text("FirstPageHeader", first_header(song)),
        text("FirstPageFooter", page_number()),
        el("PageHeader"),
        text("PageFooter", page_number()),
        text("ScoreSystemsDefaultLayout", 4),
        el("ScoreSystemsLayout"),
        text("ScoreZoomPolicy", "Value"),
        text("ScoreZoom", 1),
        text("MultiVoice", "0>"),
    ]));
    let mut master = el("MasterTrack");
    master.push(text("Tracks", numbers(0..song.tracks.len())));
    let tempos = song.bars.iter().enumerate();
    let tempos = tempos.flat_map(|(i, b)| b.tempos.iter().map(move |t| (i, t)));
    master.push(el("Automations").with(tempos.map(|(i, t)| {
        let mut new = el("Automation").with([
            text("Type", "Tempo"),
            text("Linear", false),
            text("Bar", i),
            text("Position", t.at),
            text("Visible", t.is_shown),
            text("Value", format!("{} 2", t.tempo)),
        ]);
        if !t.text.is_empty() {
            new.push(text("Text", &t.text));
        }
        new
    })));
    if song.has_pickup {
        master.push(el("Anacrusis"));
    }
    root.push(master);

    let mut lists = Lists::default();
    let drums: Vec<Vec<u8>> = song.tracks.iter().map(drums).collect();
    let mut bars = el("MasterBars");
    for (i, bar) in song.bars.iter().enumerate() {
        let mut ids = Vec::new();
        for (track, drums) in song.tracks.iter().zip(&drums) {
            for staff in &track.staves {
                ids.push(lists.bar(song, i, (track, staff), drums));
            }
        }
        bars.push(master_bar(bar, numbers(ids)));
    }
    let tracks = song.tracks.iter().zip(&drums).enumerate();
    root.push(el("Tracks").with(tracks.map(|(i, (t, drums))| track(i, t, drums))));
    root.push(bars);
    for (name, list) in [
        ("Bars", lists.bars),
        ("Voices", lists.voices),
        ("Beats", lists.beats),
        ("Notes", lists.notes),
        ("Rhythms", lists.rhythms),
    ] {
        let list = list.into_iter().enumerate();
        root.push(el(name).with(list.map(|(i, e)| e.attr("id", i))));
    }
    root
}

/// Where our sounds are, by the names that Guitar Pro's have
const SOUNDS: &str = "Orchestra/Sounds";

/// Which drums a track has, by their MIDI numbers
fn drums(track: &Track) -> Vec<u8> {
    if !track.is_drums {
        return Vec::new();
    }
    let bars = track.staves.iter().flat_map(|s| &s.bars);
    let notes = bars
        .flat_map(|b| b.voices.iter().flatten())
        .flat_map(|b| &b.notes);
    let mut all: Vec<u8> = notes.filter_map(|n| n.key).collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn track(index: usize, track: &Track, drums: &[u8]) -> El {
    // What it looks like in the list of tracks
    let (kind, name, icon) = match track.program {
        _ if track.is_drums => ("drumKit", "Drums", 18),
        24 => ("nylonGuitar", "Nylon Guitar", 2),
        25 => ("steelGuitar", "Steel Guitar", 1),
        26..=31 => ("electricGuitar", "Electric Guitar", 4),
        32 => ("acousticBass", "Acoustic Bass", 6),
        33..=39 => ("electricBass", "Electric Bass", 5),
        40 => ("violin", "Violin", 11),
        41 => ("viola", "Viola", 11),
        42 => ("cello", "Cello", 11),
        _ => ("acousticPiano", "Acoustic Piano", 10),
    };
    let articulation = |name: String, line: i32, heads: &str, midi: u8| {
        el("Articulation").with([
            text("Name", name),
            text("StaffLine", line),
            text("Noteheads", heads),
            text("TechniquePlacement", "outside"),
            el("TechniqueSymbol"),
            text(
                "InputMidiNumbers",
                if midi > 0 {
                    midi.to_string()
                } else {
                    String::new()
                },
            ),
            el("OutputRSESound"),
            text("OutputMidiNumber", midi),
        ])
    };
    let element = |name: String, kind: &str, articulation: El| {
        el("Element").with([
            text("Name", name),
            text("Type", kind),
            el("SoundbankName"),
            el("Articulations").with([articulation]),
        ])
    };
    let mut elements = el("Elements");
    for key in drums {
        let (line, head) = drum_place(*key);
        let heads = match head {
            "x" => "noteheadXBlack noteheadXBlack noteheadXBlack",
            "diamond" => "noteheadDiamondBlack noteheadDiamondWhite noteheadDiamondWhite",
            _ => "noteheadBlack noteheadHalf noteheadWhole",
        };
        let name = format!("Drum {key}");
        elements.push(element(
            name.clone(),
            "snare",
            articulation(name, line, heads, *key),
        ));
    }
    if drums.is_empty() {
        let heads = "noteheadBlack noteheadHalf noteheadWhole";
        elements.push(element(
            "Pitched".into(),
            "pitched",
            articulation(String::new(), 0, heads, 0),
        ));
    }
    // Our new scores call every part this. What it is says more.
    let is_unnamed = track.name.trim().is_empty() || track.name.starts_with("Unnamed");
    let is_known = track.is_drums || matches!(track.program, 0..=7 | 24..=42);
    let full = match is_unnamed && is_known {
        true => name,
        false => &track.name,
    };
    let short = match track.short_name.is_empty() || track.short_name.starts_with("Unn") {
        false => &track.short_name,
        true if !(is_unnamed && is_known) => full,
        // There is little room before the staff.
        true => match kind {
            "drumKit" => "drm.",
            "nylonGuitar" => "n.guit.",
            "steelGuitar" => "s.guit.",
            "electricGuitar" => "el.guit.",
            "acousticBass" => "a.bass",
            "electricBass" => "el.bass",
            "violin" => "vln.",
            "viola" => "vla.",
            "cello" => "vlc.",
            _ => "pno.",
        },
    };
    let octave = track.staves.first().map_or(0, |s| s.octave);
    // Channel 10 is for drums, and each track has two.
    let channel = match (track.is_drums, 2 * index) {
        (true, _) => 9,
        (_, n) if n % 16 == 8 => 10,
        (_, n) => n % 16,
    };
    let name_of = |program: u8| format!("Sound {program}");
    let changes = track.changes.iter().filter(|_| !track.is_drums);
    let changes: Vec<(usize, f64, u8)> = changes.copied().collect();
    let changes = [vec![(0, 0.0, track.program)], changes].concat();
    let mut programs: Vec<u8> = Vec::new();
    for (_, _, program) in &changes {
        if !programs.contains(program) {
            programs.push(*program);
        }
    }
    let mut new = el("Track").attr("id", index);
    new = new.with([
        text("Name", full),
        text("ShortName", short),
        text("Color", "70 130 180"),
        text("SystemsDefautLayout", 4),
        el("SystemsLayout"),
        text("PalmMute", 0),
        text("AutoAccentuation", 0),
        text(
            "PlayingStyle",
            if has_tab(track) {
                "StringedPick"
            } else {
                "Default"
            },
        ),
        el("UseOneChannelPerString"),
        text("IconId", icon),
        el("InstrumentSet").with([
            text("Name", name),
            text("Type", kind),
            text("LineCount", 5),
            elements,
        ]),
        el("Transpose").with([text("Chromatic", 0), text("Octave", octave)]),
        text("ForcedSound", -1),
        el("Sounds").with(programs.iter().map(|program| {
            el("Sound").with([
                text("Name", name_of(*program)),
                text("Label", name_of(*program)),
                text("Path", SOUNDS),
                text("Role", "User"),
                el("MIDI").with([
                    text("LSB", 0),
                    text("MSB", 0),
                    text("Program", if track.is_drums { 0 } else { *program }),
                ]),
            ])
        })),
        el("MidiConnection").with([
            text("Port", index / 8),
            text("PrimaryChannel", channel),
            text(
                "SecondaryChannel",
                if track.is_drums { 9 } else { channel + 1 },
            ),
            text("ForeOneChannelPerString", false),
        ]),
        text("PlaybackState", "Default"),
        text("AudioEngineState", "MIDI"),
        el("Lyrics").attr("dispatched", true),
        el("Staves").with(track.staves.iter().map(|s| staff(track, s))),
        el("Automations").with(changes.iter().map(|(bar, at, program)| {
            el("Automation").with([
                text("Type", "Sound"),
                text("Linear", false),
                text("Bar", bar),
                text("Position", at),
                text("Visible", true),
                text("Value", format!("{SOUNDS};{};User", name_of(*program))),
            ])
        })),
    ]);
    new
}

/// The strings that notes are on, from the highest
fn strings<'a>(track: &Track, staff: &'a Staff) -> &'a [u8] {
    match staff.strings.is_empty() || track.is_drums {
        true => &GUITAR,
        false => &staff.strings,
    }
}

fn staff(track: &Track, staff: &Staff) -> El {
    let strings = strings(track, staff);
    let count = strings.len();
    let pitches = strings.iter().rev();
    let pitches = numbers(pitches.map(|s| if track.is_drums { 0 } else { *s as usize }));
    let kind = match () {
        _ if track.is_drums => "Undefined",
        _ if (32..40).contains(&track.program) => "Bass",
        _ => "Guitar",
    };
    let items = |all: Vec<El>| el("Items").with(all);
    let mut properties = el("Properties").with([
        property("CapoFret", text("Fret", staff.capo)),
        property("FretCount", text("Number", 24)),
        property("PartialCapoFret", text("Fret", 0)),
        property("PartialCapoStringFlags", text("Bitset", "0".repeat(count))),
        el("Property").attr("name", "Tuning").with([
            text("Pitches", pitches),
            text("Instrument", kind),
            el("Label"),
            text("LabelVisible", true),
        ]),
    ]);
    let chords = || staff.chords.iter().enumerate();
    let diagrams = chords().map(|(i, c)| diagram(i, c, count)).collect();
    properties.push(property("DiagramCollection", items(diagrams)));
    let used = chords().map(|(i, c)| diagram(i, c, count)).collect();
    properties.push(property("DiagramWorkingSet", items(used)));
    el("Staff").with([properties])
}

fn diagram(index: usize, chord: &Chord, strings: usize) -> El {
    let mut new = el("Item").attr("id", index).attr("name", &chord.name);
    let highest = chord.frets.iter().flatten().max().copied().unwrap_or(0);
    // Frets are counted from the one above the first that is shown.
    let base = match highest {
        ..=5 => 0,
        _ => chord.first_fret.max(1) - 1,
    };
    let mut diagram = el("Diagram")
        .attr("stringCount", strings)
        .attr("fretCount", 5)
        .attr("baseFret", base)
        .attr("barsStates", vec!["1"; strings].join(" "));
    for (i, fret) in chord.frets.iter().take(strings).enumerate().rev() {
        if let Some(fret) = fret {
            let fret = if *fret > 0 {
                fret.saturating_sub(base)
            } else {
                0
            };
            diagram.push(
                el("Fret")
                    .attr("string", strings - 1 - i)
                    .attr("fret", fret),
            );
        }
    }
    if chord.frets.iter().any(Option::is_some) {
        new.push(diagram);
    }
    new
}

fn master_bar(bar: &Bar, bars: String) -> El {
    let mut new = el("MasterBar").with([
        el("Key").with([
            text("AccidentalCount", bar.key),
            text("Mode", if bar.is_minor { "Minor" } else { "Major" }),
            text("TransposeAs", if bar.key < 0 { "Flats" } else { "Sharps" }),
        ]),
        text("Time", format!("{}/{}", bar.time.0, bar.time.1)),
        text("Bars", bars),
    ]);
    if bar.is_double {
        new.push(el("DoubleBar"));
    }
    if !bar.section.is_empty() {
        new.push(el("Section").with([el("Letter"), text("Text", &bar.section)]));
    }
    if bar.repeat_starts || bar.repeat_ends.is_some() {
        let repeat = el("Repeat").attr("start", bar.repeat_starts);
        let repeat = repeat.attr("end", bar.repeat_ends.is_some());
        new.push(repeat.attr("count", bar.repeat_ends.unwrap_or(0)));
    }
    if bar.endings != 0 {
        let all = (0..8).filter(|n| bar.endings & 1 << n != 0);
        new.push(text("AlternateEndings", numbers(all.map(|n| n + 1))));
    }
    let name = |sign: &str| {
        let sign = sign
            .replace("D.C.", "Da Capo")
            .replace("D.S.S.", "Da Segno Segno");
        let sign = sign.replace("D.S.", "Da Segno").replace("To ", "Da ");
        sign.replace(" al ", " Al ").replace(' ', "")
    };
    let targets = bar.targets.iter().map(|t| text("Target", name(t)));
    let jumps = bar.jumps.iter().map(|j| text("Jump", name(j)));
    let directions = el("Directions").with(targets).with(jumps);
    if !directions.is_empty() {
        new.push(directions);
    }
    let swing = match bar.swing {
        Swing::Eighths => Some("Triplet8th"),
        Swing::Sixteenths => Some("Triplet16th"),
        Swing::None => None,
    };
    new = new.with(swing.map(|s| text("TripletFeel", s)));
    if !bar.fermatas.is_empty() {
        new.push(el("Fermatas").with(bar.fermatas.iter().map(|f| {
            // In 960ths of a quarter note, which has all places that there are
            let offset = format!("{}/960", (f * 960.0).round());
            el("Fermata").with([
                text("Type", "Medium"),
                text("Length", 0.5),
                text("Offset", offset),
            ])
        })));
    }
    new
}

impl Lists {
    fn bar(&mut self, song: &Song, i: usize, of: (&Track, &Staff), drums: &[u8]) -> usize {
        let usual = StaffBar::default();
        let bar = of.1.bars.get(i).unwrap_or(&usual);
        let mut ids: Vec<String> = Vec::new();
        for (v, beats) in bar.voices.iter().take(4).enumerate() {
            let has_any = beats.iter().any(|b| !b.is_empty);
            if !has_any && v > 0 {
                ids.push("-1".into());
                continue;
            }
            ids.push(match has_any {
                true => {
                    // Staves don't move while they are written, so this tells them apart.
                    self.now = (std::ptr::from_ref(of.1) as usize, v);
                    self.voice(beats, of, drums)
                }
                false => self.rests(song, i),
            });
        }
        if ids.is_empty() {
            ids.push(self.rests(song, i));
        }
        ids.resize(4, "-1".into());
        let clef = match bar.clef {
            Clef::Treble => "G2",
            Clef::Bass => "F4",
            Clef::Alto => "C3",
            Clef::Tenor => "C4",
            Clef::Neutral => "Neutral",
        };
        let new = el("Bar").with([text("Clef", clef), text("Voices", ids.join(" "))]);
        add(&mut self.bars, new)
    }

    fn voice(&mut self, beats: &[Beat], of: (&Track, &Staff), drums: &[u8]) -> String {
        // An empty beat still takes its time.
        let ids: Vec<usize> = beats.iter().map(|b| self.beat(b, of, drums)).collect();
        let new = el("Voice").with([text("Beats", numbers(ids))]);
        add(&mut self.voices, new).to_string()
    }

    /// A measure of rest. One as long as a whole note is right in any, but fill others as they are.
    fn rests(&mut self, song: &Song, i: usize) -> String {
        let (num, denom) = song.bars[i].time;
        let mut left = 4.0 * num as f64 / denom as f64;
        let mut beats = Vec::new();
        for value in 0..=7 {
            let one = Beat {
                value,
                ..Beat::default()
            };
            while left >= one.length() - 1e-9 {
                left -= one.length();
                beats.push(one.clone());
            }
        }
        let track = Track::default();
        self.voice(&beats, (&track, &Staff::default()), &[])
    }

    fn rhythm(&mut self, beat: &Beat) -> usize {
        let key = (beat.value, beat.dots, beat.tuplet);
        if let Some(known) = self.known.get(&key) {
            return *known;
        }
        let names = [
            "Whole", "Half", "Quarter", "Eighth", "16th", "32nd", "64th", "128th",
        ];
        let value = usize::try_from(beat.value).ok().and_then(|v| names.get(v));
        let mut new = el("Rhythm").with([text("NoteValue", value.unwrap_or(&"DoubleWhole"))]);
        if beat.dots > 0 {
            new.push(el("AugmentationDot").attr("count", beat.dots));
        }
        if beat.tuplet.0 != beat.tuplet.1 {
            let (num, den) = beat.tuplet;
            new.push(el("PrimaryTuplet").attr("num", num).attr("den", den));
        }
        let index = add(&mut self.rhythms, new);
        self.known.insert(key, index);
        index
    }

    fn beat(&mut self, beat: &Beat, of: (&Track, &Staff), drums: &[u8]) -> usize {
        let mut new = el("Beat");
        if beat.is_grace {
            new.push(text("GraceNotes", "BeforeBeat"));
        }
        let dynamics = ["PPP", "PP", "P", "MP", "MF", "F", "FF", "FFF"];
        let level = if beat.dynamic == 0 { 6 } else { beat.dynamic };
        new.push(text("Dynamic", dynamics[level.clamp(1, 8) as usize - 1]));
        new.push(el("Rhythm").attr("ref", self.rhythm(beat)));
        new = new.with(beat.chord.map(|c| text("Chord", c)));
        if !beat.text.is_empty() {
            new.push(text("FreeText", &beat.text));
        }
        new = new.with(
            beat.hairpin
                .map(|opens| text("Hairpin", if opens { "Crescendo" } else { "Decrescendo" })),
        );
        let way = |up: bool| if up { "Up" } else { "Down" };
        let stroke = beat.stroke.filter(|_| beat.notes.len() > 1);
        if let Some(s) = stroke.filter(|s| !s.is_brush) {
            new.push(text("Arpeggio", way(s.goes_up)));
        }
        new = new.with(beat.fade.map(|f| {
            let name = match f {
                Fade::In => "FadeIn",
                Fade::Out => "FadeOut",
                Fade::Swell => "VolumeSwell",
            };
            text("Fadding", name)
        }));
        new = new.with(
            beat.wah
                .map(|open| text("Wah", if open { "Open" } else { "Closed" })),
        );
        let by = |thumb: bool| if thumb { "Thumb" } else { "Finger" };
        new = new.with(beat.golpe.map(|thumb| text("Golpe", by(thumb))));
        let ottava = match beat.ottava {
            1 => Some("8va"),
            -1 => Some("8vb"),
            2 => Some("15ma"),
            -2 => Some("15mb"),
            _ => None,
        };
        new = new.with(ottava.map(|o| text("Ottavia", o)));
        if beat.tremolo > 0 {
            let speeds = ["1/2", "1/4", "1/8"];
            new.push(text("Tremolo", speeds[beat.tremolo.min(3) as usize - 1]));
        }
        new = new.with(beat.is_slashed.then(|| el("Slashed")));
        if let (Some(first), Some(last)) = (beat.bar.first(), beat.bar.last()) {
            let (from, to) = middle(&beat.bar);
            let value = |v: f32| format!("{:.6}", v * 25.0);
            let at = |v: f32| format!("{v:.6}");
            new.push(
                el("Whammy")
                    .attr("originValue", value(first.1))
                    .attr("middleValue", value(from.1))
                    .attr("destinationValue", value(last.1))
                    .attr("originOffset", at(first.0))
                    .attr("middleOffset1", at(from.0))
                    .attr("middleOffset2", at(to.0))
                    .attr("destinationOffset", at(last.0)),
            );
        }
        if beat.lyrics.iter().any(|l| !l.is_empty()) {
            let line = |i: usize| text("Line", beat.lyrics.get(i).map_or("", |l| l));
            new.push(el("Lyrics").with((0..5).map(line)));
        }
        let mut properties = el("Properties");
        if let Some(s) = stroke.filter(|s| s.is_brush) {
            properties.push(property("Brush", text("Direction", way(s.goes_up))));
        }
        if let Some(up) = beat.pick_up {
            properties.push(property("PickStroke", text("Direction", way(up))));
        }
        match beat.hit {
            Some(Hit::Slap) => properties.push(on("Slapped")),
            Some(Hit::Pop) => properties.push(on("Popped")),
            _ => {}
        }
        if beat.vibrato {
            properties.push(property("VibratoWTremBar", text("Strength", "Slight")));
        }
        let places = places(beat, of);
        let mut ids = Vec::new();
        for (note, (string, fret)) in beat.notes.iter().zip(places) {
            let Some(string) = string else { continue };
            let is_tapped = beat.hit == Some(Hit::Tap);
            let place = (strings(of.0, of.1).len() - string, fret);
            let hammered = self.hammered.entry(self.now).or_default();
            let is_there = hammered.contains(&place.0);
            hammered.retain(|s| *s != place.0);
            if note.hammer {
                hammered.push(place.0);
            }
            let new = note_element(note, of, place, drums, (is_tapped, is_there));
            ids.push(add(&mut self.notes, new));
        }
        if !ids.is_empty() {
            new.push(text("Notes", numbers(ids)));
        }
        new.push(properties);
        add(&mut self.beats, new)
    }
}

/// Curves have four points here: both ends, and two in the middle that are at one height. That is as
/// far as it goes from where it starts.
fn middle(points: &[(f32, f32)]) -> ((f32, f32), (f32, f32)) {
    let (first, last) = (points[0], points[points.len() - 1]);
    let inside = &points[1..points.len().max(2) - 1];
    let far = |p: &(f32, f32)| (p.1 - first.1).abs();
    let most = inside.iter().map(far).fold(0.0, f32::max);
    let mut there = inside.iter().filter(|p| far(p) >= most);
    let half = (50.0, (first.1 + last.1) / 2.0);
    let from = there.next().copied().unwrap_or(half);
    let to = there.rfind(|p| p.1 == from.1).copied().unwrap_or(from);
    (from, to)
}

/// The string and fret of each note, from 1 for the highest string. Notes that have none get the
/// highest that is free, and there can be more than there are strings.
fn places(beat: &Beat, of: (&Track, &Staff)) -> Vec<(Option<usize>, i32)> {
    let strings = strings(of.0, of.1);
    let mut taken = vec![false; strings.len()];
    for note in &beat.notes {
        if let Some(t) = (note.string as usize)
            .checked_sub(1)
            .and_then(|s| taken.get_mut(s))
        {
            *t = true;
        }
    }
    let mut new = vec![(None, 0); beat.notes.len()];
    let mut order: Vec<usize> = (0..beat.notes.len()).collect();
    let key = |i: usize| key_of(of.1, &beat.notes[i]);
    order.sort_by_key(|i| std::cmp::Reverse(key(*i)));
    let own = order.iter().filter(|i| beat.notes[**i].string == 0).count();
    let mut left = own;
    for i in order {
        let note = &beat.notes[i];
        if note.string > 0 {
            new[i] = (Some(note.string as usize), note.fret as i32);
            continue;
        }
        let free: Vec<usize> = (0..strings.len()).filter(|s| !taken[*s]).collect();
        let fret = |s: usize| key(i) as i32 - strings[s] as i32 - of.1.capo as i32;
        // One that it can be played on, if that leaves enough for those below it
        let enough = free
            .iter()
            .take((free.len() + 1).saturating_sub(left).max(1));
        let good = enough.clone().find(|s| (0..=24).contains(&fret(**s)));
        left -= 1;
        let far = |s: &&usize| {
            let fret = fret(**s);
            (-fret).max(fret - 24)
        };
        if let Some(&s) = good.or(free.iter().min_by_key(far)) {
            taken[s] = true;
            new[i] = (Some(s + 1), fret(s));
        }
    }
    if of.0.is_drums {
        for (place, note) in new.iter_mut().zip(&beat.notes) {
            place.1 = note.key.unwrap_or(0) as i32;
        }
    }
    new
}

fn note_element(
    note: &Note,
    (track, staff): (&Track, &Staff),
    (string, fret): (usize, i32),
    drums: &[u8],
    (is_tapped, is_hammered): (bool, bool),
) -> El {
    let mut new = el("Note");
    let drum = drums.iter().position(|d| Some(*d) == note.key);
    new.push(text("InstrumentArticulation", drum.unwrap_or(0)));
    if note.is_ghost {
        new.push(text("AntiAccent", "Normal"));
    }
    let accents = [
        (note.staccato, 1),
        (note.heavy_accent, 4),
        (note.accent, 8),
        (note.tenuto, 16),
    ];
    let accent: u8 = accents.iter().filter(|a| a.0).map(|a| a.1).sum();
    if accent > 0 {
        new.push(text("Accent", accent));
    }
    if note.is_tied || note.ties {
        let tie = el("Tie").attr("origin", note.ties);
        new.push(tie.attr("destination", note.is_tied));
    }
    if note.let_ring {
        new.push(el("LetRing"));
    }
    if note.vibrato {
        new.push(text("Vibrato", "Slight"));
    }
    let key = key_of(staff, note);
    if note.trill {
        new.push(text("Trill", key as u16 + 2));
    }
    let ornament = note.ornament.map(|o| match o {
        Ornament::Turn => "Turn",
        Ornament::InvertedTurn => "InvertedTurn",
        Ornament::UpperMordent => "UpperMordent",
        Ornament::LowerMordent => "LowerMordent",
    });
    new = new.with(ornament.map(|o| text("Ornament", o)));
    let fingers = ["P", "I", "M", "A", "C"];
    let finger = |f: u8| fingers[f.min(4) as usize];
    new = new.with(note.left_finger.map(|f| text("LeftFingering", finger(f))));
    new = new.with(note.right_finger.map(|f| text("RightFingering", finger(f))));

    let mut properties = el("Properties");
    let pitch = |up: i16| {
        // Octaves are one higher than usual here.
        let (step, alter, octave) = match track.is_drums {
            true => ('C', 0, -2),
            false => spell(key, 0, note.spelling),
        };
        let sign = ["bb", "b", "", "#", "x"][(alter + 2).clamp(0, 4) as usize];
        el("Pitch").with([
            text("Step", step),
            text("Accidental", sign),
            text("Octave", octave + 1 + up),
        ])
    };
    properties.push(property("ConcertPitch", pitch(0)));
    properties.push(property("Fret", text("Fret", fret)));
    properties.push(property("Midi", text("Number", key)));
    properties.push(property("String", text("String", string)));
    let up = if track.is_drums {
        0
    } else {
        -staff.octave as i16
    };
    properties.push(property("TransposedPitch", pitch(up)));
    for (is, name) in [
        (note.is_dead, "Muted"),
        (note.palm_mute, "PalmMuted"),
        (is_hammered, "HopoDestination"),
        (note.hammer, "HopoOrigin"),
        (is_tapped, "Tapped"),
    ] {
        if is {
            properties.push(on(name));
        }
    }
    let s = note.slide;
    let slides = [
        (s.to_next, 1),
        (s.out_down, 4),
        (s.out_up, 8),
        (s.from_below, 16),
        (s.from_above, 32),
    ];
    let slides: u8 = slides.iter().filter(|s| s.0).map(|s| s.1).sum();
    if slides > 0 {
        properties.push(property("Slide", text("Flags", slides)));
    }
    if let Some(h) = note.harmonic {
        let kind = match h.kind {
            HarmonicKind::Natural => "Natural",
            HarmonicKind::Artificial => "Artificial",
            HarmonicKind::Pinch => "Pinch",
            HarmonicKind::Tapped => "Tap",
        };
        // A natural one is touched at its own fret.
        let up = if h.up > 0.0 { h.up } else { fret as f32 };
        properties.push(on("Harmonic"));
        properties.push(property("HarmonicFret", text("HFret", format!("{up:.6}"))));
        properties.push(property("HarmonicType", text("HType", kind)));
    }
    if let (Some(first), Some(last)) = (note.bend.first(), note.bend.last()) {
        let (from, to) = middle(&note.bend);
        properties.push(on("Bended"));
        let mut push = |name: &str, value| {
            properties.push(property(&format!("Bend{name}"), float(value)));
        };
        push("OriginOffset", first.0);
        push("OriginValue", first.1 * 25.0);
        push("MiddleOffset1", from.0);
        push("MiddleOffset2", to.0);
        push("MiddleValue", from.1 * 25.0);
        push("DestinationOffset", last.0);
        push("DestinationValue", last.1 * 25.0);
    }
    new.push(properties);
    new
}
