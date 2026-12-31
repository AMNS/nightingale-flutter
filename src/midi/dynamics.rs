//! How loud notes are by the dynamic marks before them, as far as their velocities don't say.
//!
//! In OG, a mark gives its velocity to all notes as far as the next one. So hairpins do nothing,
//! what comes after `sf` is as loud as that, and `più p` is the same as `mf`. Here:
//!
//! - Notes under a hairpin go from one level to the next, and so they do after `cresc.`, `dim.` and
//!   the like, as far as the next mark.
//! - `sf` is for its own note and louder than what is around it, and after `fp` it is `p`.
//! - Marks that OG doesn't have, such as `ffp` or `sub. p`, are texts, and count too.
//! - A staff without any marks goes with another of its part, as the left hand of a piano does.
//!
//! Notes that were given other velocities, such as recorded ones, are played with those.

use super::export::dynamic_to_velocity;
use super::performance::part_of;
use super::swell::PARTS;
use crate::basic_types::{Ddist, Link};
use crate::draw::draw_object::is_sonata_font;
use crate::duration::code_to_l_dur;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, AStaff, DynamicType, GraphicType};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The most measures that `cresc.` and the like are for, unless they say `poco a poco`
const MOST_MEASURES: usize = 4;
/// `n`, for niente
const NOTHING: f32 = 1.0;

