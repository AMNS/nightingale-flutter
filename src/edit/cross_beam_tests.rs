//! Beams across staves and across systems.

use super::clipboard_tests::faults;
use super::record_tests::four_notes;
use super::spans::{beam_line, main_note, members, other_half};
use super::view_tests::editors;
use super::{drag, EditOp, EditSession, NewNote, NoteRef};
use crate::basic_types::Link;
use crate::defs::{EIGHTH_L_DUR, SIXTEENTH_L_DUR};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::reader::NglFile;
use crate::ngl::writer::NglWriter;
use crate::obj_types::BeamSet;
use crate::render::{CommandRenderer, RenderCommand};

fn beams(score: &InterpretedScore) -> Vec<(Link, BeamSet)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::BeamSet(b) => Some((o.index, b.clone())),
        _ => None,
    });
    all.collect()
}

fn beam_lines(score: &InterpretedScore) -> Vec<[f32; 5]> {
    let mut drawing = CommandRenderer::new();
    crate::draw::render_score(score, &mut drawing);
    let lines = drawing.commands().iter().filter_map(|c| match c {
        RenderCommand::Beam {
            x0,
            y0,
            x1,
            y1,
            thickness,
            ..
        } => Some([*x0, *y0, *x1, *y1, *thickness]),
        _ => None,
    });
    lines.collect()
}

/// Notes of the first voice that go back and forth between two staves
fn back_and_forth(l_durs: &[i8]) -> (EditSession, Vec<NoteRef>) {
    let mut session = EditSession::new(four_notes().score().clone());
    let syncs: Vec<Link> = {
        let syncs = session.score().walk();
        let syncs = syncs.filter(|o| matches!(o.data, ObjData::Sync(_)));
        syncs.map(|o| o.index).collect()
    };
    let before = session.score().get(syncs[0]).unwrap().header.left;
    let first = session.score().get(before).unwrap().header.right;
    let mut notes = Vec::new();
    for (i, &l_dur) in l_durs.iter().enumerate() {
        let note = NewNote {
            staffn: 1 + (i % 2) as i8,
            voice: 1,
            half_ln: 4,
            accident: 0,
            l_dur,
            ndots: 0,
            rest: false,
        };
        let insert = EditOp::InsertSync {
            before: first,
            note,
        };
        notes.push(session.apply(insert).unwrap().unwrap());
    }
    (session, notes)
}

pub(super) fn saved(score: &InterpretedScore) -> InterpretedScore {
    let bytes = NglWriter::new().write_to_bytes(score).unwrap();
    crate::ngl::interpret::interpret_heap(&NglFile::read_from_bytes(&bytes).unwrap()).unwrap()
}

#[test]
fn beams_across_staves() {
    let durs = [EIGHTH_L_DUR, SIXTEENTH_L_DUR, SIXTEENTH_L_DUR, EIGHTH_L_DUR];
    let (mut session, notes) = back_and_forth(&durs);
    session.apply(EditOp::Beam(notes.clone())).unwrap();
    let all = beams(session.score());
    let [(beam, b)] = &all[..] else {
        panic!("{all:?}")
    };
    assert_eq!((b.ext_header.staffn, b.cross_staff), (1, 1));

    // Stems go down from the upper staff and up from the lower, and overlap at the beam, which
    // is level.
    let stems = |score: &InterpretedScore| -> Vec<bool> {
        let up = |n: &NoteRef| main_note(score, n.sync, 1).map(|n| n.ystem < n.yd);
        notes.iter().map(|n| up(n).unwrap()).collect()
    };
    assert_eq!(stems(session.score()), [false, true, false, true]);
    let (first, last) = beam_line(session.score(), *beam).unwrap();
    assert_eq!(first, last);
    let lines = beam_lines(session.score());
    assert_eq!(lines.len(), 2, "one for all and one for the sixteenths");
    assert!(lines.iter().all(|l| l[1] == l[3]), "{lines:?}");
    assert!(faults(session.score()).is_empty());
    assert_eq!(beam_lines(&saved(session.score())), lines);

    // Dragging the beam up by a space moves all of it.
    let mut score = session.score().clone();
    drag::move_beam(&mut score, *beam, drag::Grip::Whole, -96);
    let moved = beam_lines(&score);
    assert_eq!(moved.len(), 2);
    for (a, b) in lines.iter().zip(&moved) {
        assert_eq!(a[1] - 6.0, b[1]);
    }

    // A changed note leaves it beamed; a deleted one, too, as long as there are two.
    let op = EditOp::SetNotePitch {
        note: notes[1],
        half_ln: 2,
        accident: 0,
    };
    session.apply(op).unwrap();
    assert_eq!(beams(session.score()).len(), 1);
    session
        .apply(EditOp::RemoveNote { note: notes[1] })
        .unwrap();
    assert_eq!(beams(session.score()).len(), 1);
    assert!(faults(session.score()).is_empty());
    let rest: Vec<NoteRef> = notes.iter().copied().filter(|n| *n != notes[1]).collect();
    session.apply(EditOp::Unbeam(rest)).unwrap();
    assert!(beams(session.score()).is_empty());
    let flags = session.score();
    let is_flagged = |n: &NoteRef| main_note(flags, n.sync, 1).is_some_and(|n| !n.beamed);
    assert!(notes.iter().filter(|n| **n != notes[1]).all(is_flagged));
}

