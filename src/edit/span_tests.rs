//! Tuplets, octave signs, beams and spaces, selected by themselves.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::{Editor, MouseDrag};
use super::place::{PagePoint, PageRect};
use super::record_tests::four_notes;
use super::select::{self, Selected};
use super::view_tests::{drawing, editors};
use super::MarkRef;
use crate::basic_types::Link;
use crate::ngl::interpret::ObjData;
use crate::render::RenderCommand;
use crate::ui::tools::{tool_for_code, ARROW};

fn drag(from: PagePoint, to: PagePoint) -> MouseDrag {
    MouseDrag {
        down: from,
        pitch_y: from.y,
        accident: 0,
        up: to,
        extend: false,
        add: false,
    }
}

fn count(e: &Editor, is_it: fn(&ObjData) -> bool) -> usize {
    e.score().walk().filter(|o| is_it(&o.data)).count()
}

/// Points along the middle of something, and along its lower edge
fn points(r: PageRect) -> Vec<PagePoint> {
    let across = (1..40).map(|i| r.left + (r.right - r.left) * i as f32 / 40.0);
    let heights = [0.5, 0.9, 0.1, 0.7, 0.3];
    let all = across.flat_map(|x| heights.map(|h| (x, r.top + (r.bottom - r.top) * h)));
    all.map(|(x, y)| PagePoint { page: r.page, x, y }).collect()
}

/// Whether it is a note, and not a rest or grace note
fn is_plain(e: &Editor, at: &super::NoteRef) -> bool {
    super::note_at(e.score(), *at).is_ok_and(|n| !n.rest)
}

/// Clicking on one selects it, Get Info shows it, the arrow keys move it unless it is a beam,
/// and Clear takes it away but leaves its notes.
#[test]
fn spans_can_be_selected_and_deleted() {
    let arrow = tool_for_code(ARROW).unwrap();
    let kinds: [fn(&ObjData) -> bool; 3] = [
        |d| matches!(d, ObjData::Tuplet(_)),
        |d| matches!(d, ObjData::Ottava(_)),
        |d| matches!(d, ObjData::BeamSet(b) if b.cross_staff == 0 && b.cross_system == 0),
    ];
    let mut done = [0; 3];
    for (name, e) in editors() {
        // None of them has an octave sign.
        let notes = |e: &Editor| {
            let items = select::items(e.score(), None).into_iter();
            let notes = items.filter(|i| i.staffn == 1).map(|i| i.what);
            let notes = notes.filter(|w| matches!(w, Selected::Note(n) if is_plain(e, n)));
            notes.take(4).collect::<Vec<_>>()
        };
        let mut e = Editor::open(&e.to_bytes().unwrap()).unwrap();
        e.set_selected(notes(&e));
        let _ = e.add_octave_sign(1);
        for (kind, is_it) in kinds.into_iter().enumerate() {
            let of_kind = e.score().walk().filter(|o| is_it(&o.data));
            let links: Vec<Link> = of_kind.map(|o| o.index).collect();
            let found = links.into_iter().take(12).find_map(|link| {
                let rect = super::drag::span_rect(e.score(), link)?;
                let on_it = |p: &PagePoint| {
                    e.click(arrow, drag(*p, *p)).unwrap();
                    e.selection_for_test() == [Selected::Mark(MarkRef::Span(link))]
                };
                points(rect).into_iter().find(on_it).map(|_| link)
            });
            let Some(link) = found else { continue };
            assert_eq!(e.selection().len(), 1, "{name}");
            let form = e.form(code::GET_INFO).unwrap();
            let answers = form.answers();
            let before = drawing(&e);
            e.submit(code::GET_INFO, &answers).unwrap();
            assert!(drawing(&e) == before, "{name}: nothing was changed");
            let moved = e.nudge(0, 1, 1.0).unwrap().page.is_some();
            assert_eq!(moved, kind != 2, "{name}");

            let notes = |e: &Editor| e.score().notes.values().map(Vec::len).sum::<usize>();
            let (had, all, faulty) = (notes(&e), count(&e, is_it), faults(e.score()).len());
            e.delete_selection().unwrap();
            assert_eq!(notes(&e), had, "{name}");
            assert_eq!(count(&e, is_it), all - 1, "{name}");
            assert!(e.score().walk().all(|o| o.index != link), "{name}");
            assert!(faults(e.score()).len() <= faulty, "{name}");
            Editor::open(&e.to_bytes().unwrap()).unwrap();
            e.undo();
            assert_eq!(count(&e, is_it), all, "{name}");
            done[kind] += 1;
        }
    }
    assert!(done.iter().all(|&n| n > 1), "{done:?}");
}

