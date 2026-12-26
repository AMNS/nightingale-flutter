//! Importing MIDI files: small ones made here, and those that the sample scores make.

use super::*;
use crate::draw::view::duration_problem;
use crate::edit::editor::Editor;
use crate::midi::export::export_to_midi;
use crate::ngl::interpret::{InterpretedScore, ObjData};

/// Notes as start, length and key, in ticks, in one track of a file
fn midi(notes: &[(u32, u32, u8)], times: &[(u32, u8, u8)]) -> Vec<u8> {
    let mut events: Vec<(u32, Vec<u8>)> = Vec::new();
    for &(at, num, power) in times {
        events.push((at, vec![0xFF, 0x58, 4, num, power, 24, 8]));
    }
    for &(start, length, key) in notes {
        events.push((start, vec![0x90, key, 80]));
        events.push((start + length, vec![0x90, key, 0]));
    }
    events.sort_by_key(|e| (e.0, e.1.last() != Some(&0)));
    let mut track = Vec::new();
    let mut now = 0;
    for (at, bytes) in events {
        let delta = at - now;
        track.extend([(delta >> 14) as u8 | 0x80, (delta >> 7) as u8 | 0x80]);
        track.push(delta as u8 & 0x7F);
        track.extend(bytes);
        now = at;
    }
    track.extend([0, 0xFF, 0x2F, 0]);
    let mut file = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    file.extend((track.len() as u32).to_be_bytes());
    file.extend(track);
    file
}

fn transcribe(bytes: &[u8], grid: i32) -> String {
    MidiFile::read(bytes)
        .unwrap()
        .transcribe(WHOLE / grid, true, true, 999)
}

/// The notes and rests: value, dots, key and ties, with | for barlines
fn written(text: &str) -> String {
    let field = |line: &str, name: &str| {
        let mut words = line.split(' ');
        let found = words.find_map(|w| w.strip_prefix(name)).unwrap_or("");
        found.to_string()
    };
    let mut out = Vec::new();
    for line in text.lines() {
        match line.chars().next() {
            Some('N' | 'R') => {
                let dots = ".".repeat(field(line, "dots=").parse().unwrap());
                let key = field(line, "nn=");
                let key = if key.is_empty() { "r".into() } else { key };
                let tie = if line.contains('(') { "(" } else { "" };
                out.push(format!("{key}:{}{dots}{tie}", field(line, "dur=")));
            }
            Some('P') => out.push(format!("[{}", field(line, "num="))),
            Some('/') => out.push("|".into()),
            _ => {}
        }
    }
    out.join(" ")
}

#[test]
fn values_ties_and_rests() {
    let q = 480;
    // Played a little early and late, and not to the end
    let file = midi(
        &[
            (3, 440, 60),
            (470, 900, 62),
            (3 * q - 5, 800, 64),
            (6 * q, 200, 65),
        ],
        &[],
    );
    assert_eq!(
        written(&transcribe(&file, 16)),
        "60:4 62:3 64:4( | 64:5. r:6 r:4 65:5 r:5 r:4 |"
    );
    // Syncopation, and a dotted note
    let file = midi(
        &[
            (0, 240, 60),
            (240, 480, 62),
            (720, 240, 64),
            (960, 720, 65),
            (1680, 240, 67),
        ],
        &[],
    );
    assert_eq!(
        written(&transcribe(&file, 8)),
        "60:5 62:4 64:5 65:4. 67:5 |"
    );
    // Six eighths are two beats.
    let file = midi(
        &[(0, 720, 60), (720, 480, 62), (1200, 480, 64)],
        &[(0, 6, 3)],
    );
    assert_eq!(written(&transcribe(&file, 8)), "60:4. 62:4 64:5 |");
    // A note through a measure, and one of rest
    let file = midi(&[(0, 3840, 60), (5760, 1920, 60)], &[]);
    assert_eq!(
        written(&transcribe(&file, 16)),
        "60:2( | 60:2 | r:-1 | 60:2 |"
    );
}

#[test]
fn triplets() {
    let t = 160;
    let file = midi(
        &[
            (0, t, 60),
            (165, t, 62),
            (318, t, 64),
            (480, 240, 65),
            (720, 240, 67),
            (960, 2 * t, 69),
            (960 + 2 * t, t, 71),
            (1440, 480, 72),
        ],
        &[],
    );
    assert_eq!(
        written(&transcribe(&file, 16)),
        "[3 60:5 62:5 64:5 65:5 67:5 [3 69:4 71:5 72:4 |"
    );
    let score = Editor::open_midi(&file, &["2", "1", "0", "1", "999"].map(String::from)).unwrap();
    let tuplets = score
        .score()
        .walk()
        .filter(|o| matches!(o.data, ObjData::Tuplet(_)));
    assert_eq!(tuplets.count(), 2);
}