/// Beams that go on in the next system: apart, together again, and shorter.
#[test]
fn beams_across_systems() {
    let mut tried = 0;
    for (name, e) in editors() {
        let halves = beams(e.score()).into_iter();
        let halves = halves.filter(|(_, b)| b.cross_system != 0 && b.first_system != 0);
        let halves: Vec<Link> = halves.map(|(l, _)| l).collect();
        for first in halves {
            let score = e.score().clone();
            let Some(second) = other_half(&score, first) else {
                panic!("{name}: L{first} is alone");
            };
            assert_eq!(other_half(&score, second), Some(first));
            tried += 1;
            let voice = match &score.get(first).unwrap().data {
                ObjData::BeamSet(b) => b.voice,
                _ => unreachable!(),
            };
            let syncs = [members(&score, first), members(&score, second)].concat();
            let note = |&sync: &Link| {
                let notes = super::place::notes_of(&score, sync);
                let index = notes.iter().position(|n| n.voice == voice).unwrap();
                NoteRef { sync, index }
            };
            let notes: Vec<NoteRef> = syncs.iter().map(note).collect();
            let crossing = |s: &InterpretedScore| {
                let all = beams(s).into_iter();
                all.filter(|(_, b)| b.cross_system != 0).count()
            };
            let all = crossing(&score);
            let mut session = EditSession::new(score.clone());
            session.apply(EditOp::Unbeam(notes.clone())).unwrap();
            assert_eq!(crossing(session.score()), all - 2, "{name}");
            session.apply(EditOp::Beam(notes.clone())).unwrap();
            assert_eq!(crossing(session.score()), all, "{name}");
            assert_eq!(
                faults(session.score()).len(),
                faults(&score).len(),
                "{name}"
            );
            assert_eq!(
                beam_lines(session.score()).len(),
                beam_lines(&score).len(),
                "{name}"
            );
            // Without the last note before the end of the system, it is two beams, or one.
            let at = members(&score, first).len() - 1;
            session.apply(EditOp::Unbeam(vec![notes[at]])).unwrap();
            assert_eq!(crossing(session.score()), all - 2, "{name}");
        }
    }
    assert!(tried > 2, "{tried}");
}

/// Slurs from one staff to the other, down and up, drawn from left to right and back
#[test]
fn slurs_across_staves() {
    let (session, notes) = back_and_forth(&[EIGHTH_L_DUR; 4]);
    let slurs = |score: &InterpretedScore| -> Vec<(i8, u8, u8)> {
        let all = score.walk().filter_map(|o| match &o.data {
            ObjData::Slur(s) => Some((s.ext_header.staffn, s.cross_staff, s.cross_stf_back)),
            _ => None,
        });
        all.collect()
    };
    for (from, to, back) in [(0, 1, 0), (1, 0, 0), (1, 2, 1), (0, 3, 0)] {
        let mut session = EditSession::new(session.score().clone());
        let slur = EditOp::AddSlur {
            note: notes[from],
            to: Some(notes[to].sync),
            letter: None,
        };
        session.apply(slur).unwrap();
        assert_eq!(slurs(session.score()), [(1, 1, back)], "{from} {to}");
        assert!(faults(session.score()).is_empty());
        let curve = |score: &InterpretedScore| {
            let mut drawing = CommandRenderer::new();
            crate::draw::render_score(score, &mut drawing);
            let curves = drawing.commands().iter().filter_map(|c| match c {
                RenderCommand::Slur { p0, p3, .. } => Some([p0.x, p0.y, p3.x, p3.y]),
                _ => None,
            });
            curves.collect::<Vec<_>>()
        };
        let drawn = curve(session.score());
        let [[x0, y0, x1, y1]] = drawn[..] else {
            panic!("{drawn:?}")
        };
        // It goes to the right, and about as far down or up as the staves are apart.
        assert!(x1 > x0, "{drawn:?}");
        let down = if back == 1 { y0 - y1 } else { y1 - y0 };
        assert!((25.0..120.0).contains(&down), "{from} {to}: {drawn:?}");
        assert_eq!(curve(&saved(session.score())), drawn);
    }
    // One on a single staff is as before.
    let mut session = EditSession::new(session.score().clone());
    let slur = EditOp::AddSlur {
        note: notes[1],
        to: Some(notes[3].sync),
        letter: None,
    };
    session.apply(slur).unwrap();
    assert_eq!(slurs(session.score()), [(2, 0, 0)]);
}
