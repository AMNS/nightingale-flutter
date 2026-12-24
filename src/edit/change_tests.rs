//! QuickChange, Get Info, Modifier Info, Flow In Text, Search and Extract Parts through the
//! editor, on the sample scores.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::Editor;
use super::form::Kind;
use super::select::Selected;
use super::view_tests::{drawing, editors, some_editors};
use super::{note_at, NoteRef};
use crate::ngl::interpret::ObjData;

fn reopened(e: &Editor) -> Editor {
    Editor::open(&e.to_bytes().unwrap()).unwrap()
}

fn notes(e: &Editor) -> Vec<NoteRef> {
    let score = e.score();
    let mut all = Vec::new();
    for o in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
        let n = score.get_notes(o.header.first_sub_obj).len();
        all.extend((0..n).map(|index| NoteRef {
            sync: o.index,
            index,
        }));
    }
    all
}

/// All that QuickChange offers with everything selected can be done, and is there again after
/// saving.
#[test]
fn quick_changes() {
    let mut done = std::collections::BTreeMap::<String, usize>::new();
    for (name, mut e) in some_editors() {
        let faulty = faults(e.score()).len();
        e.select_all();
        let form = e.form(code::QUICK_CHANGE).unwrap();
        let Kind::Menu(names) = &form.fields[0].kind else {
            panic!("{form:?}");
        };
        for (i, what) in names.iter().enumerate() {
            e.select_all();
            let before = drawing(&e);
            let menu = e.form(code::QUICK_CHANGE).unwrap();
            let Kind::Menu(now) = &menu.fields[0].kind else {
                panic!()
            };
            let at = now.iter().position(|n| n == what);
            let Some(at) = at else { continue };
            e.submit(code::QUICK_CHANGE, &[at.to_string()]).unwrap();
            assert_eq!(e.take_next(), Some(code::QUICK_VALUE), "{name} {i}");
            let form = e.form(code::QUICK_VALUE).unwrap();
            // Something other than what is there first
            let answers: Vec<String> = form
                .fields
                .iter()
                .filter_map(|f| match &f.kind {
                    Kind::Note => None,
                    Kind::Number { .. } => Some("9".into()),
                    _ => Some("1".into()),
                })
                .collect();
            let result = e.submit(code::QUICK_VALUE, &answers);
            if what.contains("voice") || what.contains("staff") {
                // Only without ties, beams and so on
                if result.is_ok() {
                    e.undo();
                }
                continue;
            }
            result.unwrap_or_else(|p| panic!("{name} {what}: {p:?}"));
            *done.entry(what.clone()).or_default() += (drawing(&e) != before) as usize;
            assert!(faults(e.score()).len() <= faulty, "{name} {what}");
            assert!(drawing(&reopened(&e)) == drawing(&e), "{name} {what}");
            e.undo();
        }
    }
    let silent = ["Note/Rest velocity", "Tuplet numerals"];
    for (what, n) in &done {
        assert!(*n > 0 || silent.contains(&&what[..]), "{what}: {done:?}");
    }
    assert!(done.len() > 20, "{done:?}");
}

/// OK in Get Info without changing anything changes nothing, and a number that is changed is
/// there again.
#[test]
fn info() {
    for (name, mut e) in some_editors() {
        e.select_all();
        let mut kinds = std::collections::HashSet::new();
        for s in e.selection_for_test() {
            let kind = match s {
                Selected::Note(n) => match note_at(e.score(), n) {
                    Ok(n) => 100 + n.rest as i8,
                    Err(_) => continue,
                },
                _ => e.score().get(s.link()).unwrap().header.obj_type,
            };
            if !kinds.insert(kind) {
                continue;
            }
            e.set_selected(vec![s]);
            for code in [code::GET_INFO, code::MODIFIER_INFO] {
                let Some(form) = e.form(code) else { continue };
                let before = drawing(&e);
                let same = form.answers();
                e.submit(code, &same).unwrap();
                assert!(drawing(&e) == before, "{name} {s:?}");
                let mut new = same.clone();
                new[0] = "3".into();
                e.submit(code, &new).unwrap();
                let now = e.form(code).unwrap().answers();
                let near = (now[0].parse::<f64>().unwrap() - 3.0).abs() < 0.05;
                assert!(near && now[1..] == new[1..], "{name} {s:?} {now:?}");
                assert!(drawing(&reopened(&e)) == drawing(&e), "{name} {s:?}");
                e.undo();
                e.undo();
                e.set_selected(vec![s]);
            }
        }
        assert!(kinds.len() > 2, "{name}");
    }
}