/// The Space tool makes room for as much as it is dragged. The space is only shown with Show
/// Invisibles, can be made wider with Get Info, and goes with Clear.
#[test]
fn spaces() {
    let mut e = four_notes();
    let rects = |e: &Editor| {
        let items = select::items(e.score(), None).into_iter();
        let notes = items.filter(|i| matches!(i.what, Selected::Note(_)));
        notes.map(|i| i.rect).collect::<Vec<_>>()
    };
    let before = rects(&e);
    let from = PagePoint {
        page: 0,
        x: (before[1].right + before[2].left) / 2.0,
        y: before[1].top,
    };
    let to = PagePoint {
        x: from.x + 60.0,
        ..from
    };
    let plain = drawing(&e).len();
    e.click(tool_for_code(b'O').unwrap(), drag(from, to))
        .unwrap();
    let after = rects(&e);
    assert!(after[2].left - after[1].left > before[2].left - before[1].left + 30.0);
    assert!(faults(e.score()).is_empty());
    assert_eq!(drawing(&e).len(), plain);
    e.command(code::INVISIBLES, false).unwrap();
    assert!(drawing(&e).len() > plain);

    let e2 = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(drawing(&e2), drawing(&e));
    let space = select::items(e.score(), None)
        .into_iter()
        .find(|i| matches!(i.what, Selected::Mark(MarkRef::Space(_))))
        .unwrap();
    let middle = PagePoint {
        page: 0,
        x: (space.rect.left + space.rect.right) / 2.0,
        y: space.rect.top + 1.0,
    };
    e.click(tool_for_code(ARROW).unwrap(), drag(middle, middle))
        .unwrap();
    assert_eq!(e.selection_for_test(), [space.what]);
    let mut answers = e.form(code::GET_INFO).unwrap().answers();
    let width: i32 = answers[1].parse().unwrap();
    answers[1] = (width + 8).to_string();
    e.submit(code::GET_INFO, &answers).unwrap();
    assert_eq!(e.form(code::GET_INFO).unwrap().answers()[1], answers[1]);
    e.delete_selection().unwrap();
    assert_eq!(count(&e, |d| matches!(d, ObjData::Spacer(_))), 0);
    let again = rects(&e);
    assert!((again[2].left - before[2].left).abs() < 8.0);
}

/// Grace notes are beamed if they are next to each other and all of one duration, and taking
/// the middle ones out leaves beams on both sides.
#[test]
fn grace_note_beams() {
    let (_, mut e) = editors()
        .into_iter()
        .find(|(n, _)| n == "beamed_grace_notes")
        .unwrap();
    let is_beam = |d: &ObjData| matches!(d, ObjData::BeamSet(b) if b.grace != 0);
    let all = count(&e, is_beam);
    let beam = e.score().walk().filter(|o| is_beam(&o.data));
    let subs = |link: Link| e.score().notebeams.get(&link).cloned().unwrap_or_default();
    let syncs = beam.map(|o| subs(o.header.first_sub_obj));
    let syncs = syncs.max_by_key(Vec::len).unwrap();
    let syncs: Vec<Link> = syncs.iter().map(|s| s.bp_sync).collect();
    let select = |e: &mut Editor, syncs: &[Link]| {
        let items = select::items(e.score(), None).into_iter();
        let ours = items.map(|i| i.what);
        let ours = ours.filter(|w| matches!(w, Selected::Note(n) if syncs.contains(&n.sync)));
        let ours: Vec<Selected> = ours.collect();
        e.set_selected(ours);
    };
    let before = drawing(&e);
    select(&mut e, &syncs);
    assert!(e.would_unbeam());
    e.beam_selection().unwrap();
    assert_eq!(count(&e, is_beam), all - 1);
    assert!(!e.would_unbeam());
    e.beam_selection().unwrap();
    assert_eq!(count(&e, is_beam), all);
    assert!(faults(e.score()).is_empty());
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(drawing(&again), drawing(&e));
    // It is about where OG had it.
    let lines = |d: &[RenderCommand]| {
        let beams = d.iter().filter(|c| matches!(c, RenderCommand::Beam { .. }));
        beams.count()
    };
    assert_eq!(lines(&drawing(&e)), lines(&before));
    if syncs.len() > 2 {
        select(&mut e, &[syncs[0], syncs[syncs.len() - 1]]);
        e.beam_selection().unwrap();
        select(&mut e, &[syncs[0], syncs[syncs.len() - 1]]);
        assert!(e.beam_selection().is_err(), "one in between is left out");
    }
}

/// Get Info is about grace notes too.
#[test]
fn info_of_grace_notes() {
    let (_, mut e) = editors()
        .into_iter()
        .find(|(n, _)| n == "beamed_grace_notes")
        .unwrap();
    let grace = |e: &Editor| {
        let items = select::items(e.score(), None).into_iter();
        let mut notes = items.map(|i| i.what);
        notes.find(|w| matches!(w, Selected::Note(n) if super::grace::is_grace(e.score(), n.sync)))
    };
    let what = grace(&e).unwrap();
    e.set_selected(vec![what]);
    let answers = e.form(code::GET_INFO).unwrap().answers();
    e.submit(code::GET_INFO, &answers).unwrap();
    assert_eq!(e.form(code::GET_INFO).unwrap().answers(), answers);
}
