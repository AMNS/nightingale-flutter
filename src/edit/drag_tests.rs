//! Dragging, shaping and double-clicking, on the sample scores.

use super::clipboard_tests::faults;
use super::drag::{handles, thing_at, Grip, Thing};
use super::editor::{Editor, Pulled};
use super::place::PagePoint;
use super::reformat_tests::bad_structure;
use super::select::{self, Selected};
use super::sign_tests::contradictions;
use super::view_tests::{drawing, editors, some_editors};
use super::MarkRef;
use crate::ngl::interpret::ObjData;
use std::collections::BTreeMap;

const OPEN_SYMBOL: i32 = 10001;

pub(super) fn moved(p: PagePoint, dx: f32, dy: f32) -> PagePoint {
    PagePoint {
        x: p.x + dx,
        y: p.y + dy,
        ..p
    }
}

/// What kind of thing it is, for counting
fn kind(e: &Editor, thing: Thing) -> String {
    let data = e.score().get(thing.link()).map(|o| &o.data);
    let name = match (thing, data) {
        (Thing::Accidental(_), _) => "accidental",
        (Thing::Beam(_), _) => "beam",
        (Thing::Tuplet(_), _) => "tuplet",
        (Thing::Ottava(_), _) => "octave sign",
        (Thing::Item(Selected::Mark(MarkRef::Modifier(..))), _) => "modifier",
        (_, Some(ObjData::Sync(_))) => "note",
        (_, Some(ObjData::GrSync(_))) => "grace note",
        (_, Some(ObjData::Clef(_))) => "clef",
        (_, Some(ObjData::KeySig(_))) => "key signature",
        (_, Some(ObjData::TimeSig(_))) => "time signature",
        (_, Some(ObjData::Measure(_))) => "barline",
        (_, Some(ObjData::Dynamic(d))) if d.dynamic_type >= 22 => "hairpin",
        (_, Some(ObjData::Dynamic(_))) => "dynamic",
        (_, Some(ObjData::Slur(_))) => "slur",
        (_, Some(ObjData::Graphic(g))) => return format!("graphic {}", g.graphic_type),
        (_, Some(ObjData::Tempo(_))) => "tempo mark",
        (_, Some(ObjData::Ending(_))) => "ending",
        _ => "other",
    };
    name.into()
}

/// A point on each thing on a page, and what is there
fn things(e: &Editor, page: usize) -> Vec<(PagePoint, Thing)> {
    let score = e.score();
    let items = select::items(score, Some(page));
    let mut points: Vec<PagePoint> = Vec::new();
    for i in &items {
        let (x, y) = (
            (i.rect.left + i.rect.right) / 2.0,
            (i.rect.top + i.rect.bottom) / 2.0,
        );
        points.push(PagePoint { page, x, y });
        // The accidental of a note
        if matches!(i.what, Selected::Note(_)) {
            points.push(PagePoint {
                page,
                x: i.rect.left - 3.0,
                y,
            });
        }
    }
    for o in score.walk() {
        if matches!(o.data, ObjData::BeamSet(_)) {
            if let [(_, a), (_, b)] = handles(score, Thing::Beam(o.index))[..] {
                if a.page == page {
                    points.push(PagePoint {
                        page,
                        x: (a.x + b.x) / 2.0,
                        y: (a.y + b.y) / 2.0,
                    });
                }
            }
        }
        // By where their first note is; the bracket or number is above or below.
        if matches!(o.data, ObjData::Tuplet(_) | ObjData::Ottava(_)) {
            let first = super::spans::members(score, o.index)[0];
            let near = items.iter().find(|i| i.link == first);
            if let Some(i) = near.filter(|i| i.rect.page == page) {
                points.extend((-15..15).map(|dy| PagePoint {
                    page,
                    x: i.rect.right + 2.0,
                    y: i.rect.top + 3.5 * dy as f32,
                }));
            }
        }
    }
    let mut found: Vec<(PagePoint, Thing)> = Vec::new();
    for p in points {
        if let Some(thing) = thing_at(score, &items, p) {
            if found.iter().all(|f| f.1 != thing) {
                found.push((p, thing));
            }
        }
    }
    found
}

/// Those on the first pages
pub(super) fn all_things(e: &Editor) -> Vec<(PagePoint, Thing)> {
    let pages = 0..e.page_count().min(3);
    pages.flat_map(|page| things(e, page)).collect()
}

