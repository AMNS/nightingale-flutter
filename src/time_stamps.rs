//! Logical times of syncs and measures, recomputed from note durations.
//!
//! Port of the time parts of OG `CFilesBoth/SpaceTime.cp`: `CalcNoteLDur`,
//! `GetSpTimeInfo`, `FixMeasTimeStamps` and `FixTimeStamps`.

use crate::basic_types::{Link, NILINK};
use crate::defs::{UNKNOWN_L_DUR, WHOLEMR_L_DUR, WHOLE_L_DUR};
use crate::duration::simple_l_dur;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::ANote;
use std::collections::HashMap;

/// `MAX_SAFE_MEASDUR` (NLimits.h), in PDUR ticks.
/// `MAX_SAFE_MEASDUR` (NLimits.h): the longest a measure can last.
pub const MAX_SAFE_MEASDUR: i32 = 65500;

/// `TimeSigDur`: nominal length of a measure in PDUR ticks.
pub fn time_sig_dur(numerator: i8, denominator: i8) -> i32 {
    numerator as i32 * simple_l_dur(WHOLE_L_DUR, 0) / (denominator as i32).max(1)
}

/// The time signature in effect on `staffn` at `link`. Each Measure and Staff
/// subobject records it, so the search does not leave the system.
pub fn time_sig_at(score: &InterpretedScore, link: Link, staffn: i8) -> Option<(i8, i8)> {
    let mut cur = link;
    while let Some(obj) = score.get(cur) {
        let key = &obj.header.first_sub_obj;
        let found = match obj.data {
            ObjData::TimeSig(_) => score.timesigs.get(key).and_then(|v| {
                let sub = v.iter().find(|t| t.header.staffn == staffn)?;
                Some((sub.numerator, sub.denominator))
            }),
            ObjData::Measure(_) => score.measures.get(key).and_then(|v| {
                let sub = v.iter().find(|m| m.header.staffn == staffn)?;
                Some((sub.numerator, sub.denominator))
            }),
            ObjData::Staff(_) => score.staffs.get(key).and_then(|v| {
                let sub = v.iter().find(|s| s.staffn == staffn)?;
                Some((sub.numerator, sub.denominator))
            }),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
        cur = obj.header.left;
    }
    None
}

/// `CalcNoteLDur`: logical duration of a note or rest in PDUR ticks. Whole-measure
/// rests last as long as the time signature says, and tuplets are applied.
pub fn calc_note_l_dur(score: &InterpretedScore, note: &ANote, sync: Link) -> i32 {
    let l_dur = note.header.sub_type;
    if l_dur == UNKNOWN_L_DUR {
        return note.play_dur as i32;
    }
    let dur = if note.rest && l_dur <= WHOLEMR_L_DUR {
        let (num, denom) = time_sig_at(score, sync, note.header.staffn).unwrap_or((4, 4));
        time_sig_dur(num, denom) * -(l_dur as i32)
    } else {
        simple_l_dur(l_dur, note.ndots)
    };
    if note.in_tuplet {
        let ratios = tuplets_at(score, sync, note.voice);
        let ratios = ratios.iter().filter_map(|t| match &score.get(*t)?.data {
            ObjData::Tuplet(t) => Some((t.acc_num as i32, t.acc_denom as i32)),
            _ => None,
        });
        let (num, denom) = ratios.fold((1, 1), |(a, b), (num, denom)| (a * num, b * denom));
        return dur * denom / num;
    }
    dur
}

/// The tuplet that a sync of a voice is in, and those that this is in, outwards
pub(crate) fn tuplets_at(score: &InterpretedScore, sync: Link, voice: i8) -> Vec<Link> {
    let mut found = Vec::new();
    // LVSearch: the nearest Tuplet to the left in this voice, but for those inside another, which
    // can be over by then.
    let mut cur = sync;
    while let Some(obj) = score.get(cur) {
        if let ObjData::Tuplet(t) = &obj.data {
            if t.voice == voice && t.acc_num != 0 {
                let subs = score.tuplets.get(&obj.header.first_sub_obj);
                let mut subs = subs.into_iter().flatten();
                if !t.is_nested() || subs.any(|s| s.tp_sync == sync) {
                    found.push(cur);
                }
                if !t.is_nested() {
                    break;
                }
            }
        }
        cur = obj.header.left;
    }
    found
}

/// `EndMeasSearch`: the object that ends the measure containing `start`.
pub fn end_meas_search(score: &InterpretedScore, start: Link) -> Link {
    let mut cur = score.get(start).map_or(NILINK, |o| o.header.right);
    while let Some(obj) = score.get(cur) {
        if matches!(
            obj.data,
            ObjData::Measure(_) | ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_)
        ) {
            break;
        }
        cur = obj.header.right;
    }
    cur
}

