//! Time signatures: those that were seen, unless the measures after them say otherwise, and how each measure is
//! to be understood then.

use super::notes::{Event, QUARTER};
use super::rhythm::{self, Place};
use crate::defs::{BAR_RPT_L, BAR_RPT_LR, BAR_RPT_R, BAR_SINGLE};
use std::collections::HashMap;

/// A measure of a system as it is on the page
pub struct Bar<'a> {
    pub from: f32,
    pub to: f32,
    /// `BAR_SINGLE` and so on
    pub end: u8,
    /// The places of its events in the system
    pub events: Vec<usize>,
    /// Those with time, by staff
    pub staves: Vec<Vec<&'a Event>>,
    /// The time signature in it, if one was seen
    pub time: Option<(i32, i32)>,
}

/// How a measure was understood
#[derive(Debug, Clone)]
pub struct Solved {
    pub time: (i32, i32),
    pub length: i32,
    pub cost: f32,
    /// What became of the events, by staff
    pub places: Vec<Vec<Place>>,
}

type Time = (i32, i32);

fn length_of(t: Time) -> i32 {
    t.0 * 4 * QUARTER / t.1
}

/// The usual time signature for a length that no signature says
fn usual(length: i32) -> Option<Time> {
    let all = [
        (4, 4),
        (3, 4),
        (2, 4),
        (6, 8),
        (5, 4),
        (3, 8),
        (9, 8),
        (12, 8),
        (7, 8),
        (6, 4),
        (5, 8),
        (1, 4),
    ];
    all.into_iter().find(|t| length_of(*t) == length)
}

mod cost {
    /// A change that no signature says, and a signature that isn't true
    pub const UNSEEN: f32 = 14.0;
    pub const UNTRUE: f32 = 10.0;
    /// A measure that is as long as it likes
    pub const ODD: f32 = 7.0;
    /// More than this for a staff says only that it can't be understood.
    pub const MOST: f32 = 14.0;
    /// Less than this is all right.
    pub const FINE: f32 = 3.0;
}

