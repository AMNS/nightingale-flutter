//! Example scores with tablature: made from the MusicXML files in `tests/tab_examples`, whose
//! notes are on staves of notation, and compared with what they were when somebody last looked.
//!
//! The `.ngl` files there are what comes out, to open in the app. After a change that is meant:
//!
//! ```sh
//! REGENERATE_REFS=1 INSTA_UPDATE=always cargo test --test tablature
//! ```
//!
//! PDFs go to `test-output/tab`.

use nightingale_core::draw::render_score;
use nightingale_core::edit::editor::Editor;
use nightingale_core::edit::{tab, NoteRef};
use nightingale_core::ngl::interpret::{InterpretedScore, ObjData};
use nightingale_core::ngl::NglWriter;
use nightingale_core::render::{CommandRenderer, MusicGlyph, PdfRenderer, RenderCommand};
use nightingale_core::tablature::{tuning_on, Tuning};
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// File, staff and tuning
const EXAMPLES: [(&str, i8, &str); 7] = [
    ("rhythm", 1, "TAB E2 A2 D3 G3 B3 E4 rhythm below"),
    ("two_voices", 1, "TAB E2 A2 D3 G3 B3 E4 rhythm below"),
    ("bass", 1, "TAB E1 A1 D2 G2 rhythm below"),
    ("banjo", 1, "TAB G4 D3 G3 B3 D4 rhythm above"),
    (
        "pedal_steel",
        2,
        "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 A=5+2,10+2 B=3+1,6+1 E=4-1,8-1",
    ),
    ("ornaments", 2, "TAB E2 A2 D3 G3 B3 E4"),
    ("lute", 1, "TAB C2 D2 F2 G2 C3 F3 A3 D4 G4 rhythm above"),
];

fn file(name: &str, kind: &str) -> PathBuf {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tab_examples/");
    format!("{dir}{name}.{kind}").into()
}

fn syncs(score: &InterpretedScore) -> Vec<u16> {
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    syncs.map(|o| o.index).collect()
}

fn example(name: &str) -> InterpretedScore {
    let (_, staffn, tuning) = EXAMPLES.iter().find(|e| e.0 == name).unwrap();
    let xml = std::fs::read(file(name, "musicxml")).unwrap();
    let score = Editor::open_musicxml(&xml).unwrap().0;
    let mut score = tab::make_tab(score.score(), *staffn, &Tuning::parse(tuning).unwrap()).unwrap();
    if name == "pedal_steel" {
        // The usual grip, without pedals and with the first two, at frets 0 and 7
        let pedals = [&[][..], &[1, 2], &[], &[1, 2]];
        for (sync, down) in syncs(&score).into_iter().zip(pedals) {
            tab::hold(&mut score, sync, *staffn, down).unwrap();
            let key = score.get(sync).unwrap().header.first_sub_obj;
            let notes = score.notes[&key].iter().enumerate();
            let notes = notes.filter(|(_, n)| n.header.staffn == *staffn && !n.rest);
            let mut notes: Vec<_> = notes.map(|(i, n)| (n.note_num, i)).collect();
            notes.sort_unstable();
            for ((_, index), string) in notes.into_iter().zip([6, 5, 4]) {
                let at = NoteRef { sync, index };
                tab::set_string(&mut score, at, string).unwrap();
            }
        }
    }
    score
}

/// What is drawn of frets and rhythm, in words
fn description(score: &InterpretedScore) -> String {
    let mut r = CommandRenderer::new();
    render_score(score, &mut r);
    let mut out = String::new();
    for c in r.commands() {
        let _ = match c {
            RenderCommand::TextString { x, y, text, font } if font.name == "Helvetica" => {
                writeln!(out, "{text} at {x:.1}, {y:.1}")
            }
            RenderCommand::MusicChar {
                x,
                y,
                glyph: MusicGlyph::Smufl(g),
                ..
            } => writeln!(out, "U+{g:04X} at {x:.1}, {y:.1}"),
            RenderCommand::NoteStem {
                x, y_top, y_bottom, ..
            } => {
                writeln!(out, "stem at {x:.1}, {y_top:.1} to {y_bottom:.1}")
            }
            RenderCommand::Beam { x0, y0, x1, y1, .. } => {
                writeln!(out, "beam from {x0:.1}, {y0:.1} to {x1:.1}, {y1:.1}")
            }
            _ => Ok(()),
        };
    }
    out
}

