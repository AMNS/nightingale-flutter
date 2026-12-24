//! Beaming by the meter, breaking and flipping beams in the sample scores.

use super::beaming::{beam_by_beat, break_beam_before, flip_fractional, flip_stems, CantBeam};
use super::clipboard_tests::faults;
use super::sign_tests::{pitches, samples};
use super::spans::{check_beam, main_note, members};
use super::EditSession;
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::BTreeMap;

fn voices(score: &InterpretedScore) -> BTreeMap<i8, Vec<Link>> {
    let mut all = BTreeMap::<i8, Vec<Link>>::new();
    for o in score.walk() {
        if let ObjData::Sync(_) = o.data {
            for n in &score.notes[&o.header.first_sub_obj] {
                let syncs = all.entry(n.voice).or_default();
                if syncs.last() != Some(&o.index) {
                    syncs.push(o.index);
                }
            }
        }
    }
    all
}

/// The beams that can be made again: the voice and syncs of each.
fn beams(score: &InterpretedScore) -> Vec<(i8, Vec<Link>)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::BeamSet(b) if b.grace == 0 && check_beam(score, o.index).is_ok() => {
            Some((b.voice, members(score, o.index)))
        }
        _ => None,
    });
    all.collect()
}

#[test]
fn beaming_by_beat_mostly_gives_the_beams_there_were() {
    let (mut same, mut had) = (0, 0);
    for (name, score) in samples() {
        let score = EditSession::new(score).score().clone();
        let mut new = score.clone();
        for (voice, syncs) in voices(&score) {
            beam_by_beat(&mut new, &syncs, voice).unwrap();
        }
        assert!(pitches(&new) == pitches(&score), "{name}");
        assert!(faults(&new).len() <= faults(&score).len(), "{name}");
        let (old, now) = (beams(&score), beams(&new));
        let kept = old.iter().filter(|b| now.contains(b)).count();
        println!("{name}: {kept} of {}, now {}", old.len(), now.len());
        same += kept;
        had += old.len();
        // Doing it again changes nothing.
        let mut again = new.clone();
        for (voice, syncs) in voices(&score) {
            beam_by_beat(&mut again, &syncs, voice).unwrap();
        }
        assert_eq!(beams(&again), now, "{name}");
    }
    println!("{same} of {had}");
    assert!(same * 2 > had, "{same} of {had}");
}

/// Each voice's stem at each sync: up, down or none, and how long.
fn stems(score: &InterpretedScore) -> Vec<(Link, i8, i16, bool)> {
    let mut all = Vec::new();
    for (voice, syncs) in voices(score) {
        for sync in syncs {
            let n = main_note(score, sync, voice).unwrap();
            if !n.rest {
                all.push((sync, voice, n.ystem - n.yd, n.beamed));
            }
        }
    }
    all
}

#[test]
fn stems_flip_and_flip_back() {
    for (name, score) in samples() {
        let score = EditSession::new(score).score().clone();
        let mut new = score.clone();
        let mut left = 0;
        for (voice, syncs) in voices(&score) {
            left += flip_stems(&mut new, &syncs, voice).unwrap();
        }
        assert!(faults(&new).len() <= faults(&score).len(), "{name}");
        assert_eq!(beams(&new).len(), beams(&score).len(), "{name}");
        let (before, after) = (stems(&score), stems(&new));
        let mut same = 0;
        for (a, b) in before.iter().zip(&after) {
            assert_eq!((a.0, a.1, a.3), (b.0, b.1, b.3), "{name}");
            if a.3 {
                same += (a.2.signum() == b.2.signum()) as usize;
            } else {
                assert_eq!(a.2, -b.2, "{name}: L{}", a.0);
            }
        }
        if left == 0 {
            // A steep beam can go through some of its notes.
            assert!(
                same * 20 <= before.len(),
                "{name}: {same} of {}",
                before.len()
            );
        }
        for (voice, syncs) in voices(&score) {
            flip_stems(&mut new, &syncs, voice).unwrap();
        }
        let back = stems(&new);
        let single = |s: &&(Link, i8, i16, bool)| !s.3;
        assert!(
            before.iter().filter(single).eq(back.iter().filter(single)),
            "{name}"
        );
    }
}

#[test]
fn beams_break_down_to_the_primary_one() {
    let (mut broken, mut refused, mut flipped) = (0, 0, 0);
    for (name, score) in samples() {
        let score = EditSession::new(score).score().clone();
        let mut new = score.clone();
        for (voice, syncs) in voices(&score) {
            for sync in syncs {
                match flip_fractional(&mut new, sync, voice) {
                    Ok(true) => flipped += 1,
                    Ok(false) | Err(CantBeam::Flip) => {}
                    Err(e) => panic!("{name}: {e:?}"),
                }
                let mut times = 0;
                while break_beam_before(&mut new, sync, voice) == Ok(true) {
                    times += 1;
                    assert!(times < 6, "{name}");
                }
                broken += times;
                refused += (times == 0) as usize;
            }
        }
        // Beams still add up: at least one all through, and none left at the end.
        for o in score.walk() {
            let ObjData::BeamSet(b) = &o.data else {
                continue;
            };
            if b.cross_system != 0 || b.grace != 0 {
                continue;
            }
            let ends = |s: &InterpretedScore| {
                let subs = &s.notebeams[&o.header.first_sub_obj];
                let sums = subs.iter().scan(0, |sum, n| {
                    *sum += n.startend as i32;
                    Some(*sum)
                });
                sums.collect::<Vec<_>>()
            };
            let (old, now) = (ends(&score), ends(&new));
            assert_eq!(old.last(), now.last(), "{name}");
            let least = |v: &[i32]| v[..v.len() - 1].iter().copied().min();
            assert!(
                least(&now) >= least(&old).min(Some(1)),
                "{name}: {old:?} {now:?}"
            );
        }
        crate::draw::draw_high_level::render_score(
            &new,
            &mut crate::render::CommandRenderer::new(),
        );
    }
    println!("{broken} {refused} {flipped}");
    assert!(broken > 50 && flipped > 0, "{broken} {refused} {flipped}");
}
