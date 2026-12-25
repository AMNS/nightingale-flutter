//! Commands with their dialogs, as the user gives them, that no other test does.

use super::clipboard_tests::faults;
use super::drag_tests::{all_things, moved};
use super::editor::commands::code;
use super::editor::Editor;
use super::master::Master;
use super::master_tests::{arrow, at, mouse};
use super::note_command_tests::all_notes;
use super::ottavas::{can_cover, create};
use super::pitches_tests::sounding;
use super::place;
use super::reformat::{system_of, Reformat};
use super::reformat_tests::{bad_structure, reformat_all};
use super::select::Selected;
use super::sign_tests::contradictions;
use super::spans;
use super::view_tests::{drawing, some_editors};
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::obj_types::PartInfo;
use crate::time_stamps::measure_of;
use crate::ui::tools::TOOLS;

fn strings(answers: &[&str]) -> Vec<String> {
    answers.iter().map(|a| a.to_string()).collect()
}

/// The dialogs of the Master Page, and that what they say is there afterwards
#[test]
fn master_page_dialogs() {
    let (mut small, mut named) = (0, 0);
    for (name, mut e) in some_editors() {
        let staves = crate::draw::helpers::count_staves(e.score());
        e.command(501, false).unwrap();
        for code in [901, 909, 910, 911] {
            let form = e.form(code).unwrap();
            assert!(!form.answers().is_empty(), "{name} {code}");
        }
        small += e.submit(909, &strings(&["7", "1"])).is_ok() as i32;
        if e.submit(901, &strings(&["2", "1"])).is_err() {
            continue; // No room
        }
        e.submit(910, &strings(&["6", "0"])).unwrap();
        assert!(e.submit(911, &strings(&["8", "0.5", "8", "0.5"])).is_err());
        e.submit(911, &strings(&["0.5", "0.5", "0.5", "0.5"]))
            .unwrap();

        // The first staff's part: its name and range
        let m = Master::of(e.score()).unwrap();
        let ([left, _, right, _], (top, bottom)) = (m.system(), m.staff(1).unwrap());
        let on = at((left + right) as f32 / 32.0, (top + bottom) as f32 / 32.0);
        e.click(arrow(), mouse(on, on)).unwrap();
        if let Some(form) = e.form(913) {
            let mut a = form.answers();
            (a[0], a[1]) = ("Nightingale".into(), "Ng.".into());
            let mut wrong = a.clone();
            wrong[5] = "H9".into();
            assert!(e.submit(913, &wrong).is_err());
            (wrong[5], wrong[7]) = ("C2".into(), "C6".into());
            assert!(e.submit(913, &wrong).is_err());
            e.submit(913, &a).unwrap();
        }
        let leave = e.form(501).unwrap().answers();
        if e.submit(501, &leave).is_err() {
            continue;
        }
        let new = e.score();
        assert_eq!(
            crate::draw::helpers::count_staves(new),
            staves + 2,
            "{name}"
        );
        assert!(new.staffs.values().flatten().all(|s| s.staff_lines == 6));
        assert_eq!(bad_structure(new), Vec::<String>::new(), "{name}");
        let is_ours = |p: &PartInfo| PartInfo::name_str(p) == "Nightingale";
        named += new.part_infos.iter().any(is_ours) as i32;
    }
    assert!(small > 3 && named > 3, "{small} {named}");
}

/// Accidentals that aren't needed come and go, and nothing sounds different.
#[test]
fn redundant_accidentals() {
    let mut changed = [0; 2];
    for (name, mut e) in some_editors() {
        let sounds = sounding(e.score());
        e.select_all();
        for (i, changed) in changed.iter_mut().enumerate() {
            let before = drawing(&e);
            let done = match i {
                0 => e.add_redundant(true),
                _ => e.delete_redundant(false),
            };
            done.unwrap();
            *changed += (drawing(&e) != before) as i32;
            assert_eq!(sounding(e.score()), sounds, "{name} {i}");
        }
    }
    assert!(changed.iter().all(|&n| n > 5), "{changed:?}");
}

