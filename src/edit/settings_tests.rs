//! Commands that change settings of a whole score, on the sample scores.

use super::editor::commands::code;
use super::editor::Editor;
use super::settings::{left_ends, measure_numbers, page_numbers, OnPages};
use super::view_tests::{drawing, editors, some_editors};
use crate::render::RenderCommand;

const SETTINGS: [i32; 6] = [
    code::SCORE_INFO,
    code::LEFT_END,
    code::TEXT_STYLE,
    code::MEASURE_NUMBERS,
    code::PAGE_NUMBERS,
    code::PART_MIDI,
];

fn texts(e: &Editor) -> Vec<String> {
    let texts = drawing(e).into_iter().filter_map(|c| match c {
        RenderCommand::TextString { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

fn answers(e: &Editor, code: i32) -> Vec<String> {
    e.form(code).unwrap().answers()
}

fn reopened(e: &Editor) -> Editor {
    Editor::open(&e.to_bytes().unwrap()).unwrap()
}

/// OK without changing anything changes nothing.
#[test]
fn ok_changes_nothing() {
    for (name, mut e) in some_editors() {
        let before = drawing(&e);
        for code in SETTINGS {
            let same = answers(&e, code);
            e.submit(code, &same)
                .unwrap_or_else(|p| panic!("{name} {code}: {p:?}"));
            assert!(drawing(&e) == before, "{name} {code}");
            assert_eq!(answers(&e, code), same, "{name} {code}");
        }
        assert!(drawing(&reopened(&e)) == before, "{name}");
    }
}

#[test]
fn measure_and_page_numbers() {
    for (name, mut e) in editors() {
        // Number every measure, from 101 on.
        let new = ["1", "1", "101", "0", "0", "6", "1", "0", "0"].map(String::from);
        e.submit(code::MEASURE_NUMBERS, &new).unwrap();
        assert!(texts(&e).contains(&"101".to_string()), "{name}");
        let mut new = answers(&e, code::PAGE_NUMBERS);
        new[0] = "2".into();
        new[1] = "7".into();
        *new.last_mut().unwrap() = "p. %".into();
        new[9] = "1".into();
        e.submit(code::PAGE_NUMBERS, &new).unwrap();
        assert!(
            texts(&e).contains(&"p. 7".to_string()),
            "{name} {:?} {:?}",
            page_numbers(e.score()),
            texts(&e)
        );
        let again = reopened(&e);
        assert_eq!(measure_numbers(again.score()).first, 101, "{name}");
        assert_eq!(
            page_numbers(again.score()),
            page_numbers(e.score()),
            "{name}"
        );
        assert_eq!(page_numbers(again.score()).show, OnPages::All, "{name}");
        assert!(drawing(&again) == drawing(&e), "{name}");
        assert!(e.undo().is_some() && e.undo().is_some());
    }
}

#[test]
fn indents_move_the_left_end_only() {
    for (name, mut e) in editors() {
        let systems = |e: &Editor| -> Vec<(i16, i16)> {
            let score = e.score();
            let rects = score.walk().filter_map(|o| match &o.data {
                crate::ngl::interpret::ObjData::System(s) => {
                    Some((s.system_rect.left, s.system_rect.right))
                }
                _ => None,
            });
            rects.collect()
        };
        let before = systems(&e);
        let (first, others) = left_ends(e.score());
        let new = ["1", "1.5", "2", "0.25"].map(String::from);
        if e.submit(code::LEFT_END, &new).is_err() {
            assert!(name.starts_with("tc_"), "{name}");
            continue;
        }
        let after = systems(&e);
        for (i, (old, new)) in before.iter().zip(&after).enumerate() {
            let by = match i {
                0 => 108 * 16 - first.indent,
                _ => 18 * 16 - others.indent,
            };
            assert_eq!(*new, (old.0 + by, old.1), "{name} {i}");
        }
        assert_eq!(
            left_ends(reopened(&e).score()),
            left_ends(e.score()),
            "{name}"
        );
        let bad = ["1", "-1", "2", "0.25"].map(String::from);
        assert!(e.submit(code::LEFT_END, &bad).is_err());
    }
}

#[test]
fn styles_parts_and_comments() {
    for (name, mut e) in some_editors() {
        // The first style, then the font to 30 points and bold
        e.submit(code::TEXT_STYLES, &["10".into()]).unwrap();
        assert_eq!(e.take_next(), Some(code::TEXT_STYLE));
        let mut new = answers(&e, code::TEXT_STYLE);
        (new[1], new[2], new[4]) = ("0".into(), "30".into(), "1".into());
        e.submit(code::TEXT_STYLE, &new).unwrap();
        let mut midi = answers(&e, code::PART_MIDI);
        midi[1] = "42".into();
        e.submit(code::PART_MIDI, &midi).unwrap();
        e.submit(code::SCORE_INFO, &["Caf\u{e9}".into()]).unwrap();

        let mut again = reopened(&e);
        again.submit(code::TEXT_STYLES, &["10".into()]).unwrap();
        // The relative size that is not used isn't saved.
        new[3] = answers(&again, code::TEXT_STYLE)[3].clone();
        assert_eq!(answers(&again, code::TEXT_STYLE), new, "{name}");
        assert_eq!(answers(&again, code::PART_MIDI), midi, "{name}");
        assert_eq!(answers(&again, code::SCORE_INFO), ["Caf\u{e9}"], "{name}");
    }
}

/// The spacing tables are those that OG put into its files.
#[test]
fn spacing_tables() {
    let mut used = std::collections::BTreeMap::new();
    for (name, e) in super::view_tests::editors() {
        let Some((_, h)) = super::settings::read_headers(e.score()) else {
            continue;
        };
        *used.entry(h.space_table).or_insert(0) += 1;
        let map = crate::respace::space_table(h.space_table);
        assert_eq!(map[..], h.space_map[..9], "{name}: {}", h.space_table);
    }
    assert!(used.len() > 1, "{used:?}");
}