#[test]
fn spelling() {
    let name = |key, sharps| {
        let (letter, acc) = spell(key, sharps);
        let letter = b"CDEFGAB"[letter as usize] as char;
        format!("{letter}{}", ["bb", "b", "", "#", "x"][acc as usize - 1])
    };
    assert_eq!(
        [66, 63, 70, 61].map(|k| name(k, 0)),
        ["F#", "Eb", "Bb", "C#"]
    );
    assert_eq!(
        [66, 65, 61, 63].map(|k| name(k, 1)),
        ["F#", "F", "C#", "D#"]
    );
    assert_eq!(
        [66, 65, 61, 63].map(|k| name(k, -3)),
        ["Gb", "F", "Db", "Eb"]
    );
    assert_eq!([65, 64].map(|k| name(k, 7)), ["E#", "E"]);
    assert_eq!([59, 60].map(|k| name(k, -7)), ["Cb", "C"]);
}

#[test]
fn damaged_files_are_refused_or_cut_short() {
    let file = midi(&[(0, 480, 60), (480, 480, 62)], &[]);
    for n in 0..file.len() {
        let _ = MidiFile::read(&file[..n]).map(|f| f.transcribe(120, true, true, 999));
    }
    assert!(MidiFile::read(b"%%Notelist").is_err());
    let mut film = file.clone();
    film[12] = 0xE8;
    assert!(MidiFile::read(&film).unwrap_err().contains("film"));
}

fn sounding(score: &InterpretedScore) -> usize {
    let all = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let notes = all.flat_map(|o| score.get_notes(o.header.first_sub_obj));
    notes.filter(|n| !n.rest && !n.tied_l).count()
}

/// The sample scores as MIDI files, and back: the notes that begin in each.
#[test]
fn sample_scores_come_back() {
    let (mut all, mut same) = (0, 0);
    for (name, e) in crate::edit::view_tests::editors() {
        // Some have only rests.
        if sounding(e.score()) == 0 {
            continue;
        }
        let bytes = export_to_midi(e.score(), None);
        let file = MidiFile::read(&bytes).unwrap();
        let answers = file.form(&name).answers();
        let mut answers = answers;
        answers[0] = "3".into();
        let new = Editor::open_midi(&bytes, &answers).unwrap_or_else(|p| panic!("{name}: {p}"));
        let (a, b) = (file.count(), sounding(new.score()));
        all += a;
        same += b.min(a);
        assert!(b * 100 >= a * 80, "{name}: {b} of {a}");
        // The lengths in each measure add up.
        let score = new.score();
        let bars = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)));
        let bad: Vec<_> = bars
            .enumerate()
            .filter(|(_, m)| duration_problem(score, m.index).is_some())
            .map(|(i, _)| i + 1)
            .collect();
        assert!(bad.is_empty(), "{name}: measures {bad:?}");
    }
    assert!(same * 100 >= all * 97, "{same} of {all}");
}

/// A measure that is far too low or high for its clef gets another, at the barline before.
#[test]
fn clefs_change() {
    let low = [
        (0, 1920, 72),
        (1920, 1920, 40),
        (3840, 1920, 43),
        (5760, 1920, 76),
    ];
    let file = midi(&low, &[]);
    let text = transcribe(&file, 4);
    let clefs = text.lines().filter(|l| l.starts_with("C ")).count();
    assert_eq!(clefs, 3, "{text}");
    let answers = |clefs: &str| ["2", "1", "1", clefs, "999"].map(String::from);
    let count = |clefs: &str| {
        let e = Editor::open_midi(&file, &answers(clefs)).unwrap();
        let clefs = e.score().walk();
        clefs
            .filter(|o| matches!(&o.data, ObjData::Clef(c) if c.in_measure))
            .count()
    };
    assert_eq!((count("1"), count("0")), (2, 0));
}

/// The pedal's symbols and pan settings are where the controllers changed.
#[test]
fn controllers_come_back_as_symbols() {
    let mut file = midi(&[(0, 480, 60), (480, 480, 62), (960, 480, 64)], &[]);
    // At the start: pan 20, pedal down and down again. At the end: up.
    let track = file.windows(4).position(|w| w == b"MTrk").unwrap() + 8;
    let start = [0, 0xB0, 10, 20, 0, 0xB0, 64, 127, 0, 0xB0, 64, 100];
    let end = [0, 0xB0, 64, 0];
    let last = file.len() - 4;
    file.splice(last..last, end);
    file.splice(track..track, start);
    let length = (file.len() - track) as u32;
    file.splice(track - 4..track, length.to_be_bytes());
    let answers = ["2", "1", "1", "1", "999"].map(String::from);
    let e = Editor::open_midi(&file, &answers).unwrap();
    assert!(!e.can_undo() && e.is_changed());
    let events = crate::midi::export::export_to_midi(e.score(), None);
    let again = MidiFile::read(&events).unwrap();
    let controls: Vec<_> = again
        .controls()
        .next()
        .unwrap()
        .iter()
        .map(|c| c.1)
        .collect();
    assert_eq!(
        controls,
        [
            Control::Pan(20),
            Control::Pedal(true),
            Control::Pedal(false)
        ]
    );
}