/// Start times of the syncs in the measure starting at `measure`, and the time at
/// which it ends.
fn measure_times(score: &InterpretedScore, measure: Link) -> (Vec<(Link, i32)>, i32) {
    let (mut objects, end_time) = object_times(score, measure);
    objects.retain(|(l, _)| matches!(score.get(*l).map(|o| &o.data), Some(ObjData::Sync(_))));
    (objects, end_time)
}

/// `GetSpTimeInfo` without the spacing information: start times (`GetLTime`) of
/// the objects in a measure, and the time at which it ends. Objects attached to
/// others, such as beams and slurs, are left out.
pub fn object_times(score: &InterpretedScore, measure: Link) -> (Vec<(Link, i32)>, i32) {
    let dur = |note: &ANote, sync| Some(calc_note_l_dur(score, note, sync));
    object_times_with(score, measure, &dur)
}

/// `object_times`, with another way to tell how long notes last. `None` is for those that
/// last as long as the others make the measure.
pub(crate) fn object_times_with(
    score: &InterpretedScore,
    measure: Link,
    dur_of: &dyn Fn(&ANote, Link) -> Option<i32>,
) -> (Vec<(Link, i32)>, i32) {
    let mut staff_times: HashMap<i8, i32> = HashMap::new();
    // Voices not in the map are at `rest_time`, as OG's non-participating voices.
    let mut voice_times: HashMap<i8, i32> = HashMap::new();
    let mut other_voices = 0;
    let mut voice_staves: HashMap<i8, i8> = HashMap::new();
    let mut times = Vec::new();

    // Clefs, key and time signatures wait for the voices on their staves.
    fn sync_staves(
        staves: Vec<i8>,
        staff_times: &mut HashMap<i8, i32>,
        voice_times: &mut HashMap<i8, i32>,
        voice_staves: &HashMap<i8, i8>,
    ) -> i32 {
        let mut here = 0;
        for s in &staves {
            here = here.max(staff_times.get(s).copied().unwrap_or(0));
            for (v, _) in voice_staves.iter().filter(|(_, vs)| *vs == s) {
                here = here.max(voice_times.get(v).copied().unwrap_or(0));
            }
        }
        for s in &staves {
            staff_times.insert(*s, here);
            for (v, _) in voice_staves.iter().filter(|(_, vs)| *vs == s) {
                let t = voice_times.entry(*v).or_insert(here);
                *t = (*t).max(here);
            }
        }
        here
    }

    let end = end_meas_search(score, measure);
    let mut cur = score.get(measure).map_or(NILINK, |o| o.header.right);
    while cur != end {
        let Some(obj) = score.get(cur) else { break };
        let key = &obj.header.first_sub_obj;
        let start_time = |notes: &[ANote], voices: &HashMap<i8, i32>, other: i32| {
            notes.iter().fold(0, |t: i32, n| {
                t.max(voices.get(&n.voice).copied().unwrap_or(other))
                    .max(staff_times.get(&n.header.staffn).copied().unwrap_or(0))
            })
        };
        match obj.data {
            ObjData::Sync(_) => {
                let notes = score.notes.get(key).map_or(&[][..], |v| &v[..]);
                let here = start_time(notes, &voice_times, other_voices);
                let mut min_dur = None;
                for n in notes {
                    voice_staves.insert(n.voice, n.header.staffn);
                    let Some(dur) = dur_of(n, cur) else { continue };
                    min_dur = Some(min_dur.map_or(dur, |min: i32| min.min(dur)));
                    voice_times.insert(n.voice, here + dur);
                }
                times.push((cur, here));
                let Some(min_dur) = min_dur else {
                    cur = obj.header.right;
                    continue;
                };
                // Voices that take no part catch up with the shortest that does.
                for (v, t) in voice_times.iter_mut() {
                    if *t <= here && !notes.iter().any(|n| n.voice == *v) {
                        *t = here + min_dur;
                    }
                }
                if other_voices <= here {
                    other_voices = here + min_dur;
                }
            }
            ObjData::GrSync(_) => {
                let notes = score.grnotes.get(key).map_or(&[][..], |v| &v[..]);
                let here = start_time(notes, &voice_times, other_voices);
                for n in notes {
                    voice_times.insert(n.voice, here);
                    voice_staves.insert(n.voice, n.header.staffn);
                }
                times.push((cur, here));
            }
            ObjData::Clef(_) | ObjData::KeySig(_) | ObjData::TimeSig(_) => {
                let staves: Vec<i8> = match obj.data {
                    ObjData::Clef(_) => score
                        .clefs
                        .get(key)
                        .map(|v| v.iter().map(|s| s.header.staffn).collect()),
                    ObjData::KeySig(_) => score
                        .keysigs
                        .get(key)
                        .map(|v| v.iter().map(|s| s.header.staffn).collect()),
                    _ => score
                        .timesigs
                        .get(key)
                        .map(|v| v.iter().map(|s| s.header.staffn).collect()),
                }
                .unwrap_or_default();
                let here = sync_staves(staves, &mut staff_times, &mut voice_times, &voice_staves);
                times.push((cur, here));
            }
            ObjData::PsMeas(_) | ObjData::RptEnd(_) | ObjData::Spacer(_) => {
                let ends = voice_times.values().chain(staff_times.values());
                times.push((cur, ends.fold(other_voices, |a, b| a.max(*b))));
            }
            _ => {}
        }
        cur = obj.header.right;
    }

    let end_time = voice_times
        .values()
        .chain(staff_times.values())
        .fold(other_voices, |a, b| a.max(*b));
    (times, end_time)
}

