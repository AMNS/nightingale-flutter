//! Adding, clearing, copying and pasting systems and pages of the sample scores.

use super::clipboard_tests::faults;
use super::pitches_tests::opened;
use super::place;
use super::reformat::Reformat;
use super::reformat_tests::{bad_structure, reformat_all, systems};
use super::sign_tests::contradictions;
use super::signs::{insert_clef, insert_key_sig, insert_time_sig, SignPlace};
use super::systems::{
    add_page, add_system, clear_pages, clear_system, copy_pages, copy_system, pages_to_edit, paste,
    Overflow,
};
use crate::basic_types::Link;
use crate::ngl::interpret::{interpret_heap, InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::ngl::NglFile;

/// Lines, durations and accidentals of all notes in a system.
fn music(score: &InterpretedScore, system: Link) -> Vec<(i8, i16, i8, u8, bool)> {
    let mut all = Vec::new();
    let links = score.walk().skip_while(|o| o.index != system).skip(1);
    for o in links.take_while(|o| !matches!(o.data, ObjData::System(_) | ObjData::Page(_))) {
        for n in place::notes_of(score, o.index) {
            all.push((
                n.header.staffn,
                n.yd,
                n.header.sub_type,
                n.accident,
                n.beamed,
            ));
        }
    }
    all
}

struct Before {
    faults: usize,
    contradictions: usize,
}

impl Before {
    fn of(score: &InterpretedScore) -> Self {
        Self {
            faults: faults(score).len(),
            contradictions: contradictions(score).len(),
        }
    }

    fn check(&self, score: &InterpretedScore, what: &str) {
        let wrong = faults(score);
        assert!(wrong.len() <= self.faults, "{what}: {wrong:?}");
        let wrong = contradictions(score);
        assert!(wrong.len() <= self.contradictions, "{what}: {wrong:?}");
        assert_eq!(bad_structure(score), Vec::<String>::new(), "{what}");
        let mut edited = score.clone();
        edited.heaps_raw = None;
        let bytes = NglWriter::new().write_to_bytes(&edited);
        let file = NglFile::read_from_bytes(&bytes.expect(what)).expect(what);
        let again = interpret_heap(&file).expect(what);
        assert_eq!(systems(&again).len(), systems(score).len(), "{what}");
    }
}

/// The first, second, a middle and the last system.
fn some(systems: &[Link]) -> Vec<usize> {
    let mut all = vec![0, 1, systems.len() / 2, systems.len() - 1];
    all.sort();
    all.dedup();
    all.retain(|&i| i < systems.len());
    all
}

fn bar(score: &InterpretedScore, system: Link) -> Link {
    let mut from = score.walk().skip_while(|o| o.index != system);
    let bar = from.find(|o| matches!(o.data, ObjData::Measure(_)));
    bar.unwrap().index
}

#[test]
fn systems_and_pages_can_be_added_anywhere() {
    for (name, score) in opened() {
        let before = Before::of(&score);
        let old = systems(&score);
        for i in some(&old) {
            let mut new = score.clone();
            let added = add_system(&mut new, Some(bar(&score, old[i])), Some(Overflow::Page));
            let added = added.unwrap_or_else(|e| panic!("{name} {i}: {e:?}"));
            let what = format!("{name}: system after {i}");
            before.check(&new, &what);
            let all = systems(&new);
            assert_eq!(all.len(), old.len() + 1, "{what}");
            assert_eq!(all[i + 1], added.system, "{what}");
            assert!(music(&new, added.system).is_empty());

            let mut new = score.clone();
            let added = add_page(&mut new, Some(bar(&score, old[i]))).unwrap();
            let what = format!("{name}: page after system {i}");
            before.check(&new, &what);
            assert_eq!(
                place::page_of(&new, added.system),
                place::page_of(&score, old[i]) + 1
            );
        }
        // What is wrong with the first can be there twice now.
        let before = Before {
            contradictions: 2 * before.contradictions,
            ..before
        };
        let mut new = score.clone();
        let added = add_system(&mut new, Some(old[0]), Some(Overflow::Score)).unwrap();
        before.check(&new, &format!("{name}: first system"));
        assert_eq!(systems(&new)[0], added.system);
        let mut new = score.clone();
        let added = add_page(&mut new, Some(old[0])).unwrap();
        before.check(&new, &format!("{name}: first page"));
        assert_eq!(systems(&new)[0], added.system);
    }
}

#[test]
fn a_cleared_system_can_be_pasted_back() {
    for (name, score) in opened() {
        let before = Before::of(&score);
        let old = systems(&score);
        for i in some(&old).into_iter().skip(1) {
            let what = format!("{name}: system {i}");
            let block = copy_system(&score, old[i]);
            let mut new = score.clone();
            // The only one on its page can't be cleared.
            if clear_system(&mut new, old[i]).is_err() {
                continue;
            }
            before.check(&new, &format!("{what} cleared"));
            assert_eq!(systems(&new).len(), old.len() - 1);
            let there = systems(&new)[i - 1];
            let at = bar(&new, there);
            paste(&mut new, &block, at).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            before.check(&new, &format!("{what} pasted"));
            let all = systems(&new);
            assert_eq!(all.len(), old.len(), "{what}");
            let plain = |score: &InterpretedScore, s: Link| -> Vec<_> {
                let all = music(score, s).into_iter();
                all.map(|n| (n.0, n.1, n.2)).collect()
            };
            assert_eq!(plain(&new, all[i]), plain(&score, old[i]), "{what}");
        }
    }
}

#[test]
fn a_system_can_be_pasted_first() {
    for (name, score) in opened() {
        let before = Before::of(&score);
        let old = systems(&score);
        let last = *old.last().unwrap();
        let mut new = score.clone();
        paste(&mut new, &copy_system(&score, last), old[0]).unwrap();
        before.check(&new, &name);
        let all = systems(&new);
        assert_eq!(all.len(), old.len() + 1);
        assert_eq!(music(&new, all[0]).len(), music(&score, last).len());
    }
}

#[test]
fn pages_can_be_cleared_and_pasted() {
    let mut tried = 0;
    for (name, score) in opened() {
        let before = Before::of(&score);
        let old = systems(&score);
        let last = *old.last().unwrap();
        let (page, _) = pages_to_edit(&score, bar(&score, last), last).unwrap();
        let block = copy_pages(&score, page, page);
        let mut new = score.clone();
        if clear_pages(&mut new, page, page).is_ok() {
            tried += 1;
            before.check(&new, &format!("{name} cleared"));
            let tail = new.walk().last().unwrap().index;
            paste(&mut new, &block, tail).unwrap();
            before.check(&new, &format!("{name} pasted"));
            let all = systems(&new);
            assert_eq!(all.len(), old.len(), "{name}");
            for (a, b) in all.iter().zip(&old) {
                assert_eq!(music(&new, *a).len(), music(&score, *b).len(), "{name}");
            }
        }
        // And before the first
        let mut new = score.clone();
        paste(&mut new, &block, old[0]).unwrap();
        // Something wrong in the score can be there twice now.
        let before = Before {
            contradictions: 2 * before.contradictions,
            ..before
        };
        before.check(&new, &format!("{name} pasted first"));
    }
    assert!(tried > 5);
}

#[test]
fn commands_for_systems_say_what_they_do() {
    use super::editor::{commands::code, Editor, PasteProblem};
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/01_me_and_lucy.ngl"
    );
    let mut e = Editor::open(&std::fs::read(path).unwrap()).unwrap();
    let name = |e: &Editor, code: i32| {
        let mut names = e.names().into_iter();
        names.find(|n| n.0 == code).unwrap().1
    };
    let count = |e: &Editor| systems(e.score()).len();
    let n = count(&e);
    let pages = e.page_count();
    assert!(e.commands().contains(&code::COPY_SYSTEM));
    e.select_all();
    assert!(name(&e, code::COPY_PAGES).ends_with(" Pages"));
    // The first clef is selected too.
    assert_eq!(name(&e, code::ADD_SYSTEM), "Add System Before");
    assert!(!e.commands().contains(&code::CLEAR_SYSTEM));
    let _ = e.command(code::ADD_PAGE, false).unwrap();
    assert_eq!((count(&e), e.page_count()), (n + 1, pages + 1));
    // The insertion point is after the new page.
    let done = e.command(code::CLEAR_SYSTEM, false);
    assert!(matches!(done, Err(PasteProblem::Alert(_))));
    e.undo();
    assert_eq!(count(&e), n);
    e.select_all();
    e.command(code::COPY_SYSTEM, false).unwrap();
    assert_eq!(name(&e, code::PASTE), "Paste System");
    let _ = e.paste(false).unwrap();
    assert_eq!(count(&e), n + 1);
}