#[test]
fn everything_can_be_dragged() {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (name, mut e) in some_editors() {
        let faulty = faults(e.score()).len();
        let bad = bad_structure(e.score()).len();
        let wrong = contradictions(e.score()).len();
        let before = drawing(&e);
        for (at, thing) in all_things(&e) {
            let what = kind(&e, thing);
            let count = counts.entry(what.clone()).or_default();
            // Enough of each
            if *count >= 25 {
                continue;
            }
            *count += 1;
            let what = format!("{name} {what} {at:?} {thing:?}");
            assert!(e.grab(at, true), "{what}");
            assert_eq!(e.pull(moved(at, 1.0, 1.0), false, false), Pulled::Nothing);
            // Mostly sideways, but beams only go up and down.
            let by = if matches!(thing, Thing::Beam(_)) {
                (0.0, 9.0)
            } else {
                (7.0, 6.0)
            };
            let to = moved(at, by.0, by.1);
            assert_eq!(e.pull(to, false, false), Pulled::Page(at.page), "{what}");
            let live = drawing(&e);
            let done = e.let_go().unwrap();
            assert_eq!(
                (done.page, done.note.as_str()),
                (Some(at.page), ""),
                "{what}"
            );
            if !matches!(thing, Thing::Beam(_)) {
                assert_eq!(drawing(&e), live, "{what}");
            }
            // Something next to it can be in the way.
            let stuck = matches!(thing, Thing::Item(Selected::Note(_) | Selected::Sign(_)));
            assert!(stuck || live != before, "{what}");
            assert!(faults(e.score()).len() <= faulty, "{what}");
            assert!(bad_structure(e.score()).len() <= bad, "{what}");
            assert!(contradictions(e.score()).len() <= wrong, "{what}");
            e.undo();
            assert_eq!(drawing(&e), before, "{what}");
        }
    }
    println!("{counts:?}");
    for what in [
        "accidental",
        "beam",
        "tuplet",
        "modifier",
        "note",
        "grace note",
        "clef",
        "key signature",
        "time signature",
        "barline",
        "hairpin",
        "dynamic",
        "slur",
        "tempo mark",
    ] {
        assert!(counts.contains_key(what), "no {what}");
    }
}

/// A note that goes up is not for this, but a rest is. With the Shift key text goes one way.
#[test]
fn ways_to_go() {
    let mut seen = [0; 3];
    for (_, mut e) in some_editors() {
        for (at, thing) in all_things(&e) {
            let link = thing.link();
            let up = moved(at, 1.0, -20.0);
            match thing {
                Thing::Item(Selected::Note(n)) if seen[0] < 9 || seen[1] < 9 => {
                    let rest = super::place::notes_of(e.score(), n.sync)[n.index].rest;
                    assert!(e.grab(at, true));
                    let pulled = e.pull(up, false, false);
                    assert_eq!(pulled == Pulled::Pitch, !rest);
                    seen[rest as usize] += 1;
                    e.let_go().unwrap();
                    if rest {
                        e.undo();
                    }
                }
                Thing::Item(Selected::Mark(MarkRef::Text(_))) if seen[2] < 9 => {
                    let place = |e: &Editor| {
                        let h = &e.score().get(link).unwrap().header;
                        (h.xd, h.yd)
                    };
                    let old = place(&e);
                    assert!(e.grab(at, true));
                    e.pull(up, true, false);
                    e.let_go().unwrap();
                    let new = place(&e);
                    assert_eq!(new.0, old.0);
                    assert!(new.1 < old.1);
                    seen[2] += 1;
                    e.undo();
                }
                _ => {}
            }
        }
    }
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
}

