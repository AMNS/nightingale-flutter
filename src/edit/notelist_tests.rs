//! Notelists opened as scores to edit.

use super::clipboard_tests::faults;
use super::editor::{Editor, PlayWhat};
use super::pitches_tests::disagreeing;
use super::sign_tests::contradictions;
use crate::draw::draw_high_level::render_score;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::render::CommandRenderer;
use std::path::PathBuf;

fn examples() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/notelist_examples");
    let files = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    let mut files: Vec<PathBuf> = files
        .filter(|p| p.extension().is_some_and(|e| e == "nl"))
        .collect();
    files.sort();
    let read = |p: PathBuf| {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        (name, std::fs::read(&p).unwrap())
    };
    files.into_iter().map(read).collect()
}

fn drawing(score: &InterpretedScore) -> Vec<String> {
    let mut r = CommandRenderer::new();
    render_score(score, &mut r);
    r.commands().iter().map(|c| format!("{c:?}")).collect()
}

#[test]
fn notelists_open_as_sound_scores_that_play_and_save() {
    let examples = examples();
    assert!(examples.len() > 35);
    for (name, bytes) in examples {
        let editor = Editor::open_notelist(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!editor.is_changed(), "{name}");
        assert_eq!(faults(editor.score()), Vec::<String>::new(), "{name}");
        assert_eq!(
            contradictions(editor.score()),
            Vec::<String>::new(),
            "{name}"
        );
        // Three have notes whose accidentals don't go with their numbers.
        assert!(disagreeing(editor.score()) <= 2, "{name}");

        // Saved and opened again, it looks the same.
        let saved = editor.to_bytes().unwrap();
        let again = Editor::open(&saved).unwrap();
        assert!(drawing(editor.score()) == drawing(again.score()), "{name}");

        assert!(!editor.perform(PlayWhat::Entire).notes.is_empty(), "{name}");
    }
}

#[test]
fn systems_of_a_notelist_are_full_and_on_the_page() {
    for (name, bytes) in examples() {
        let editor = Editor::open_notelist(&bytes).unwrap();
        let score = editor.score();
        let mut bottom = 0;
        for obj in score.walk() {
            match &obj.data {
                ObjData::Page(_) => bottom = 0,
                ObjData::System(s) => {
                    let rect = s.system_rect;
                    assert!(
                        rect.top >= bottom && rect.bottom > rect.top,
                        "{name}: {rect:?}"
                    );
                    assert!(rect.bottom <= 792 * 16, "{name}: {rect:?}");
                    bottom = rect.bottom;
                }
                _ => {}
            }
        }
    }
}

#[test]
fn voices_of_each_part_have_their_own_numbers() {
    let (_, bytes) = examples()
        .into_iter()
        .find(|(n, _)| n.starts_with("Webern"))
        .unwrap();
    let editor = Editor::open_notelist(&bytes).unwrap();
    let score = editor.score();
    assert_eq!(
        score.part_infos.len(),
        5,
        "four parts and the one that isn't"
    );
    for note in score.notes.values().flatten().filter(|n| n.voice <= 4) {
        assert_eq!(note.voice, note.header.staffn);
    }
}