/// The samples on the web site. Of three, the notes were compared with their sources.
#[test]
fn samples_can_be_played() {
    // As General MIDI counts, from 1. It has no lute.
    const NYLON: u8 = 25;
    const OVERDRIVEN: u8 = 30;
    let tunings = |score: &InterpretedScore| -> Vec<_> {
        let of = |s| tuning_on(score, s).map(|t| t.to_string());
        (1..=2).map(of).collect()
    };
    for (name, count, patch) in [
        ("carcassi_etude", 367, NYLON),
        ("milan_pavana", 204, NYLON),
        ("weiss_tombeau", 695, NYLON),
        ("spandex_sunrise", 127, OVERDRIVEN),
    ] {
        let path = format!(
            "{}/tests/tab_samples/{name}.ngl",
            env!("CARGO_MANIFEST_DIR")
        );
        let editor = Editor::open(&std::fs::read(path).unwrap()).unwrap();
        let score = editor.score();
        let mut parts = score.part_infos.iter().skip(1);
        assert!(parts.all(|p| p.patch_num == patch), "{name}");
        let mut all = 0;
        for o in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
            let notes = score.notes.get(&o.header.first_sub_obj);
            for (index, _) in notes
                .into_iter()
                .flatten()
                .enumerate()
                .filter(|n| !n.1.rest)
            {
                let at = NoteRef {
                    sync: o.index,
                    index,
                };
                let fret = tab::played(score, at).and_then(|p| p.1);
                assert!(fret.is_some(), "{name}: {at:?}");
                all += 1;
            }
        }
        assert_eq!(all, count, "{name}");
        let (again, lost) = Editor::open_musicxml(editor.to_musicxml(name).as_bytes()).unwrap();
        assert_eq!(lost, "", "{name}");
        assert_eq!(tunings(again.score()), tunings(score), "{name}");
    }
}

#[test]
fn examples_look_as_they_did() {
    let regenerate = std::env::var("REGENERATE_REFS").is_ok();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-output/tab");
    std::fs::create_dir_all(&out).unwrap();
    for (name, _, tuning) in EXAMPLES {
        let score = example(name);
        let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
        if regenerate {
            std::fs::write(file(name, "ngl"), &bytes).unwrap();
        }
        let now = description(&score);
        // Nothing is lost in the file.
        let saved = std::fs::read(file(name, "ngl")).unwrap();
        let saved = Editor::open(&saved).unwrap();
        assert_eq!(description(saved.score()), now, "{name}");
        assert!(
            !now.contains('?'),
            "{name}: all can be played with {tuning}"
        );
        insta::assert_snapshot!(format!("tab_{name}"), now);

        let mut pdf = PdfRenderer::new(612.0, 792.0);
        pdf.load_music_font_file(Path::new("assets/fonts/Bravura.otf"));
        render_score(&score, &mut pdf);
        std::fs::write(out.join(format!("{name}.pdf")), pdf.finish()).unwrap();
    }
}

/// The same music as `two_voices`, shown on tablature below it that has no notes itself
#[test]
fn tablature_follows_notation() {
    let xml = std::fs::read(file("two_voices", "musicxml")).unwrap();
    let score = Editor::open_musicxml(&xml).unwrap().0;
    let tuning = Tuning::parse("TAB E2 A2 D3 G3 B3 E4 rhythm below").unwrap();
    // With a slur, which shows on both
    let mut score = score.score().clone();
    let first = syncs(&score);
    let note = NoteRef {
        sync: first[0],
        index: 0,
    };
    nightingale_core::edit::slurs::add_slur(&mut score, note, first[1]).unwrap();
    let score = tab::add_tab(&score, 1, &tuning).unwrap();
    let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
    if std::env::var("REGENERATE_REFS").is_ok() {
        std::fs::write(file("follows", "ngl"), &bytes).unwrap();
    }
    let saved = Editor::open(&std::fs::read(file("follows", "ngl")).unwrap()).unwrap();
    assert_eq!(description(saved.score()), description(&score));
    insta::assert_snapshot!("tab_follows", description(&score));
    let mut pdf = PdfRenderer::new(612.0, 792.0);
    pdf.load_music_font_file(Path::new("assets/fonts/Bravura.otf"));
    render_score(&score, &mut pdf);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-output/tab");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("follows.pdf"), pdf.finish()).unwrap();
}

/// Grace notes have small frets, and no stems or beams.
#[test]
fn grace_notes_are_small() {
    let grace = std::fs::read("tests/fixtures/beamed_grace_notes.ngl").unwrap();
    let score = Editor::open(&grace).unwrap();
    let tuning = Tuning::parse("TAB E2 A2 D3 G3 B3 E4 B4 E5 rhythm below").unwrap();
    let new = tab::make_tab(score.score(), 1, &tuning).unwrap();
    let sizes = |score: &InterpretedScore| -> Vec<f32> {
        let mut r = CommandRenderer::new();
        render_score(score, &mut r);
        let all = r.commands().iter().filter_map(|c| match c {
            RenderCommand::TextString { font, .. } if font.name == "Helvetica" => Some(font.size),
            _ => None,
        });
        all.collect()
    };
    let on_staff = |notes: Option<&Vec<_>>| {
        let notes = notes.into_iter().flatten();
        notes
            .filter(|n: &&nightingale_core::obj_types::ANote| {
                n.header.staffn == 1 && !n.rest && n.header.visible
            })
            .count()
    };
    let mut expected = 0;
    for o in new.walk() {
        if matches!(o.data, ObjData::GrSync(_)) {
            expected += on_staff(new.grnotes.get(&o.header.first_sub_obj));
        }
    }
    let sizes = sizes(&new);
    let largest = sizes.iter().copied().fold(0.0, f32::max);
    let small = sizes.iter().filter(|s| (**s - 0.7 * largest).abs() < 0.01);
    assert!(expected > 0);
    assert_eq!(small.count(), expected);
}

