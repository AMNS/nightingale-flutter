//! Notelists opened as scores to edit.

use super::clipboard_tests::faults;
use super::editor::{Editor, PlayWhat};
use super::pitches_tests::disagreeing;
use super::sign_tests::contradictions;
use crate::draw::draw_high_level::render_score;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::render::CommandRenderer;
use crate::test_scores::least;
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

fn killing_me() -> Editor {
    let mut all = examples().into_iter();
    let (_, bytes) = all.find(|(n, _)| n.starts_with("KillingMe")).unwrap();
    Editor::open_notelist(&bytes).unwrap()
}

#[test]
fn a_muted_part_is_not_played() {
    let mut editor = killing_me();
    let all = editor.perform(PlayWhat::Entire).notes.len();
    // Nothing is selected, so it is the first.
    let (part, name) = editor.part_to_mute();
    assert_eq!((part, name.as_str()), (1, "Unnamed"));
    editor.muted = Some(1);
    let piano = editor.perform(PlayWhat::Entire).notes.len();
    editor.muted = Some(2);
    let voice = editor.perform(PlayWhat::Entire).notes.len();
    assert!(piano > 0 && voice > 0);
    assert_eq!(piano + voice, all);
}

#[test]
fn half_the_speed_takes_twice_as_long() {
    let editor = killing_me();
    let marked = editor.perform(PlayWhat::Entire);
    let slow = marked.clone().at_speed(50);
    for (a, b) in marked.notes.iter().zip(&slow.notes) {
        assert_eq!((a.start * 2.0, a.end * 2.0), (b.start, b.end));
    }
    assert_eq!(marked.clone().at_speed(100), marked);
}

#[test]
fn transposed_score_changes_what_is_heard_and_is_saved() {
    use super::editor::commands::code::TRANSPOSED_SCORE;
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut heard = 0;
    for file in std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()) {
        let Some(mut editor) = std::fs::read(&file)
            .ok()
            .and_then(|b| Editor::open(&b).ok())
        else {
            continue;
        };
        let transposing = editor
            .score()
            .part_infos
            .iter()
            .skip(1)
            .any(|p| p.transpose != 0);
        let was = editor.checked().contains(&TRANSPOSED_SCORE);
        let before = editor.perform(PlayWhat::Entire).notes;
        assert!(editor.command(TRANSPOSED_SCORE, false).is_ok());
        assert_ne!(editor.checked().contains(&TRANSPOSED_SCORE), was);
        assert!(editor.is_changed());
        let after = editor.perform(PlayWhat::Entire).notes;
        if !transposing {
            assert_eq!(before, after);
        }
        heard += (before != after) as usize;
        // Older files have another header, which isn't kept.
        let header = editor.score().score_header_raw.as_ref();
        if header.is_none_or(|h| h.len() != 2148) {
            continue;
        }
        let again = Editor::open(&editor.to_bytes().unwrap()).unwrap();
        assert_ne!(again.checked().contains(&TRANSPOSED_SCORE), was, "{file:?}");
    }
    assert!(heard > 0);
}

#[test]
fn a_new_score_has_two_staves_and_takes_notes() {
    let editor = Editor::new_score().unwrap();
    let score = editor.score();
    assert!(!editor.is_changed());
    assert_eq!(faults(score), Vec::<String>::new());
    assert_eq!(score.part_infos.len(), 2);
    let measures = score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Measure(_)));
    assert_eq!(measures.count(), 1);
    assert!(Editor::open(&editor.to_bytes().unwrap()).is_ok());
}

/// Notelists of all of a score say what is in it: opened, they have the same notes.
#[test]
fn saved_notelists_have_the_same_notes() {
    use super::view_tests::some_editors;
    let music = |s: &InterpretedScore| {
        let mut all = Vec::new();
        for o in s.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
            let notes = s.get_notes(o.header.first_sub_obj);
            let mut here: Vec<_> = notes
                .iter()
                .map(|n| {
                    let num = if n.rest { 0 } else { n.note_num };
                    (n.header.staffn, num, n.header.sub_type, n.ndots, n.rest)
                })
                .collect();
            here.sort();
            all.extend(here);
        }
        all
    };
    let (mut same, mut not) = (0, Vec::new());
    for (name, mut e) in some_editors() {
        e.select_all();
        let bytes = e.to_notelist(&name).unwrap();
        match Editor::open_notelist(&bytes) {
            Ok(new) if music(new.score()) == music(e.score()) => same += 1,
            Ok(new) => {
                let (a, b) = (music(e.score()), music(new.score()));
                let at = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
                not.push(format!(
                    "{name} {} {} {at} {:?} {:?}",
                    a.len(),
                    b.len(),
                    a.get(at),
                    b.get(at)
                ));
            }
            Err(p) => not.push(format!("{name}: {p}")),
        }
    }
    assert!(not.is_empty(), "{not:#?}");
    assert!(same > least(50), "{same}");
}
