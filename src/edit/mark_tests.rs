//! Dynamics and note modifiers put in all over the sample scores.

use super::sign_tests::{samples, some_samples};
use super::*;
use crate::context::get_context_at;
use crate::defs::FIRSTHAIRPIN_DYNAM;
use crate::ngl::writer::NglWriter;

fn every_note(score: &InterpretedScore) -> Vec<(NoteRef, i8)> {
    let mut all = Vec::new();
    for obj in score.walk() {
        if !matches!(obj.data, ObjData::Sync(_)) {
            continue;
        }
        let notes = &score.notes[&obj.header.first_sub_obj];
        all.extend(notes.iter().enumerate().map(|(index, n)| {
            let at = NoteRef {
                sync: obj.index,
                index,
            };
            (at, n.header.staffn)
        }));
    }
    all
}

/// OG put most of the modifiers in the sample scores where `modifier_level` does.
#[test]
fn modifiers_go_where_og_put_them() {
    let (mut same, mut total) = (0, 0);
    for (_, score) in samples() {
        for (at, _) in every_note(&score) {
            let first = note_at(&score, at).unwrap().first_mod;
            let Some(mods) = score.modnrs.get(&first).filter(|_| first != NILINK) else {
                continue;
            };
            let m = &mods[0];
            if mods.len() != 1 || (24..=29).contains(&m.mod_code) {
                continue;
            }
            // As before it was entered
            let mut bare = score.clone();
            marks::remove_modifier(&mut bare, at, 0).unwrap();
            total += 1;
            if marks::modifier_level(&bare, at, m.mod_code) * 2 == m.ystdpit as i16 {
                same += 1;
            }
        }
    }
    // The others are each off by a different distance, as if moved by hand.
    assert!(same >= 232, "{same} of {total}");
}

/// The dynamic in effect at each sync, by the marks themselves and by the context.
fn dynamics_disagree(score: &InterpretedScore, staffn: i8) -> Vec<Link> {
    let mut now = None;
    let mut wrong = Vec::new();
    for obj in score.walk() {
        match &obj.data {
            ObjData::Dynamic(d) if d.dynamic_type < FIRSTHAIRPIN_DYNAM as i8 => {
                let subs = &score.dynamics[&obj.header.first_sub_obj];
                if subs.iter().any(|s| s.header.staffn == staffn) {
                    now = Some(d.dynamic_type);
                }
            }
            ObjData::Measure(_) => {
                let says = get_context_at(score, obj.index, staffn).dynamic_type;
                if now.is_some_and(|n| n != says) {
                    wrong.push(obj.index);
                }
            }
            _ => {}
        }
    }
    wrong
}

#[test]
fn marks_can_go_on_every_note_and_come_off_again() {
    let mut tried = 0;
    for (name, score) in some_samples() {
        for (i, (at, staffn)) in every_note(&score).into_iter().enumerate().step_by(37) {
            let already = dynamics_disagree(&score, staffn).len();
            let mut session = EditSession::new(score.clone());
            let kind = 2 + (i % 8) as i8;
            let x = 16 * 20 + score.sys_rel_xd(at.sync) as Ddist;
            let insert = EditOp::InsertDynamic {
                sync: at.sync,
                staffn,
                kind,
                x,
                half_ln: 12,
                end: None,
            };
            session.apply(insert).expect("enters a dynamic");
            let s = session.score();
            let new = s.get(at.sync).unwrap().header.left;
            assert!(
                matches!(&s.get(new).unwrap().data, ObjData::Dynamic(d) if d.dynamic_type == kind)
            );
            assert_eq!(
                get_context_at(s, at.sync, staffn).dynamic_type,
                kind,
                "{name}"
            );
            // As in OG, nothing is carried on when the dynamic is already in effect.
            let before = get_context_at(&score, at.sync, staffn).dynamic_type;
            let now = dynamics_disagree(s, staffn).len();
            assert!(kind == before || now <= already, "{name} {at:?}");

            let code = [0, 3, 10, 12, 14, 16, 22, 25, 30][i % 9];
            let had = s.modnrs.values().map(Vec::len).sum::<usize>();
            let add = EditOp::AddModifier {
                note: at,
                code,
                q_level: None,
            };
            session.apply(add).expect("adds a modifier");
            // Tremolo slashes go to the note with the stem.
            let s = session.score();
            assert_eq!(s.modnrs.values().map(Vec::len).sum::<usize>(), had + 1);

            session.apply(EditOp::RemoveDynamic { link: new }).unwrap();
            let s = session.score();
            assert_eq!(
                get_context_at(s, at.sync, staffn).dynamic_type,
                get_context_at(&score, at.sync, staffn).dynamic_type,
                "{name}"
            );
            tried += 1;
        }
    }
    assert!(tried > 100);
}

/// Everything entered is still there after saving.
#[test]
fn marks_are_saved() {
    let (_, score) = samples().remove(0);
    let notes = every_note(&score);
    let (at, staffn) = notes[0];
    let last = notes.iter().rev().find(|n| n.1 == staffn).unwrap().0;
    let mut session = EditSession::new(score);
    let ops = [
        EditOp::InsertDynamic {
            sync: at.sync,
            staffn,
            kind: 23,
            x: session.score().sys_rel_xd(at.sync) as Ddist,
            half_ln: 14,
            end: Some(marks::HairpinEnd {
                sync: at.sync,
                x: session.score().sys_rel_xd(at.sync) as Ddist + 16 * 12,
            }),
        },
        EditOp::AddModifier {
            note: last,
            code: 14,
            q_level: Some(-6),
        },
    ];
    for op in ops {
        session.apply(op).unwrap();
    }
    let wedge = session.score().get(at.sync).unwrap().header.left;
    let bytes = NglWriter::new().write_to_bytes(session.score()).unwrap();
    let again = super::sign_tests::read(&bytes);
    let subs = |s: &InterpretedScore| {
        let mut all: Vec<_> = s
            .walk()
            .filter(|o| matches!(o.data, ObjData::Dynamic(_)))
            .map(|o| {
                let d = &s.dynamics[&o.header.first_sub_obj][0];
                (o.header.xd, d.mouth_width, d.endxd, d.yd, d.endyd)
            })
            .collect();
        all.sort();
        all
    };
    assert!(matches!(
        &session.score().get(wedge).unwrap().data,
        ObjData::Dynamic(_)
    ));
    assert_eq!(subs(session.score()), subs(&again));
}

/// Slashes that need room lengthen the stem, and taking them off shortens it again
/// (Don's issue #56).
#[test]
fn tremolo_slashes_make_room_on_the_stem() {
    let mut lengthened = 0;
    for (name, score) in some_samples() {
        for (at, _) in every_note(&score).into_iter().step_by(7) {
            let note = note_at(&score, at).unwrap();
            if note.rest || note.beamed || note.ystem == note.yd || note.first_mod != NILINK {
                continue;
            }
            let mut marked = score.clone();
            marks::add_modifier(&mut marked, at, crate::ornaments::MOD_TREMOLO1 + 3, None).unwrap();
            let after = note_at(&marked, at).unwrap().ystem;
            let length = |end: i16| (end - note.yd).abs();
            assert!(length(after) >= length(note.ystem), "{name} {at:?}");
            if after != note.ystem {
                lengthened += 1;
                marks::remove_modifier(&mut marked, at, 0).unwrap();
                let back = note_at(&marked, at).unwrap().ystem;
                assert!(length(back) < length(after), "{name} {at:?}");
            }
        }
    }
    assert!(lengthened > 20, "{lengthened}");
}
