//! Tablature, from notes to files.

use super::clipboard_tests::faults;
use super::editor::Editor;
use super::record_tests::four_notes;
use super::tab::{make_tab, set_changes, set_string};
use super::NoteRef;
use crate::basic_types::Link;
use crate::draw::draw_high_level::render_score;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::render::{CommandRenderer, MusicGlyph, RenderCommand};
use crate::tablature::{tab_staves, Asked, Tuning};

const GUITAR: &str = "TAB E2 A2 D3 G3 B3 E4";

fn tab(score: &InterpretedScore, tuning: &str) -> InterpretedScore {
    make_tab(score, 1, &Tuning::parse(tuning).unwrap()).unwrap()
}

fn syncs(score: &InterpretedScore) -> Vec<Link> {
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    syncs.map(|o| o.index).collect()
}

fn drawn(score: &InterpretedScore) -> Vec<RenderCommand> {
    let mut r = CommandRenderer::new();
    render_score(score, &mut r);
    r.commands().to_vec()
}

fn texts(score: &InterpretedScore) -> Vec<(f32, String)> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::TextString { y, text, font, .. } if font.name == "Helvetica" => {
            Some((y, text))
        }
        _ => None,
    });
    let is_fret = |t: &(f32, String)| t.1 == "?" || t.1.parse::<u8>().is_ok();
    all.filter(is_fret).collect()
}

fn frets(score: &InterpretedScore) -> Vec<String> {
    texts(score).into_iter().map(|t| t.1).collect()
}

fn glyphs(score: &InterpretedScore) -> Vec<u32> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::MusicChar {
            glyph: MusicGlyph::Smufl(g),
            ..
        } => Some(g),
        _ => None,
    });
    all.collect()
}

#[test]
fn notes_become_frets() {
    let e = four_notes();
    // C5, D5, E5 and F5 are high on the first string.
    let score = tab(e.score(), GUITAR);
    assert_eq!(frets(&score), ["8", "10", "12", "13"]);
    assert!(faults(&score).is_empty());
    let glyphs = glyphs(&score);
    assert!(glyphs.contains(&0xE06D));
    // Neither clefs nor heads of other staves, nor the tuning
    assert!(!glyphs.iter().any(|g| [0xE050, 0xE0A4].contains(g)));
    let is_tuning = |c: &RenderCommand| matches!(c, RenderCommand::TextString { text, .. } if text.starts_with("TAB"));
    assert!(!drawn(&score).iter().any(is_tuning));

    // Another tuning takes the place of the first.
    let bass = tab(&score, "TAB E1 A1 D2 G2");
    assert_eq!(tab_staves(&bass).len(), 1);
    assert_eq!(frets(&bass), ["?"; 4]);
    let capo = tab(&score, &format!("{GUITAR} capo 3"));
    assert_eq!(frets(&capo), ["5", "7", "9", "10"]);
    assert!(make_tab(&score, 9, &Tuning::parse(GUITAR).unwrap()).is_err());
}

/// All strings that a note can say, and tunings, are the same in a file that was saved.
#[test]
fn files_keep_strings_and_tunings() {
    let e = four_notes();
    let steel = "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 C4 C4 C4 C4 C4 capo 1";
    for from in [0, 4, 8, 12, 16, 124] {
        let mut score = tab(e.score(), steel);
        let syncs: Vec<_> = syncs(&score);
        for (sync, string) in syncs.into_iter().zip(from..from + 4) {
            set_string(&mut score, NoteRef { sync, index: 0 }, string).unwrap();
        }
        let strings = |s: &InterpretedScore| -> Vec<u8> {
            let syncs = s.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
            let notes = syncs.flat_map(|o| &s.notes[&o.header.first_sub_obj]);
            notes.map(|n| Asked::of(s, n).string).collect()
        };
        let again = super::cross_beam_tests::saved(&score);
        assert_eq!(strings(&again), [from, from + 1, from + 2, from + 3]);
        assert_eq!(tab_staves(&again), tab_staves(&score));
        assert_eq!(frets(&again), frets(&score));
    }
}

/// The string that a note asks for decides its line.
#[test]
fn notes_go_on_their_strings() {
    let mut score = tab(four_notes().score(), GUITAR);
    let before = texts(&score);
    for sync in syncs(&score) {
        set_string(&mut score, NoteRef { sync, index: 0 }, 2).unwrap();
    }
    let after = texts(&score);
    let frets: Vec<_> = after.iter().map(|t| t.1.as_str()).collect();
    assert_eq!(frets, ["13", "15", "17", "18"]);
    assert!(before.iter().zip(&after).all(|(b, a)| a.0 > b.0));
}

