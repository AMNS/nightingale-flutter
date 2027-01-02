//! Reformatting, justifying and respacing the sample scores.

use super::clipboard_tests::faults;
use super::editor::{Editor, PasteProblem};
use super::reformat::{
    measures_in, move_measures, move_system, reformat, CantReformat, Reformat, Reformatted, Way,
};
use super::sign_tests::{contradictions, pitches, read, samples, some_samples};
use super::{EditOp, EditSession, NoteRef};
use crate::basic_types::{Link, NILINK};
use crate::draw::draw_high_level::render_score;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::render::CommandRenderer;
use crate::test_scores::least;
use crate::time_stamps::{end_meas_search, measure_of};

fn of_kind(score: &InterpretedScore, is_it: fn(&ObjData) -> bool) -> Vec<Link> {
    let all = score.walk().filter(|o| is_it(&o.data));
    all.map(|o| o.index).collect()
}

pub(super) fn systems(score: &InterpretedScore) -> Vec<Link> {
    of_kind(score, |d| matches!(d, ObjData::System(_)))
}

pub(super) fn pages(score: &InterpretedScore) -> Vec<Link> {
    of_kind(score, |d| matches!(d, ObjData::Page(_)))
}

/// Each sync, and when it is in the score.
fn times(score: &InterpretedScore) -> Vec<(Link, i32)> {
    let mut measure = 0;
    let mut all = Vec::new();
    for o in score.walk() {
        match &o.data {
            ObjData::Measure(m) => measure = m.l_time_stamp,
            ObjData::Sync(s) => all.push((o.index, measure + s.time_stamp as i32)),
            _ => {}
        }
    }
    all
}

/// Everything that is drawn.
pub(super) fn drawing(score: &InterpretedScore) -> Vec<String> {
    let mut renderer = CommandRenderer::new();
    render_score(score, &mut renderer);
    let all = renderer.commands().iter();
    all.map(|c| format!("{c:?}")).collect()
}

/// The links of pages, systems, staves and measures that are wrong.
pub(super) fn bad_structure(score: &InterpretedScore) -> Vec<String> {
    let mut wrong = Vec::new();
    let (mut page, mut system, mut measure) = (NILINK, NILINK, NILINK);
    let mut after_page = false;
    for o in score.walk() {
        match &o.data {
            ObjData::Page(_) => after_page = true,
            ObjData::System(_) => after_page = false,
            ObjData::Clef(_) | ObjData::KeySig(_) | ObjData::TimeSig(_) if after_page => {
                wrong.push(format!("L{} is in no system", o.index));
            }
            _ => {}
        }
        let ok = match &o.data {
            ObjData::Page(p) => std::mem::replace(&mut page, o.index) == p.l_page,
            ObjData::System(s) => {
                std::mem::replace(&mut system, o.index) == s.l_system && s.page_l == page
            }
            ObjData::Measure(m) => {
                std::mem::replace(&mut measure, o.index) == m.l_measure && m.system_l == system
            }
            ObjData::Staff(s) => s.system_l == system,
            _ => true,
        };
        if !ok {
            wrong.push(format!("L{}", o.index));
        }
    }
    wrong
}

fn all_ways(score: &InterpretedScore) -> Vec<(&'static str, Reformat)> {
    let usual = Reformat::usual(score);
    vec![
        ("as many as fit", usual),
        (
            "one",
            Reformat {
                measures: Some(1),
                ..usual
            },
        ),
        (
            "at most three, justified",
            Reformat {
                measures: Some(3),
                justify: true,
                ..usual
            },
        ),
        (
            "exactly five",
            Reformat {
                measures: Some(5),
                exactly: true,
                ..usual
            },
        ),
        (
            "one system to a page",
            Reformat {
                systems: false,
                systems_per_page: Some(1),
                title_margin: 20,
                ..usual
            },
        ),
    ]
}

pub(super) fn reformat_all(
    score: &mut InterpretedScore,
    how: &Reformat,
) -> Result<Reformatted, CantReformat> {
    let all = systems(score);
    reformat(score, all[0], all[all.len() - 1], how)
}