#[test]
fn empty_measures_are_filled_once() {
    use super::editor::{commands::code, Editor};
    let mut e = Editor::new_score().unwrap();
    e.command(code::ADD_SYSTEM, false).unwrap();
    e.select_all();
    let form = e.form(code::FILL_EMPTY).unwrap();
    let done = e.submit(code::FILL_EMPTY, &form.answers()).unwrap();
    assert!(done.page.is_some());
    let rests = |e: &Editor| {
        e.score()
            .notes
            .values()
            .flatten()
            .filter(|n| n.rest)
            .count()
    };
    let made = rests(&e);
    assert!(made >= 2);
    assert_eq!(done.note, format!("Added {made} whole-measure rests."));
    let done = e.submit(code::FILL_EMPTY, &form.answers()).unwrap();
    assert_eq!((done.page, rests(&e)), (None, made));
    assert!(e
        .submit(code::FILL_EMPTY, &["1".into(), "99".into()])
        .is_err());
}

/// A new system or page has the clefs, keys and meters that are in effect there, wherever it goes.
#[test]
fn what_is_added_has_the_signs_in_effect() {
    let mut wrong = Vec::new();
    for (name, e) in super::view_tests::some_editors() {
        let old = super::sign_tests::contradictions(e.score());
        let bars: Vec<_> = e
            .score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_) | ObjData::System(_)))
            .map(|o| o.index)
            .collect();
        // In this file, the first measures say 3/4 after a sign for 4/4. A new first system is
        // like them.
        let flawed = name == "wedding_16_prelude_a";
        for at in bars.into_iter().skip(if flawed { 2 } else { 0 }) {
            for page in [false, true] {
                let mut score = e.score().clone();
                let done = match page {
                    false => add_system(&mut score, Some(at), Some(Overflow::Score)).is_ok(),
                    true => add_page(&mut score, Some(at)).is_ok(),
                };
                let new = super::sign_tests::contradictions(&score);
                if done && new.len() > old.len() {
                    let fresh: Vec<_> = new.iter().filter(|n| !old.contains(n)).take(2).collect();
                    wrong.push(format!("{name} L{at} page {page}: {fresh:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// Without the system that a clef, key or meter changes in, the next one still has the new
/// ones. They stay when it goes on in the same system as what is before.
#[test]
fn changes_stay_when_the_system_they_were_in_is_cleared() {
    let mut changed = 0;
    for (name, e) in super::view_tests::some_editors() {
        let score = e.score();
        if !contradictions(score).is_empty() {
            continue;
        }
        let signs = |score: &InterpretedScore| {
            let is_sign = |o: &&crate::ngl::interpret::InterpretedObject| match &o.data {
                ObjData::Clef(c) => c.in_measure,
                ObjData::KeySig(k) => k.in_measure,
                ObjData::TimeSig(t) => t.in_measure,
                _ => false,
            };
            score.walk().filter(is_sign).count()
        };
        for &system in systems(score).iter().skip(1) {
            let mut new = score.clone();
            // A clef and a key that go on in the next system
            let mut inside = score.walk().skip_while(|o| o.index != system);
            let sync = inside.find(|o| matches!(o.data, ObjData::Sync(_)));
            let Some(sync) = sync.map(|o| o.index) else {
                continue;
            };
            let place = SignPlace::Before(sync);
            let clef = crate::context::get_context_at(&new, sync, 1).clef_type;
            let other = if clef == 10 { 3 } else { 10 };
            let put = insert_clef(&mut new, place, 1, other).is_ok()
                && insert_key_sig(&mut new, place, None, 5).is_ok()
                && insert_time_sig(&mut new, place, None, 1, 7, 8).is_ok();
            if !put || !contradictions(&new).is_empty() {
                continue;
            }
            if clear_system(&mut new, system).is_err() || !contradictions(&new).is_empty() {
                continue;
            }
            assert_eq!(
                bad_structure(&new),
                Vec::<String>::new(),
                "{name} L{system}"
            );
            // Signs before the system that begins with the changes stop there.
            let first = new.walk().find(|o| matches!(o.data, ObjData::Sync(_)));
            let place = SignPlace::Before(first.unwrap().index);
            let mut other = new.clone();
            insert_clef(&mut other, place, 1, 6).unwrap();
            insert_key_sig(&mut other, place, None, -2).unwrap();
            let wrong = contradictions(&other);
            assert!(wrong.is_empty(), "{name} L{system}: {:?}", &wrong[..1]);
            let had = signs(&new);
            // As many measures as fit, so that systems are joined
            let how = Reformat {
                measures: Some(12),
                exactly: true,
                ..Reformat::usual(&new)
            };
            if reformat_all(&mut new, &how).is_err() {
                continue;
            }
            let wrong = contradictions(&new);
            assert!(
                wrong.is_empty(),
                "{name} L{system}: {:?}",
                &wrong[..wrong.len().min(3)]
            );
            assert_eq!(
                bad_structure(&new),
                Vec::<String>::new(),
                "{name} L{system}"
            );
            changed += (signs(&new) > had) as usize;
        }
    }
    assert!(changed > 2, "{changed}");
}

/// Undoing or changing the paper can take away what the insertion point is before.
#[test]
fn the_insertion_point_stays_in_the_score() {
    use super::editor::commands::code;
    let there = |e: &super::editor::Editor| {
        let start = e.start().unwrap();
        assert!(e.score().walk().any(|o| o.index == start), "{start}");
    };
    for (_, mut e) in super::view_tests::some_editors() {
        let at = systems(e.score()).last().map(|&s| bar(e.score(), s));
        e.put_caret(e.score().get(at.unwrap()).unwrap().header.right, 1);
        // Looking at a voice leaves it alone.
        let start = e.start();
        e.submit(code::LOOK_AT, &["1".into()]).unwrap();
        assert_eq!(e.start(), start);
        if e.submit(code::ADD_SYSTEM, &["1".into()]).is_ok() {
            there(&e);
            e.undo();
            there(&e);
            e.redo();
            there(&e);
        }
    }
}

/// A beam of grace notes whose end goes with a system is one of those that are left.
#[test]
fn a_cleared_system_takes_its_grace_notes_out_of_beams() {
    use super::place::PagePoint;
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/beamed_grace_notes.ngl"
    );
    let mut e = super::editor::Editor::open(&std::fs::read(file).unwrap()).unwrap();
    // A barline after the first of five grace notes that have a beam
    let in_it = PagePoint {
        page: 0,
        x: 141.5,
        y: 106.0,
    };
    let barline = crate::ui::tools::TOOLS
        .iter()
        .find(|t| t.name == "Two-way repeat");
    let mouse = super::editor::MouseDrag {
        down: in_it,
        pitch_y: 106.0,
        up: in_it,
        accident: 0,
        extend: false,
        add: false,
    };
    e.click(barline.unwrap(), mouse).unwrap();
    let bars = |e: &super::editor::Editor| -> Vec<Link> {
        let all = e.score().walk();
        all.filter(|o| matches!(o.data, ObjData::Measure(_)))
            .map(|o| o.index)
            .collect()
    };
    let second = bars(&e)[1];
    let after = e.score().walk().skip_while(|o| o.index != second).skip(1);
    let note = after.map(|o| o.index).next().unwrap();
    let note = super::select::Selected::Note(super::NoteRef {
        sync: note,
        index: 0,
    });
    e.set_selected(vec![note]);
    for code in [522, 311] {
        e.command(code, true).unwrap();
        assert_eq!(
            super::clipboard_tests::faults(e.score()),
            Vec::<String>::new(),
            "{code}"
        );
    }
}
