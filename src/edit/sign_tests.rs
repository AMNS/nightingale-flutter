//! Clefs, signatures and barlines put in all over the sample scores.

use super::signs::SignPlace;
use super::*;
use crate::accidentals::effective_acc;
use crate::basic_types::KsInfo;
use crate::context::ContextState;
use crate::ngl::writer::NglWriter;
use crate::ngl::{interpret_heap, NglFile};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::test_scores::least;

pub(super) fn read(bytes: &[u8]) -> InterpretedScore {
    interpret_heap(&NglFile::read_from_bytes(bytes).expect("parses")).expect("interprets")
}

pub(super) fn samples() -> Vec<(String, InterpretedScore)> {
    open(crate::test_scores::all())
}

/// Those for tests that take long
pub(super) fn some_samples() -> Vec<(String, InterpretedScore)> {
    open(crate::test_scores::some())
}

fn open(files: Vec<std::path::PathBuf>) -> Vec<(String, InterpretedScore)> {
    let named = files.into_iter().map(|p| {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        (name, read(&std::fs::read(p).unwrap()))
    });
    named.collect()
}

fn keys(ks: &KsInfo) -> Vec<(i8, bool)> {
    let n = ks.n_ks_items.clamp(0, 7) as usize;
    let items = ks.ks_item[..n].iter();
    items.map(|i| (i.letcode, i.sharp != 0)).collect()
}

/// What is in effect on each staff, by the signs themselves.
type InEffect = (i8, Vec<(i8, bool)>, (i8, i8));