/// Handles come with a double click, and go with a click somewhere else.
#[test]
fn handles_shape_things() {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (name, mut e) in some_editors() {
        for (at, thing) in all_things(&e) {
            let grips = handles(e.score(), thing);
            let what = kind(&e, thing);
            let count = counts.entry(what.clone()).or_default();
            if grips.is_empty() || *count >= 15 {
                continue;
            }
            *count += 1;
            let what = format!("{name} {what} {thing:?}");
            e.open_symbol(at).unwrap();
            assert_eq!(e.take_next(), None, "{what}");
            assert_eq!(e.handles().len(), grips.len(), "{what}");
            for (i, (grip, place)) in grips.iter().enumerate() {
                let others = grips.iter().filter(|g| g.0 != *grip);
                let near = |p: &PagePoint| (p.x - place.x).hypot(p.y - place.y) < 6.0;
                if others.clone().any(|g| near(&g.1)) {
                    continue;
                }
                // Undo takes the handles away.
                e.open_symbol(at).unwrap();
                assert!(e.grab(*place, false), "{what} {grip:?}");
                // Away from the edges of the system
                let dx = if place.x > 300.0 { -4.0 } else { 4.0 };
                e.pull(moved(*place, dx, -5.0), false, false);
                let now = e.handles();
                let beam = matches!(thing, Thing::Beam(_));
                let dx = if beam { 0.0 } else { dx };
                let (x, y) = (now[i].x - place.x, now[i].y - place.y);
                let outside = place.y < 20.0;
                assert!((x - dx).abs() < 0.3, "{what} {grip:?} {x}");
                assert!((y + 5.0).abs() < 0.3 || outside, "{what} {grip:?} {y}");
                // The other end stays.
                let end = |g: Grip| grips.iter().position(|h| h.0 == g).unwrap();
                let other = match grip {
                    Grip::First => end(Grip::Last),
                    _ => end(Grip::First),
                };
                assert!((now[other].x - grips[other].1.x).abs() < 0.1, "{what}");
                assert!((now[other].y - grips[other].1.y).abs() < 0.1, "{what}");
                e.let_go().unwrap();
                e.undo();
            }
            let away = PagePoint {
                page: at.page,
                x: 1.0,
                y: 1.0,
            };
            e.open_symbol(at).unwrap();
            assert!(!e.grab(away, false), "{what}");
            assert!(e.handles().is_empty(), "{what}");
        }
    }
    println!("{counts:?}");
    for what in ["slur", "beam", "hairpin"] {
        assert!(counts[what] > 0, "no {what}");
    }
}

/// Each dialog leaves the score as it was if nothing is changed in it, and changes it if
/// something is.
#[test]
fn double_clicks_open_dialogs() {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (name, mut e) in some_editors() {
        let (faulty, bad) = (faults(e.score()).len(), bad_structure(e.score()).len());
        let wrong = contradictions(e.score()).len();
        for (at, thing) in all_things(&e) {
            let what = kind(&e, thing);
            if counts.get(&what).is_some_and(|&n| n >= 8) {
                continue;
            }
            e.open_symbol(at).unwrap();
            if e.take_next() != Some(OPEN_SYMBOL) {
                continue;
            }
            *counts.entry(what.clone()).or_default() += 1;
            let what = format!("{name} {what} {thing:?}");
            let form = e.form(OPEN_SYMBOL).unwrap();
            let mut answers = form.answers();
            let before = drawing(&e);
            let sign = matches!(thing, Thing::Item(Selected::Sign(_)));
            e.submit(OPEN_SYMBOL, &answers).unwrap();
            // Signatures are entered again, and placed anew.
            assert!(sign || drawing(&e) == before, "{what}");
            assert!(faults(e.score()).len() <= faulty, "{what}");
            assert!(contradictions(e.score()).len() <= wrong, "{what}");
            e.undo();
            e.open_symbol(at).unwrap();
            e.take_next();
            // The first field: a number, a choice or text
            answers[0] = match (thing, answers[0].parse::<i32>()) {
                (Thing::Item(Selected::Sign(_)), Ok(n)) if form.title == "Key Signature" => {
                    if n == 3 { "2" } else { "3" }.into()
                }
                (Thing::Item(Selected::Sign(_)), _) => {
                    // Some are in 7/8.
                    answers[1] = if answers[1] == "5" { "7" } else { "5" }.into();
                    answers[2] = "8".into();
                    "0".into()
                }
                (_, Ok(n)) if !form.title.contains("Mark") && form.title != "Text" => {
                    if n == 0 { "1" } else { "0" }.into()
                }
                _ => format!("{}x", answers[0]),
            };
            e.submit(OPEN_SYMBOL, &answers).unwrap();
            assert_ne!(drawing(&e), before, "{what}");
            assert!(faults(e.score()).len() <= faulty, "{what}");
            assert!(bad_structure(e.score()).len() <= bad, "{what}");
            assert!(contradictions(e.score()).len() <= wrong, "{what}");
            let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
            assert_eq!(drawing(&again), drawing(&e), "{what}");
            e.undo();
        }
    }
    println!("{counts:?}");
    for what in [
        "modifier",
        "tuplet",
        "dynamic",
        "key signature",
        "time signature",
        "tempo mark",
    ] {
        assert!(counts.contains_key(what), "no {what}");
    }
}