/// `GetTrackInfo`: what "Info…" shows
#[test]
fn info() {
    let info = |notes: &[(u32, u32, u8)]| MidiFile::read(&midi(notes, &[])).unwrap().info();
    let [about, heads, row] = &info(&[(0, 480, 60), (480, 240, 62), (720, 240, 64)])[..] else {
        panic!("one track");
    };
    assert_eq!(about, "480 ticks per quarter. Approx. 2 quarters.");
    assert_eq!(row, "1\t3\t0\teighths\t960\t1");
    assert_eq!(row.matches('\t').count(), heads.matches('\t').count());
    let grid = |notes: &[(u32, u32, u8)]| info(notes)[2].split('\t').nth(3).unwrap().to_owned();
    assert_eq!(
        grid(&[(0, 160, 60), (160, 160, 62), (320, 160, 64)]),
        "eighths*3"
    );
    assert_eq!(grid(&[(0, 100, 60), (101, 100, 62)]), "(none)");
}

/// Events of a track that the notes are not in, or that few files have
#[test]
fn rare_events() {
    let file = |format: u8, tracks: &[&[u8]]| {
        let mut all = b"MThd\0\0\0\x06\0".to_vec();
        all.extend([format, 0, tracks.len() as u8, 1, 0xE0]);
        for t in tracks {
            all.extend(b"MTrk");
            all.extend((t.len() as u32).to_be_bytes());
            all.extend(*t);
        }
        all
    };
    assert!(is_midi(&file(1, &[])) && !is_midi(b"RIFF"));
    let error = |bytes: &[u8]| MidiFile::read(bytes).err().unwrap();
    assert!(error(&file(2, &[])).contains("separate patterns"));
    assert!(error(&file(1, &[])).contains("no notes"));
    assert!(error(b"MThd\0\0\0\x06\0\x01\0\x01\xE7\x28").contains("frames of film"));

    // A name, for two channels
    let first: &[u8] = &[
        &[0, 0xFF, 3, 3][..],
        b"Duo",
        // System exclusive, and then pressure, a bent pitch, volume, pan and a program
        &[0, 0xF0, 2, 1, 0xF7, 0, 0xD0, 9, 0, 0xE0, 1, 2],
        &[0, 0xB0, 7, 100, 0, 10, 30, 0, 0xC0, 40],
        &[0, 0x90, 60, 80, 0, 0x91, 67, 80],
        // Pressed again without being let go
        &[0x83, 0x60, 0x90, 60, 80, 0x83, 0x60, 0x91, 67, 0],
        &[0, 0xFF, 0x2F, 0],
    ]
    .concat();
    // One that ends inside of system exclusive, and one with nothing it could go on with
    let cut: &[u8] = &[0, 0x90, 60, 80, 0, 0xF0, 100, 1];
    let bad: &[u8] = &[0, 0x90, 60, 80, 10, 0x80, 60, 0, 0, 0xFF, 1, 0, 0, 5];
    let file = MidiFile::read(&file(1, &[first, &[0, 0xFF, 0x2F, 0], cut, bad])).unwrap();
    let names: Vec<&str> = file.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Duo 1", "Duo 2", "", ""]);
    let lengths: Vec<Vec<f64>> = file
        .tracks
        .iter()
        .map(|t| t.notes.iter().map(|n| n.end - n.start).collect())
        .collect();
    assert_eq!(lengths[..2], [vec![480.0, 480.0], vec![960.0]]);
    assert_eq!(file.tracks[0].controls, [(0.0, Control::Pan(30))]);
    assert_eq!(file.tracks[0].program, Some(40));
    let info = file.info();
    assert!(info[3].starts_with("2\t0\t\t"), "{info:?}");
}

/// Lengths that no one note has are tied, in triplets and compound meters too.
#[test]
fn odd_lengths() {
    // Five sixths of a beat, and a sixth, in triplets of eighths
    let both = written(&transcribe(&midi(&[(0, 80, 62), (80, 400, 60)], &[]), 16));
    assert!(both.starts_with("[6 62:6 60:4( 60:6 "), "{both}");
    // 6/8: a note of five eighths, and one from the second to the fifth
    let meter = [(0, 6, 3)];
    let five = written(&transcribe(
        &midi(&[(0, 1200, 60), (1200, 240, 62)], &meter),
        16,
    ));
    assert!(five.starts_with("60:4.( 60:4 62:5"), "{five}");
    let middle = written(&transcribe(&midi(&[(240, 960, 60)], &meter), 16));
    assert_eq!(middle.matches("60:").count(), 2, "{middle}");
    let short = written(&transcribe(
        &midi(&[(0, 600, 60), (600, 840, 62)], &meter),
        16,
    ));
    assert!(short.matches("60:").count() == 2, "{short}");
}
