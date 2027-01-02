//! The Master Page and Work on Page Format, on the sample scores.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::{Editor, MouseDrag, Picture};
use super::master::Master;
use super::place::{PagePoint, PageRect};
use super::reformat_tests::bad_structure;
use super::sign_tests::contradictions;
use super::view_tests::{editors, some_editors};
use crate::draw::render_score;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::render::{CommandRenderer, RenderCommand};
use crate::test_scores::least;
use crate::ui::tools::ToolKind;

const MASTER: i32 = 501;
const FORMAT: i32 = 502;

fn drawn(score: &InterpretedScore) -> Vec<RenderCommand> {
    let mut r = CommandRenderer::new();
    render_score(score, &mut r);
    r.commands().to_vec()
}

/// Pitch, duration, voice and staff of all notes and rests
fn notes(score: &InterpretedScore) -> Vec<(u8, i8, i8, i8)> {
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let notes = syncs.flat_map(|o| {
        let mut here: Vec<_> = score.get_notes(o.header.first_sub_obj).to_vec();
        here.sort_by_key(|n| (n.header.staffn, n.voice, n.yd));
        here
    });
    notes
        .map(|n| (n.note_num, n.header.sub_type, n.voice, n.header.staffn))
        .collect()
}

/// The score is as sound as it was, and the same once it has been saved.
fn check(what: &str, old: &InterpretedScore, new: &InterpretedScore) {
    let worse = faults(new).len() > faults(old).len();
    assert!(!worse, "{what}: {:?}", faults(new));
    let bad = bad_structure(new);
    assert!(bad.len() <= bad_structure(old).len(), "{what}: {bad:?}");
    let odd = contradictions(new);
    assert!(odd.len() <= contradictions(old).len(), "{what}: {odd:?}");
    let staves = new.part_infos.last().unwrap().last_staff as usize;
    for o in new.objects.iter() {
        let key = &o.header.first_sub_obj;
        let n = match &o.data {
            ObjData::Staff(_) => new.staffs[key].len(),
            ObjData::Measure(_) => new.measures[key].len(),
            _ => continue,
        };
        assert_eq!((n, o.header.n_entries as usize), (staves, staves), "{what}");
    }
    let bytes = NglWriter::new().write_to_bytes(new).unwrap();
    let again = Editor::open(&bytes).unwrap();
    assert_eq!(drawn(again.score()), drawn(new), "{what}: saved");
}

/// After anything vertical has changed, systems go where the Master Page has them.
fn laid_out(score: &InterpretedScore) -> InterpretedScore {
    let mut m = Master::of(score).unwrap();
    m.drag_staff(m.staves(), 32);
    m.drag_staff(m.staves(), -32);
    m.apply()
}

#[test]
fn parts_come_and_go() {
    let mut like_ours = 0;
    for (name, e) in editors() {
        let score = e.score();
        let untouched = Master::of(score).unwrap();
        assert!(!untouched.is_changed());
        assert_eq!(drawn(&untouched.apply()), drawn(score), "{name}");
        let same = laid_out(score);
        like_ours += (drawn(&same) == drawn(score)) as i32;
        let parts = score.part_infos.len() - 1;
        for before in [None, Some(1), Some(parts)] {
            for staves in [1, 2] {
                let what = format!("{name} {before:?} {staves}");
                let mut m = Master::of(score).unwrap();
                if let Some(p) = before {
                    let p = &score.part_infos[p];
                    m.selected = (p.first_staff..=p.last_staff).collect();
                }
                if m.add_parts(2, staves).is_err() {
                    continue;
                }
                let new = m.apply();
                check(&what, score, &new);
                assert_eq!(new.part_infos.len(), parts + 3, "{what}");
                assert_eq!(notes(&new).len(), notes(score).len(), "{what}");
                // The new parts are the last or just above the selected one.
                let at = before.unwrap_or(parts + 1);
                for _ in 0..2 {
                    let p = m.score.part_infos[at].clone();
                    m.selected = (p.first_staff..=p.last_staff).collect();
                    assert_eq!(m.delete_question(), Ok(None), "{what}");
                    m.delete_part();
                }
                let back = m.apply();
                assert_eq!(notes(&back), notes(score), "{what}");
                assert_eq!(drawn(&back), drawn(&same), "{what}");
            }
        }
    }
    assert!(like_ours > 25, "{like_ours}");
}