/// The time signature of each measure, and how it is understood with that
pub fn find(bars: &[&Bar]) -> Vec<Solved> {
    let mut known: HashMap<(usize, i32), (f32, Vec<Vec<Place>>)> = HashMap::new();
    let mut solve = |i: usize, length: i32| -> f32 {
        let all = known.entry((i, length));
        let all = all.or_insert_with(|| rhythm::measure(&bars[i].staves, length));
        all.0.min(cost::MOST * bars[i].staves.len() as f32)
    };

    // What there could be: all that were seen, and what the measures seem to be when none fits
    let mut times: Vec<Time> = Vec::new();
    for bar in bars {
        times.extend(bar.time.filter(|t| !times.contains(t)));
    }
    let seems: Vec<Option<i32>> = bars.iter().map(|b| rhythm::seems(&b.staves)).collect();
    let mut counts: HashMap<i32, usize> = HashMap::new();
    for length in seems.iter().flatten() {
        *counts.entry(*length).or_default() += 1;
    }
    let mut often: Vec<(i32, usize)> = counts.into_iter().filter(|c| c.1 > 1).collect();
    often.sort_by_key(|c| (std::cmp::Reverse(c.1), c.0));
    for (length, _) in often {
        let new = !times.iter().any(|t| length_of(*t) == length);
        times.extend(usual(length).filter(|_| new && times.len() < 8));
    }
    if times.is_empty() {
        times.push((4, 4));
    }

    // An upbeat, or a measure that a repeat sign divides, is shorter.
    let is_part = |i: usize| {
        let begins = i == 0 || matches!(bars[i - 1].end, BAR_RPT_L | BAR_RPT_R | BAR_RPT_LR);
        begins || bars[i].end != BAR_SINGLE
    };
    // The best way to get to each time signature
    let mut ways: Vec<Vec<(f32, usize)>> = Vec::new();
    for (i, bar) in bars.iter().enumerate() {
        let own: Vec<f32> = times
            .iter()
            .map(|t| {
                let length = length_of(*t);
                let plain = solve(i, length);
                let fine = cost::FINE * bar.staves.len() as f32;
                match seems[i].filter(|s| *s != length && plain > fine) {
                    Some(other) => {
                        let odd = if is_part(i) && other < length {
                            1.0
                        } else {
                            cost::ODD
                        };
                        plain.min(solve(i, other) + odd)
                    }
                    None => plain,
                }
            })
            .collect();
        let change = |from: usize, to: usize| match bar.time {
            Some(t) if t == times[to] => 0.0,
            Some(_) if from == to => cost::UNTRUE,
            None if from == to => 0.0,
            None if i == 0 => 1.0,
            Some(_) if i == 0 => cost::UNTRUE,
            Some(_) => cost::UNTRUE + cost::UNSEEN,
            None => cost::UNSEEN,
        };
        let before = ways.last();
        let all = (0..times.len()).map(|to| {
            let from = (0..times.len()).map(|from| {
                let so_far = before.map_or(0.0, |b| b[from].0);
                (
                    so_far + change(if i == 0 { usize::MAX } else { from }, to),
                    from,
                )
            });
            let best = from.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0));
            (best.0 + own[to], best.1)
        });
        let all = all.collect();
        ways.push(all);
    }
    let mut found = Vec::new();
    let last = ways
        .last()
        .map(|w| (0..w.len()).min_by(|a, b| w[*a].0.total_cmp(&w[*b].0)));
    let mut at = last.flatten().unwrap_or(0);
    for i in (0..bars.len()).rev() {
        let length = length_of(times[at]);
        let mut choice = length;
        let plain = solve(i, length);
        if let Some(other) =
            seems[i].filter(|s| *s != length && plain > cost::FINE * bars[i].staves.len() as f32)
        {
            let odd = if is_part(i) && other < length {
                1.0
            } else {
                cost::ODD
            };
            if solve(i, other) + odd < plain {
                choice = other;
            }
        }
        solve(i, choice);
        found.push((times[at], choice));
        at = ways[i][at].1;
    }
    found.reverse();
    let found = found.into_iter().enumerate();
    let found = found.map(|(i, (time, length))| {
        let (cost, places) = known.remove(&(i, length)).unwrap_or_default();
        Solved {
            time,
            length,
            cost,
            places,
        }
    });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omr::notes::tests::event;

    fn bars(all: &[Vec<Event>], times: &[Option<Time>]) -> Vec<(Time, i32)> {
        let bars: Vec<Bar> = all
            .iter()
            .zip(times)
            .map(|(events, time)| Bar {
                from: 0.0,
                to: 400.0,
                end: BAR_SINGLE,
                events: (0..events.len()).collect(),
                staves: vec![events.iter().collect()],
                time: *time,
            })
            .collect();
        find(&bars.iter().collect::<Vec<_>>())
            .iter()
            .map(|s| (s.time, s.length))
            .collect()
    }

    fn quarters(n: usize) -> Vec<Event> {
        (0..n)
            .map(|i| event(i as f32 * 50.0, Some(0), 4, true))
            .collect()
    }

    #[test]
    fn a_signature_that_was_overlooked() {
        let all = [
            quarters(4),
            quarters(4),
            quarters(3),
            quarters(3),
            quarters(3),
            quarters(3),
        ];
        let found = bars(&all, &[Some((4, 4)), None, None, None, None, None]);
        let times: Vec<Time> = found.iter().map(|f| f.0).collect();
        assert_eq!(times, [(4, 4), (4, 4), (3, 4), (3, 4), (3, 4), (3, 4)]);
    }

    #[test]
    fn a_signature_that_was_read_wrong() {
        let all = [quarters(3), quarters(3), quarters(3), quarters(3)];
        let found = bars(&all, &[Some((2, 4)), None, None, None]);
        assert!(found.iter().all(|f| f.0 == (3, 4)), "{found:?}");
    }

    #[test]
    fn an_upbeat() {
        let all = [quarters(1), quarters(4), quarters(4)];
        let found = bars(&all, &[Some((4, 4)), None, None]);
        assert_eq!(found, [((4, 4), 480), ((4, 4), 1920), ((4, 4), 1920)]);
    }
}
