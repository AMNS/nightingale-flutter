//! How loud notes are by the dynamic marks before them, as far as their velocities don't say.
//!
//! In OG, a mark gives its velocity to all notes as far as the next one. So hairpins do nothing,
//! what comes after `sf` is as loud as that, and `più p` is the same as `mf`. Here, notes under a
//! hairpin go from one level to the next, `sf` is for its own note, and after `fp` it is `p`.
//! Notes that were given other velocities, such as recorded ones, are played with those.

use super::export::dynamic_to_velocity;
use crate::basic_types::Link;
use crate::defs::{FIRSTHAIRPIN_DYNAM, FIRSTREL_DYNAM, FIRSTSF_DYNAM};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, DynamicType};
use std::collections::HashMap;

/// From one level to another between two times. Before the next one it stays there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Curve {
    start: i64,
    end: i64,
    from: f32,
    to: f32,
}

/// A mark or hairpin, and its times in ticks
#[derive(Debug, Clone, Copy)]
struct Mark {
    start: i64,
    end: i64,
    kind: u8,
}

impl Mark {
    fn is_hairpin(&self) -> bool {
        self.kind >= FIRSTHAIRPIN_DYNAM
    }
}

#[derive(Debug, Default)]
struct OfStaff {
    /// What the marks have given to notes, from when on
    given: Vec<(i64, u8)>,
    curves: Vec<Curve>,
}

/// The dynamics of each staff
#[derive(Debug, Default)]
pub struct Dynamics(HashMap<i8, OfStaff>);

/// One level louder or softer than a velocity
fn next_level(from: f32, louder: bool) -> f32 {
    let (pppp, ffff) = (DynamicType::PpppDynam as i8, DynamicType::FfffDynam as i8);
    let mut levels = (pppp..=ffff).map(|kind| dynamic_to_velocity(kind) as f32);
    match louder {
        true => levels.find(|l| *l > from + 1.0),
        false => levels.rfind(|l| *l < from - 1.0),
    }
    .unwrap_or(from)
}

impl Dynamics {
    pub fn of(score: &InterpretedScore) -> Self {
        if !crate::prefs::with(|p| p.expression) {
            return Self::default();
        }
        let mut places = HashMap::<Link, i64>::new();
        let mut marks = HashMap::<i8, Vec<Mark>>::new();
        let mut notes = HashMap::<i8, Vec<i64>>::new();
        let mut first = HashMap::<i8, u8>::new();
        let mut measure = 0;
        for obj in score.walk() {
            let key = &obj.header.first_sub_obj;
            match &obj.data {
                ObjData::Staff(_) => {
                    for s in score.staffs.get(key).into_iter().flatten() {
                        let kind = s.dynamic_type.max(0) as u8;
                        first.entry(s.staffn).or_insert(kind);
                    }
                }
                ObjData::Measure(m) => {
                    measure = m.l_time_stamp.max(0) as i64;
                    places.insert(obj.index, measure);
                }
                ObjData::Sync(s) => {
                    let now = measure + s.time_stamp as i64;
                    places.insert(obj.index, now);
                    for n in score.notes.get(key).into_iter().flatten() {
                        notes.entry(n.header.staffn).or_default().push(now);
                    }
                }
                _ => {}
            }
        }
        for obj in score.walk() {
            let ObjData::Dynamic(d) = &obj.data else {
                continue;
            };
            let Some(&start) = places.get(&d.first_sync_l) else {
                continue;
            };
            let end = places.get(&d.last_sync_l).copied().unwrap_or(start);
            for sub in score
                .dynamics
                .get(&obj.header.first_sub_obj)
                .into_iter()
                .flatten()
            {
                marks.entry(sub.header.staffn).or_default().push(Mark {
                    start,
                    end: end.max(start),
                    kind: d.dynamic_type.max(0) as u8,
                });
            }
        }
        let all = marks.into_iter().map(|(staffn, marks)| {
            let notes = notes.get(&staffn).map_or(&[][..], |n| n);
            let first = first.get(&staffn).copied().unwrap_or(0);
            (staffn, OfStaff::of(marks, notes, first))
        });
        Self(all.collect())
    }

    /// The velocity of a note at a time
    pub fn velocity(&self, note: &ANote, time: i64) -> u8 {
        let old = note.on_velocity;
        let staff = self.0.get(&note.header.staffn);
        staff.map_or(old, |s| s.velocity(old, time))
    }
}

