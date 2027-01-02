//! Beaming by the meter, breaking and flipping beams in the sample scores.

use super::beaming::{beam_by_beat, break_beam_before, flip_fractional, flip_stems, CantBeam};
use super::clipboard_tests::faults;
use super::sign_tests::{pitches, samples, some_samples};
use super::spans::{main_note, members};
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
        ObjData::BeamSet(b) if b.grace == 0 => Some((b.voice, members(score, o.index))),
        _ => None,
    });
    all.collect()
}

#[test]
fn beaming_by_beat_mostly_gives_the_beams_there_were() {
    let (mut same, mut had) = (0, 0);
    for (name, score) in some_samples() {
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
    for (name, score) in some_samples() {
        let score = EditSession::new(score).score().clone();
        let mut new = score.clone();
        for (voice, syncs) in voices(&score) {
            flip_stems(&mut new, &syncs, voice).unwrap();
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
        {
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

/// Feathered beams meet at one end, have the usual distance at the other, and come back from
/// MusicXML and from a file.
#[test]
fn feathered_beams() {
    use super::editor::Editor;
    use crate::render::{CommandRenderer, RenderCommand};
    let note = |i: usize| {
        let beam = match i {
            0 => "begin",
            5 => "end",
            _ => "continue",
        };
        let beams: String = (1..=3)
            .map(|n| format!("<beam number=\"{n}\">{beam}</beam>"))
            .collect();
        format!(
            "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration>
<voice>1</voice><type>32nd</type><stem>up</stem>{beams}</note>"
        )
    };
    let notes: String = (0..6).map(note).collect();
    let plain = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>8</divisions>
<time><beats>3</beats><beat-type>16</beat-type></time>
<clef><sign>G</sign><line>2</line></clef></attributes>{notes}</measure></part></score-partwise>"#
    );
    // The heights that the beams have at the left and at the right, from the first to the last
    let heights = |e: &Editor| -> (f32, f32) {
        let mut r = CommandRenderer::new();
        crate::draw::render_score(e.score(), &mut r);
        let all = r.commands().iter().filter_map(|c| match c {
            RenderCommand::Beam { y0, y1, .. } => Some((*y0, *y1)),
            _ => None,
        });
        let all: Vec<(f32, f32)> = all.collect();
        assert_eq!(all.len(), 3);
        let spread = |of: fn(&(f32, f32)) -> f32| {
            let ys = all.iter().map(of);
            ys.clone().fold(f32::MIN, f32::max) - ys.fold(f32::MAX, f32::min)
        };
        (spread(|b| b.0), spread(|b| b.1))
    };
    let usual = heights(&Editor::open_musicxml(plain.as_bytes()).unwrap().0);
    assert!(usual.0 > 5.0 && (usual.0 - usual.1).abs() < 0.01);
    for (fan, wanted) in [("accel", (0.0, usual.1)), ("rit", (usual.0, 0.0))] {
        let new = format!("<beam number=\"1\" fan=\"{fan}\">begin");
        let xml = plain.replace("<beam number=\"1\">begin", &new);
        let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        for _ in 0..2 {
            let now = heights(&e);
            assert!((now.0 - wanted.0).abs() < 0.01 && (now.1 - wanted.1).abs() < 0.01);
            assert!(e.to_musicxml("").contains(&new));
            e = Editor::open(&e.to_bytes().unwrap()).unwrap();
        }
        // Notes that are turned keep it, and the command goes on to the next way.
        let mut score = e.score().clone();
        let (voice, syncs) = voices(&score).into_iter().next().unwrap();
        let of = |score: &InterpretedScore| {
            let mut all = score.walk().filter_map(|o| match &o.data {
                ObjData::BeamSet(b) => Some(b.feather),
                _ => None,
            });
            all.next().unwrap()
        };
        let was = of(&score);
        flip_stems(&mut score, &syncs, voice).unwrap();
        assert_eq!(of(&score), was);
        for i in 1..=3 {
            super::beaming::feather(&mut score, &syncs, voice);
            assert_eq!(of(&score), (was + i) % 3);
        }
    }
}

/// Rests under a beam can have stemlets, which leave the beam as it is.
#[test]
fn stemlets() {
    use super::editor::Editor;
    use crate::render::{CommandRenderer, RenderCommand};
    let note = |inside: &str, beam: &str| {
        format!(
            "<note>{inside}<duration>1</duration><voice>1</voice><type>eighth</type>\
             <beam number=\"1\">{beam}</beam></note>"
        )
    };
    let pitch = "<pitch><step>E</step><octave>5</octave></pitch>";
    let notes = note(pitch, "begin") + &note("<rest/>", "continue") + &note(pitch, "end");
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>2</divisions><time><beats>3</beats>\
         <beat-type>8</beat-type></time></attributes>{notes}</measure></part></score-partwise>"
    );
    let count = |e: &Editor| {
        let mut r = CommandRenderer::new();
        crate::draw::render_score(e.score(), &mut r);
        let all = r.take_commands();
        let beams = all
            .iter()
            .filter(|c| matches!(c, RenderCommand::Beam { .. }));
        let lines = all
            .iter()
            .filter(|c| matches!(c, RenderCommand::Line { .. }));
        (beams.count(), lines.count())
    };
    let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let before = count(&e);
    e.select_all();
    e.command(1132, false).unwrap();
    assert_eq!(count(&e), (before.0, before.1 + 1));
    e.command(1132, false).unwrap();
    assert_eq!(count(&e), before);
}