#[test]
fn deleted_parts_take_only_their_notes() {
    let mut deleted = 0;
    for (name, e) in editors() {
        let score = e.score();
        for part in 1..score.part_infos.len() {
            let what = format!("{name} {part}");
            let mut m = Master::of(score).unwrap();
            let p = &score.part_infos[part];
            let staves = p.first_staff..=p.last_staff;
            m.selected = staves.clone().collect();
            let Ok(question) = m.delete_question() else {
                assert_eq!(score.part_infos.len(), 2);
                continue;
            };
            let pitches = |s: &InterpretedScore, but: std::ops::RangeInclusive<i8>| {
                let all = notes(s).into_iter().filter(|n| !but.contains(&n.3));
                all.map(|n| (n.0, n.1)).collect::<Vec<_>>()
            };
            let left = pitches(score, staves.clone());
            assert!(question.is_some() || left.len() == notes(score).len());
            m.delete_part();
            let new = m.apply();
            #[allow(clippy::reversed_empty_ranges)]
            let none = 1..=0;
            assert_eq!(pitches(&new, none), left, "{what}");
            check(&what, score, &new);
            deleted += 1;
        }
    }
    assert!(deleted > 20, "{deleted}");
}

#[test]
fn groups_and_sizes() {
    let (mut grouped, mut split) = (0, 0);
    for (name, e) in editors() {
        let score = e.score();
        let staves = score.part_infos.last().unwrap().last_staff;
        let mut m = Master::of(score).unwrap();
        m.selected = (1..=staves).collect();
        if score.part_infos.len() > 2 && !m.has_group() {
            m.group(2, true);
            assert!(m.has_group());
            check(&format!("{name} grouped"), score, &m.apply());
            assert_ne!(drawn(&m.apply()), drawn(score));
            m.ungroup();
            assert!(!m.has_group());
            check(&format!("{name} ungrouped"), score, &m.apply());
            grouped += 1;
        }
        for p in score.part_infos.iter().skip(1) {
            let mut m = Master::of(score).unwrap();
            m.selected = (p.first_staff..=p.last_staff).collect();
            if m.split_part().is_ok() {
                check(&format!("{name} split"), score, &m.apply());
                assert_eq!(notes(&m.apply()), notes(score));
                split += 1;
            }
        }
        let mut m = Master::of(score).unwrap();
        let size = m.staff_size();
        assert!(m.set_staff_size(8, true), "{name}");
        check(&format!("{name} small"), score, &m.apply());
        assert_eq!(m.staff_size(), 8);
        // Smaller notes in the same places
        assert!(size == 8 || drawn(&m.apply()) != drawn(score));
        let mut m = Master::of(score).unwrap();
        m.set_staff_lines(1, false, false);
        check(&format!("{name} lines"), score, &m.apply());
    }
    assert!(grouped > 30 && split > 4, "{grouped} {split}");
}

/// However often the size changes, the notes stay on their lines and spaces.
#[test]
fn sizes_come_and_go() {
    let mut tried = 0;
    for (name, e) in some_editors() {
        if !contradictions(e.score()).is_empty() {
            continue;
        }
        let mut m = Master::of(e.score()).unwrap();
        // From every size to every other
        for (a, b) in (0..81).map(|n| (n / 9, n % 9)) {
            m.set_staff_size(a, false);
            m.set_staff_size(b, false);
        }
        let wrong = contradictions(&m.apply());
        assert!(wrong.is_empty(), "{name}: {:?}", &wrong[..1]);
        tried += 1;
    }
    assert!(tried > 5, "{tried}");
}

/// A new score has a Master Page too, and so does one from a Notelist.
#[test]
fn new_scores_get_parts() {
    let e = Editor::new_score().unwrap();
    assert_eq!(e.score().master_page_list().len(), 6);
    let mut m = Master::of(e.score()).unwrap();
    assert_eq!(m.staves(), 2);
    m.add_parts(3, 1).unwrap();
    let new = m.apply();
    assert_eq!(new.part_infos.len(), 5);
    check("new", e.score(), &new);
}

