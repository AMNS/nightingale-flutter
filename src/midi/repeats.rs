//! Repeats and endings when a score is played. OG plays neither.
//!
//! What is between repeat signs is played twice, or as often as the endings after it say. The
//! sign at the start can be missing, as at the start of a piece. Endings that can't be meant so,
//! such as those without a repeat sign, are played as they are written. D.C., D.S. and Fine don't
//! do anything yet.

use super::performance::{perform, Control, Performance, PlayedControl, Tempi};
use crate::basic_types::Link;
use crate::defs::{BAR_RPT_L, BAR_RPT_LR, BAR_RPT_R};
use crate::draw::draw_object::ending_label;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// What is from one barline to the next
#[derive(Debug, Clone, Default)]
struct Bar {
    /// In ticks
    start: i64,
    /// Whether there are repeat signs at its start and end
    left: bool,
    right: bool,
    /// The times that it is played, if it is in an ending, and the number of what endings that is
    /// among
    times: Vec<usize>,
    group: Option<usize>,
}

fn times_of(label: u8) -> Vec<usize> {
    let numbers = ending_label(label).split('.');
    numbers.filter_map(|n| n.parse().ok()).collect()
}

fn bars(score: &InterpretedScore) -> Vec<Bar> {
    // Signs at a time, before and after it
    let mut signs = BTreeMap::<i64, (bool, bool)>::new();
    // The time of an object, and of the measure it is in
    let mut places = HashMap::<Link, (i64, i64)>::new();
    let (mut measure, mut now) = (0, 0);
    let mut endings = Vec::new();
    for obj in score.walk() {
        let kind = match &obj.data {
            ObjData::Measure(m) => {
                (measure, now) = (m.l_time_stamp.max(0) as i64, m.l_time_stamp.max(0) as i64);
                let subs = score.measures.get(&obj.header.first_sub_obj);
                let sub = subs.and_then(|s| s.first());
                Some(sub.map_or(0, |s| s.header.sub_type as u8))
            }
            ObjData::RptEnd(r) => Some(r.sub_type as u8),
            ObjData::Sync(s) => {
                now = measure + s.time_stamp as i64;
                None
            }
            ObjData::Ending(e) => {
                endings.push(e);
                None
            }
            _ => None,
        };
        places.insert(obj.index, (now, measure));
        if let Some(kind) = kind {
            let is_repeat = matches!(kind, BAR_RPT_L | BAR_RPT_R | BAR_RPT_LR);
            if is_repeat || matches!(obj.data, ObjData::Measure(_)) {
                let sign = signs.entry(now).or_default();
                sign.0 |= matches!(kind, BAR_RPT_R | BAR_RPT_LR);
                sign.1 |= matches!(kind, BAR_RPT_L | BAR_RPT_LR);
            }
        }
    }
    let mut bars: Vec<Bar> = signs
        .iter()
        .map(|(&start, &(_, left))| Bar {
            start,
            left,
            ..Bar::default()
        })
        .collect();
    let ends = signs.values().skip(1).map(|s| s.0);
    for (bar, right) in bars.iter_mut().zip(ends) {
        bar.right = right;
    }
    for e in endings {
        let Some(&(_, first)) = places.get(&e.first_obj_l) else {
            continue;
        };
        let (at, measure) = *places.get(&e.last_obj_l).unwrap_or(&(first, first));
        for bar in &mut bars {
            // The barline at its end begins the next bar.
            let is_before_end = bar.start < at || bar.start == measure && measure == first;
            if bar.start >= first && is_before_end {
                bar.times = times_of(e.end_num);
            }
        }
    }
    group(&mut bars);
    bars
}

/// Find which endings belong together, and forget those that make no sense.
fn group(bars: &mut [Bar]) {
    let mut at = 0;
    while at < bars.len() {
        let mut end = at + 1;
        if bars[at].times.is_empty() {
            at = end;
            continue;
        }
        while end < bars.len() && !bars[end].times.is_empty() && !bars[end].left {
            end += 1;
        }
        let endings = &mut bars[at..end];
        let goes_back = |time: usize| {
            let mut all = endings.iter();
            all.any(|b| b.right && b.times.contains(&time))
        };
        let sensible = (1..count(endings)).all(goes_back);
        for bar in endings {
            match sensible {
                true => bar.group = Some(at),
                false => bar.times.clear(),
            }
        }
        at = end;
    }
}