#[test]
fn reformatting_keeps_the_music() {
    let mut changed = 0;
    let mut refused = Vec::new();
    for (name, score) in some_samples() {
        let score = super::EditSession::new(score).score().clone();
        let sounding = pitches(&score);
        let when = times(&score);
        let before = contradictions(&score).len();
        let had = faults(&score).len();
        for (way, how) in all_ways(&score) {
            let name = format!("{name}, {way}");
            let mut new = score.clone();
            let done = match reformat_all(&mut new, &how) {
                Ok(done) => done,
                Err(e) => {
                    refused.push((name, e));
                    continue;
                }
            };
            changed += done.changed as usize;
            if done.changed {
                new.heaps_raw = None;
            }
            assert!(pitches(&new) == sounding, "{name}");
            assert!(times(&new) == when, "{name}");
            let wrong = contradictions(&new);
            assert!(wrong.len() <= before, "{name}: {wrong:#?}");
            let wrong = faults(&new);
            assert!(wrong.len() <= had, "{name}: {wrong:#?}");
            assert_eq!(bad_structure(&new), Vec::<String>::new(), "{name}");
            // Nothing below the bottom of a page, and no empty pages.
            let height = new.page_height_pt * 16.0;
            for s in systems(&new) {
                let Some(ObjData::System(s)) = new.get(s).map(|o| &o.data) else {
                    unreachable!()
                };
                assert!((s.system_rect.bottom as f32) < height, "{name}");
            }
            let holders = systems(&new);
            let used: std::collections::BTreeSet<_> = holders
                .iter()
                .map(|&s| super::place::page_of(&new, s))
                .collect();
            assert_eq!(used.len(), pages(&new).len(), "{name}");
            if let Some(most) = how.measures {
                for &s in &holders {
                    let real = measures_in(&new, s).into_iter();
                    let real = real.filter(|&m| !super::barlines::is_fake(&new, m));
                    assert!(real.count() <= most as usize, "{name}");
                }
            }
            // It can be saved.
            let saved = read(&NglWriter::new().write_to_bytes(&new).unwrap());
            let (a, b) = (drawing(&new), drawing(&saved));
            assert_eq!(a.len(), b.len(), "{name}");
            let moved = a.iter().zip(&b).find(|(a, b)| a != b);
            assert_eq!(moved, None, "{name}");
        }
    }
    println!("{refused:#?}");
    assert!(changed > least(150), "{changed}");
}

fn open(name: &str) -> Editor {
    let path = format!("{}/tests/fixtures/{name}.ngl", env!("CARGO_MANIFEST_DIR"));
    Editor::open(&std::fs::read(path).unwrap()).unwrap()
}

/// Where the last barline of each system is, if nothing comes after it, and the right end.
fn right_ends(score: &InterpretedScore) -> Vec<(i32, i32)> {
    let ends = systems(score).into_iter().filter_map(|s| {
        let last = *measures_in(score, s).last().unwrap();
        let header = &score.get(last).unwrap().header;
        let ends_it = end_meas_search(score, last) == header.right;
        ends_it.then(|| (header.xd as i32, super::reformat::staff_length(score, s)))
    });
    ends.collect()
}

#[test]
fn justified_systems_are_full() {
    let mut editor = open("wedding_12_swiss_ann");
    let three = Reformat {
        measures: Some(3),
        ..Reformat::usual(editor.score())
    };
    editor.select_all();
    assert!(editor.reformat_range().unwrap().has_first);
    let done = editor.reformat(&three, false).unwrap();
    assert!(done.page == Some(0) && done.note.is_empty());
    let ragged = right_ends(editor.score());
    let short = |ends: &[(i32, i32)]| ends.iter().filter(|e| e.0 < e.1 - 200).count();
    assert!(short(&ragged) > ragged.len() / 2, "{ragged:?}");

    editor.select_all();
    // It would take a lot of stretching.
    assert!(matches!(editor.justify(false), Err(PasteProblem::Ask(_))));
    let done = editor.justify(true).unwrap();
    let full = right_ends(editor.score());
    // Four have so little in them that not even five times the normal spacing is enough.
    assert_eq!(short(&full), 4, "{full:?}");
    assert!(done.note.contains("can't justify"), "{}", done.note);
    // Each measure starts after the one before, and what is in it is inside.
    for s in systems(editor.score()) {
        let measures = measures_in(editor.score(), s);
        let xd = |l: Link| editor.score().get(l).unwrap().header.xd;
        assert!(measures.windows(2).all(|w| xd(w[0]) < xd(w[1])));
    }
    let two_undos = [editor.undo(), editor.undo(), editor.undo()];
    assert_eq!(two_undos, [Some(0), Some(0), None]);
}