/// What a mark or a word says
#[derive(Debug, Clone, Copy, PartialEq)]
enum Meaning {
    /// This loud from here on
    Level(f32),
    /// This many levels louder, or softer
    Steps(i8),
    /// For its own note alone
    Accent(Attack),
    /// For its own note, and then this loud
    AccentThen(Attack, f32),
    /// Little by little, this many levels
    Hairpin(i8),
    /// The same in words, which don't say how far it goes. `long` is whether they say it takes long.
    Word { steps: i8, long: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Attack {
    /// `sf`: louder than what is around it
    Sforzando,
    /// This loud
    Level(f32),
}

impl Attack {
    fn level(self, around: f32) -> f32 {
        match self {
            Self::Sforzando => next_level(next_level(around, true), true),
            Self::Level(level) => level,
        }
    }
}

fn level_of(kind: DynamicType) -> f32 {
    dynamic_to_velocity(kind as i8) as f32
}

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

fn steps_from(from: f32, steps: i8) -> f32 {
    (0..steps.abs()).fold(from, |level, _| next_level(level, steps > 0))
}

impl Meaning {
    /// Of one of OG's marks
    fn of(kind: i8) -> Option<Self> {
        use DynamicType::*;
        let is = |other: DynamicType| kind == other as i8;
        Some(match kind {
            k if (PpppDynam as i8..=FfffDynam as i8).contains(&k) => {
                Self::Level(dynamic_to_velocity(k) as f32)
            }
            _ if is(PiupDynam) || is(MenofDynam) => Self::Steps(-1),
            _ if is(PiufDynam) || is(MenopDynam) => Self::Steps(1),
            _ if is(FpDynam) => Self::AccentThen(Attack::Level(level_of(FDynam)), level_of(PDynam)),
            _ if is(SfpDynam) => Self::AccentThen(Attack::Sforzando, level_of(PDynam)),
            k if (SfDynam as i8..=RfzDynam as i8).contains(&k) => Self::Accent(Attack::Sforzando),
            _ if is(DimDynam) => Self::Hairpin(-1),
            _ if is(CrescDynam) => Self::Hairpin(1),
            _ => return None,
        })
    }

    /// Of letters such as `ffp`
    fn of_letters(text: &str) -> Option<Self> {
        let run = |text: &str, letter: char| text.chars().take_while(|c| *c == letter).count();
        // More of them than OG has are as loud or soft as those.
        let soft = |count: usize| {
            let all = [
                DynamicType::PDynam,
                DynamicType::PpDynam,
                DynamicType::PppDynam,
                DynamicType::PpppDynam,
            ];
            level_of(all[count.clamp(1, 4) - 1])
        };
        let loud = |count: usize| {
            let all = [
                DynamicType::FDynam,
                DynamicType::FfDynam,
                DynamicType::FffDynam,
                DynamicType::FfffDynam,
            ];
            level_of(all[count.clamp(1, 4) - 1])
        };
        match text {
            "n" | "niente" => return Some(Self::Level(NOTHING)),
            "mp" => return Some(Self::Level(level_of(DynamicType::MpDynam))),
            "mf" => return Some(Self::Level(level_of(DynamicType::MfDynam))),
            _ => {}
        }
        let (p, f) = (run(text, 'p'), run(text, 'f'));
        if p > 0 && p == text.len() {
            return Some(Self::Level(soft(p)));
        }
        if f > 0 && f == text.len() {
            return Some(Self::Level(loud(f)));
        }
        // sf, sfz, sffz, rf, rfz, fz, sfp, sffzpp, ffp, fmp and so on
        let is_forced = text.starts_with(['s', 'r']);
        let rest = text.trim_start_matches(['s', 'r']);
        let f = run(rest, 'f');
        let after = &rest[f..];
        let is_z = after.starts_with('z');
        let after = after.strip_prefix('z').unwrap_or(after);
        if f == 0 || text.len() - rest.len() > 1 {
            return None;
        }
        let attack = match (is_forced || is_z, f) {
            (true, 1) => Attack::Sforzando,
            (true, f) => Attack::Level(loud(f + 1)),
            (false, f) => Attack::Level(loud(f)),
        };
        if after.is_empty() {
            return Some(Self::Accent(attack));
        }
        match Self::of_letters(after)? {
            Self::Level(level) => Some(Self::AccentThen(attack, level)),
            _ => None,
        }
    }

    /// Of a text, which is in the music font or not
    fn read(text: &str, is_music: bool) -> Option<Self> {
        if is_music {
            return Self::of_letters(text.trim());
        }
        let text = text.to_lowercase();
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
        let (mut steps, mut level, mut more) = (None, None, None);
        let (mut much, mut poco) = (false, 0);
        for &word in &words {
            match word {
                "cresc" | "crescendo" => steps = Some(1),
                "dim" | "dimin" | "diminuendo" | "decresc" | "decrescendo" | "calando" => {
                    steps = Some(-1)
                }
                // To nothing, or nearly
                "morendo" | "smorz" | "smorzando" | "perdendosi" | "perdendo" => steps = Some(-3),
                "molto" => much = true,
                "poco" => poco += 1,
                "più" | "piu" => more = Some(true),
                "meno" => more = Some(false),
                "sub" | "subito" => {}
                "a" | "e" | "ed" | "sempre" | "ma" | "non" | "troppo" | "un" | "marc"
                | "marcato" | "espr" | "espressivo" | "dolce" | "cantabile" | "legato"
                | "leggiero" | "possibile" => {}
                "rit" | "ritard" | "ritardando" | "rall" | "rallentando" | "allarg"
                | "allargando" | "accel" | "accelerando" | "string" | "stringendo" => {}
                "piano" => level = Some("p"),
                "pianissimo" => level = Some("pp"),
                "pianississimo" => level = Some("ppp"),
                "forte" => level = Some("f"),
                "fortissimo" => level = Some("ff"),
                "fortississimo" => level = Some("fff"),
                "sforzando" | "sforzato" | "rinforzando" | "forzando" => level = Some("sf"),
                "mezzo" => {}
                _ if level.is_none() && Self::of_letters(word).is_some() => level = Some(word),
                _ => return None,
            }
        }
        if let Some(steps) = steps {
            let steps = if much { 2 * steps } else { steps };
            let long = poco > 1;
            return Some(Self::Word { steps, long });
        }
        let level = level?;
        // A letter alone can be a finger, a rehearsal mark, or the name of an instrument, as "piano"
        // can.
        if words.len() == 1 && matches!(level, "p" | "f" | "n") {
            return (words == ["forte"]).then(|| Self::Level(level_of(DynamicType::FDynam)));
        }
        if let (Some(more), "p" | "f") = (more, level) {
            return Some(Self::Steps(if more == (level == "f") { 1 } else { -1 }));
        }
        match (words.contains(&"mezzo"), level) {
            (true, "p") => Self::of_letters("mp"),
            (true, "f") => Self::of_letters("mf"),
            _ => Self::of_letters(level),
        }
    }
}

/// A mark, and its times in ticks
#[derive(Debug, Clone, Copy)]
struct Mark {
    start: i64,
    end: i64,
    /// OG's kind, or 0 for a text
    kind: u8,
    meaning: Meaning,
}

impl Mark {
    fn is_gradual(&self) -> bool {
        matches!(self.meaning, Meaning::Hairpin(_) | Meaning::Word { .. })
    }
}

/// From one level to another between two times. Before the next one it stays there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Curve {
    start: i64,
    end: i64,
    from: f32,
    to: f32,
}

#[derive(Debug, Default, Clone)]
struct OfStaff {
    /// What the marks have given to notes, from when on
    given: Vec<(i64, u8)>,
    curves: Vec<Curve>,
    /// Accents, by when they are
    attacks: BTreeMap<i64, f32>,
}

/// The dynamics of each staff
#[derive(Debug, Default)]
pub struct Dynamics(HashMap<i8, OfStaff>);

/// The staff that a mark is for, that belongs to one of `staves` and is `down` from its top. That is its
/// own, unless it was dragged past a whole other staff. Then it is the one that it is below. So is a
/// hairpin above a staff that has its letters below it, as `is_below` says.
fn staff_above(staves: &[(i8, i32, i32)], staffn: i8, down: i32, is_below: bool) -> i8 {
    let Some(own) = staves.iter().position(|s| s.0 == staffn) else {
        return staffn;
    };
    let y = staves[own].1 + down;
    let is_past_above = own > 0 && (is_below && down < 0 || y < staves[own - 1].1);
    let is_past_below = staves.get(own + 1).is_some_and(|next| y > next.2);
    if !(is_past_below || is_past_above) {
        return staffn;
    }
    let above = staves.iter().rfind(|s| s.1 < y);
    above.map_or(staves[0].0, |s| s.0)
}

/// Where syncs, barlines and the ends of systems are, across the page and in time. Marks say how far
/// they are from one, and that can be far: a hairpin under one long note begins and ends at its sync.
#[derive(Debug, Default)]
struct Places {
    /// Which system each is in, where, and when
    of: HashMap<Link, (usize, i32, i64)>,
    /// From left to right
    systems: Vec<Vec<(i32, i64)>>,
    /// As near as this is at the same place: a few spaces, since letters are as wide as that
    near: i32,
}

impl Places {
    fn of(score: &InterpretedScore) -> Self {
        let mut new = Self::default();
        let (mut measure, mut right, mut end) = (0, 0, 0);
        for obj in score.walk() {
            let x = score.sys_rel_xd(obj.index);
            let add = |new: &mut Self, x: i32, time: i64| {
                let system = new.systems.len().saturating_sub(1);
                new.of.insert(obj.index, (system, x, time));
                if let Some(all) = new.systems.last_mut() {
                    all.push((x, time));
                }
            };
            match &obj.data {
                ObjData::System(_) => {
                    // The one before ends when this begins, which is what is known by then.
                    if let Some(all) = new.systems.last_mut() {
                        all.push((right, end));
                    }
                    new.systems.push(Vec::new());
                    add(&mut new, 0, end);
                }
                ObjData::Staff(_) => {
                    let staffs = score.staffs.get(&obj.header.first_sub_obj);
                    if let Some(s) = staffs.and_then(|s| s.first()) {
                        right = s.staff_right as i32;
                        new.near = s.staff_height as i32 * 7 / 8;
                    }
                }
                ObjData::Measure(m) => {
                    measure = m.l_time_stamp.max(0) as i64;
                    end = end.max(measure);
                    add(&mut new, x, measure);
                }
                ObjData::Sync(s) => {
                    let now = measure + s.time_stamp as i64;
                    for n in crate::edit::place::notes_of(score, obj.index) {
                        let l_dur = n.header.sub_type.max(1);
                        end = end.max(now + code_to_l_dur(l_dur, n.ndots) as i64);
                    }
                    add(&mut new, x, now);
                }
                _ => {}
            }
        }
        if let Some(all) = new.systems.last_mut() {
            all.push((right, end));
        }
        new
    }

