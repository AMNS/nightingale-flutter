//! Tuplets taken apart and put together again all over the sample scores.

use super::sign_tests::{read, samples};
use super::spans::members;
use super::*;
use crate::ngl::writer::NglWriter;
use crate::time_stamps::object_times;

/// Every note of a measure: voice, height, duration, and when it begins.
fn notes_in(score: &InterpretedScore, measure: Link) -> Vec<(i8, i8, i8, u8, i32)> {
    let mut all = Vec::new();
    for (link, time) in object_times(score, measure).0 {
        let obj = score.get(link).unwrap();
        if matches!(obj.data, ObjData::Sync(_)) {
            for n in &score.notes[&obj.header.first_sub_obj] {
                all.push((n.voice, n.yqpit, n.header.sub_type, n.ndots, time));
            }
        }
    }
    all.sort();
    all
}

/// Everything that names a sync must name one that is in the list.
fn dangling(score: &InterpretedScore) -> Vec<Link> {
    let syncs: std::collections::HashSet<Link> = score.walk().map(|o| o.index).collect();
    let mut bad = Vec::new();
    for o in score.walk() {
        let mut names = members(score, o.index);
        match &o.data {
            ObjData::Slur(s) => names.extend([s.first_sync_l, s.last_sync_l]),
            ObjData::Graphic(g) => names.push(g.first_obj),
            ObjData::Dynamic(d) => names.push(d.first_sync_l),
            _ => {}
        }
        if names.iter().any(|l| *l != NILINK && !syncs.contains(l)) {
            bad.push(o.index);
        }
    }
    bad
}

#[test]
fn tuplets_come_apart_and_together_again() {
    let (mut same, mut like, mut total) = (0, 0, 0);
    let (mut brackets, mut heights) = (0, 0);
    for (name, score) in samples() {
        let tuplets = score.walk().filter_map(|o| match &o.data {
            ObjData::Tuplet(t) => Some((o.index, t.clone())),
            _ => None,
        });
        let already = dangling(&score);
        for (link, old) in tuplets.step_by(3) {
            let Some(measure) = measure_of(&score, link) else {
                continue;
            };
            let mut again = score.clone();
            let n = members(&score, link).len();
            let first = tuplets::unmake(&mut again, link).unwrap();
            assert_eq!(dangling(&again), already, "{name} L{link}");
            let whole = notes_in(&score, measure).len();
            assert_eq!(notes_in(&again, measure).len(), whole, "{name}");

            // The same notes
            let after = again.walk().map(|o| o.index).skip_while(|l| *l != first);
            let of_voice = |l: &Link| !spans::voice_notes(&again, *l, old.voice).is_empty();
            let syncs: Vec<Link> = after.filter(of_voice).take(n).collect();
            let made = tuplets::make(&mut again, &syncs, old.voice);
            assert!(made.is_ok(), "{name} L{link}: {made:?} {old:?}");
            assert_eq!(dangling(&again), already, "{name} L{link}");
            let new = again.objects.last().unwrap();
            let ObjData::Tuplet(new) = &again.get(new.index).unwrap().data else {
                panic!("{name}")
            };
            total += 1;
            let usual = (new.acc_num, new.acc_denom) == (old.acc_num, old.acc_denom);
            if usual {
                like += 1;
                brackets += (new.brack_vis == old.brack_vis) as usize;
                heights += (new.yd_first == old.yd_first) as usize;
                let what = |s: &InterpretedScore| {
                    let syncs = object_times(s, measure).0.len();
                    (notes_in(s, measure), syncs)
                };
                if what(&again) == what(&score) {
                    same += 1;
                } else {
                    let (a, b) = (what(&score), what(&again));
                    let differ = a.0.iter().zip(&b.0).filter(|(a, b)| a != b);
                    println!(
                        "{name} L{link} {}/{}: {:?}",
                        a.1,
                        b.1,
                        differ.take(3).collect::<Vec<_>>()
                    );
                }
            }
            let bytes = NglWriter::new().write_to_bytes(&again).unwrap();
            assert_eq!(notes_count(&read(&bytes)), notes_count(&score), "{name}");
        }
    }
    // Many were moved up or down afterwards.
    assert!(
        brackets * 10 > like * 9 && heights * 4 > like,
        "{brackets}, {heights}"
    );
    println!("{same} the same of {like} with the usual numbers, of {total}");
    assert!(same * 10 >= like * 9 && like > 0);
}

fn notes_count(score: &InterpretedScore) -> usize {
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    syncs
        .map(|o| score.notes[&o.header.first_sub_obj].len())
        .sum()
}