#[test]
fn respacing_asks_before_it_reformats() {
    let mut editor = open("wedding_12_swiss_ann");
    let sounding = pitches(editor.score());
    let before = systems(editor.score()).len();
    editor.select_all();
    let (least, most) = editor.spacing().unwrap();
    assert!(0 < least && least <= most, "{least} {most}");
    assert!(matches!(
        editor.respace(200, false),
        Err(PasteProblem::Ask(_))
    ));
    assert!(!editor.can_undo());
    editor.respace(200, true).unwrap();
    assert!(systems(editor.score()).len() > before + 5);
    assert!(pitches(editor.score()) == sounding);
    editor.select_all();
    assert_eq!(editor.spacing(), Some((200, 200)));
    editor.undo();
    assert_eq!(systems(editor.score()).len(), before);

    // Closer together, everything still fits, so there is nothing to ask.
    editor.select_all();
    editor.respace(30, false).unwrap();
    assert_eq!(systems(editor.score()).len(), before);
    editor.select_all();
    editor
        .reformat(&Reformat::usual(editor.score()), false)
        .unwrap();
    assert!(systems(editor.score()).len() < before);
    assert!(pitches(editor.score()) == sounding);
}

#[test]
fn a_big_paste_gets_the_room_it_needs() {
    let mut editor = open("wedding_12_swiss_ann");
    let before = systems(editor.score()).len();
    editor.select_all();
    editor.copy().unwrap();
    // At the end of the selection, in place of everything
    editor.paste(false).unwrap();
    editor.paste(false).unwrap();
    assert_eq!(faults(editor.score()), Vec::<String>::new());
    editor.select_all();
    editor.respace(80, true).unwrap();
    assert!(systems(editor.score()).len() > before);
    assert_eq!(faults(editor.score()), Vec::<String>::new());
    let ends = right_ends(editor.score());
    assert!(ends.iter().all(|e| e.0 <= e.1 + 32), "{ends:?}");
}

/// Every beam: which it is, whether it is half of one, and if so whether the first.
fn beams(score: &InterpretedScore) -> Vec<(Link, u8, u8)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::BeamSet(b) => Some((o.index, b.cross_system, b.first_system)),
        _ => None,
    });
    all.collect()
}

/// Notes of voice 1 that could be beamed together, from the last `n` of a measure to the
/// first `n` of the next.
fn across_a_barline(score: &InterpretedScore, n: usize) -> Option<Vec<NoteRef>> {
    let mut run: Vec<(NoteRef, Link)> = Vec::new();
    for o in score.walk() {
        let ObjData::Sync(_) = o.data else { continue };
        let notes = &score.notes[&o.header.first_sub_obj];
        let Some(index) = notes.iter().position(|n| n.voice == 1) else {
            continue;
        };
        let note = &notes[index];
        if note.rest || note.in_chord || note.beamed || note.header.sub_type < 5 {
            run.clear();
            continue;
        }
        let sync = o.index;
        run.push((NoteRef { sync, index }, measure_of(score, sync)?));
        if let Some(from) = run.len().checked_sub(2 * n) {
            let last = &run[from..];
            let (a, b) = last.split_at(n);
            let same = |v: &[(NoteRef, Link)]| v.iter().all(|x| x.1 == v[0].1);
            if same(a) && same(b) && a[0].1 != b[0].1 {
                return Some(last.iter().map(|r| r.0).collect());
            }
        }
    }
    None
}