/// How often what these endings are for is played. After the only one, it goes on without.
fn count(endings: &[Bar]) -> usize {
    let most = endings.iter().flat_map(|b| &b.times).max();
    let is_only = endings.windows(2).all(|b| b[0].times == b[1].times);
    most.map_or(2, |m| m + is_only as usize)
}

/// For each bar, the one that a repeat sign after it goes back to
fn sections(bars: &[Bar]) -> Vec<usize> {
    let mut section = 0;
    let all = bars.iter().enumerate().map(|(i, bar)| {
        if let Some(before) = i.checked_sub(1).map(|b| &bars[b]) {
            let same_group = bar.group.is_some() && bar.group == before.group;
            if (before.right || before.group.is_some()) && !same_group {
                section = i;
            }
        }
        if bar.left {
            section = i;
        }
        section
    });
    all.collect()
}

/// What to play one after the other from a time on, all in ticks. The last goes on to the end.
fn order(bars: &[Bar], from: i64) -> Vec<Range<i64>> {
    let sections = sections(bars);
    let end = |i: usize| bars.get(i + 1).map_or(i64::MAX, |b| b.start);
    let mut at = bars.iter().rposition(|b| b.start <= from).unwrap_or(0);
    let mut time = bars.get(at).and_then(|b| b.times.first()).map_or(1, |t| *t);
    let mut section = sections.get(at).copied().unwrap_or(0);
    let mut result: Vec<Range<i64>> = Vec::new();
    while let Some(bar) = bars.get(at) {
        if sections[at] != section {
            (section, time) = (sections[at], 1);
        }
        if !bar.times.is_empty() && !bar.times.contains(&time) {
            at += 1;
            continue;
        }
        let start = if result.is_empty() { from } else { bar.start };
        match result.last_mut().filter(|r| r.end == start) {
            Some(last) => last.end = end(at),
            None => result.push(start..end(at)),
        }
        let endings: Vec<Bar> = bars[section..]
            .iter()
            .zip(&sections[section..])
            .filter(|(b, s)| **s == section && b.group.is_some())
            .map(|(b, _)| b.clone())
            .collect();
        if bar.right && time < count(&endings) {
            (at, time) = (section, time + 1);
        } else {
            at += 1;
        }
    }
    result
}

/// As `perform` for all notes from an object on, with what is repeated played again
pub fn perform_repeats(score: &InterpretedScore, from: Link, muted: Option<usize>) -> Performance {
    let once = perform(score, from, None, muted);
    let bars = bars(score);
    let tempi = Tempi::of(score);
    // The first notes, in ticks
    let mut measure = 0;
    let first_in = |p: &Performance, measure: &mut i64| {
        let first = p.syncs.first()?.sync;
        score.walk().find_map(|o| match &o.data {
            ObjData::Measure(m) => {
                *measure = m.l_time_stamp.max(0) as i64;
                None
            }
            ObjData::Sync(s) if o.index == first => Some(*measure + s.time_stamp as i64),
            _ => None,
        })
    };
    let Some(from) = first_in(&once, &mut measure) else {
        return once;
    };
    let order = order(&bars, from);
    if order.len() < 2 {
        return once;
    }
    // Repeats can go back to before where it starts.
    let start = score.walk().next().map_or(from as Link, |o| o.index);
    let all = perform(score, start, None, muted);
    let Some(zero) = first_in(&all, &mut measure) else {
        return once;
    };
    let zero = tempi.milliseconds(zero);
    let ms = |ticks: i64| match ticks {
        i64::MAX => f64::INFINITY,
        ticks => tempi.milliseconds(ticks) - zero,
    };
    let ranges: Vec<_> = order.iter().map(|r| ms(r.start)..ms(r.end)).collect();
    unfold(&all, &ranges)
}

/// Less than this is no difference, in milliseconds.
const NEAR: f64 = 0.001;