    /// When something is that is this far to the right of an object. Unless `is_gradual`, it isn't
    /// before that because it is a little to the left.
    fn time(&self, link: Link, right: Ddist, is_gradual: bool) -> Option<i64> {
        let &(system, x, time) = self.of.get(&link)?;
        let right = right as i32;
        if right.abs() <= self.near {
            return Some(time);
        }
        let at = x + right;
        let all = &self.systems[system];
        let nearest = all.iter().min_by_key(|p| (p.0 - at).abs())?;
        if (nearest.0 - at).abs() <= self.near {
            return Some(nearest.1);
        }
        if right < 0 && !is_gradual {
            return Some(time);
        }
        let before = all.iter().rfind(|p| p.0 <= at);
        let after = all.iter().find(|p| p.0 > at);
        Some(match (before, after) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (at - a.0) as i64 / (b.0 - a.0) as i64,
            (Some(only), None) | (None, Some(only)) => only.1,
            (None, None) => time,
        })
    }
}

/// Times that the marks of all staves need, in ticks
#[derive(Debug, Default)]
struct Times {
    measures: Vec<i64>,
    end: i64,
}

impl Dynamics {
    pub fn of(score: &InterpretedScore) -> Self {
        if !crate::prefs::with(|p| p.expression) {
            return Self::default();
        }
        let places = Places::of(score);
        let mut marks = HashMap::<i8, Vec<Mark>>::new();
        let mut notes = HashMap::<i8, Vec<i64>>::new();
        let mut first = BTreeMap::<i8, u8>::new();
        let mut times = Times::default();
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
                    if times.measures.last().is_none_or(|last| *last < measure) {
                        times.measures.push(measure);
                    }
                    times.end = times.end.max(measure);
                }
                ObjData::Sync(s) => {
                    let now = measure + s.time_stamp as i64;
                    times.end = times.end.max(now);
                    for n in score.notes.get(key).into_iter().flatten() {
                        notes.entry(n.header.staffn).or_default().push(now);
                    }
                }
                _ => {}
            }
        }
        // Staves whose letters are all below them
        let is_letters = |d: &&InterpretedObject| match &d.data {
            ObjData::Dynamic(d) => matches!(Meaning::of(d.dynamic_type), Some(Meaning::Level(_))),
            _ => false,
        };
        let letters = score.walk().filter(is_letters);
        let subs = letters.filter_map(|o| score.dynamics.get(&o.header.first_sub_obj));
        let mut below = HashSet::new();
        let mut above = HashSet::new();
        for sub in subs.flatten() {
            let side = if sub.yd < 0 { &mut above } else { &mut below };
            side.insert(sub.header.staffn);
        }
        below.retain(|staffn| !above.contains(staffn));
        // Of the system: its staves that are seen, how high they are and where they end
        let mut staves: Vec<(i8, i32, i32)> = Vec::new();
        for obj in score.walk() {
            match &obj.data {
                ObjData::Staff(_) => {
                    let all = score.staffs.get(&obj.header.first_sub_obj);
                    let all = all.into_iter().flatten().filter(|s| s.visible);
                    let place = |s: &AStaff| {
                        let top = s.staff_top as i32;
                        (s.staffn, top, top + s.staff_height as i32)
                    };
                    staves = all.map(place).collect();
                    staves.sort_by_key(|s| s.1);
                }
                ObjData::Dynamic(d) => {
                    let Some(meaning) = Meaning::of(d.dynamic_type) else {
                        continue;
                    };
                    let is_gradual = matches!(meaning, Meaning::Hairpin(_));
                    let subs = score.dynamics.get(&obj.header.first_sub_obj);
                    for sub in subs.into_iter().flatten() {
                        let right = obj.header.xd + sub.xd;
                        let Some(start) = places.time(d.first_sync_l, right, is_gradual) else {
                            continue;
                        };
                        let end = is_gradual.then(|| places.time(d.last_sync_l, sub.endxd, true));
                        let staffn = sub.header.staffn;
                        let is_below = is_gradual && below.contains(&staffn);
                        let staffn = staff_above(&staves, staffn, sub.yd as i32, is_below);
                        marks.entry(staffn).or_default().push(Mark {
                            start,
                            end: end.flatten().map_or(start, |end| end.max(start)),
                            kind: d.dynamic_type.max(0) as u8,
                            meaning,
                        });
                    }
                }
                ObjData::Graphic(g) if g.graphic_type == GraphicType::GrString as i8 => {
                    let text = score.graphic_strings.get(&obj.header.first_sub_obj);
                    let meaning = text.and_then(|t| Meaning::read(t, is_sonata_font(g, score)));
                    let (Some(start), Some(meaning)) =
                        (places.time(g.first_obj, obj.header.xd, false), meaning)
                    else {
                        continue;
                    };
                    marks.entry(g.ext_header.staffn).or_default().push(Mark {
                        start,
                        end: start,
                        kind: 0,
                        meaning,
                    });
                }
                _ => {}
            }
        }
        let of_staff = |staffn: i8, marks: Vec<Mark>| {
            let notes = notes.get(&staffn).map_or(&[][..], |n| n);
            OfStaff::of(
                marks,
                notes,
                first.get(&staffn).copied().unwrap_or(0),
                &times,
            )
        };
        let all = first.keys().filter_map(|&staffn| {
            let own = marks.get(&staffn).cloned();
            let marks = own.or_else(|| {
                let part = part_of(score, staffn)?;
                let others = part.first_staff..=part.last_staff;
                let nearest = others.filter(|s| marks.contains_key(s));
                let nearest = nearest.min_by_key(|s| (s - staffn).abs())?;
                // They didn't give anything to the notes here.
                let marks = marks[&nearest].iter();
                Some(marks.map(|m| Mark { kind: 0, ..*m }).collect())
            })?;
            Some((staffn, of_staff(staffn, marks)))
        });
        Self(all.collect())
    }

    /// The velocities that a note would have between two times, if they aren't the same
    pub fn during(&self, note: &ANote, start: i64, end: i64) -> Option<[u8; PARTS + 1]> {
        let staff = self.0.get(&note.header.staffn)?;
        if !staff.is_given(note.on_velocity, start) {
            return None;
        }
        let mut all = [self.velocity(note, start); PARTS + 1];
        for (i, velocity) in all.iter_mut().enumerate().skip(1) {
            let time = start + (end - start) * i as i64 / PARTS as i64;
            // The end is where the next note begins, which can have another mark.
            *velocity = to_velocity(staff.level(time.min(end - 1)));
        }
        all.iter().any(|v| *v != all[0]).then_some(all)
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
    fn of(mut marks: Vec<Mark>, notes: &[i64], first: u8, times: &Times) -> Self {
        // A mark at the start of a hairpin is where that begins.
        marks.sort_by_key(|m| (m.start, m.is_gradual()));
        let mut level = dynamic_to_velocity(first as i8) as f32;
        let mut result = Self {
            given: vec![(i64::MIN, first)],
            curves: vec![Curve {
                start: i64::MIN,
                end: i64::MIN,
                from: level,
                to: level,
            }],
            attacks: BTreeMap::new(),
        };
        let any_between = |from: i64, to: i64| notes.iter().any(|time| *time > from && *time < to);
        let mut at = 0;
        // The last hairpin: when it ends, and which way it goes
        let mut hairpin = (i64::MIN, 0);
        while let Some(&mark) = marks.get(at) {
            at += 1;
            if mark.kind != 0 && !mark.is_gradual() {
                result.given.push((mark.start, mark.kind));
            }
            let mut end = mark.end;
            let before = level;
            match mark.meaning {
                Meaning::Level(new) => level = new,
                Meaning::Steps(steps) => level = steps_from(level, steps),
                Meaning::Accent(attack) => {
                    // That of a hairpin goes on.
                    let around = result.level(mark.start);
                    result.attacks.insert(mark.start, attack.level(around));
                    continue;
                }
                Meaning::AccentThen(attack, new) => {
                    let around = result.level(mark.start);
                    result.attacks.insert(mark.start, attack.level(around));
                    level = new;
                }
                // Two voices can have the same one.
                Meaning::Hairpin(steps) if hairpin.1 == steps && mark.start < hairpin.0 => continue,
                Meaning::Hairpin(steps) => {
                    // One that goes on in the next system is two.
                    while let Some(more) = marks.get(at).filter(|m| {
                        m.meaning == mark.meaning && m.start >= end && !any_between(end, m.start)
                    }) {
                        end = more.end;
                        at += 1;
                    }
                    hairpin = (end, steps);
                    // Its letters can begin before it ends.
                    let nearly = end - (end - mark.start) / 4;
                    level = goal(&marks[at..], level, steps, |start| {
                        start >= nearly && start > mark.start && !any_between(end, start)
                    });
                }
                Meaning::Word { steps, long } => {
                    let last = result.curves.last();
                    let is_in_hairpin = last.is_some_and(|c| c.end > mark.start);
                    let later = marks[at..].iter();
                    let mut later = later.filter(|m| !matches!(m.meaning, Meaning::Accent(_)));
                    let next = later.next().map(|m| m.start);
                    // A hairpin there says the same.
                    if is_in_hairpin || next == Some(mark.start) {
                        continue;
                    }
                    let most = MOST_MEASURES * if long { 4 } else { 1 };
                    let measures = times.measures.iter().filter(|m| **m > mark.start);
                    let furthest = measures.copied().nth(most - 1).unwrap_or(times.end);
                    end = next.unwrap_or(times.end).min(furthest).max(mark.start);
                    level = goal(&marks[at..], level, steps, |start| start <= end);
                }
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

    /// How loud it is at a time, without accents
    fn level(&self, time: i64) -> f32 {
        let Some(curve) = self.curves.iter().rfind(|c| c.start <= time) else {
            return 0.0;
        };
        if time >= curve.end {
            return curve.to;
        }
        let part = (time - curve.start) as f32 / (curve.end - curve.start) as f32;
        curve.from + part * (curve.to - curve.from)
    }

    fn velocity(&self, old: u8, time: i64) -> u8 {
        if !self.is_given(old, time) {
            return old;
        }
        let attack = self.attacks.get(&time).copied();
        let level = attack.unwrap_or_else(|| self.level(time));
        to_velocity(level)
    }

    /// Whether a note at a time has the velocity that a mark gave it: the last one, or one before it if
    /// that was there first
    fn is_given(&self, velocity: u8, time: i64) -> bool {
        let mut given = self.given.iter().filter(|g| g.0 <= time);
        given.any(|g| velocity == dynamic_to_velocity(g.1 as i8))
    }
}

fn to_velocity(level: f32) -> u8 {
    level.round().clamp(1.0, 127.0) as u8
}

/// Where something gradual goes to from a level: to the mark after it, if that is `right_after` and
/// it goes that way. Otherwise it is this many levels.
fn goal(later: &[Mark], from: f32, steps: i8, right_after: impl Fn(i64) -> bool) -> f32 {
    let mut later = later.iter().filter(|m| right_after(m.start));
    let next = later.next().and_then(|m| match m.meaning {
        Meaning::Level(level) => Some(level),
        _ => None,
    });
    let next = next.filter(|level| *level != from && (*level > from) == (steps > 0));
    next.unwrap_or_else(|| steps_from(from, steps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use DynamicType::*;

    const NOTES: [i64; 9] = [0, 10, 20, 30, 40, 50, 60, 70, 80];

    fn mark(kind: DynamicType, start: i64, end: i64) -> Mark {
        Mark {
            start,
            end,
            kind: kind as u8,
            meaning: Meaning::of(kind as i8).unwrap(),
        }
    }

    fn text(text: &str, start: i64) -> Mark {
        Mark {
            start,
            end: start,
            kind: 0,
            meaning: Meaning::read(text, false).unwrap(),
        }
    }

    /// What notes 10 ticks apart are played with, two to a measure
    fn velocities(marks: &[Mark]) -> Vec<u8> {
        let times = Times {
            measures: vec![0, 20, 40, 60, 80],
            end: 80,
        };
        let staff = OfStaff::of(marks.to_vec(), &NOTES, 0, &times);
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
        let p = mark(PDynam, 0, 0);
        let hairpin = mark(CrescDynam, 10, 50);
        assert_eq!(velocities(&[p, hairpin, mark(FDynam, 50, 50)]), to_f);
        assert_eq!(velocities(&[p, hairpin, mark(FDynam, 60, 60)]), to_f);
        // Without a mark after it, or with one that is softer, to the next level
        let alone = velocities(&[p, hairpin]);
        assert_eq!(alone, [35, 35, 40, 45, 50, 55, 55, 55, 55]);
        let sudden = velocities(&[p, hairpin, mark(PDynam, 60, 60)]);
        assert_eq!(sudden, [35, 35, 40, 45, 50, 55, 35, 35, 35]);
        // In two systems
        let halves = [p, mark(CrescDynam, 10, 30), mark(CrescDynam, 30, 50)];
        assert_eq!(velocities(&halves), alone);
        // There and back
        let both = [p, mark(CrescDynam, 0, 20), mark(DimDynam, 20, 40)];
        assert_eq!(velocities(&both), [35, 45, 55, 45, 35, 35, 35, 35, 35]);
    }

    #[test]
    fn accents_are_for_their_own_notes() {
        let sf = velocities(&[mark(PDynam, 0, 0), mark(SfDynam, 20, 20)]);
        assert_eq!(sf[..4], [35, 35, 75, 35]);
        let loud = velocities(&[mark(FDynam, 0, 0), mark(SfzDynam, 20, 20)]);
        assert_eq!(loud[..4], [90, 90, dynamic_to_velocity(9), 90]);
        assert_eq!(velocities(&[mark(FpDynam, 10, 10)])[..4], [75, 90, 35, 35]);
        assert_eq!(
            velocities(&[mark(SfpDynam, 10, 10)])[..4],
            [75, 105, 35, 35]
        );
        assert_eq!(velocities(&[mark(PiufDynam, 10, 10)])[..3], [75, 90, 90]);
        assert_eq!(velocities(&[mark(PiupDynam, 10, 10)])[..3], [75, 55, 55]);
    }

    #[test]
    fn words_go_as_far_as_the_next_mark() {
        let p = mark(PDynam, 0, 0);
        let to_f = velocities(&[p, text("cresc.", 10), mark(FDynam, 50, 50)]);
        assert_eq!(to_f, [35, 35, 49, 63, 76, 90, 90, 90, 90]);
        // With none, to the end or for four measures
        let alone = velocities(&[mark(FDynam, 0, 0), text("dim.", 0)]);
        assert!(alone.is_sorted_by(|a, b| a > b), "{alone:?}");
        assert_eq!((alone[0], alone[8]), (90, 75));
        // A hairpin at the same note says how far.
        let both = velocities(&[p, text("cresc.", 10), mark(CrescDynam, 10, 30)]);
        assert_eq!(both, [35, 35, 45, 55, 55, 55, 55, 55, 55]);
    }

    #[test]
    fn texts_are_read() {
        use Meaning::*;
        let (p, pp, f, ff) = (
            level_of(PDynam),
            level_of(PpDynam),
            level_of(FDynam),
            level_of(FfDynam),
        );
        for (text, meaning) in [
            (
                "cresc.",
                Word {
                    steps: 1,
                    long: false,
                },
            ),
            (
                "cresc. poco a poco",
                Word {
                    steps: 1,
                    long: true,
                },
            ),
            (
                "molto cresc.",
                Word {
                    steps: 2,
                    long: false,
                },
            ),
            (
                "dim. e rit.",
                Word {
                    steps: -1,
                    long: false,
                },
            ),
            (
                "morendo",
                Word {
                    steps: -3,
                    long: false,
                },
            ),
            ("sub. p", Level(p)),
            ("pp subito", Level(pp)),
            ("sempre ff", Level(ff)),
            ("fortissimo", Level(ff)),
            ("mezzo forte", Level(level_of(MfDynam))),
            ("ppppp", Level(level_of(PpppDynam))),
            ("niente", Level(NOTHING)),
            ("più f", Steps(1)),
            ("piu piano", Steps(-1)),
            ("meno f", Steps(-1)),
            ("sfz", Accent(Attack::Sforzando)),
            ("sffz", Accent(Attack::Level(level_of(FffDynam)))),
            ("ffp", AccentThen(Attack::Level(ff), p)),
            ("sfpp", AccentThen(Attack::Sforzando, pp)),
            ("sfzp", AccentThen(Attack::Sforzando, p)),
            ("fmp", AccentThen(Attack::Level(f), level_of(MpDynam))),
        ] {
            assert_eq!(Meaning::read(text, false), Some(meaning), "{text}");
        }
        for text in [
            "",
            "p",
            "F",
            "n",
            "Piano",
            "poco",
            "molto",
            "sul pont.",
            "f# minor",
            "sempre",
        ] {
            assert_eq!(Meaning::read(text, false), None, "{text}");
        }
        assert_eq!(Meaning::read("p", true), Some(Level(p)));
    }

    #[test]
    fn other_velocities_stay() {
        let times = Times {
            measures: vec![0],
            end: 80,
        };
        let staff = OfStaff::of(vec![mark(CrescDynam, 0, 80)], &NOTES, 0, &times);
        assert_eq!(staff.velocity(75, 40), 83);
        assert_eq!(staff.velocity(64, 40), 64);
    }

    /// The left hand of a piano, below marks for both
    #[test]
    fn a_staff_without_marks_goes_with_its_part() {
        let note = |staff: u8, step: &str| {
            format!(
                "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration>\
                 <voice>{staff}</voice><type>quarter</type><staff>{staff}</staff></note>"
            )
        };
        let xml = format!(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part>\
             </part-list><part id=\"P1\"><measure><attributes><divisions>1</divisions><time>\
             <beats>2</beats><beat-type>4</beat-type></time><staves>2</staves></attributes>{}\
             <direction placement=\"below\"><direction-type><dynamics><ff/></dynamics>\
             </direction-type><staff>1</staff></direction>{}<backup><duration>2</duration></backup>\
             {}{}</measure></part></score-partwise>",
            note(1, "C"),
            note(1, "C"),
            note(2, "E"),
            note(2, "E")
        );
        let e = crate::edit::editor::Editor::open_musicxml(xml.as_bytes()).unwrap();
        let all = e.0.perform(crate::edit::editor::PlayWhat::Entire).notes;
        let mut left: Vec<_> = all.iter().filter(|n| n.key == 64).collect();
        left.sort_by(|a, b| a.start.total_cmp(&b.start));
        let velocities: Vec<_> = left.iter().map(|n| n.velocity).collect();
        assert_eq!(velocities, [75, dynamic_to_velocity(8)]);
    }

    #[test]
    fn marks_that_were_dragged_to_other_staves() {
        let staves = [(1, 0, 40), (2, 100, 140), (3, 200, 240)];
        let at = |staffn, down| staff_above(&staves, staffn, down, false);
        // Below its staff, a little above it, and just below the next one's top
        assert_eq!([at(1, 60), at(3, -20), at(1, 110)], [1, 3, 1]);
        // Below the first staff, whichever it belongs to
        assert_eq!([at(3, -130), at(2, -30), at(3, -30)], [1, 2, 3]);
        assert_eq!([at(1, 170), at(3, -260)], [2, 1]);
        // A hairpin above a staff with letters below
        assert_eq!(staff_above(&staves, 3, -20, true), 2);
        assert_eq!(staff_above(&staves, 1, -20, true), 1);
    }

    #[test]
    fn hairpins_under_a_held_note() {
        // Whole notes in measures 400 wide
        let mut places = Places {
            near: 30,
            ..Places::default()
        };
        places.systems = vec![vec![(0, 0), (50, 0), (400, 1920), (450, 1920), (800, 3840)]];
        places.of.insert(7, (0, 50, 0));
        assert_eq!(places.time(7, 20, true), Some(0));
        assert_eq!(places.time(7, 175, true), Some(960));
        // Near the next barline is there.
        assert_eq!(places.time(7, 340, true), Some(1920));
        // A letter to the left is for its own note.
        assert_eq!(places.time(7, -40, false), Some(0));
        // f, a hairpin down to p, and p below its end: from one to the other
        let f = mark(FDynam, 0, 0);
        let marks = [f, mark(DimDynam, 0, 40), mark(PDynam, 35, 35)];
        assert_eq!(velocities(&marks)[..5], [90, 76, 63, 49, 35]);
        let twice = [
            f,
            mark(DimDynam, 0, 40),
            mark(DimDynam, 2, 40),
            mark(PDynam, 35, 35),
        ];
        assert_eq!(velocities(&twice), velocities(&marks));
    }
}