#[test]
fn beams_across_a_break_are_divided_and_joined_again() {
    let mut tried = [0; 2];
    for (name, score) in samples() {
        for n in [1, 2] {
            let mut session = EditSession::new(score.clone());
            // Free all notes first, so that there are enough to choose from.
            let mut all = Vec::new();
            for o in session.score().walk() {
                if let ObjData::Sync(_) = o.data {
                    let count = session.score().notes[&o.header.first_sub_obj].len();
                    all.extend((0..count).map(|index| NoteRef {
                        sync: o.index,
                        index,
                    }));
                }
            }
            if session.apply(EditOp::Unbeam(all)).is_err() {
                continue;
            }
            let Some(notes) = across_a_barline(session.score(), n) else {
                continue;
            };
            // Not if there is a system break there already.
            let before = beams(session.score()).len();
            let beamed = session.apply(EditOp::Beam(notes));
            let old = beams(session.score());
            if beamed.is_err() || old.len() != before + 1 {
                continue;
            }
            let whole = |b: &&(Link, u8, u8)| b.1 == 0;
            let count = old.iter().filter(whole).count();

            let mut new = session.score().clone();
            let one = Reformat {
                measures: Some(1),
                ..Reformat::usual(&new)
            };
            let done = reformat_all(&mut new, &one).unwrap();
            let now = beams(&new);
            assert_eq!(now.iter().filter(whole).count(), count - 1, "{name}");
            let halves: Vec<_> = now.iter().filter(|b| b.1 != 0).map(|b| b.2).collect();
            // One note on each side is not enough for a half, so those get flags.
            let expected: &[u8] = if n == 1 { &[] } else { &[1, 0] };
            assert_eq!(halves, expected, "{name}");
            assert_eq!(done.truncated.beams, (n == 1) as usize, "{name}");
            assert!(faults(&new).len() <= faults(&score).len(), "{name}");
            if n == 2 {
                let usual = Reformat::usual(&new);
                reformat_all(&mut new, &usual).unwrap();
                let now = beams(&new);
                let halves = now.iter().filter(|b| b.1 != 0).count();
                // Unless there is a break there again
                assert!(halves == 0 && now.len() == count || halves == 2, "{name}");
                tried[1] += (halves == 0) as usize;
            } else {
                tried[0] += 1;
            }
        }
    }
    assert!(tried.iter().all(|t| *t > 1), "{tried:?}");
}

/// Most of the samples were last laid out by OG's own Reformat, so there is nothing to do to
/// them. The rest have systems that were squeezed later, or other margins.
#[test]
fn what_og_laid_out_stays_as_it_is() {
    let all = samples();
    let count = all.len();
    let mut changed = Vec::new();
    for (name, mut score) in all {
        let usual = Reformat::usual(&score);
        if reformat_all(&mut score, &usual).unwrap().changed {
            changed.push(name);
        }
    }
    assert!(count - changed.len() >= 44, "{changed:?}");
}

/// `score` after a move: the same music, sound links, and the same drawing once saved.
fn check_moved(name: &str, old: &InterpretedScore, new: &mut InterpretedScore) {
    new.heaps_raw = None;
    let (a, b) = (pitches(new), pitches(old));
    let other = a.iter().zip(&b).find(|(a, b)| a != b);
    assert_eq!((other, a.len()), (None, b.len()), "{name}");
    assert!(times(new) == times(old), "{name}");
    let wrong = contradictions(new);
    assert!(
        wrong.len() <= contradictions(old).len(),
        "{name}: {wrong:#?}"
    );
    let wrong = faults(new);
    assert!(wrong.len() <= faults(old).len(), "{name}: {wrong:#?}");
    assert_eq!(bad_structure(new), Vec::<String>::new(), "{name}");
    let saved = read(&NglWriter::new().write_to_bytes(new).unwrap());
    let (a, b) = (drawing(new), drawing(&saved));
    assert_eq!(a.len(), b.len(), "{name}");
    let moved = a.iter().zip(&b).find(|(a, b)| a != b);
    assert_eq!(moved, None, "{name}");
}