/// Tablature below notation leaves that as it was.
#[test]
fn notation_beside_it_stays() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let score = Editor::open_musicxml(xml).unwrap().0.score().clone();
    let staves = crate::draw::helpers::count_staves(&score) as i8;
    let sizes = |s: &InterpretedScore| -> Vec<f32> {
        let all = drawn(s).into_iter().filter_map(|c| match c {
            RenderCommand::SetMusicSize(size) => Some(size),
            _ => None,
        });
        all.collect()
    };
    let new = make_tab(&score, staves, &Tuning::parse(GUITAR).unwrap()).unwrap();
    let usual = sizes(&score)[0];
    assert!(sizes(&new).iter().all(|s| *s == usual));
    assert!(faults(&new).is_empty());
    let expected = [
        &["3", "0", "1", "0"][..],
        &["3", "2", "0", "1", "0"],
        &["0", "2", "2", "1"],
        &["0", "2", "2", "1", "0"],
        &["0", "2", "2", "1", "0", "0"],
        // The second A is tied to the first.
        &["5", "11", "10", "12"],
    ];
    assert_eq!(frets(&new), expected.concat());
}
/// What is below a staff moves as far as that grows.
#[test]
fn staves_below_make_room() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let score = Editor::open_musicxml(xml).unwrap().0.score().clone();
    let staves = |s: &InterpretedScore| -> Vec<(i32, i32)> {
        let first = s.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
        let mut staves = s.staffs[&first.unwrap().header.first_sub_obj].clone();
        staves.sort_by_key(|s| s.staffn);
        let all = staves.iter();
        all.map(|s| (s.staff_top as i32, s.staff_height as i32))
            .collect()
    };
    let old = staves(&score);
    let new = make_tab(&score, 1, &Tuning::parse(GUITAR).unwrap()).unwrap();
    let new = staves(&new);
    assert!(new[0].1 > old[0].1);
    let below = |s: &[(i32, i32)]| s[1].0 - s[0].0 - s[0].1;
    assert_eq!(below(&new), below(&old));
    assert_eq!(new[1].1, old[1].1);
}

fn stems(score: &InterpretedScore) -> Vec<(f32, f32)> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::NoteStem {
            y_top, y_bottom, ..
        } => Some((y_top, y_bottom)),
        _ => None,
    });
    all.collect()
}

/// Stems are where the tuning says, and none without it saying so.
#[test]
fn rhythm_is_above_or_below() {
    let e = four_notes();
    let score = tab(e.score(), GUITAR);
    assert!(stems(&score).is_empty());
    let first = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
    let staff = &score.staffs[&first.unwrap().header.first_sub_obj][0];
    let height = staff.staff_height as f32 / 16.0;
    let below = stems(&tab(e.score(), &format!("{GUITAR} rhythm below")));
    let above = stems(&tab(e.score(), &format!("{GUITAR} rhythm above")));
    assert_eq!((below.len(), above.len()), (4, 4));
    for (b, a) in below.iter().zip(&above) {
        // On both sides of the staff, and as far from it
        assert!(b.0 - a.1 > height);
        assert!((b.1 - b.0 - (a.1 - a.0)).abs() < 0.01);
    }
}

/// Pedals change frets, are written after them, and are saved.
#[test]
fn pedals_are_written_and_saved() {
    let e = four_notes();
    let mut score = tab(e.score(), &format!("{GUITAR} A=1+2 B=1-1 capo 1"));
    let all = syncs(&score);
    let at = |i: usize| NoteRef {
        sync: all[i],
        index: 0,
    };
    for i in 0..4 {
        set_string(&mut score, at(i), 1).unwrap();
    }
    assert_eq!(frets(&score), ["7", "9", "11", "12"]);
    set_changes(&mut score, at(1), &[1]).unwrap();
    set_changes(&mut score, at(2), &[1, 2]).unwrap();
    set_changes(&mut score, at(3), &[2]).unwrap();
    let shown = |s: &InterpretedScore| -> Vec<String> {
        let all = drawn(s).into_iter().filter_map(|c| match c {
            RenderCommand::TextString { text, font, .. } if font.name == "Helvetica" => Some(text),
            _ => None,
        });
        all.collect()
    };
    assert_eq!(shown(&score), ["7", "7A", "10AB", "13B"]);
    let again = super::cross_beam_tests::saved(&score);
    assert_eq!(shown(&again), shown(&score));
    assert!(faults(&again).is_empty());
    // And taken off again, with nothing left
    for i in 0..4 {
        set_changes(&mut score, at(i), &[]).unwrap();
        set_string(&mut score, at(i), 0).unwrap();
    }
    assert_eq!(shown(&score), ["7", "9", "11", "12"]);
    assert!(score.modnrs.is_empty());
}