/// Other paper, with the music on it broken into systems anew
#[test]
fn page_setup() {
    for (name, mut e) in some_editors() {
        let old = e.score().clone();
        let columns = e.page_columns();
        let answers = e.form(219).unwrap().answers();
        e.submit(219, &answers).unwrap();
        assert!(!e.is_changed(), "{name}");
        let wide = old.page_width_pt > old.page_height_pt;
        let answers = ["3", if wide { "0" } else { "1" }, "1"].map(String::from);
        if e.submit(219, &answers).is_err() {
            continue;
        }
        let size = (e.score().page_width_pt, e.score().page_height_pt);
        assert_eq!(size, if wide { (595.0, 842.0) } else { (842.0, 595.0) });
        assert_eq!(notes(e.score()).len(), notes(&old).len(), "{name}");
        check(&name, &old, e.score());
        // A score can have its own.
        assert!(columns == e.page_columns() || columns > 1, "{name}");
        e.submit(218, &["1", "1"].map(String::from)).unwrap();
        assert_eq!(e.page_columns(), e.page_count());
    }
}

pub(super) fn at(x: f32, y: f32) -> PagePoint {
    PagePoint { page: 0, x, y }
}

pub(super) fn mouse(down: PagePoint, up: PagePoint) -> MouseDrag {
    MouseDrag {
        down,
        up,
        pitch_y: up.y,
        accident: 0,
        extend: false,
        add: false,
    }
}

pub(super) fn arrow() -> &'static crate::ui::tools::Tool {
    let tools = crate::ui::tools::palette().into_iter().filter_map(|c| c.0);
    tools
        .into_iter()
        .find(|t| t.kind == ToolKind::Arrow)
        .unwrap()
}

pub(super) fn middle(r: &PageRect) -> PagePoint {
    r.middle()
}

/// As the user does it: open it, select a part, add one, drag a staff and a margin, and
/// leave.
#[test]
fn working_on_the_master_page() {
    for (name, mut e) in some_editors() {
        let before = drawn(e.score());
        e.command(MASTER, false).unwrap();
        assert_eq!((e.mode(), e.page_count()), (1, 1));
        assert!(e.form(MASTER).is_none(), "nothing to ask yet");
        let Picture::Master { systems, .. } = e.picture() else {
            panic!()
        };
        assert!(systems >= 1);
        let mut r = CommandRenderer::new();
        e.picture().draw(&mut r);
        assert!(r.commands().len() > 8);

        // Nothing is selected, so it goes at the bottom.
        let answers = ["1".to_string(), "1".to_string()];
        if e.submit(901, &answers).is_err() {
            continue;
        }
        let m = Master::of(e.score()).unwrap();
        let (top, bottom) = m.staff(1).unwrap();
        let [left, _, right, _] = m.system();
        let on = at((left + right) as f32 / 32.0, (top + bottom) as f32 / 32.0);
        e.click(arrow(), mouse(on, on)).unwrap();
        let there = e.selection();
        if there.is_empty() {
            // The staff is so near the margin that this is a click on that.
            assert!((on.y - m.margins.top as f32).abs() < 5.0, "{name}");
            continue;
        }
        assert!(e.commands().contains(&902) && !e.commands().contains(&code::DOUBLE));
        let down = at(on.x, on.y + 3.0);
        let shown = e.drag_rect(on, down).unwrap();
        assert!((shown.top - there[0].top - 3.0).abs() < 0.2, "{name}");
        e.click(arrow(), mouse(on, down)).unwrap();
        assert!((e.selection()[0].top - shown.top).abs() < 0.2, "{name}");
        // The right margin, 10 points to the left
        let edge = at(m.margins.right as f32 + 1.0, 400.0);
        e.click(arrow(), mouse(edge, at(edge.x - 10.0, 400.0)))
            .unwrap();

        let form = e.form(MASTER).unwrap();
        assert!(e.is_changed() && !e.can_undo());
        assert_eq!(drawn(e.score()), before, "not until it is left");
        let mut discard = Editor::open(&e.to_bytes().unwrap()).unwrap();
        discard.command(MASTER, false).unwrap();
        let old = e.score().clone();
        e.submit(MASTER, &form.answers()).unwrap();
        assert_eq!(e.mode(), 0);
        assert_eq!(e.score().part_infos.len(), old.part_infos.len() + 1);
        check(&name, &old, e.score());
        e.undo();
        assert_eq!(drawn(e.score()), before, "{name}");
    }
}