/// A key up and down again, with nothing selected but the first signs of the staves
#[test]
fn transposing_keys() {
    let mut any = 0;
    for (name, mut e) in some_editors() {
        let sounds = sounding(e.score());
        let first: Vec<Selected> = super::select::items(e.score(), Some(0))
            .into_iter()
            .map(|i| i.what)
            .filter(|w| matches!(w, Selected::Sign(s) if matches!(e.score().get(s.link).map(|o| &o.data), Some(ObjData::Clef(c)) if !c.in_measure)))
            .collect();
        let n = crate::draw::helpers::count_staves(e.score());
        e.set_selected(first.into_iter().take(n).collect());
        assert!(e.commands().contains(&code::TRANSPOSE_KEY), "{name}");
        let answers = e.form(code::TRANSPOSE_KEY).unwrap().answers();
        e.submit(code::TRANSPOSE_KEY, &answers).unwrap();
        assert!(!e.is_changed(), "{name}: by nothing");
        // An octave up
        let mut up = answers.clone();
        up[0] = "3".into();
        if e.submit(code::TRANSPOSE_KEY, &up).is_err() {
            continue;
        }
        let higher = sounding(e.score());
        let selected = higher.iter().zip(&sounds).filter(|(a, b)| a.2 == b.2 + 12);
        any += (selected.count() > 0) as i32;
        e.undo();
        assert_eq!(sounding(e.score()), sounds, "{name}");
    }
    assert!(any > 8, "{any}");
}

/// C clefs go up and down, which makes them others, and the notes keep their pitches.
#[test]
fn c_clefs_can_be_dragged() {
    use super::signs::{insert_clef, SignPlace};
    let mut kinds = std::collections::BTreeSet::new();
    for (name, e) in some_editors() {
        if !contradictions(e.score()).is_empty() {
            continue;
        }
        let mut score = e.score().clone();
        let notes = all_notes(&score);
        let sync = notes[notes.len() / 4].0.sync;
        if insert_clef(&mut score, SignPlace::Before(sync), 1, 6).is_err() {
            continue;
        }
        score.heaps_raw = None;
        let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
        let mut e = Editor::open(&bytes).unwrap();
        let pitches = sounding(e.score());
        let is_ours = |e: &Editor, t: &super::drag::Thing| {
            let clef = |l: Link| match e.score().get(l).map(|o| (&o.data, o.header.first_sub_obj)) {
                Some((ObjData::Clef(c), key)) if c.in_measure => {
                    e.score().clefs[&key].iter().any(|c| c.header.sub_type == 6)
                }
                _ => false,
            };
            matches!(t, super::drag::Thing::Item(Selected::Sign(s)) if s.staves.0 == 1 && clef(s.link))
        };
        let Some((on, _)) = all_things(&e).into_iter().find(|(_, t)| is_ours(&e, t)) else {
            continue;
        };
        for dy in [-20.0, -8.0, 8.0, 20.0] {
            assert!(e.grab(on, true), "{name}");
            e.pull(moved(on, 0.0, dy), true, false);
            e.let_go().unwrap();
            assert_eq!(
                contradictions(e.score()),
                Vec::<String>::new(),
                "{name} {dy}"
            );
            let now = sounding(e.score());
            assert_eq!(now.len(), pitches.len(), "{name} {dy}");
            let other = now.iter().zip(&pitches).find(|(a, b)| a != b);
            assert_eq!(other, None, "{name} {dy}");
            kinds.extend(
                e.score()
                    .clefs
                    .values()
                    .flatten()
                    .map(|c| c.header.sub_type),
            );
            if e.can_undo() {
                e.undo();
            }
        }
    }
    println!("{kinds:?}");
    assert!([4, 5, 8, 9].iter().any(|k| kinds.contains(k)), "{kinds:?}");
}

/// When a break comes inside an octave sign, it ends there, and the notes after it are
/// written where they sound.
#[test]
fn octave_signs_end_at_breaks() {
    let mut cut = 0;
    for (name, e) in some_editors() {
        if !contradictions(e.score()).is_empty() {
            continue;
        }
        let mut score = e.score().clone();
        let one = system_of(&score, all_notes(&score)[0].0.sync);
        let syncs: Vec<Link> = score
            .walk()
            .map(|o| o.index)
            .filter(|&l| {
                let sounds = |n: &crate::obj_types::ANote| n.header.staffn == 1 && !n.rest;
                super::ottavas::notes_at(&score, l).iter().any(sounds)
            })
            .filter(|&l| system_of(&score, l) == one)
            .take(100)
            .collect();
        let Some(runs) = can_cover(&score, &syncs, 1) else {
            continue;
        };
        for run in &runs {
            create(&mut score, run, 1, 1).unwrap();
        }
        let sounds: Vec<u8> = sounding(&score).iter().map(|s| s.2).collect();
        let how = Reformat {
            measures: Some(1),
            exactly: true,
            ..Reformat::usual(&score)
        };
        let Ok(done) = reformat_all(&mut score, &how) else {
            continue;
        };
        cut += done.truncated.octave_signs;
        let after: Vec<u8> = sounding(&score).iter().map(|s| s.2).collect();
        assert_eq!(after, sounds, "{name}");
        assert_eq!(contradictions(&score), Vec::<String>::new(), "{name}");
        for o in score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Ottava(_)))
        {
            let mut systems: Vec<_> = spans::members(&score, o.index)
                .into_iter()
                .map(|s| system_of(&score, s))
                .collect();
            systems.dedup();
            assert_eq!(systems.len(), 1, "{name} L{}", o.index);
        }
    }
    assert!(cut > 3, "{cut}");
}