/// `RhythmUnderstood` (not strict): no unknown durations, or some known ones.
fn rhythm_understood(score: &InterpretedScore, syncs: &[(Link, i32)]) -> bool {
    let mut durs = syncs.iter().filter_map(|(l, _)| {
        let key = score.get(*l)?.header.first_sub_obj;
        score.notes.get(&key)
    });
    let mut any = false;
    let known = durs.any(|notes| {
        any |= !notes.is_empty();
        notes.iter().any(|n| n.header.sub_type != UNKNOWN_L_DUR)
    });
    known || !any
}

fn next_measure(score: &InterpretedScore, measure: Link) -> Option<Link> {
    let mut cur = score.get(measure)?.header.right;
    while let Some(obj) = score.get(cur) {
        if matches!(obj.data, ObjData::Measure(_)) {
            return Some(cur);
        }
        cur = obj.header.right;
    }
    None
}

/// The Measure object at or before `link`.
pub fn measure_of(score: &InterpretedScore, link: Link) -> Option<Link> {
    let mut cur = link;
    while let Some(obj) = score.get(cur) {
        if matches!(obj.data, ObjData::Measure(_)) {
            return Some(cur);
        }
        cur = obj.header.left;
    }
    None
}

fn measure_time(obj: Option<&InterpretedObject>) -> i32 {
    match obj.map(|o| &o.data) {
        Some(ObjData::Measure(m)) => m.l_time_stamp,
        _ => 0,
    }
}

/// `FixTimeStamps` for the measure containing `link`: recompute its syncs' times
/// from their durations, and move the following measures by its change in length.
pub fn fix_time_stamps(score: &mut InterpretedScore, link: Link) {
    let Some(measure) = measure_of(score, link) else {
        return;
    };
    let (syncs, end_time) = measure_times(score, measure);
    if !rhythm_understood(score, &syncs) {
        return;
    }
    for (link, time) in syncs {
        if let Some(ObjData::Sync(s)) = score.get_mut(link).map(|o| &mut o.data) {
            s.time_stamp = if time > MAX_SAFE_MEASDUR {
                u16::MAX
            } else {
                time as u16
            };
        }
    }

    let Some(next) = next_measure(score, measure) else {
        return;
    };
    let old_dur = measure_time(score.get(next)).saturating_sub(measure_time(score.get(measure)));
    let change = end_time.saturating_sub(old_dur);
    let mut cur = Some(next);
    while let Some(m) = cur.filter(|_| change != 0) {
        if let Some(ObjData::Measure(m)) = score.get_mut(m).map(|o| &mut o.data) {
            m.l_time_stamp = m.l_time_stamp.saturating_add(change);
        }
        cur = next_measure(score, m);
    }
}

/// One object in a measure, with what decides the space after it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpineItem {
    pub link: Link,
    pub is_sync: bool,
    /// Duration that controls the space after this object, 0 if it is not a sync.
    pub dur: i32,
    /// Fraction of `dur` that applies.
    pub frac: f32,
}

/// `GetSpTimeInfo` with `GetSpaceInfo`: the objects of a measure. At each sync, the
/// space is controlled by the note that ends first, of those in any voice that last
/// until the next object, and by the shortest of these if several end together.
pub fn measure_spine(score: &InterpretedScore, measure: Link) -> Vec<SpineItem> {
    let (objects, end_time) = object_times(score, measure);
    let mut voices: HashMap<i8, (i32, i32)> = HashMap::new(); // end time, duration
    let mut spine = Vec::new();
    for (i, &(link, start)) in objects.iter().enumerate() {
        let obj = score.get(link).map(|o| (&o.data, o.header.first_sub_obj));
        let Some((ObjData::Sync(_), key)) = obj else {
            spine.push(SpineItem {
                link,
                is_sync: false,
                dur: 0,
                frac: 1.0,
            });
            continue;
        };
        for n in score.notes.get(&key).into_iter().flatten() {
            let dur = calc_note_l_dur(score, n, link);
            voices.insert(n.voice, (start + dur, dur));
        }
        let next = objects.get(i + 1).map_or(end_time, |o| o.1);
        let lasting = voices.values();
        let control = lasting.filter(|(end, _)| *end > start && *end >= next);
        let (end, dur) = control.min().copied().unwrap_or((next, next - start));
        spine.push(SpineItem {
            link,
            is_sync: true,
            dur,
            frac: if dur > 0 {
                (end - start) as f32 / dur as f32
            } else {
                0.0
            },
        });
    }
    spine
}
