//! Extracting the parts of the sample scores.

use super::clipboard_tests::faults;
use super::master::Master;
use super::parts::{extract, Layout};
use super::reformat_tests::bad_structure;
use super::sign_tests::contradictions;
use super::view_tests::editors;
use crate::ngl::interpret::{interpret_heap, InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::ngl::NglFile;

const USUAL: Layout = Layout {
    percent: 100,
    staff_size: None,
};

/// Measure numbers, durations, pitches and staves of what there is, rests too.
fn music(score: &InterpretedScore) -> Vec<(i16, i8, u8, i8, bool)> {
    let mut measure = 0;
    let mut all = Vec::new();
    for o in score.walk() {
        let key = &o.header.first_sub_obj;
        match &o.data {
            ObjData::Measure(_) => measure = score.measures[key][0].measure_num,
            ObjData::Sync(_) => all.extend(score.get_notes(*key).iter().map(|n| {
                let num = if n.rest { 0 } else { n.note_num };
                (measure, n.header.sub_type, num, n.header.staffn, n.rest)
            })),
            _ => {}
        }
    }
    all
}

#[test]
fn parts_have_their_music() {
    let mut rests = 0;
    for (name, e) in editors() {
        let score = e.score();
        for part in 1..score.part_infos.len() {
            let (first, last) = (
                score.part_infos[part].first_staff,
                score.part_infos[part].last_staff,
            );
            let what = format!("{name} {part}");
            let small = Layout {
                percent: 85,
                staff_size: None,
            };
            let large = Layout {
                staff_size: Some(1),
                ..small
            };
            for layout in [None, Some(small), Some(large)] {
                let new = extract(score, part, layout).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                let notes = |s: &InterpretedScore, down: i8| -> Vec<_> {
                    let all = music(s).into_iter().filter(|n| !n.4);
                    all.map(|n| (n.1, n.2, n.3 - down)).collect()
                };
                let mut wanted = notes(score, first - 1);
                wanted.retain(|n| (1..=last - first + 1).contains(&n.2));
                assert_eq!(notes(&new, 0), wanted, "{what}");
                rests += music(&new).iter().filter(|n| n.4 && n.1 < -1).count();
                assert!(
                    faults(&new).len() <= faults(score).len(),
                    "{what}: {:?}",
                    faults(&new)
                );
                assert!(
                    contradictions(&new).len() <= contradictions(score).len(),
                    "{what}: {:?}",
                    contradictions(&new)
                );
                assert_eq!(bad_structure(&new), Vec::<String>::new(), "{what}");
                let bytes = NglWriter::new().write_to_bytes(&new).expect(&what);
                let again = interpret_heap(&NglFile::read_from_bytes(&bytes).unwrap()).unwrap();
                assert_eq!(music(&again), music(&new), "{what}");
                assert_eq!(again.part_infos.len(), 2);
            }
        }
    }
    assert!(rests > 20);
}

/// OG's own parts of two scores, which their composer extracted, have just the same notes and
/// rests of several measures.
#[test]
fn the_same_parts_as_og() {
    let all = editors();
    let get = |name: &str| all.iter().find(|(n, _)| n == name).unwrap().1.score();
    for score in ["wedding_11_penjinskya", "wedding_12_swiss_ann"] {
        for (i, part) in ["violin_i", "violin_ii", "viola", "cello"]
            .iter()
            .enumerate()
        {
            let og = music(get(&format!("{score}_{part}")));
            let ours = extract(get(score), i + 1, Some(USUAL)).unwrap();
            assert_eq!(music(&ours), og, "{score} {part}");
        }
    }
}

/// Neighbouring parts of the same quartets that are combined into a score of their own: on each
/// staff are the notes of the part that OG extracted.
#[test]
fn combined_parts_have_the_notes_of_ogs() {
    let all = editors();
    let get = |name: &str| all.iter().find(|(n, _)| n == name).unwrap().1.score();
    let on = |score: &InterpretedScore, staffn: i8| -> Vec<_> {
        let all = music(score).into_iter().filter(|n| !n.4 && n.3 == staffn);
        all.map(|n| (n.0, n.1, n.2)).collect()
    };
    for name in ["wedding_11_penjinskya", "wedding_12_swiss_ann"] {
        let parts = ["violin_i", "violin_ii", "viola", "cello"];
        let score = get(name);
        for (a, b) in [(1, 2), (2, 3), (3, 4), (1, 3), (2, 4), (1, 4)] {
            let mut m = Master::of(score).unwrap();
            m.selected = (a..=b).collect();
            m.ungroup();
            m.combine_parts().unwrap();
            let combined = extract(&m.apply(), a as usize, Some(USUAL)).unwrap();
            assert_eq!(combined.part_infos.len(), 2);
            for staffn in a..=b {
                let part = parts[staffn as usize - 1];
                let og = on(get(&format!("{name}_{part}")), 1);
                assert!(og.len() > 10);
                let ours = on(&combined, staffn - a + 1);
                assert_eq!(ours, og, "{name}: {part} of {a} to {b}");
            }
        }
    }
}