#[test]
fn octave_signs_can_be_dragged() {
    let mut e = Editor::new_score().unwrap();
    let tail = e.score().walk().last().unwrap().index;
    e.put_caret(tail, 1);
    e.start_step(false, None).unwrap();
    let keys = (0..4).map(|i| (300.0 * i as f64, vec![0x90, 90 + i, 70]));
    e.step_midi(5000.0, &keys.collect::<Vec<_>>()).unwrap();
    e.stop_step().unwrap();
    e.add_octave_sign(1).unwrap();
    let before = drawing(&e);
    let all = things(&e, 0);
    let (at, _) = all
        .into_iter()
        .find(|t| matches!(t.1, Thing::Ottava(_)))
        .unwrap();
    assert!(e.grab(at, true));
    e.pull(moved(at, 5.0, -8.0), false, false);
    e.let_go().unwrap();
    assert_ne!(drawing(&e), before);
    e.undo();
    assert_eq!(drawing(&e), before);
}

/// A text can have a font, size and so on of its own.
#[test]
fn a_text_with_its_own_look() {
    let mut done = 0;
    for (name, mut e) in editors() {
        let texts = select::items(e.score(), None).into_iter();
        let mut texts = texts.filter(|i| matches!(i.what, Selected::Mark(MarkRef::Text(_))));
        let found = texts.find_map(|i| {
            let middle = i.rect.middle();
            let _ = e.open_symbol(middle);
            let opened = e.take_next() == Some(OPEN_SYMBOL);
            let form = e.form(OPEN_SYMBOL).filter(|f| opened && f.title == "Text");
            form.map(|f| (middle, f))
        });
        let Some((at, form)) = found else { continue };
        let mut answers = form.answers();
        let super::form::Kind::Menu(styles) = &form.fields[1].kind else {
            panic!("{form:?}")
        };
        let own = styles.iter().position(|s| s == "This Item Only").unwrap();
        // A circle makes its style its own, and nothing else changes.
        let mut circled = form.answers();
        *circled.last_mut().unwrap() = "2".into();
        e.submit(OPEN_SYMBOL, &circled).unwrap();
        e.open_symbol(at).unwrap();
        circled[1] = own.to_string();
        assert_eq!(e.form(OPEN_SYMBOL).unwrap().answers(), circled, "{name}");
        e.undo();
        e.open_symbol(at).unwrap();
        // Its style, then Expanded, the font, an absolute size of 31 points, and bold
        answers[1] = own.to_string();
        answers[5] = "0".into();
        answers[6] = "31".into();
        answers[8] = "1".into();
        e.submit(OPEN_SYMBOL, &answers).unwrap();
        let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
        for e in [&e, &again] {
            let large = super::view_tests::drawing(e).into_iter().any(|c| match c {
                crate::render::RenderCommand::TextString { font, .. } => {
                    font.size == 31.0 && font.bold
                }
                _ => false,
            });
            assert!(large, "{name}");
        }
        e.open_symbol(at).unwrap();
        let mut now = e.form(OPEN_SYMBOL).unwrap().answers();
        // The relative size means nothing now.
        now[7].clone_from(&answers[7]);
        assert_eq!(now, answers, "{name}");
        done += 1;
    }
    assert!(done > 5, "{done}");
}

#[test]
fn a_rehearsal_mark_in_a_circle() {
    let mut done = 0;
    for (name, mut e) in editors() {
        let texts = select::items(e.score(), None).into_iter();
        let mut texts = texts.filter(|i| matches!(i.what, Selected::Mark(MarkRef::Text(_))));
        let found = texts.find_map(|i| {
            let middle = i.rect.middle();
            let _ = e.open_symbol(middle);
            let opened = e.take_next() == Some(OPEN_SYMBOL);
            let form = e.form(OPEN_SYMBOL);
            let form = form.filter(|f| opened && f.title == "Rehearsal Mark")?;
            Some((middle, form))
        });
        let Some((at, form)) = found else { continue };
        let mut answers = form.answers();
        answers[1] = "2".into();
        e.submit(OPEN_SYMBOL, &answers).unwrap();
        e.open_symbol(at).unwrap();
        assert_eq!(e.form(OPEN_SYMBOL).unwrap().answers(), answers, "{name}");
        done += 1;
    }
    assert!(done > 0);
}