/// What is attached to what is shown for every tool, and for all there is.
#[test]
fn attachments_are_shown() {
    let mut with_tools = std::collections::BTreeSet::new();
    let mut things = 0;
    for (name, e) in some_editors() {
        let notes = all_things(&e).into_iter().step_by(9).take(40);
        for (on, _) in notes {
            for tool in TOOLS.iter() {
                let lines = e.attached_with(tool.kind, on, moved(on, 60.0, 0.0));
                for l in &lines {
                    assert!(l.top < l.bottom && l.page < e.page_count(), "{name}");
                }
                if !lines.is_empty() {
                    with_tools.insert(tool.code);
                }
            }
            things += !e.attachments_at(on).is_empty() as usize;
        }
    }
    println!("{} tools, {things}", with_tools.len());
    assert!(
        with_tools.len() > 40 && things > 100,
        "{} {things}",
        with_tools.len()
    );
}

/// Grace notes can be moved up and down.
#[test]
fn grace_notes_move() {
    let mut any = 0;
    for (name, e) in some_editors() {
        let mut score = e.score().clone();
        let clean = contradictions(&score).is_empty();
        let grace = |o: &&InterpretedObject| matches!(o.data, ObjData::GrSync(_));
        let all: Vec<Link> = score
            .walk()
            .filter(grace)
            .map(|o| o.index)
            .take(20)
            .collect();
        for sync in all {
            let at = super::NoteRef { sync, index: 0 };
            let faulty = faults(&score).len();
            for to in [-2, 3, 10] {
                super::grace::move_to(&mut score, at, to, 0).unwrap();
                assert!(faults(&score).len() <= faulty, "{name}");
                assert!(!clean || contradictions(&score).is_empty(), "{name}");
            }
            any += 1;
        }
    }
    assert!(any > 10, "{any}");
}

/// Paste Merge and Double, through the menu
#[test]
fn merging_and_doubling() {
    let (mut merged, mut doubled) = (0, 0);
    for (name, mut score, bar, from, into) in super::merge_tests::cases() {
        // Links are others once it has been saved, but bars are in the same order.
        let bars = |s: &InterpretedScore| -> Vec<Link> {
            let is_bar = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
            s.walk().filter(is_bar).map(|o| o.index).collect()
        };
        let at = bars(&score).iter().position(|&b| b == bar).unwrap();
        score.heaps_raw = None;
        let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
        let mut e = Editor::open(&bytes).unwrap();
        let bar = bars(e.score())[at];
        let count = |e: &Editor| all_notes(e.score()).len();
        let before = count(&e);
        let clean = contradictions(e.score()).is_empty();
        let here: Vec<Selected> = all_notes(e.score())
            .into_iter()
            .filter(|n| measure_of(e.score(), n.0.sync) == Some(bar))
            .filter(|n| {
                place::notes_of(e.score(), n.0.sync)[n.0.index]
                    .header
                    .staffn
                    == from
            })
            .map(|n| Selected::Note(n.0))
            .collect();
        e.set_selected(here.clone());
        let mut form = e.form(code::DOUBLE).unwrap().answers();
        if into == from + 1 {
            if e.submit(code::DOUBLE, &form).is_ok() {
                assert!(count(&e) > before, "{name}");
                assert!(!clean || contradictions(e.score()).is_empty(), "{name}");
                doubled += 1;
                e.undo();
            }
            form[1] = "99".into();
            assert!(e.submit(code::DOUBLE, &form).is_err());
        }
        e.set_selected(here);
        e.copy().unwrap();
        let first = e.score().get(bar).unwrap().header.right;
        e.put_caret(first, into);
        assert!(e.commands().contains(&code::PASTE_MERGE), "{name}");
        if e.command(code::PASTE_MERGE, true).is_ok() {
            assert!(count(&e) > before, "{name}");
            assert!(!clean || contradictions(e.score()).is_empty(), "{name}");
            merged += 1;
        }
    }
    assert!(merged > 5 && doubled > 5, "{merged} {doubled}");
}
