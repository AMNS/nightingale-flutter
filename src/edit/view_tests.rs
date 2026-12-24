//! The View menu's commands.

use super::editor::commands::code;
use super::editor::Editor;
use super::notes::part_and_voice;
use crate::draw::draw_high_level::render_view;
use crate::draw::view::{duration_problem, ColorVoices};
use crate::ngl::interpret::ObjData;
use crate::render::{Color, CommandRenderer, RenderCommand};

/// The sample scores, opened.
pub(super) fn editors() -> Vec<(String, Editor)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let files = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    let mut files: Vec<_> = files
        .filter(|p| p.extension().is_some_and(|e| e == "ngl"))
        .collect();
    files.sort();
    let open = |p: std::path::PathBuf| {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        (name, Editor::open(&std::fs::read(&p).unwrap()).unwrap())
    };
    files.into_iter().map(open).collect()
}

pub(super) fn drawing(e: &Editor) -> Vec<RenderCommand> {
    let mut r = CommandRenderer::new();
    render_view(e.score(), &e.view(), &mut r);
    r.commands().to_vec()
}

const TOGGLES: [i32; 6] = [
    code::DURATION_PROBLEMS,
    code::SYNC_LINES,
    code::INVISIBLES,
    code::SYSTEM_BOXES,
    code::COLOR_VOICES,
    code::PIANOROLL,
];

/// Each can be turned on and off again, which leaves the drawing as it was and nothing to
/// undo, and what OG saves of it is there when the file is opened again.
#[test]
fn view_commands_come_and_go() {
    let mut changed = [0; TOGGLES.len()];
    for (name, mut e) in editors() {
        for (i, code) in TOGGLES.into_iter().enumerate() {
            let before = drawing(&e);
            let was_on = e.checked().contains(&code);
            e.command(code, false).unwrap();
            assert_ne!(e.checked().contains(&code), was_on, "{name} {code}");
            changed[i] += (drawing(&e) != before) as i32;
            let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
            assert_eq!(
                again.view().color_voices != ColorVoices::None,
                e.view().color_voices != ColorVoices::None,
                "{name}"
            );
            assert_eq!(again.view().invisibles, e.view().invisibles, "{name}");
            assert_eq!(
                again.view().duration_problems,
                e.view().duration_problems,
                "{name}"
            );
            e.command(code, false).unwrap();
            if code != code::COLOR_VOICES {
                assert!(drawing(&e) == before, "{name} {code}");
            }
        }
        assert!(!e.can_undo() && !e.is_changed(), "{name}");
    }
    assert!(changed.iter().all(|&n| n > 5), "{changed:?}");
}

/// Looking at a voice dims all others and keeps the selection to it, and notes go into it.
#[test]
fn looking_at_a_voice() {
    let (_, mut e) = editors().into_iter().find(|(n, _)| n == "tc_02").unwrap();
    let form = e.form(code::LOOK_AT).unwrap();
    assert_eq!(form.answers(), ["1"]);
    e.submit(code::LOOK_AT, &["2".into()]).unwrap();
    let voice = e.view().look_voice.unwrap();
    let (part, number) = part_and_voice(e.score(), voice).unwrap();
    assert_eq!(number, 2);
    assert!(e.score().part_infos[part].first_staff >= 1);
    let dimmed = drawing(&e)
        .iter()
        .any(|c| matches!(c, RenderCommand::SetColor(c) if *c != Color::BLACK));
    assert!(dimmed);
    e.select_all();
    assert!(e.selected_voices().iter().all(|&v| v == voice));
    e.command(code::ALL_VOICES, false).unwrap();
    assert_eq!(e.view().look_voice, None);
}

/// Few measures of finished scores are too long or too short.
#[test]
fn measures_with_wrong_durations() {
    let (mut bad, mut total) = (0, 0);
    for (_, e) in editors() {
        let score = e.score();
        let measures = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)));
        for m in measures {
            total += 1;
            bad += duration_problem(score, m.index).is_some() as usize;
        }
    }
    assert!(bad > 0 && bad * 20 < total, "{bad} of {total}");
}