/// Dragging and hiding staves, and showing them again
#[test]
fn working_on_page_format() {
    let (mut moved, mut hidden) = (0, 0);
    for (name, mut e) in some_editors() {
        let old = e.score().clone();
        e.command(FORMAT, false).unwrap();
        assert_eq!(e.mode(), 2);
        let system = old.walk().find_map(|o| match &o.data {
            ObjData::System(s) => Some(s.system_rect),
            _ => None,
        });
        let system = system.unwrap();
        let y =
            system.top as f32 / 16.0 + old.staffs[&first_staff(&old)][0].staff_top as f32 / 16.0;
        let on = at((system.left + system.right) as f32 / 32.0, y + 3.0);
        e.click(arrow(), mouse(on, on)).unwrap();
        let there = e.selection();
        assert_eq!(there.len(), 1, "{name}");
        let shown = e.drag_rect(on, at(on.x, on.y + 4.0)).unwrap();
        e.click(arrow(), mouse(on, at(on.x, on.y + 4.0))).unwrap();
        check(&name, &old, e.score());
        let p = middle(&shown);
        e.click(arrow(), mouse(p, p)).unwrap();
        assert_eq!(e.selection().len(), 1, "{name}");
        moved += (e.selection()[0].top > there[0].top + 3.0) as i32;

        if !e.commands().contains(&1301) {
            continue;
        }
        let before = drawn(e.score());
        if e.command(1301, true).is_err() {
            continue;
        }
        check(&format!("{name} hidden"), &old, e.score());
        assert_ne!(drawn(e.score()), before, "{name}");
        let staff = first_staff(e.score());
        let next = e.score().staffs[&staff]
            .iter()
            .find(|s| s.visible)
            .unwrap()
            .clone();
        let top = system.top as f32 / 16.0 + next.staff_top as f32 / 16.0;
        let on = at(on.x, top + 3.0);
        e.click(arrow(), mouse(on, on)).unwrap();
        assert!(e.commands().contains(&1302), "{name}");
        e.command(1302, true).unwrap();
        check(&format!("{name} shown"), &old, e.score());
        hidden += 1;
    }
    assert!(
        moved > least(20) as i32 && hidden > least(10) as i32,
        "{moved} {hidden}"
    );
}

fn first_staff(score: &InterpretedScore) -> crate::basic_types::Link {
    let staff = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
    staff.unwrap().header.first_sub_obj
}

/// What the parts of a score are: their staves, their voices, braces and barlines
fn parts(score: &InterpretedScore) -> impl PartialEq + std::fmt::Debug {
    let infos = |p: &[crate::obj_types::PartInfo]| {
        let all = p.iter().skip(1).map(|p| (p.first_staff, p.last_staff));
        all.collect::<Vec<_>>()
    };
    let connects = score.connects.iter().map(|(&key, all)| {
        let all = all.iter().filter(|c| c.conn_level != 0);
        let mut all: Vec<_> = all
            .map(|c| (c.staff_above, c.staff_below, c.conn_level, c.xd))
            .collect();
        all.sort_unstable();
        (key, all)
    });
    let bars = score.measures.iter().map(|(&key, all)| {
        let all = all.iter();
        let all = all.map(|m| (m.header.staffn, m.conn_above, m.conn_staff));
        (key, all.collect::<Vec<_>>())
    });
    let voices = super::parts::VOICE_TAB;
    let voices = &score.score_header_raw.as_ref().unwrap()[voices..voices + 202];
    (
        (infos(&score.part_infos), infos(&score.master_part_infos)),
        connects.collect::<std::collections::BTreeMap<_, _>>(),
        bars.collect::<std::collections::BTreeMap<_, _>>(),
        // Their parts and roles. The numbers of extra voices within a part are given anew. What
        // isn't used can have anything in it.
        voices
            .chunks(2)
            .skip(1)
            .take_while(|v| v[0] > 0)
            .map(|v| [v[0], v[1] & 0xE0])
            .collect::<Vec<_>>(),
    )
}