/// Whether a measure has no notes or rests. What is attached to its barline doesn't count.
fn is_quiet(score: &InterpretedScore, measure: Link) -> bool {
    let end = end_meas_search(score, measure);
    let inside = super::reformat::range(score, measure, end);
    let sync = |l: &Link| {
        score
            .get(*l)
            .is_some_and(|o| matches!(o.data, ObjData::Sync(_)))
    };
    !inside.iter().any(sync)
}

/// How many measures of each system have notes or rests.
fn used(score: &InterpretedScore) -> Vec<usize> {
    let real = |s: Link| {
        let all = measures_in(score, s).into_iter();
        all.filter(|&m| !is_quiet(score, m)).count()
    };
    systems(score).into_iter().map(real).collect()
}

#[test]
fn measures_move_to_the_systems_around() {
    let mut tried = [0; 3];
    for (name, score) in some_samples() {
        let score = EditSession::new(score).score().clone();
        let all = systems(&score);
        let had = used(&score);
        let some = [0, 1, all.len() / 2, all.len() - 1];
        for i in std::collections::BTreeSet::from(some) {
            let Some(&system) = all.get(i) else { continue };
            let measures = measures_in(&score, system);
            if had[i] < 2 {
                continue;
            }
            if i > 0 && !is_quiet(&score, measures[0]) {
                let name = format!("{name}, first of system {i} up");
                let mut new = score.clone();
                move_measures(&mut new, measures[0], measures[0], Way::Up).expect(&name);
                check_moved(&name, &score, &mut new);
                let now = used(&new);
                // Without a barline at the end of the system before, it goes on there, after a
                // cautionary time signature if there is one.
                let before = *measures_in(&score, all[i - 1]).last().unwrap();
                let more = is_quiet(&score, before) as usize;
                let wanted = (had[i - 1] + more, had[i] - 1);
                assert_eq!((now[i - 1], now[i]), wanted, "{name}");
                assert_eq!(pages(&new).len(), pages(&score).len(), "{name}");
                tried[0] += 1;
            }
            let last = *measures.iter().rfind(|&&m| !is_quiet(&score, m)).unwrap();
            let end = *measures.last().unwrap();
            let name = format!("{name}, last of system {i} down");
            let mut new = score.clone();
            move_measures(&mut new, last, end, Way::Down).expect(&name);
            check_moved(&name, &score, &mut new);
            let now = used(&new);
            if i + 1 < all.len() {
                assert_eq!((now[i], now[i + 1]), (had[i] - 1, had[i + 1] + 1), "{name}");
                assert_eq!(pages(&new).len(), pages(&score).len(), "{name}");
                tried[1] += 1;
            } else {
                assert_eq!((now[i], now[i + 1]), (had[i] - 1, 1), "{name}");
                tried[2] += 1;
            }
            // Where nothing was moved, nothing changed.
            assert_eq!(
                now[..i.saturating_sub(1)],
                had[..i.saturating_sub(1)],
                "{name}"
            );
        }
    }
    println!("{tried:?}");
    assert!(tried.iter().all(|&n| n > least(20)), "{tried:?}");
}

#[test]
fn systems_move_to_the_pages_around() {
    let per_page = |score: &InterpretedScore| {
        let mut n = vec![0; pages(score).len()];
        for s in systems(score) {
            n[super::place::page_of(score, s)] += 1;
        }
        n
    };
    let mut tried = [0; 3];
    for (name, score) in some_samples() {
        let score = EditSession::new(score).score().clone();
        let all = systems(&score);
        let had = per_page(&score);
        let page = |s: Link| super::place::page_of(&score, s);
        for pair in all.windows(2).filter(|w| page(w[0]) != page(w[1])) {
            for (system, way) in [(pair[1], Way::Up), (pair[0], Way::Down)] {
                let name = format!("{name}, {way:?} from page {}", page(system));
                let mut new = score.clone();
                let from = page(system);
                if had[from] == 1 {
                    let result = move_system(&mut new, system, way);
                    assert_eq!(result, Err(CantReformat::OnlySystem), "{name}");
                    tried[2] += 1;
                    continue;
                }
                move_system(&mut new, system, way).expect(&name);
                check_moved(&name, &score, &mut new);
                let mut wanted = had.clone();
                wanted[from] -= 1;
                wanted[if way == Way::Up { from - 1 } else { from + 1 }] += 1;
                assert_eq!(per_page(&new), wanted, "{name}");
                assert_eq!(systems(&new), all, "{name}");
                tried[(way == Way::Down) as usize] += 1;
            }
        }
    }
    println!("{tried:?}");
    assert!(tried[0] > 10 && tried[1] > 10, "{tried:?}");
}