/// Where a Staff or Measure object says something else is in effect than the signs
/// before it do, or a note is not where its clef puts it.
pub(super) fn contradictions(score: &InterpretedScore) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut now: std::collections::HashMap<i8, InEffect> = Default::default();
    let mut context = ContextState::new(crate::draw::helpers::count_staves(score));
    for obj in score.walk() {
        context.update_from_object(obj, score);
        let key = &obj.header.first_sub_obj;
        match &obj.data {
            ObjData::Clef(_) => {
                for c in &score.clefs[key] {
                    now.entry(c.header.staffn).or_default().0 = c.header.sub_type;
                }
            }
            ObjData::KeySig(_) => {
                for k in &score.keysigs[key] {
                    now.entry(k.header.staffn).or_default().1 = keys(&k.ks_info);
                }
            }
            ObjData::TimeSig(_) => {
                for t in &score.timesigs[key] {
                    now.entry(t.header.staffn).or_default().2 = (t.numerator, t.denominator);
                }
            }
            ObjData::Measure(_) => {
                for m in &score.measures[key] {
                    let says = (m.clef_type, keys(&m.ks_info), (m.numerator, m.denominator));
                    let signs = &now[&m.header.staffn];
                    if *signs != says {
                        let staffn = m.header.staffn;
                        wrong.push(format!(
                            "L{} staff {staffn}: {says:?}, {signs:?}",
                            obj.index
                        ));
                    }
                }
            }
            ObjData::Sync(_) | ObjData::GrSync(_) => {
                let notes = match obj.data {
                    ObjData::Sync(_) => &score.notes[key],
                    _ => &score.grnotes[key],
                };
                for n in notes.iter().filter(|n| !n.rest) {
                    let ctx = context.get(n.header.staffn).unwrap();
                    let half_ln = qd2half_ln(n.yqpit) + clef_middle_c_half_ln(ctx.clef_type as u8);
                    let halves = 2 * (ctx.staff_lines as i16 - 1).max(1);
                    if n.yd != (half_ln as i32 * ctx.staff_height as i32 / halves as i32) as i16 {
                        let (height, lines) = (ctx.staff_height, ctx.staff_lines);
                        wrong.push(format!(
                            "L{} note at {}, not {half_ln} on {lines} lines, {height} high",
                            obj.index, n.yd
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    wrong
}

/// Each note's line or space from middle C, and the accidental in effect on it. A
/// note tied to the one before sounds as that does.
pub(super) fn pitches(score: &InterpretedScore) -> Vec<(Link, i8, Option<u8>)> {
    let mut all = Vec::new();
    for obj in score.walk() {
        let notes = match obj.data {
            ObjData::Sync(_) => &score.notes[&obj.header.first_sub_obj],
            ObjData::GrSync(_) => &score.grnotes[&obj.header.first_sub_obj],
            _ => continue,
        };
        for n in notes.iter().filter(|n| !n.rest) {
            // One accidental can serve two voices.
            let shown = notes.iter().find(|m| {
                let same = (m.header.staffn, m.yqpit) == (n.header.staffn, n.yqpit);
                same && m.accident != 0
            });
            let shown = shown.unwrap_or(n);
            let acc = (!n.tied_l).then(|| effective_acc(score, obj.index, shown));
            all.push((obj.index, n.yqpit, acc));
        }
    }
    all
}

fn assert_same(new: &[(Link, i8, Option<u8>)], old: &[(Link, i8, Option<u8>)], what: &str) {
    assert_eq!(new.len(), old.len(), "{what}");
    for (i, (a, b)) in new.iter().zip(old).enumerate() {
        assert_eq!(a, b, "{what}, note {i}");
    }
}

/// Some objects inside measures.
fn places(score: &InterpretedScore, step: usize) -> Vec<Link> {
    let mut in_measure = false;
    let objects = score.walk().filter(|o| {
        match o.data {
            ObjData::Measure(_) => in_measure = true,
            ObjData::System(_) | ObjData::Page(_) => in_measure = false,
            _ => return in_measure && matches!(o.data, ObjData::Sync(_)),
        }
        false
    });
    objects.map(|o| o.index).step_by(step).collect()
}

fn edited(score: &InterpretedScore, op: EditOp) -> Result<InterpretedScore, EditError> {
    let mut session = EditSession::new(score.clone());
    session.apply(op)?;
    Ok(session.score().clone())
}

/// Check that a score reads back the same, as far as these tests look.
fn check_saved(name: &str, score: &InterpretedScore) {
    let saved = read(&NglWriter::new().write_to_bytes(score).unwrap());
    let numbers = |s: &InterpretedScore| -> Vec<i16> {
        let bars = s.walk().filter(|o| matches!(o.data, ObjData::Measure(_)));
        bars.map(|o| s.measures[&o.header.first_sub_obj][0].measure_num)
            .collect()
    };
    assert_eq!(numbers(&saved), numbers(score), "{name}");
    let sounds = |s: &InterpretedScore| -> Vec<_> {
        pitches(s).into_iter().map(|(_, q, a)| (q, a)).collect()
    };
    assert_eq!(sounds(&saved), sounds(score), "{name}");
    assert_eq!(contradictions(&saved).len(), contradictions(score).len());
}

#[test]
fn new_clefs_move_notes_and_keep_their_pitches() {
    let mut tried = 0;
    for (name, score) in some_samples() {
        let before = contradictions(&score);
        let sounding = pitches(&score);
        let stems = |s: &InterpretedScore| -> Vec<i16> {
            let notes = s.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
            let notes = notes.flat_map(|o| s.get_notes(o.header.first_sub_obj));
            notes
                .filter(|n| !n.rest && !n.beamed)
                .map(|n| n.ystem - n.yd)
                .collect()
        };
        for (i, link) in places(&score, 1201).into_iter().enumerate() {
            let staffn = score.get_notes(score.get(link).unwrap().header.first_sub_obj)[0]
                .header
                .staffn;
            let clef = [3, 6, 10, 7, 1, 11][i % 6];
            let place = if i == 0 {
                SignPlace::Opening
            } else {
                SignPlace::Before(link)
            };
            let op = EditOp::InsertClef {
                place,
                staffn,
                clef,
            };
            let new = edited(&score, op).unwrap_or_else(|e| panic!("{name} L{link}: {e:?}"));
            assert_same(&pitches(&new), &sounding, &format!("{name} L{link}"));
            let wrong = contradictions(&new);
            assert!(
                wrong.len() <= before.len(),
                "{name} L{link} {clef}: {wrong:#?}"
            );
            assert_eq!(stems(&new).len(), stems(&score).len());
            if i % 3 == 0 {
                check_saved(&name, &new);
            }
            tried += 1;
        }
    }
    assert!(tried > least(20), "{tried}");
}

#[test]
fn new_key_signatures_keep_notes_sounding_the_same() {
    let (mut tried, mut refused) = (0, 0);
    for (name, score) in some_samples() {
        let before = contradictions(&score);
        let sounding = pitches(&score);
        for (i, link) in places(&score, 1201).into_iter().enumerate() {
            let sharps = [3, -2, 7, 0, -7, 1][i % 6];
            let staffn = (i % 2 == 1).then_some(1);
            let place = if i == 0 {
                SignPlace::Opening
            } else {
                SignPlace::Before(link)
            };
            let op = EditOp::InsertKeySig {
                place,
                staffn,
                sharps,
            };
            let new = match edited(&score, op) {
                Ok(new) => new,
                Err(EditError::NoKeyToCancel(_)) => {
                    refused += 1;
                    continue;
                }
                Err(e) => panic!("{name} L{link}: {e:?}"),
            };
            assert_same(
                &pitches(&new),
                &sounding,
                &format!("{name} L{link} {sharps}"),
            );
            let wrong = contradictions(&new);
            assert!(wrong.len() <= before.len(), "{name} L{link}: {wrong:#?}");
            if i % 3 == 0 {
                check_saved(&name, &new);
            }
            tried += 1;
        }
    }
    assert!(tried > least(20), "{tried}, {refused} refused");
}

#[test]
fn new_time_signatures_carry_on_to_the_next() {
    for (name, score) in samples() {
        let before = contradictions(&score);
        for (i, link) in places(&score, 1201).into_iter().enumerate() {
            let place = if i == 0 {
                SignPlace::Opening
            } else {
                SignPlace::Before(link)
            };
            let op = EditOp::InsertTimeSig {
                place,
                staffn: (i % 2 == 1).then_some(1),
                kind: 1,
                numerator: 5,
                denominator: 8,
            };
            let new = edited(&score, op).unwrap_or_else(|e| panic!("{name} L{link}: {e:?}"));
            let wrong = contradictions(&new);
            assert!(wrong.len() <= before.len(), "{name} L{link}: {wrong:#?}");
        }
    }
}

#[test]
fn new_barlines_split_a_measure() {
    let (mut tried, mut refused) = (0, 0);
    for (name, mut score) in some_samples() {
        // In one file, a measure number is out of date.
        super::barlines::number_measures(&mut score, None);
        let score = score;
        let before = contradictions(&score);
        let sounding = pitches(&score);
        let bars = |s: &InterpretedScore| -> Vec<(i32, i16)> {
            let bars = s.walk().filter_map(|o| match &o.data {
                ObjData::Measure(m) => {
                    let number = s.measures[&o.header.first_sub_obj][0].measure_num;
                    Some((m.l_time_stamp, number))
                }
                _ => None,
            });
            bars.collect()
        };
        for (i, link) in places(&score, 701).into_iter().enumerate() {
            let op = EditOp::InsertBarline {
                before: link,
                kind: 1,
            };
            let new = match edited(&score, op) {
                Ok(new) => new,
                Err(EditError::TupletAcross(_)) => {
                    refused += 1;
                    continue;
                }
                Err(e) => panic!("{name} L{link}: {e:?}"),
            };
            assert_same(&pitches(&new), &sounding, &format!("{name} L{link}"));
            let wrong = contradictions(&new);
            assert!(
                wrong.len() <= before.len() + !before.is_empty() as usize,
                "{name} L{link}: {wrong:#?}"
            );
            let (old, now) = (bars(&score), bars(&new));
            assert_eq!(now.len(), old.len() + 1);
            assert!(now.windows(2).all(|w| w[0].0 <= w[1].0), "{name}: {now:?}");
            assert_eq!(now.last().unwrap().1, old.last().unwrap().1 + 1, "{name}");
            if i % 3 == 0 {
                check_saved(&name, &new);
            }
            tried += 1;
        }
    }
    assert!(tried > least(20), "{tried}, {refused} refused");
}

#[test]
fn deleting_signs_and_barlines_keeps_the_pitches() {
    let mut tried = [0; 4];
    for (name, score) in some_samples() {
        // Its hidden opening time signature is 4/4, but its first measure says 3/4, so
        // there is no telling what should be in effect without the next one.
        if name == "wedding_16_prelude_a" {
            continue;
        }
        let before = contradictions(&score);
        let sounding = pitches(&score);
        let staves = (1, crate::draw::helpers::count_staves(&score) as i8);
        let mut seen = [0; 4];
        let mut found = Vec::new();
        for obj in score.walk() {
            let (kind, step) = match &obj.data {
                ObjData::Clef(c) if c.in_measure => (0, 5),
                ObjData::KeySig(k) if k.in_measure => (1, 1),
                ObjData::TimeSig(t) if t.in_measure => (2, 9),
                ObjData::Measure(_) if !barlines::starts_system(&score, obj.index) => (3, 41),
                _ => continue,
            };
            if seen[kind] % step == 0 {
                found.push((kind, obj.index));
            }
            seen[kind] += 1;
        }
        // The opening ones too
        for (kind, is_kind) in [
            (
                0,
                (|d| matches!(d, ObjData::Clef(_))) as fn(&ObjData) -> bool,
            ),
            (1, |d| matches!(d, ObjData::KeySig(_))),
            (2, |d| matches!(d, ObjData::TimeSig(_))),
        ] {
            let mut objects = score.walk();
            found.extend(objects.find(|o| is_kind(&o.data)).map(|o| (kind, o.index)));
        }
        for (i, (kind, link)) in found.into_iter().enumerate() {
            let op = EditOp::RemoveSign { link, staves };
            let new = edited(&score, op).unwrap_or_else(|e| panic!("{name} L{link}: {e:?}"));
            assert_same(&pitches(&new), &sounding, &format!("{name} L{link}"));
            let wrong = contradictions(&new);
            assert!(wrong.len() <= before.len(), "{name} L{link}: {wrong:#?}");
            if i % 4 == 0 {
                check_saved(&name, &new);
            }
            tried[kind] += 1;
        }
    }
    eprintln!("clefs, key and time signatures, barlines: {tried:?}");
    assert!(tried.iter().all(|n| *n > 10), "{tried:?}");
}