#[test]
fn parts_are_combined() {
    let (mut combined, mut whole_again) = (0, 0);
    for (name, e) in editors() {
        let score = e.score();
        let n = score.part_infos.len() - 1;
        let staves = |a: usize, b: usize| {
            (score.part_infos[a].first_staff..=score.part_infos[b].last_staff).collect()
        };
        for (a, b) in [(1, 2), (n.max(2) - 1, n), (1, n)] {
            if a >= b || b > n {
                continue;
            }
            let mut m = Master::of(score).unwrap();
            m.selected = staves(a, b);
            if m.has_group() {
                assert!(m.combine_parts().is_err());
                m.ungroup();
            }
            m.combine_parts().unwrap();
            let new = m.apply();
            let what = format!("{name} {a} and {b}");
            check(&what, score, &new);
            assert_eq!(notes(&new), notes(score), "{what}");
            assert_eq!(new.part_infos.len(), score.part_infos.len() - (b - a));
            // Every note's voice is of the part that its staff is in.
            let table = super::parts::VOICE_TAB;
            let voices = |s: &InterpretedScore| s.score_header_raw.as_ref().unwrap().clone();
            let (old, now) = (voices(score), voices(&new));
            for note in new.notes.values().flatten() {
                let at = table + 2 * note.voice as usize;
                let part = |s: &InterpretedScore, v: &[u8]| {
                    let staff = note.header.staffn;
                    let p = s.part_infos.get(v[at] as usize);
                    p.is_some_and(|p| p.first_staff <= staff && staff <= p.last_staff)
                };
                assert!(!part(score, &old) || part(&new, &now), "{what}");
            }
            // One brace and one barline
            for all in new.connects.values() {
                let (top, bottom) = (new.part_infos[a].first_staff, new.part_infos[a].last_staff);
                let ours = all.iter().filter(|c| c.conn_level == 7);
                let ours = ours.filter(|c| c.staff_below >= top && c.staff_above <= bottom);
                let ours: Vec<_> = ours.map(|c| (c.staff_above, c.staff_below)).collect();
                assert_eq!(ours, [(top, bottom)], "{what}");
            }
            combined += 1;
        }
        // Split, and put together again
        for part in 1..=n {
            let mut m = Master::of(score).unwrap();
            m.selected = staves(part, part);
            let before = parts(&m.apply());
            if m.split_part().is_err() {
                continue;
            }
            m.selected = staves(part, part);
            m.ungroup();
            m.combine_parts().unwrap();
            assert!(parts(&m.apply()) == before, "{name} {part}");
            whole_again += 1;
        }
    }
    println!("{combined} combined, {whole_again} split and combined");
    assert!(combined > 20 && whole_again > 2, "{combined} {whole_again}");
}

#[test]
fn parts_are_combined_by_the_command() {
    let mut n = 0;
    for (name, mut e) in some_editors() {
        let Some(form) = e
            .form(code::COMBINE)
            .filter(|_| e.score().part_infos.len() > 2)
        else {
            assert!(!e.commands().contains(&code::COMBINE));
            continue;
        };
        let old = e.score().clone();
        let mut answers = form.answers();
        (answers[0], answers[1]) = ("0".into(), "1".into());
        // To a score of its own, which leaves this one as it is
        answers[2] = "1".into();
        e.submit(code::COMBINE, &answers)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(notes(e.score()), notes(&old));
        let [(_, new)] = &e.take_extracted()[..] else {
            panic!("{name}: one score");
        };
        let staves = old.part_infos[2].last_staff;
        let sounding = |s: &InterpretedScore| {
            let all = notes(s).into_iter().filter(|n| n.0 > 0 && n.3 <= staves);
            all.map(|n| (n.0, n.1, n.3)).collect::<Vec<_>>()
        };
        assert_eq!(new.score().part_infos.len(), 2, "{name}");
        assert_eq!(sounding(new.score()), sounding(&old), "{name}");

        answers[2] = "0".into();
        if e.submit(code::COMBINE, &answers).is_err() {
            // In a group
            assert_eq!(e.score().part_infos.len(), old.part_infos.len());
            continue;
        }
        assert_eq!(e.score().part_infos.len(), old.part_infos.len() - 1);
        e.undo();
        assert_eq!(e.score().part_infos.len(), old.part_infos.len());
        n += 1;
    }
    assert!(n > 0);
}