/// Wherever measures are moved to, they have the clefs, keys and meters they had.
#[test]
fn moved_measures_keep_the_signs_in_effect() {
    use super::sign_tests::contradictions;
    let mut wrong = Vec::new();
    for (name, score) in some_samples() {
        let old = contradictions(&score);
        // What is wrong in a file can be copied.
        if !old.is_empty() {
            continue;
        }
        for system in systems(&score) {
            let measures = measures_in(&score, system);
            for &m in &measures {
                let ways = [
                    (measures[0], m, Way::Up),
                    (m, measures[measures.len() - 1], Way::Down),
                ];
                for (first, last, way) in ways {
                    let mut new = score.clone();
                    if move_measures(&mut new, first, last, way).is_err() {
                        continue;
                    }
                    if let Some(found) = contradictions(&new).first() {
                        wrong.push(format!("{name} L{first}-L{last} {way:?}: {found}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

/// A line or a slur can be dragged from the last note of a page to the first of the next, and is drawn on both.
#[test]
fn lines_and_slurs_go_to_the_next_page() {
    use super::{editor::MouseDrag, select};
    use crate::render::RenderCommand;
    use crate::ui::tools::{ToolKind, TOOLS};
    let note = |step: &str| {
        format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>half</type></note>")
    };
    let bar = |i: usize| {
        let first = "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>";
        let first = if i == 1 { first } else { "" };
        format!(
            "<measure number=\"{i}\">{first}{}{}</measure>",
            note("E"),
            note("G")
        )
    };
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\">{}{}</part></score-partwise>",
        bar(1),
        bar(2)
    );
    let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let how = Reformat {
        measures: Some(1),
        exactly: true,
        anew: true,
        systems_per_page: Some(1),
        ..Reformat::usual(e.score())
    };
    e.select_all();
    e.reformat(&how, true).unwrap();
    let notes: Vec<NoteRef> = times(e.score())
        .iter()
        .map(|(sync, _)| NoteRef {
            sync: *sync,
            index: 0,
        })
        .collect();
    let at = |e: &Editor, i: usize| {
        let rects = select::rects_of(e.score(), select::Selected::Note(notes[i]));
        rects[0].middle()
    };
    let (down, up) = (at(&e, 1), at(&e, 2));
    assert_eq!((down.page, up.page), (0, 1));
    // How many of something there are on each page
    let count = |e: &Editor, is: fn(&RenderCommand) -> bool| -> Vec<usize> {
        let mut r = CommandRenderer::new();
        render_score(e.score(), &mut r);
        let all = r.take_commands();
        let pages = all.split(|c| c.name() == "EndPage");
        let counts = pages.map(|p| p.iter().filter(|c| is(c)).count());
        counts.take(2).collect()
    };
    for (is_it, is) in [
        (
            (|k| matches!(k, ToolKind::Line)) as fn(&ToolKind) -> bool,
            (|c| matches!(c, RenderCommand::Line { .. })) as fn(&RenderCommand) -> bool,
        ),
        (
            |k| matches!(k, ToolKind::Slur(None)),
            |c| c.name() == "Slur",
        ),
    ] {
        let tool = TOOLS.iter().find(|t| is_it(&t.kind)).unwrap();
        let before = count(&e, is);
        let drag = |up| MouseDrag {
            down,
            pitch_y: down.y,
            accident: 0,
            up,
            extend: false,
            add: false,
        };
        e.click(tool, drag(up)).unwrap();
        let after = count(&e, is);
        assert!(
            after.len() == 2 && after.iter().zip(&before).all(|(a, b)| a > b),
            "{before:?} {after:?}"
        );
        // And it is there again from a file.
        let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!(count(&again, is), after);
        assert!(faults(e.score()).is_empty());
    }
}