#[test]
fn words_under_notes() {
    for (name, mut e) in editors() {
        let first = notes(&e)[0];
        let voice = note_at(e.score(), first).unwrap().voice;
        let mut chosen = notes(&e);
        chosen.retain(|&n| note_at(e.score(), n).is_ok_and(|n| n.voice == voice));
        let free = |at: &&NoteRef| {
            let at = **at;
            let n = note_at(e.score(), at).unwrap();
            let key = e.score().get(at.sync).unwrap().header.first_sub_obj;
            let chord = e.score().get_notes(key);
            !n.rest && !chord.iter().any(|n| n.voice == voice && n.tied_l)
        };
        let mut syncs: Vec<_> = chosen.iter().filter(free).map(|n| n.sync).collect();
        syncs.dedup();
        if syncs.len() < 6 {
            continue;
        }
        let end = chosen.iter().position(|n| n.sync == syncs[5]).unwrap();
        e.set_selected(chosen[..=end].iter().map(|n| Selected::Note(*n)).collect());
        let mut answers = e.form(code::FLOW_IN).unwrap().answers();
        answers[2] = "hal-le-lu-jah we all sing".into();
        let faulty = faults(e.score()).len();
        let done = e.submit(code::FLOW_IN, &answers).unwrap();
        assert!(done.note.contains("sing"), "{name}: {}", done.note);
        let texts: Vec<&String> = e.score().graphic_strings.values().collect();
        for word in ["hal", "le", "lu", "jah", "we", "all"] {
            let hyphenated = format!("{word}-");
            assert!(
                texts.iter().any(|t| **t == word || **t == hyphenated),
                "{name} {word}"
            );
        }
        assert!(faults(e.score()).len() <= faulty, "{name}");
        assert!(drawing(&reopened(&e)) == drawing(&e), "{name}");
    }
}

#[test]
fn searching() {
    let mut found = 0;
    for (name, mut e) in some_editors() {
        let first = notes(&e)[0];
        let voice = note_at(e.score(), first).unwrap().voice;
        let all: Vec<_> = notes(&e)
            .into_iter()
            .filter(|&n| note_at(e.score(), n).is_ok_and(|n| n.voice == voice))
            .take(3)
            .collect();
        e.set_selected(all.iter().map(|n| Selected::Note(*n)).collect());
        // They can be one chord, or tied to one that isn't among them.
        let answers = e.form(code::SEARCH).unwrap().answers();
        if e.submit(code::SEARCH, &answers).is_err() {
            continue;
        }
        // Each one is after the one before, so it ends.
        for _ in 0..10_000 {
            let before = e.selection_for_test();
            let done = e.command(code::SEARCH_AGAIN, false).unwrap();
            if done.page.is_none() {
                assert!(done.note.contains("not found"), "{name}");
                break;
            }
            assert_ne!(e.selection_for_test(), before, "{name}");
            found += 1;
        }
    }
    assert!(found > 20, "{found}");
}

#[test]
fn searching_in_files() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut e =
        Editor::open(&std::fs::read(format!("{folder}/09_swiss_ann.ngl")).unwrap()).unwrap();
    let some = notes(&e).into_iter().take(30).map(Selected::Note).collect();
    e.set_selected(some);
    e.set_path(Some(format!("{folder}/09_swiss_ann.ngl").into()));
    let answers = e.form(code::SEARCH_FILES).unwrap().answers();
    assert_eq!(answers[10], folder);
    let done = e.submit(code::SEARCH_FILES, &answers).unwrap();
    assert!(done.note.contains("\n09_swiss_ann.ngl: "), "{}", done.note);
    let mut nowhere = answers.clone();
    nowhere[10] = "/no such folder".into();
    assert!(e.submit(code::SEARCH_FILES, &nowhere).is_err());
}

#[test]
fn midi_preferences() {
    let mut e = editors().swap_remove(0).1;
    let mut answers = e.form(815).unwrap().answers();
    e.submit(815, &answers).unwrap();
    assert!(!e.is_changed());
    answers[2] = "80".into();
    answers[3] = "1".into();
    answers[5] = "-12".into();
    e.submit(815, &answers).unwrap();
    let e = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(e.form(815).unwrap().answers(), answers);
}

#[test]
fn saving_parts() {
    let dir = std::env::temp_dir().join(format!("ngale-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let all = editors();
    let mut e = all
        .into_iter()
        .find(|(n, _)| n == "wedding_11_penjinskya")
        .unwrap()
        .1;
    let mut answers = e.form(code::EXTRACT).unwrap().answers();
    assert_eq!(answers[3], "1", "there is no folder to save them in");
    e.submit(code::EXTRACT, &answers).unwrap();
    let open = e.take_extracted();
    assert_eq!(open.len(), e.score().part_infos.len() - 1);
    assert!(open.iter().all(|(_, part)| part.is_changed()));
    answers[3] = "0".into();
    assert!(e.submit(code::EXTRACT, &answers).is_err());
    e.set_path(Some(dir.join("Penjinskya.ngl")));
    e.submit(code::EXTRACT, &answers).unwrap();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let names = ["Cello", "Viola", "Violin I", "Violin II"];
    assert_eq!(files, names.map(|n| format!("Penjinskya-{n}.ngl")));
    for f in &files {
        let part = Editor::open(&std::fs::read(dir.join(f)).unwrap()).unwrap();
        assert_eq!(part.score().part_infos.len(), 2);
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(e.to_pdf(None).starts_with(b"%PDF-"));
}