/// A voice that the score's table doesn't have, as after some undoing, doesn't become that of another staff.
#[test]
fn unknown_voices_stay_apart() {
    let mut score = {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wedding_01_mothers.ngl"
        );
        Editor::open(&std::fs::read(file).unwrap())
            .unwrap()
            .score()
            .clone()
    };
    let staves = Master::of(&score).unwrap().staves();
    let voice = staves + 1;
    let first = score
        .notes
        .values_mut()
        .flatten()
        .find(|n| n.header.staffn == 1);
    first.unwrap().voice = voice;
    let mut master = Master::of(&score).unwrap();
    master.selected = [2].into();
    master.add_parts(1, 1).unwrap();
    let new = master.apply();
    let mut staff_of = std::collections::BTreeMap::new();
    for n in new.notes.values().flatten() {
        let staffn = *staff_of.entry(n.voice).or_insert(n.header.staffn);
        assert_eq!(staffn, n.header.staffn, "voice {}", n.voice);
    }
    assert_eq!(staff_of.len() as i8, voice);
}

/// A staff can be smaller than the others, with all that is on it, and stays so in files.
#[test]
fn staves_of_two_sizes() {
    use crate::render::{CommandRenderer, RenderCommand};
    let heights = |score: &InterpretedScore| {
        let mut staves = score.staffs.values().next().unwrap().clone();
        staves.sort_by_key(|s| s.staffn);
        staves.iter().map(|s| s.staff_height).collect::<Vec<_>>()
    };
    // The sizes of the font that noteheads are in
    let sizes = |score: &InterpretedScore| {
        let mut r = CommandRenderer::new();
        crate::draw::render_score(score, &mut r);
        let (mut now, mut all) = (0, std::collections::BTreeSet::new());
        for c in r.commands() {
            match c {
                RenderCommand::SetMusicSize(size) => now = (size * 10.0) as i32,
                RenderCommand::MusicChar { .. } => {
                    all.insert(now);
                }
                _ => {}
            }
        }
        all.len()
    };
    let mut tried = 0;
    for (name, e) in some_editors() {
        let staves = e.score().part_infos.last().unwrap().last_staff;
        let old = heights(e.score());
        let tabs = crate::tablature::tab_staves(e.score());
        if staves < 2 || !tabs.is_empty() || old.iter().any(|h| *h != old[0]) {
            continue;
        }
        let places = |score: &InterpretedScore| {
            let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
            syncs.map(|o| o.header.xd).collect::<Vec<_>>()
        };
        let (before, music) = (places(e.score()), notes(e.score()));
        let mut m = Master::of(e.score()).unwrap();
        let size = (m.staff_size() + 2).min(8);
        if size - m.staff_size() < 2 {
            continue;
        }
        m.selected = [1].into();
        m.set_selected_size(size);
        let new = m.apply();
        check(&name, e.score(), &new);
        let small = heights(&new);
        assert!(
            small[0] < old[0] && small[1..] == old[1..],
            "{name}: {small:?}"
        );
        assert_eq!((places(&new), notes(&new)), (before, music), "{name}");
        assert_eq!((sizes(e.score()), sizes(&new)), (1, 2), "{name}");
        assert_eq!(crate::context::main_staff(&new), 2);
        let bytes = crate::ngl::writer::NglWriter::new()
            .write_to_bytes(&new)
            .unwrap();
        let again = Editor::open(&bytes).unwrap();
        assert_eq!(heights(again.score()), small, "{name}");
        let (again, _) = Editor::open_musicxml(again.to_musicxml("").as_bytes()).unwrap();
        let again = heights(again.score());
        assert!(again[0] < again[1], "{name}: {again:?}");
        tried += 1;
    }
    assert!(tried > 2, "{tried}");
}
