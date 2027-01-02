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

/// A tuplet can be inside another: three eighths in the time of two, in place of the second of three
/// quarters in the time of two.
#[test]
fn a_tuplet_inside_another() {
    use super::editor::Editor;
    use super::select::Selected;
    let note = |kind: &str, ticks: i32| {
        format!(
            "<note><pitch><step>C</step><octave>5</octave></pitch><duration>{ticks}</duration><voice>1</voice>\
             <type>{kind}</type></note>"
        )
    };
    let notes = note("quarter", 2)
        + &note("eighth", 1).repeat(3)
        + &note("quarter", 2)
        + &note("eighth", 1);
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>2</divisions><time><beats>4</beats>\
         <beat-type>4</beat-type></time></attributes>{notes}</measure></part></score-partwise>"
    );
    let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let syncs = |e: &Editor| -> Vec<(Link, i32)> {
        let all = e.score().walk();
        let all = all.filter_map(|o| match &o.data {
            ObjData::Sync(s) => Some((o.index, s.time_stamp as i32)),
            _ => None,
        });
        all.collect()
    };
    let times = |e: &Editor| syncs(e).iter().map(|s| s.1).collect::<Vec<i32>>();
    let choose = |e: &mut Editor, which: std::ops::Range<usize>| {
        let all = syncs(e);
        let notes = all[which].iter().map(|s| NoteRef {
            sync: s.0,
            index: 0,
        });
        e.set_selected(notes.map(Selected::Note).collect());
    };
    let levels = |e: &Editor| {
        let all = e.score().walk();
        let all = all.filter_map(|o| match &o.data {
            ObjData::Tuplet(t) => Some((t.acc_num, t.acc_denom, t.is_nested())),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let fancy = |e: &mut Editor| {
        let code = super::editor::commands::code::FANCY_TUPLET;
        let answers = e.form(code).unwrap().answers();
        e.submit(code, &answers).unwrap();
    };
    let nested = vec![0, 320, 427, 533, 640, 960];
    let near = |a: Vec<i32>| a.len() == 6 && a.iter().zip(&nested).all(|(a, b)| (a - b).abs() <= 2);

    // First the one inside, and then the one around it
    choose(&mut e, 1..4);
    fancy(&mut e);
    assert_eq!(times(&e), [0, 480, 640, 800, 960, 1440]);
    choose(&mut e, 0..5);
    fancy(&mut e);
    assert_eq!(levels(&e), [(3, 2, false), (3, 2, true)]);
    assert!(near(times(&e)), "{:?}", times(&e));

    // It is so in files,
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(levels(&again), levels(&e));
    assert!(near(times(&again)));
    let xml = e.to_musicxml("");
    assert!(xml.contains("<actual-notes>9</actual-notes>"), "{xml}");
    let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    assert_eq!(levels(&again), levels(&e));
    assert!(near(times(&again)), "{:?}", times(&again));

    // and either can go first.
    choose(&mut e, 2..3);
    e.tuple_selection().unwrap();
    assert_eq!(levels(&e), [(3, 2, false)]);
    assert_eq!(times(&e), [0, 320, 480, 640, 800, 1120]);
    choose(&mut e, 1..4);
    fancy(&mut e);
    assert_eq!(levels(&e), [(3, 2, false), (3, 2, true)]);
    assert!(near(times(&e)), "{:?}", times(&e));
    choose(&mut e, 0..1);
    e.tuple_selection().unwrap();
    assert_eq!(levels(&e), [(3, 2, false)]);
    assert_eq!(times(&e), [0, 480, 640, 800, 960, 1440]);

    // Create Tuplet does the same, without asking,
    choose(&mut e, 0..5);
    assert!(!e.would_untuple());
    e.tuple_selection().unwrap();
    assert_eq!(levels(&e), [(3, 2, false), (3, 2, true)]);
    // and for all of one, whichever it is, it is Remove Tuplet.
    choose(&mut e, 1..4);
    assert!(e.would_untuple());
    e.tuple_selection().unwrap();
    assert_eq!(levels(&e), [(3, 2, false)]);
    choose(&mut e, 1..4);
    assert!(!e.would_untuple());
    e.tuple_selection().unwrap();
    assert_eq!(levels(&e), [(3, 2, false), (3, 2, true)]);
    choose(&mut e, 0..5);
    assert!(e.would_untuple());
    e.tuple_selection().unwrap();
    assert_eq!(levels(&e), []);
    choose(&mut e, 1..4);
    e.tuple_selection().unwrap();
    // Two notes of one take it apart, as before.
    choose(&mut e, 1..3);
    assert!(e.would_untuple());

    // A note less ends both.
    choose(&mut e, 0..5);
    fancy(&mut e);
    choose(&mut e, 2..3);
    e.delete_selection().unwrap();
    assert_eq!(levels(&e), []);
    let any = syncs(&e)
        .iter()
        .any(|s| super::place::notes_of(e.score(), s.0)[0].in_tuplet);
    assert!(!any);
}