/// Play these times of a performance one after the other.
fn unfold(all: &Performance, ranges: &[Range<f64>]) -> Performance {
    let mut result = Performance::default();
    let mut now = 0.0;
    for (i, range) in ranges.iter().enumerate() {
        let is_in = |t: f64| t >= range.start - NEAR && t < range.end - NEAR;
        let moved = |t: f64| (t - range.start + now).max(0.0);
        let controls = states_at(all, range.start).into_iter();
        result
            .controls
            .extend(controls.map(|(part, control)| PlayedControl {
                start: now,
                part,
                control,
            }));
        let controls = all.controls.iter().filter(|c| is_in(c.start));
        result.controls.extend(controls.map(|c| PlayedControl {
            start: moved(c.start),
            ..*c
        }));
        let last = i + 1 == ranges.len();
        let notes = all.notes.iter().filter(|n| is_in(n.start));
        result.notes.extend(notes.map(|n| {
            // What is tied to the next bar doesn't go on over another.
            let end = if last { n.end } else { n.end.min(range.end) };
            super::performance::PlayedNote {
                start: moved(n.start),
                end: moved(end),
                ..*n
            }
        }));
        let syncs = all.syncs.iter().filter(|s| is_in(s.start));
        result
            .syncs
            .extend(syncs.map(|s| super::performance::PlayedSync {
                start: moved(s.start),
                ..*s
            }));
        now += range.end - range.start;
    }
    result
}

/// What the controllers of each part are just before a time
fn states_at(all: &Performance, time: f64) -> Vec<(u8, Control)> {
    let mut states = BTreeMap::new();
    for c in &all.controls {
        let (kind, usual) = match c.control {
            Control::Patch(_) | Control::Drums => (0, None),
            Control::Pan(_) => (1, Some(Control::Pan(64))),
            Control::Pedal(_) => (2, Some(Control::Pedal(false))),
        };
        let state = states.entry((c.part, kind)).or_insert(usual);
        if c.start < time - NEAR {
            *state = Some(c.control);
        }
    }
    let known = states.into_iter();
    known
        .filter_map(|((part, _), state)| Some((part, state?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars of 10 ticks from a text such as `|: a | b [1 c :| [2 d | e`, and the letters in the
    /// order that they are played
    fn played_from(text: &str, from: &str) -> String {
        let mut bars: Vec<Bar> = Vec::new();
        let (mut names, mut left, mut times) = (Vec::new(), false, Vec::new());
        for word in text.split(' ') {
            match word {
                "|:" => left = true,
                ":|" => bars.last_mut().unwrap().right = true,
                "]" => times.clear(),
                _ if word.starts_with('[') => {
                    let digits = word.chars().filter_map(|c| c.to_digit(10));
                    times = digits.map(|d| d as usize).collect();
                }
                name => {
                    bars.push(Bar {
                        start: 10 * names.len() as i64,
                        left: std::mem::take(&mut left),
                        times: times.clone(),
                        ..Bar::default()
                    });
                    names.push(name);
                }
            }
        }
        group(&mut bars);
        let first = names.iter().position(|n| *n == from).unwrap() as i64 * 10;
        let last = 10 * names.len() as i64;
        let mut result = String::new();
        for range in order(&bars, first) {
            for start in (range.start..range.end.min(last)).step_by(10) {
                result += names[start as usize / 10];
            }
        }
        result
    }

    #[test]
    fn repeats_are_played_again() {
        for (text, played) in [
            ("a b c", "abc"),
            ("a |: b c :| d", "abcbcd"),
            // Without a sign at the start
            ("a b :| c d :| e", "ababcdcde"),
            ("a :| |: b :|", "aabb"),
            ("|: a b [1 c :| [2 d ] e", "abcabde"),
            ("|: a [1 b c :| [2 d e ] f :| g", "abcadeffg"),
            ("|: a [12 b :| [3 c ] d", "ababacd"),
            ("|: a [1 b :| [2 c :| [3 d ] e", "abacade"),
            // Only one ending, or a sign after the last
            ("|: a [1 b :| ] c", "abac"),
            ("|: a [1 b :| [2 c :| ] d", "abacd"),
            ("|: a [12 b :| ] c", "ababac"),
            // Not meant to be repeated
            ("a [1 b [2 c ] d", "abcd"),
            ("a [2 b ] c", "abc"),
        ] {
            assert_eq!(played_from(text, "a"), played, "{text}");
        }
    }

    #[test]
    fn repeats_go_back_before_where_it_starts() {
        assert_eq!(played_from("a |: b c :| d", "c"), "cbcd");
        assert_eq!(played_from("|: a [1 b :| [2 c ] d", "b"), "bacd");
        assert_eq!(played_from("|: a [1 b :| [2 c ] d", "c"), "cd");
        assert_eq!(played_from("a :| b c", "c"), "c");
    }
}
