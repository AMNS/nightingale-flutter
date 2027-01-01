//! QuickChange, Get Info, Modifier Info, Flow In Text, Search and Extract Parts through the
//! editor, on the sample scores.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::Editor;
use super::form::Kind;
use super::place::{self, PagePoint};
use super::select::{self, Selected};
use super::slurs;
use super::view_tests::{drawing, editors, some_editors};
use super::{note_at, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};

fn reopened(e: &Editor) -> Editor {
    Editor::open(&e.to_bytes().unwrap()).unwrap()
}

pub(super) fn notes(e: &Editor) -> Vec<NoteRef> {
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

fn middle(e: &Editor, at: NoteRef) -> PagePoint {
    let r = select::rects_of(e.score(), Selected::Note(at))[0];
    r.middle()
}

/// `SSVCheck`: notes can only go to a voice that has nothing there.
#[test]
fn voices_that_are_taken() {
    let mut refused = 0;
    for (name, mut e) in some_editors() {
        for at in notes(&e) {
            let key = e.score().get(at.sync).unwrap().header.first_sub_obj;
            let here = e.score().get_notes(key);
            let own = here[at.index].voice;
            let free = |v: i8| {
                let mut there = here.iter().filter(|n| n.voice == v);
                !there.any(|n| {
                    n.beamed || n.in_tuplet || n.tied_l || n.tied_r || n.slurred_l || n.slurred_r
                })
            };
            // From the first voice of the first staff to the next voice
            let taken = own == 1 && free(1) && here.iter().any(|n| n.voice == 2);
            let one_part = e.score().part_infos[1].last_staff > 1;
            if !taken || !one_part {
                continue;
            }
            e.set_selected(vec![Selected::Note(at)]);
            let form = e.form(code::QUICK_CHANGE).unwrap();
            let Kind::Menu(names) = &form.fields[0].kind else {
                panic!()
            };
            let which = names.iter().position(|n| n.contains("voice")).unwrap();
            e.submit(code::QUICK_CHANGE, &[which.to_string()]).unwrap();
            e.take_next();
            let result = format!("{:?}", e.submit(code::QUICK_VALUE, &["2".into()]));
            assert!(result.contains("already used"), "{name}: {result}");
            refused += 1;
            break;
        }
    }
    assert!(refused > 0);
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
                    // No character of SMuFL
                    Kind::Text if what.contains("appearance") => Some(String::new()),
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

fn contents(score: &InterpretedScore) -> Vec<String> {
    score.walk().map(|o| format!("{o:?}")).collect()
}

/// Flow In Text: a click on a note for a syllable, and then Tab
#[test]
fn words_under_notes() {
    let mut used = 0;
    for (name, mut e) in some_editors() {
        let is_note = |at: &NoteRef| {
            let note = note_at(e.score(), *at).unwrap();
            !note.rest && place::note_at_point(e.score(), middle(&e, *at)) == Some(*at)
        };
        let Some(first) = notes(&e).into_iter().find(is_note) else {
            continue;
        };
        let voice = note_at(e.score(), first).unwrap().voice;
        let next = |e: &Editor, sync| slurs::next_in_voice(e.score(), sync, voice);
        let mut syncs = vec![first.sync];
        while let Some(sync) = next(&e, syncs[syncs.len() - 1]).filter(|_| syncs.len() < 6) {
            syncs.push(sync);
        }
        if syncs.len() < 6 {
            continue;
        }
        used += 1;
        let (before, faulty) = (e.score().clone(), faults(e.score()).len());
        let selected = e.selection_for_test();
        let mut answers = e.form(code::FLOW_IN).unwrap().answers();
        answers[1] = "hal-le-lu-jah\nwe all sing".into();
        e.submit(code::FLOW_IN, &answers).unwrap();
        assert!(e.is_flowing());
        assert_eq!(e.message(), ["hal-", "CMD-. TO EXIT"]);

        // Beside the notes, nothing happens.
        let corner = PagePoint {
            page: 0,
            x: 1.0,
            y: 1.0,
        };
        assert_eq!(e.flow_click(corner, None, false, true).unwrap().page, None);
        let on = middle(&e, first);
        assert!(e.flow_click(on, None, false, true).unwrap().page.is_some());
        for _ in 0..4 {
            assert!(e.flow_next(false, true).unwrap().page.is_some(), "{name}");
        }
        assert_eq!(e.message()[0], "all");
        // The last one goes away, and is there again after that.
        assert!(e.flow_back().page.is_some());
        assert_eq!(e.message()[0], "we");
        e.flow_next(false, true).unwrap();
        e.flow_next(false, true).unwrap();
        assert!(e.is_changed());
        e.stop_flow().unwrap();
        assert!(!e.is_flowing());
        assert_eq!(e.selection_for_test(), selected);

        let words = |e: &Editor| {
            let texts = e.score().walk().filter_map(|o| match &o.data {
                ObjData::Graphic(g) if g.voice == voice => {
                    let text = e.score().graphic_strings.get(&o.header.first_sub_obj)?;
                    let place = syncs.iter().position(|&s| s == g.first_obj)?;
                    (text != "-").then(|| (place, text.clone()))
                }
                _ => None,
            });
            texts.collect::<Vec<_>>()
        };
        let expected = ["hal", "le", "lu", "jah", "we", "all"];
        for (i, word) in expected.into_iter().enumerate() {
            let found = words(&e).into_iter().filter(|w| *w == (i, word.into()));
            assert_eq!(found.count(), 1, "{name} {word}");
        }
        assert!(faults(e.score()).len() <= faulty, "{name}");
        assert!(drawing(&reopened(&e)) == drawing(&e), "{name}");
        // It is all one change.
        e.undo();
        assert!(contents(e.score()) == contents(&before), "{name}");
        // It can go on where it stopped.
        let form = e.form(code::FLOW_IN).unwrap();
        assert!(form.fields.iter().any(|f| f.label.contains("sing")));
        e.submit(code::FLOW_IN, &form.answers()).unwrap();
        assert_eq!(e.message()[0], "sing");
        e.stop_flow().unwrap();
        assert_eq!(e.score().walk().count(), before.walk().count());
    }
    assert!(used > 3, "{used}");
}

/// With the Option key the last word comes again, for another voice; with Shift it starts at
/// the note. Where the mouse is let go is how high it goes.
#[test]
fn words_with_keys_held_down() {
    let (_, mut e) = editors().into_iter().next().unwrap();
    let at = notes(&e).into_iter().find(|&at| {
        !note_at(e.score(), at).unwrap().rest
            && place::note_at_point(e.score(), middle(&e, at)) == Some(at)
    });
    let on = middle(&e, at.unwrap());
    let mut answers = e.form(code::FLOW_IN).unwrap().answers();
    answers[1] = "one two".into();
    e.submit(code::FLOW_IN, &answers).unwrap();
    let last = |e: &Editor| {
        let new = e.score().objects.last().unwrap();
        let text = &e.score().graphic_strings[&new.header.first_sub_obj];
        (text.clone(), new.header.xd, new.header.yd)
    };
    e.flow_click(on, None, false, true).unwrap();
    let (text, xd, yd) = last(&e);
    assert_eq!((text.as_str(), xd < 0), ("one", true));
    e.flow_click(on, None, true, true).unwrap();
    assert_eq!(last(&e), (text, xd, yd));
    assert_eq!(e.message()[0], "two");
    e.flow_click(on, Some(on.y + 60.0), false, false).unwrap();
    let (text, xd, lower) = last(&e);
    assert_eq!((text.as_str(), xd), ("two", 0));
    assert!(lower > yd);
    assert_eq!(e.message()[0], "[end of text]");
    assert_eq!(e.flow_click(on, None, false, true).unwrap().page, None);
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
    assert_eq!(answers[4], "1", "there is no folder to save them in");
    e.submit(code::EXTRACT, &answers).unwrap();
    let open = e.take_extracted();
    assert_eq!(open.len(), e.score().part_infos.len() - 1);
    assert!(open.iter().all(|(_, part)| part.is_changed()));
    answers[4] = "0".into();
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
    assert!(e.to_pdf(Vec::new()).starts_with(b"%PDF-"));
}