/// Ornaments are in MusicXML files too, with how far they go, and on both kinds of staves.
#[test]
fn ornaments_come_back_from_musicxml() {
    let modifiers = |score: &InterpretedScore| -> Vec<Vec<(u8, i8)>> {
        let mut all = Vec::new();
        for sync in syncs(score) {
            for n in &score.notes[&score.get(sync).unwrap().header.first_sub_obj] {
                let mods = score.modnrs.get(&n.first_mod).into_iter().flatten();
                all.push(mods.map(|m| (m.mod_code, m.data)).collect());
            }
        }
        all
    };
    let xml = std::fs::read(file("ornaments", "musicxml")).unwrap();
    let first = Editor::open_musicxml(&xml).unwrap().0;
    let again = first.to_musicxml("Ornaments");
    let again = Editor::open_musicxml(again.as_bytes()).unwrap().0;
    let all = modifiers(first.score());
    assert_eq!(all.concat().len(), 2 * 15);
    assert_eq!(modifiers(again.score()), all);
}

/// All of them are valid, and come back as they were. The pedals of steel guitars don't, since
/// MusicXML has nothing for them.
#[test]
fn examples_come_back_from_musicxml() {
    // The strings and frets of each chord
    let places = |score: &InterpretedScore, staffn: i8| -> Vec<Vec<_>> {
        let score = &*nightingale_core::follow::shown(score);
        let tuning = tuning_on(score, staffn).unwrap();
        let chords = syncs(score).into_iter().map(|sync| {
            let all = &score.notes[&score.get(sync).unwrap().header.first_sub_obj];
            let here = all.iter().filter(|n| n.header.staffn == staffn && !n.rest);
            let places = here.map(|n| tuning.place_of(score, n, all));
            let mut places: Vec<_> = places.map(|p| p.map(|p| (p.string, p.fret))).collect();
            places.sort_unstable();
            places
        });
        chords.collect()
    };
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-output/tab");
    std::fs::create_dir_all(&out).unwrap();
    for (name, staffn, _) in EXAMPLES {
        let score = example(name);
        let mut editor = Editor::open(&NglWriter::new().write_to_bytes(&score).unwrap()).unwrap();
        let xml = editor.to_musicxml(name);
        std::fs::write(out.join(format!("{name}.musicxml")), &xml).unwrap();
        editor = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        if name != "pedal_steel" {
            let again = places(editor.score(), staffn);
            assert_eq!(again, places(&score, staffn), "{name}");
        }
    }
}

/// A full page of a real score: no room for a staff at the usual size, so tablature is added
/// after the staves are made smaller, and it is drawn, written and read again.
#[test]
fn tablature_on_a_full_page() {
    use nightingale_core::edit::master::Master;
    let bytes = std::fs::read("tests/fixtures/07_new_york_debutante.ngl").unwrap();
    let score = Editor::open(&bytes).unwrap();
    let tuning = Tuning::parse("TAB E2 A2 D3 G3 B3 E4 rhythm below").unwrap();
    // As it is, the page has no room
    let full = tab::add_tab(score.score(), 1, &tuning);
    assert!(full.is_err(), "the page is full at the usual size");
    // Smaller staves make room, and the new staff goes in after the first part
    // Sizes 2 to 5 are too big for the new staff; 6 is the first that is not.
    let mut smaller = None;
    for size in 2..=8 {
        let mut master = Master::of(score.score()).unwrap();
        master.set_staff_size(size, false);
        if let Ok(tabbed) = tab::add_tab(&master.score, 1, &tuning) {
            smaller = Some((master.score.clone(), tabbed));
            break;
        }
    }
    let (smaller, with_tab) = smaller.expect("some smaller size leaves room");
    let staves = |s: &InterpretedScore| s.part_infos.iter().map(|p| p.last_staff).max();
    assert!(staves(&with_tab) > staves(&smaller));
    assert_eq!(nightingale_core::tablature::tab_staves(&with_tab).len(), 1);
    // It draws, and is the same once written and read again
    let bytes = NglWriter::new().write_to_bytes(&with_tab).unwrap();
    let saved = Editor::open(&bytes).unwrap();
    assert_eq!(description(saved.score()), description(&with_tab));
    let xml = nightingale_core::musicxml::export::export_musicxml(&with_tab);
    assert!(xml.matches("<string>").count() > 0);
}
