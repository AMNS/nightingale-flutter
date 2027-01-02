//! Scores that are printed as PDF, and read again from that

use nightingale_core::edit::editor::Editor;
use nightingale_core::omr;
use std::collections::BTreeMap;

type Notes = BTreeMap<(usize, usize, i32, i32), i32>;

/// How many notes there are at each place: part, measure, when it begins, and pitch, with how long it is
fn notes(e: &Editor) -> Notes {
    let xml = e.to_musicxml("");
    let mut found = Notes::new();
    let (mut part, mut measure, mut now, mut last) = (0, 0, 0, 0);
    let (mut divisions, mut rest, mut chord, mut grace) = (1, false, false, false);
    let (mut letter, mut alter, mut octave, mut length) = (0, 0, 0, 0);
    let value = |line: &str| {
        let from = line.find('>').map_or(0, |i| i + 1);
        line[from..].split('<').next().unwrap_or("").to_string()
    };
    let (mut moves, mut in_part) = (0, false);
    for line in xml.lines().map(str::trim) {
        let number = || value(line).parse::<i32>().unwrap_or(0);
        match line
            .trim_start_matches('<')
            .split([' ', '>', '/'])
            .next()
            .unwrap_or("")
        {
            "part" => {
                part += 1;
                measure = 0;
                in_part = true;
            }
            "measure" if in_part => {
                measure += 1;
                now = 0;
            }
            "divisions" => divisions = number(),
            "note" => (rest, chord, grace, alter, length) = (false, false, false, 0, 0),
            "rest" => rest = true,
            "chord" => chord = true,
            "grace" | "cue" => grace = true,
            "step" => letter = "C D EF G A B".find(&value(line)).unwrap_or(0) as i32,
            "alter" => alter = number(),
            "octave" => octave = number(),
            "duration" => length = number() * 480 / divisions,
            "backup" => moves = -1,
            "forward" => moves = 1,
            _ => {}
        }
        if line == "</backup>" || line == "</forward>" {
            now += moves * length;
        }
        if line == "</note>" && !grace {
            if !chord {
                last = now;
                now += length;
            }
            if !rest {
                found.insert((part, measure, last, octave * 12 + letter + alter), length);
            }
        }
    }
    found
}

/// Print a score as PDF, read that, and say what part of its notes came back at the right time and with the right
/// pitch, and how long they should be.
fn again(file: &str) -> (f32, f32) {
    let data = std::fs::read(file).unwrap();
    let before = match file.ends_with(".nl") {
        true => Editor::open_notelist(&data).unwrap(),
        false => Editor::open(&data).unwrap(),
    };
    let font = std::fs::read("assets/fonts/Briard.ttf").unwrap();
    let scanned = omr::read(&before.to_pdf(vec![font])).unwrap();
    let (after, message) = Editor::open_scan(&scanned).unwrap();
    assert!(message.contains("Compare"), "{message}");
    let (wanted, read) = (notes(&before), notes(&after));
    let right = wanted.keys().filter(|k| read.contains_key(k)).count() as f32;
    let long = wanted
        .iter()
        .filter(|(k, l)| read.get(k) == Some(l))
        .count() as f32;
    let all = wanted.len().max(read.len()) as f32;
    eprintln!(
        "{file}: {} notes, {} read, {right} right, {long} as long",
        wanted.len(),
        read.len()
    );
    (right / all, long / all)
}

#[test]
fn a_printed_duet_comes_back() {
    let (right, long) = again("tests/fixtures/byrd_lento_duet.ngl");
    assert!(right > 0.95 && long > 0.9, "{right} {long}");
}

#[test]
fn what_cant_be_read_is_an_error() {
    for data in [
        &b""[..],
        b"N105",
        b"%PDF-1.4 damaged",
        b"\x89PNG damaged",
        b"\xff\xd8 damaged",
    ] {
        assert!(omr::read(data).is_err());
    }
    // A page without music
    let blank = nightingale_core::render::PdfRenderer::new(612.0, 792.0);
    use nightingale_core::render::MusicRenderer;
    let mut blank = blank;
    blank.begin_page(1);
    blank.end_page();
    assert!(omr::read(&blank.finish()).unwrap_err().contains("no music"));
}
