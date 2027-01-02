//! When notes begin, and which voice each is in.
//!
//! What was seen can be wrong in places. But voices have no holes, things above each other begin
//! together, and a measure is as long as its time signature says. Of all ways to understand a
//! measure, this takes the one with the fewest breaches of that, which can also be that a dot or a
//! beam was overlooked.

use super::notes::{Event, QUARTER};
use super::staves::SPACE;
use std::collections::BTreeMap;

/// What became of an event
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub voice: usize,
    /// From the start of the measure, in ticks
    pub start: i32,
    pub ticks: i32,
}

/// The voices that a staff can have
const VOICES: usize = 3;
/// How many ways are followed at a time
const WAYS: usize = 80;

#[derive(Clone)]
struct Way {
    cost: f32,
    /// Until when each voice has something
    ends: [i32; VOICES],
    time: i32,
    /// Where the first of those is that began then
    x: f32,
    places: Vec<Place>,
}

/// What breaches cost
mod cost {
    pub const HOLE: f32 = 5.0;
    pub const LATE_START: f32 = 2.5;
    pub const OVERLAP: f32 = 12.0;
    pub const SECOND_VOICE: f32 = 1.2;
    pub const THIRD_VOICE: f32 = 6.0;
    pub const WRONG_STEM: f32 = 0.8;
    pub const NOT_TOGETHER: f32 = 4.0;
    pub const TOO_SHORT: f32 = 5.0;
    pub const TOO_LONG: f32 = 9.0;
    pub const OTHER_DOT: f32 = 4.0;
    pub const OTHER_VALUE: f32 = 6.5;
    pub const TRIPLET: f32 = 5.0;
}

/// Ticks of an event, and what it costs to take it to be so
fn lengths(e: &Event, careful: bool) -> Vec<(i32, f32)> {
    let ticks = e.ticks();
    let ticks = if e.triplet { ticks * 2 / 3 } else { ticks };
    let mut all = vec![(ticks, 0.0)];
    if careful {
        let plain = 4 * QUARTER / e.value;
        if e.dots == 0 {
            all.push((ticks * 3 / 2, cost::OTHER_DOT));
        } else {
            all.push((if e.triplet { plain * 2 / 3 } else { plain }, cost::OTHER_DOT));
        }
        if e.value >= 4 {
            all.push((ticks / 2, cost::OTHER_VALUE));
        }
        if e.value >= 4 || e.is_rest() {
            all.push((ticks * 2, cost::OTHER_VALUE));
        }
        if e.value == 2 && !e.is_rest() {
            all.push((ticks / 2, cost::OTHER_VALUE + 1.0));
        }
        if !e.triplet && e.value >= 4 && e.dots == 0 {
            all.push((ticks * 2 / 3, cost::TRIPLET));
        }
    }
    all
}

/// How unlikely it is that two things so far apart, in staff spaces, begin together, and that they don't.
/// Notes of two voices can be beside each other, with their dots or accidentals between them.
fn together(dx: f32) -> (f32, f32) {
    match dx {
        d if d < 0.5 => (0.0, 9.0),
        d if d < 0.9 => (0.0, 5.0),
        d if d < 1.5 => (1.0, 1.0),
        d if d < 2.8 => (1.0 + 2.5 * (d - 1.5), 0.0),
        _ => (f32::MAX, 0.0),
    }
}

