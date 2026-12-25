//! Octave signs, and flipping and deleting slurs, in the sample scores.

use super::attached::remove_whole_slur;
use super::clipboard_tests::faults;
use super::ottavas::{can_cover, create, notes_at, remove, take_out};
use super::pitches_tests::{disagreeing, opened, some_opened, sounding};
use super::place::MarkRef;
use super::select::{items, Selected};
use super::sign_tests::read;
use super::slurs::flip;
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::test_scores::least;

fn numbers(score: &InterpretedScore) -> Vec<u8> {
    sounding(score).into_iter().map(|s| s.2).collect()
}

fn on_staff(score: &InterpretedScore, staffn: i8) -> Vec<Link> {
    let all = score.walk().map(|o| o.index);
    let ours = |l: &Link| {
        let mut notes = notes_at(score, *l).iter();
        notes.any(|n| n.header.staffn == staffn && !n.rest)
    };
    all.filter(ours).collect()
}

#[test]
fn octave_signs_come_and_go() {
    let mut made = 0;
    for (name, score) in some_opened() {
        for staffn in 1..=crate::draw::helpers::count_staves(&score).min(3) as i8 {
            let syncs = on_staff(&score, staffn);
            let from = syncs.len() / 3;
            let some = &syncs[from..syncs.len().min(from + 7)];
            for kind in [1 + staffn as u8 % 2, 4] {
                let Some(runs) = can_cover(&score, some, staffn) else {
                    continue;
                };
                let name = format!("{name}, staff {staffn}, kind {kind}");
                let mut new = score.clone();
                let mut signs = Vec::new();
                for run in &runs {
                    signs.push(create(&mut new, run, staffn, kind).expect(&name));
                }
                made += signs.len();
                assert_eq!(numbers(&new), numbers(&score), "{name}");
                assert!(disagreeing(&new) <= disagreeing(&score), "{name}");
                assert!(faults(&new).len() <= faults(&score).len(), "{name}");
                new.heaps_raw = None;
                let saved = read(&NglWriter::new().write_to_bytes(&new).unwrap());
                assert_eq!(sounding(&saved).len(), sounding(&new).len(), "{name}");

                // Out of the middle: something stays on both sides.
                if runs.len() == 1 && some.len() == 7 {
                    let mut part = new.clone();
                    assert!(take_out(&mut part, &some[3..4], staffn).unwrap(), "{name}");
                    let left = part.walk().filter(|o| match &o.data {
                        ObjData::Ottava(s) => s.ext_header.staffn == staffn,
                        _ => false,
                    });
                    assert_eq!(left.count(), 2, "{name}");
                    assert!(disagreeing(&part) <= disagreeing(&score), "{name}");
                    let out = notes_at(&part, some[3]).iter();
                    let mut out = out.filter(|n| n.header.staffn == staffn && !n.rest);
                    assert!(out.all(|n| !n.in_ottava), "{name}");
                }
                for sign in signs {
                    remove(&mut new, sign).unwrap();
                }
                assert!(sounding(&new) == sounding(&score), "{name}");
            }
        }
    }
    println!("{made}");
    assert!(made > least(100), "{made}");
}

fn slurs(score: &InterpretedScore) -> Vec<(Link, usize)> {
    let all = items(score, None).into_iter().filter_map(|i| match i.what {
        Selected::Mark(MarkRef::Slur(link, index)) => Some((link, index)),
        _ => None,
    });
    all.collect()
}

#[test]
fn slurs_flip_and_flip_back() {
    let (mut n, mut anew) = (0, 0);
    for (name, score) in opened() {
        let all = slurs(&score);
        n += all.len();
        let mut new = score.clone();
        for &(link, index) in &all {
            flip(&mut new, link, index);
        }
        let shape = |score: &InterpretedScore, (link, index): (Link, usize)| {
            let s = &score.slurs[&score.get(link).unwrap().header.first_sub_obj][index];
            [s.seg.knot, s.seg.c0, s.seg.c1, s.end_knot].map(|p| (p.h as i32, p.v as i32))
        };
        for &slur in &all {
            let (a, b) = (shape(&score, slur), shape(&new, slur));
            assert_eq!(a[0].1.signum(), -b[0].1.signum(), "{name}");
            // One of two voices can go from stem to stem there, which makes it another curve.
            if a[0].1 != -b[0].1 {
                anew += 1;
                continue;
            }
            // The curve is as long, on the other side.
            let size = |p: (i32, i32)| (p.0 as f64).hypot(p.1 as f64);
            assert!((size(a[1]) - size(b[1])).abs() < 3.0, "{name}: {a:?} {b:?}");
        }
        for &(link, index) in &all {
            flip(&mut new, link, index);
        }
        for &slur in &all {
            let (a, b) = (shape(&score, slur), shape(&new, slur));
            // With ends at different distances from their notes, the line between them turns
            // too, as in OG.
            let even = (a[0].1 - a[3].1).abs() < 8;
            for (p, q) in a.iter().zip(&b).filter(|_| even) {
                let close = (p.0 - q.0).abs() <= 60 && (p.1 - q.1).abs() <= 60;
                assert!(close, "{name}: {a:?} {b:?}");
            }
        }
    }
    println!("{n}, {anew} made anew");
    assert!(n > 1000 && anew < n / 10, "{n}, {anew} made anew");
}

#[test]
fn deleting_all_slurs_leaves_the_pitches() {
    for (name, score) in some_opened() {
        let mut new = score.clone();
        for (link, _) in slurs(&score) {
            remove_whole_slur(&mut new, link);
        }
        assert_eq!(slurs(&new), Vec::new(), "{name}");
        assert_eq!(numbers(&new), numbers(&score), "{name}");
        let wrong = (disagreeing(&new), disagreeing(&score));
        assert!(wrong.0 <= wrong.1, "{name}: {wrong:?}");
        assert!(faults(&new).len() <= faults(&score).len(), "{name}");
    }
}
/// Taking away the octave signs of an old score and making them again puts the notes where they
/// were, and the signs at the height they had, but for one that was probably moved.
#[test]
fn octave_signs_are_made_as_og_makes_them() {
    let file = "/tests/fixtures/tc_old_ravel_scarbo_10.ng1";
    let path = format!("{}{file}", env!("CARGO_MANIFEST_DIR"));
    let score = read(&std::fs::read(path).unwrap());
    let signs = score.walk().filter_map(|o| match &o.data {
        ObjData::Ottava(s) => Some((o.index, s.clone())),
        _ => None,
    });
    let mut heights = Vec::new();
    for (link, old) in signs.collect::<Vec<_>>() {
        let mut new = score.clone();
        let chords = new.ottavas[&old.header.first_sub_obj].len();
        let syncs = remove(&mut new, link).unwrap();
        assert!(sounding(&new) != sounding(&score));
        let (staffn, kind) = (old.ext_header.staffn, old.oct_sign_type);
        let again = create(&mut new, &syncs, staffn, kind).unwrap();
        assert!(sounding(&new) == sounding(&score));
        let Some(ObjData::Ottava(made)) = new.get(again).map(|o| &o.data) else {
            unreachable!()
        };
        assert_eq!(new.ottavas[&made.header.first_sub_obj].len(), chords);
        heights.push((old.yd_first, made.yd_first));
    }
    let same = heights.iter().filter(|h| h.0 == h.1).count();
    assert_eq!((same, heights.len()), (3, 4), "{heights:?}");
}