impl OfStaff {
    /// `notes` are the times of notes and rests, and `first` is the dynamic at the start.
    fn of(mut marks: Vec<Mark>, notes: &[i64], first: u8) -> Self {
        // A mark at the start of a hairpin is where that begins.
        marks.sort_by_key(|m| (m.start, m.is_hairpin()));
        let mut level = dynamic_to_velocity(first as i8) as f32;
        let mut result = Self {
            given: vec![(i64::MIN, first)],
            curves: vec![Curve {
                start: i64::MIN,
                end: i64::MIN,
                from: level,
                to: level,
            }],
        };
        let any_between = |from: i64, to: i64| notes.iter().any(|time| *time > from && *time < to);
        let mut at = 0;
        while let Some(&mark) = marks.get(at) {
            at += 1;
            let mut end = mark.end;
            let before = level;
            if !mark.is_hairpin() {
                result.given.push((mark.start, mark.kind));
                level = match mark.kind {
                    k if k < FIRSTREL_DYNAM => dynamic_to_velocity(k as i8) as f32,
                    k if k < FIRSTSF_DYNAM => {
                        let louder = [DynamicType::MenopDynam, DynamicType::PiufDynam];
                        next_level(level, louder.iter().any(|l| *l as u8 == k))
                    }
                    k if [DynamicType::FpDynam, DynamicType::SfpDynam]
                        .iter()
                        .any(|l| *l as u8 == k) =>
                    {
                        dynamic_to_velocity(DynamicType::PDynam as i8) as f32
                    }
                    _ => continue,
                };
            } else {
                // One that goes on in the next system is two.
                while let Some(more) = marks
                    .get(at)
                    .filter(|m| m.kind == mark.kind && m.start >= end && !any_between(end, m.start))
                {
                    end = more.end;
                    at += 1;
                }
                let louder = mark.kind == DynamicType::CrescDynam as u8;
                let next = marks[at..].iter().find(|m| m.start >= end);
                let next = next.filter(|m| m.kind < FIRSTREL_DYNAM);
                let next = next.filter(|m| !any_between(end, m.start));
                let goal = next.map(|m| dynamic_to_velocity(m.kind as i8) as f32);
                let goal = goal.filter(|g| *g != level && (*g > level) == louder);
                level = goal.unwrap_or(next_level(level, louder));
            }
            result.curves.push(Curve {
                start: mark.start,
                end,
                from: before,
                to: level,
            });
        }
        result
    }

    fn velocity(&self, old: u8, time: i64) -> u8 {
        let given = self.given.iter().rfind(|g| g.0 <= time);
        let (from, kind) = *given.unwrap_or(&(i64::MIN, 0));
        if old != dynamic_to_velocity(kind as i8) {
            return old;
        }
        if kind >= FIRSTSF_DYNAM && from == time {
            return match kind == DynamicType::FpDynam as u8 {
                true => dynamic_to_velocity(DynamicType::FDynam as i8),
                false => old,
            };
        }
        let Some(curve) = self.curves.iter().rfind(|c| c.start <= time) else {
            return old;
        };
        let level = if time >= curve.end {
            curve.to
        } else {
            let part = (time - curve.start) as f32 / (curve.end - curve.start) as f32;
            curve.from + part * (curve.to - curve.from)
        };
        level.round().clamp(1.0, 127.0) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DynamicType::*;

    const NOTES: [i64; 9] = [0, 10, 20, 30, 40, 50, 60, 70, 80];

    /// What notes 10 ticks apart are played with, after marks from one time to another
    fn velocities(marks: &[(DynamicType, i64, i64)]) -> Vec<u8> {
        let all = marks.iter().map(|&(kind, start, end)| Mark {
            start,
            end,
            kind: kind as u8,
        });
        let staff = OfStaff::of(all.collect(), &NOTES, 0);
        let played = NOTES.iter().map(|&time| {
            let given = staff.given.iter().rfind(|g| g.0 <= time).unwrap().1;
            staff.velocity(dynamic_to_velocity(given as i8), time)
        });
        played.collect()
    }

    #[test]
    fn hairpins_go_from_level_to_level() {
        // p to f, which is at its end or at the next note
        let to_f = [35, 35, 49, 63, 76, 90, 90, 90, 90];
        let hairpin = (CrescDynam, 10, 50);
        assert_eq!(
            velocities(&[(PDynam, 0, 0), hairpin, (FDynam, 50, 50)]),
            to_f
        );
        let next = velocities(&[(PDynam, 0, 0), hairpin, (FDynam, 60, 60)]);
        assert_eq!(next, to_f);
        // Without a mark after it, or with one that is softer, to the next level
        let alone = velocities(&[(PDynam, 0, 0), hairpin]);
        assert_eq!(alone, [35, 35, 40, 45, 50, 55, 55, 55, 55]);
        let sudden = velocities(&[(PDynam, 0, 0), hairpin, (PDynam, 60, 60)]);
        assert_eq!(sudden, [35, 35, 40, 45, 50, 55, 35, 35, 35]);
        // In two systems
        let halves = [(PDynam, 0, 0), (CrescDynam, 10, 30), (CrescDynam, 30, 50)];
        assert_eq!(velocities(&halves), alone);
        // There and back
        let both = [(PDynam, 0, 0), (CrescDynam, 0, 20), (DimDynam, 20, 40)];
        assert_eq!(velocities(&both), [35, 45, 55, 45, 35, 35, 35, 35, 35]);
    }

    #[test]
    fn accents_are_for_their_own_notes() {
        let sf = velocities(&[(PDynam, 0, 0), (SfDynam, 20, 20)]);
        assert_eq!(sf[..4], [35, 35, 127, 35]);
        assert_eq!(velocities(&[(FpDynam, 10, 10)])[..4], [75, 90, 35, 35]);
        assert_eq!(velocities(&[(SfpDynam, 10, 10)])[..4], [75, 127, 35, 35]);
        assert_eq!(velocities(&[(PiufDynam, 10, 10)])[..3], [75, 90, 90]);
        assert_eq!(velocities(&[(PiupDynam, 10, 10)])[..3], [75, 55, 55]);
    }

    #[test]
    fn other_velocities_stay() {
        let marks = vec![Mark {
            start: 0,
            end: 80,
            kind: CrescDynam as u8,
        }];
        let staff = OfStaff::of(marks, &NOTES, 0);
        assert_eq!(staff.velocity(75, 40), 83);
        assert_eq!(staff.velocity(64, 40), 64);
    }
}