/// Understand one staff's part of a measure. `hints` are when things begin on other staves, by where they
/// are. Returns the cost too.
fn solve(events: &[&Event], length: i32, hints: &BTreeMap<i32, i32>, careful: bool) -> (f32, Vec<Place>) {
    let start = Way {
        cost: 0.0,
        ends: [0; VOICES],
        time: -1,
        x: f32::MIN,
        places: Vec::new(),
    };
    let mut ways = vec![start];
    // With two stem directions at a time there are two voices.
    let two = events.windows(2).any(|w| w[1].x - w[0].x < 0.6 * SPACE && !w[0].is_rest());
    for (i, e) in events.iter().enumerate() {
        let x = e.x;
        let hint = hints
            .range((x - 0.6 * SPACE) as i32..=(x + 0.6 * SPACE) as i32)
            .min_by_key(|(h, _)| (*h - x as i32).abs())
            .map(|h| *h.1);
        // Between what is before and after on other staves
        let after = hints.range(..(x - 1.2 * SPACE) as i32).next_back().map(|h| *h.1);
        let before = hints.range((x + 1.2 * SPACE) as i32..).next().map(|h| *h.1);
        let near = events.iter().filter(|o| (o.x - x).abs() < 1.0 * SPACE);
        let above = near.filter(|o| o.y < e.y - 1.0).count();
        let mut next: Vec<Way> = Vec::new();
        for way in &ways {
            let (with, apart) = together((x - way.x) / SPACE);
            let mut times: Vec<(i32, f32)> = Vec::new();
            if way.time >= 0 && with < f32::MAX {
                times.push((way.time, with));
            }
            let later = way.ends.iter().copied().chain(hint).filter(|t| *t > way.time);
            times.extend(later.map(|t| (t, apart)));
            if way.time < 0 {
                times.push((0, 0.0));
            }
            times.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            times.dedup_by_key(|t| t.0);
            for (time, mut base) in times {
                base += way.cost;
                match hint {
                    Some(h) if h != time => base += cost::NOT_TOGETHER,
                    None if after.is_some_and(|a| time < a) || before.is_some_and(|b| time > b) => {
                        base += cost::NOT_TOGETHER;
                    }
                    _ => {}
                }
                for voice in 0..VOICES {
                    let end = way.ends[voice];
                    let mut more = base;
                    if end > time {
                        more += cost::OVERLAP;
                    } else if end < time {
                        more += if end == 0 { cost::LATE_START } else { cost::HOLE };
                    }
                    if end == 0 {
                        more += [0.0, cost::SECOND_VOICE, cost::THIRD_VOICE][voice];
                    }
                    let used = two || way.ends[0] > 0 && way.ends[1] > 0;
                    match e.stem {
                        Some(stem) if used && voice < 2 && stem.up != (voice == 0) => more += cost::WRONG_STEM,
                        // The higher one is for the first voice.
                        None if used && above != voice => more += cost::WRONG_STEM,
                        _ => {}
                    }
                    // Beamed notes are in one voice.
                    if e.group.is_some() {
                        let mut placed = way.places.iter().zip(events);
                        if placed.any(|(p, o)| o.group == e.group && p.voice != voice) {
                            more += cost::OVERLAP;
                        }
                    }
                    for (ticks, c) in lengths(e, careful) {
                        let mut ends = way.ends;
                        ends[voice] = time + ticks;
                        let mut places = Vec::with_capacity(events.len());
                        places.extend_from_slice(&way.places);
                        places.push(Place {
                            voice,
                            start: time,
                            ticks,
                        });
                        next.push(Way {
                            cost: more + c,
                            ends,
                            time,
                            x: if time == way.time { way.x } else { x },
                            places,
                        });
                    }
                }
            }
        }
        next.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        // Of those that are at the same point, only the best
        let mut kept: Vec<Way> = Vec::new();
        for w in next {
            if !kept.iter().any(|k| k.ends == w.ends && k.time == w.time && k.x == w.x) {
                kept.push(w);
            }
            if kept.len() >= WAYS {
                break;
            }
        }
        debug_assert!(!kept.is_empty(), "event {i} has nowhere to go");
        ways = kept;
    }
    let total = |w: &Way| {
        let each = w.ends.iter().map(|e| match e {
            0 => 0.0,
            e if *e == length => 0.0,
            e if *e < length => cost::TOO_SHORT,
            _ => cost::TOO_LONG,
        });
        let any = w.ends.contains(&length);
        w.cost + each.sum::<f32>() + if any { 0.0 } else { 3.0 }
    };
    let best = ways.into_iter().min_by(|a, b| total(a).total_cmp(&total(b)));
    best.map_or((f32::MAX, Vec::new()), |w| (total(&w), w.places))
}

/// The notes of a measure on all staves. Grace notes have no time. `length` is what the time signature
/// says, and `strict` whether it has to be that long.
pub fn measure(staves: &[Vec<&Event>], length: i32) -> (f32, Vec<Vec<Place>>) {
    let mut solved: Vec<Option<(f32, Vec<Place>)>> = vec![None; staves.len()];
    let mut hints: BTreeMap<i32, i32> = BTreeMap::new();
    // A rest alone is for the whole measure.
    for (events, done) in staves.iter().zip(&mut solved) {
        if let [only] = events[..] {
            if only.is_rest() && only.value == 1 && only.dots == 0 {
                let place = Place {
                    voice: 0,
                    start: 0,
                    ticks: length,
                };
                *done = Some((0.0, vec![place]));
            }
        }
        if events.is_empty() {
            *done = Some((0.0, Vec::new()));
        }
    }
    // Those that are clear first. They help with the others.
    for careful in [false, true] {
        loop {
            let open = (0..staves.len()).filter(|i| solved[*i].is_none());
            let tried = open.map(|i| (i, solve(&staves[i], length, &hints, careful)));
            let best = tried.min_by(|a, b| {
                let each = |s: &(usize, (f32, Vec<Place>))| s.1 .0 / (staves[s.0].len() as f32 + 3.0);
                each(a).total_cmp(&each(b))
            });
            let Some((i, (cost, places))) = best else { break };
            if !careful && cost >= cost::TOO_SHORT {
                break;
            }
            for (e, p) in staves[i].iter().zip(&places) {
                hints.entry(e.x as i32).or_insert(p.start);
            }
            solved[i] = Some((cost, places));
        }
    }
    let solved = solved.into_iter().flatten();
    let (costs, places): (Vec<f32>, Vec<Vec<Place>>) = solved.unzip();
    (costs.iter().sum(), places)
}

/// How long a measure seems to be if nothing says so
pub fn seems(staves: &[Vec<&Event>]) -> Option<i32> {
    let of = |events: &Vec<&Event>| {
        let mut sum = 0;
        let mut rest = &events[..];
        // Of those above each other, the shortest
        while let Some(first) = rest.first() {
            let n = rest.iter().take_while(|e| e.x - first.x < 0.9 * SPACE).count();
            sum += rest[..n].iter().map(|e| lengths(e, false)[0].0).min().unwrap_or(0);
            rest = &rest[n..];
        }
        sum
    };
    let all = staves.iter().filter(|s| s.iter().any(|e| !e.is_rest()));
    all.map(of).filter(|t| *t > 0).max()
}
