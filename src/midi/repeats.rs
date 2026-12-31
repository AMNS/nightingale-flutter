//! Repeats and endings when a score is played. OG plays neither.
//!
//! What is between repeat signs is played twice, or as often as the endings after it say. The
//! sign at the start can be missing, as at the start of a piece. Endings that can't be meant so,
//! such as those without a repeat sign, are played as they are written.
//!
//! D.C., D.S., segno, coda and Fine are texts, in words or as signs of the music font. Each D.C.
//! and D.S. is followed once, at the end of its measure, after the repeats before it. What was
//! played already then has no repeats, and only its last endings, as is usual.

use super::performance::{perform, Control, Performance, PlayedControl};
use super::tempi::Tempi;
use crate::basic_types::Link;
use crate::defs::{BAR_RPT_L, BAR_RPT_LR, BAR_RPT_R};
use crate::draw::draw_object::{ending_label, is_sonata_font};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{GraphicType, RptEndType};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// What a text or sign says about the order in which a score is played
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Segno,
    /// Where the coda begins, and from where to go to it
    Coda,
    ToCoda,
    Fine,
    /// D.C.
    FromStart(Until),
    /// D.S.
    FromSegno(Until),
    /// How often what the repeat sign there is for is played: `3x`
    Times(u8),
}

/// Where what is played again after a D.C. or D.S. ends: `al Fine`, `al Coda`, or whichever comes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    Fine,
    Coda,
    Any,
}

impl Sign {
    /// Whether it is about the start of its measure, and not the end
    pub(crate) fn is_at_start(self) -> bool {
        matches!(self, Self::Segno | Self::Coda)
    }

    /// What a text says, if it is one of the music font (`is_music`) or not
    fn read(text: &str, is_music: bool) -> Option<Self> {
        let text = text.trim_matches(|c: char| c.is_whitespace() || c.is_control());
        if is_music {
            return match text {
                "%" => Some(Self::Segno),
                "D" => Some(Self::FromStart(Until::Any)),
                "d" => Some(Self::FromSegno(Until::Any)),
                // MacRoman's 0xDE and 0x9E
                "\u{fb01}" | "\u{fb}" => Some(Self::Coda),
                _ => None,
            };
        }
        let text = text.to_lowercase().replace('.', " ");
        let words: Vec<&str> = text.split_whitespace().collect();
        if let Some(times) = read_times(&words) {
            return Some(Self::Times(times));
        }
        let (back, rest): (fn(Until) -> Self, _) = match words.as_slice() {
            ["fine"] | ["al", "fine"] => return Some(Self::Fine),
            ["segno"] => return Some(Self::Segno),
            ["coda"] => return Some(Self::Coda),
            ["to", "coda"] | ["al", "coda"] => return Some(Self::ToCoda),
            ["d", "c", rest @ ..] | ["dc", rest @ ..] | ["da", "capo", rest @ ..] => {
                (Self::FromStart, rest)
            }
            ["d", "s", rest @ ..] | ["ds", rest @ ..] | ["dal", "segno", rest @ ..] => {
                (Self::FromSegno, rest)
            }
            _ => return None,
        };
        match rest {
            [] => Some(back(Until::Any)),
            ["al", "fine", ..] => Some(back(Until::Fine)),
            ["al", "coda", ..] | ["al", "segno", ..] => Some(back(Until::Coda)),
            ["al" | "e" | "con" | "senza", ..] => Some(back(Until::Any)),
            _ => None,
        }
    }
}

/// Whether a sign is about the measure before what it is attached to: that is at a barline, and the sign
/// says what to do there. How often to repeat something can also be said where that begins.
pub(crate) fn ends_measure(score: &InterpretedScore, at: Link, sign: Sign) -> bool {
    let is_line = |o: &InterpretedObject| match &o.data {
        ObjData::Measure(_) => {
            let subs = score.measures.get(&o.header.first_sub_obj);
            let kind = subs
                .and_then(|s| s.first())
                .map(|s| s.header.sub_type as u8);
            !matches!(sign, Sign::Times(_)) || kind != Some(BAR_RPT_L)
        }
        _ => false,
    };
    !sign.is_at_start() && score.get(at).is_some_and(is_line)
}

/// How often to play something, as it is written over a repeat sign: `3x`, `x3`, `4 x total`, `play 3
/// times` and the like, in brackets or not
fn read_times(words: &[&str]) -> Option<u8> {
    let is_filler = |w: &&&str| matches!(**w, "total" | "in" | "all");
    let all: String = words.iter().filter(|w| !is_filler(w)).copied().collect();
    let all = all.trim_matches(|c| matches!(c, '(' | ')' | '[' | ']'));
    let all = all.strip_prefix("play").unwrap_or(all);
    let is_x = |c: char| matches!(c, 'x' | '\u{d7}');
    let number = all
        .strip_suffix("times")
        .or_else(|| all.strip_suffix(is_x))
        .or_else(|| all.strip_prefix(is_x))?;
    let is_number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    let number = number.parse().ok().filter(|_| is_number);
    number.filter(|n| (2..=MOST_TIMES).contains(n))
}

/// How often a text says to play what is repeated, if it does
pub(crate) fn times_of(text: &str) -> Option<u8> {
    match Sign::read(text, false)? {
        Sign::Times(n) => Some(n),
        _ => None,
    }
}

/// More than this is no number of times.
const MOST_TIMES: u8 = 99;

/// The texts of a score that are such signs, with where they are attached
pub fn signs(score: &InterpretedScore) -> Vec<(Link, Link, Sign)> {
    let mut all: Vec<_> = score
        .walk()
        .filter_map(|o| {
            let (at, sign) = match &o.data {
                ObjData::Graphic(g) => {
                    let is = |kind: GraphicType| g.graphic_type == kind as i8;
                    let is_text = is(GraphicType::GrString) || is(GraphicType::GrRehearsal);
                    let text = score.graphic_strings.get(&o.header.first_sub_obj);
                    let text = text.filter(|_| is_text && !score.is_page_type(g.first_obj))?;
                    (g.first_obj, Sign::read(text, is_sonata_font(g, score))?)
                }
                ObjData::Ending(e) if ending_label(e.end_num) == "Fine" => {
                    (e.first_obj_l, Sign::Fine)
                }
                ObjData::RptEnd(r) => {
                    let is = |kind: RptEndType| r.sub_type == kind as i8;
                    let sign = match () {
                        _ if is(RptEndType::RptDc) => Sign::FromStart(Until::Any),
                        _ if is(RptEndType::RptDs) => Sign::FromSegno(Until::Any),
                        _ if is(RptEndType::RptSegno1) || is(RptEndType::RptSegno2) => Sign::Segno,
                        _ => return None,
                    };
                    (o.index, sign)
                }
                _ => return None,
            };
            Some((o.index, at, sign))
        })
        .collect();
    // Of two signs for a coda, one says to go to the other. They can be on many staves.
    if !all.iter().any(|s| s.2 == Sign::ToCoda) {
        let last = all.iter().rfind(|s| s.2 == Sign::Coda).map(|s| s.1);
        for sign in &mut all {
            if sign.2 == Sign::Coda && Some(sign.1) != last {
                sign.2 = Sign::ToCoda;
            }
        }
    }
    all
}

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
    signs: Vec<Sign>,
}

fn times_in(label: u8) -> Vec<usize> {
    let numbers = ending_label(label).split('.');
    numbers.filter_map(|n| n.parse().ok()).collect()
}

fn bars(score: &InterpretedScore) -> Vec<Bar> {
    // Signs at a time, before and after it
    let mut lines = BTreeMap::<i64, (bool, bool)>::new();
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
                let line = lines.entry(now).or_default();
                line.0 |= matches!(kind, BAR_RPT_R | BAR_RPT_LR);
                line.1 |= matches!(kind, BAR_RPT_L | BAR_RPT_LR);
            }
        }
    }
    let mut bars: Vec<Bar> = lines
        .iter()
        .map(|(&start, &(_, left))| Bar {
            start,
            left,
            ..Bar::default()
        })
        .collect();
    let ends = lines.values().skip(1).map(|s| s.0);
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
                bar.times = times_in(e.end_num);
            }
        }
    }
    group(&mut bars);
    for (_, at, sign) in signs(score) {
        let Some(&(_, measure)) = places.get(&at) else {
            continue;
        };
        let Some(bar) = bars.iter().rposition(|b| b.start <= measure) else {
            continue;
        };
        let is_before = ends_measure(score, at, sign);
        bars[bar.saturating_sub(is_before as usize)]
            .signs
            .push(sign);
    }
    bars
}

/// Find which endings belong together, and forget those that make no sense.
fn group(bars: &mut [Bar]) {
    // One that would go on in the next system stops at the end of the first, as in OG. So it goes
    // on to a repeat sign, if there is another ending right after that.
    for i in 1..bars.len() {
        let is_open = |b: &Bar| b.times.is_empty() && !b.left;
        if !is_open(&bars[i]) || bars[i - 1].right || bars[i - 1].times.is_empty() {
            continue;
        }
        let rest = &bars[i..];
        let more = rest.iter().take_while(|b| is_open(b)).count();
        let ends = rest.iter().take(more).position(|b| b.right);
        if ends.is_some_and(|end| end + 1 == more && more < rest.len() && !rest[more].left) {
            let times = bars[i - 1].times.clone();
            for bar in &mut bars[i..i + more] {
                bar.times.clone_from(&times);
            }
        }
    }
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
    // Those D.C. and D.S. that were followed, and of the last one, where it is and until where it
    // goes, while what comes was played already
    let mut followed = Vec::new();
    let mut again: Option<(usize, Until)> = None;
    let endings_of = |section: usize| -> Vec<Bar> {
        let all = bars.iter().zip(&sections);
        let endings = all.filter(|(b, s)| **s == section && b.group.is_some());
        endings.map(|(b, _)| b.clone()).collect()
    };
    while let Some(bar) = bars.get(at) {
        again = again.filter(|(last, _)| at <= *last);
        if sections[at] != section {
            (section, time) = (sections[at], 1);
        }
        if again.is_some() {
            time = count(&endings_of(section));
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
        let endings = endings_of(section);
        // It can be written at the start of the repeat or at its end.
        let said = bars[section.min(at)..=at].iter().flat_map(|b| &b.signs);
        let said = { said }.find_map(|s| match s {
            Sign::Times(n) => Some(*n as usize),
            _ => None,
        });
        // Endings say themselves how often. What is played after a D.C. has no repeats.
        let times = said.filter(|_| endings.is_empty() && again.is_none());
        if bar.right && time < times.unwrap_or_else(|| count(&endings)) {
            (at, time) = (section, time + 1);
            continue;
        }
        if let Some((_, until)) = again {
            if bar.signs.contains(&Sign::Fine) && until != Until::Coda {
                break;
            }
            let coda = bars.iter().rposition(|b| b.signs.contains(&Sign::Coda));
            let coda = coda.filter(|c| *c > at && until != Until::Fine);
            if let Some(coda) = coda.filter(|_| bar.signs.contains(&Sign::ToCoda)) {
                (at, section, again) = (coda, sections[coda], None);
                time = bars[coda].times.first().map_or(1, |t| *t);
                continue;
            }
        }
        let back = bar.signs.iter().find_map(|s| match s {
            Sign::FromStart(until) => Some((0, *until)),
            Sign::FromSegno(until) => {
                let mut before = bars[..=at].iter();
                let segno = before.rposition(|b| b.signs.contains(&Sign::Segno))?;
                Some((segno, *until))
            }
            _ => None,
        });
        match back.filter(|_| !followed.contains(&at)) {
            Some((to, until)) => {
                followed.push(at);
                again = Some((at, until));
                (at, section) = (to, sections[to]);
            }
            None => at += 1,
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

/// The whole score as it is played, from its first measure on, and what it plays in ticks one after
/// the other. `repeats` is whether to play those.
pub(super) fn all_as_played(
    score: &InterpretedScore,
    muted: Option<usize>,
    repeats: bool,
) -> (Performance, Vec<Range<i64>>) {
    let start = score.walk().next().map_or(0, |o| o.index);
    let all = perform(score, start, None, muted);
    let mut order = order(&bars(score), 0);
    if !repeats || order.is_empty() {
        order = std::iter::once(0..i64::MAX).collect();
    }
    let first = all.syncs.first().map(|s| s.sync);
    let mut measure = 0;
    let zero = score.walk().find_map(|o| match &o.data {
        ObjData::Measure(m) => {
            measure = m.l_time_stamp.max(0) as i64;
            None
        }
        ObjData::Sync(s) if Some(o.index) == first => Some(measure + s.time_stamp as i64),
        _ => None,
    });
    let tempi = Tempi::of(score);
    let zero = tempi.milliseconds(zero.unwrap_or(0));
    let ms = |ticks: i64| match ticks {
        i64::MAX => f64::INFINITY,
        ticks => tempi.milliseconds(ticks) - zero,
    };
    let ranges: Vec<_> = order.iter().map(|r| ms(r.start)..ms(r.end)).collect();
    (unfold(&all, &ranges), order)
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
        let notes = all.notes.iter().filter(|n| is_in(n.start + n.early));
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
                // Signs come after the bar that they are in.
                _ if word.starts_with('(') => {
                    let sign = word.trim_matches(['(', ')']).replace('_', " ");
                    let sign = match sign.as_str() {
                        "%" => Sign::Segno,
                        text => Sign::read(text, false).unwrap(),
                    };
                    bars.last_mut().unwrap().signs.push(sign);
                }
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
            // Endings for more than one time, not next to each other
            ("|: a [13 b :| [24 c :| ] d", "abacabacd"),
            // As often as is said
            ("a |: b c :| (3x) d", "abcbcbcd"),
            ("a :| (play_4_times) b :|", "aaaabb"),
            ("|: a (4_x_total) b c :| d", "abcabcabcabcd"),
            // The one before has nothing to do with it.
            ("|: a :| (3x) |: b :| c", "aaabbc"),
            // Endings know better.
            ("|: a [1 b :| (5x) [2 c ] d", "abacd"),
            // Not meant to be repeated
            ("a [1 b [2 c ] d", "abcd"),
            ("a [2 b ] c", "abc"),
            // The first goes on in another system.
            ("|: a [1 b ] c d :| [2 e ] f", "abcdaef"),
            ("|: a [1 b :| ] c d :| [2 e ] f", "abacdcdef"),
        ] {
            assert_eq!(played_from(text, "a"), played, "{text}");
        }
    }

    #[test]
    fn what_is_after_da_capo_and_dal_segno() {
        for (text, played) in [
            ("a b (Fine) c (D.C._al_Fine)", "abcab"),
            ("a b (%) c (Fine) d (D.S._al_Fine)", "abcdbc"),
            // Whichever is there, or to the end
            ("a b (Fine) c (D.C.)", "abcab"),
            ("a b c (D.C.) d", "abcabcd"),
            ("a b (%) c (D.S.) d", "abcbcd"),
            ("a b (To_Coda) c (D.C._al_Coda) d (Coda) e", "abcabde"),
            ("a b (%) c (To_Coda) d (D.S.) e (Coda)", "abcdbce"),
            // Fine is not where it is to go
            ("a (Fine) b (To_Coda) c (D.C._al_Coda) d (Coda)", "abcabd"),
            // To the last segno before it
            ("a (%) b (D.S.) c (%) d (D.S.) e", "ababcdcde"),
            // Repeats before it are played first, and then not again, but those of the coda are.
            ("|: a b :| c (Fine) d (D.C.)", "ababcdabc"),
            (
                "|: a [1 b :| [2 c ] (To_Coda) d (D.C.) |: e (Coda) f :|",
                "abacdacefef",
            ),
            ("|: a :| (3x) b (D.C.) |: c :| (3x)", "aaababccc"),
            // Past where it was, there are new repeats.
            ("a b (D.C.) |: c :|", "ababcc"),
            // To nothing
            ("a b (D.S.) c", "abc"),
            ("a b (Fine) c (To_Coda) d", "abcd"),
        ] {
            assert_eq!(played_from(text, "a"), played, "{text}");
        }
    }

    #[test]
    fn signs_are_read() {
        use Until::*;
        let read = |text| Sign::read(text, false);
        for text in ["D.C.", "DC", "D. C.", "Da Capo", "da capo "] {
            assert_eq!(read(text), Some(Sign::FromStart(Any)), "{text}");
        }
        for text in [
            "D.S. al Coda",
            "Dal Segno al coda",
            "D.S. al Coda (no rep.)",
        ] {
            assert_eq!(read(text), Some(Sign::FromSegno(Coda)), "{text}");
        }
        assert_eq!(read("D.C. al Fine"), Some(Sign::FromStart(Fine)));
        assert_eq!(read("Fine."), Some(Sign::Fine));
        for text in [
            "3x",
            "(3x)",
            "x3",
            "3 X",
            "3\u{d7}",
            "Play 3 times",
            "3 x total",
            "3 times",
        ] {
            assert_eq!(read(text), Some(Sign::Times(3)), "{text}");
        }
        assert_eq!(read("To Coda"), Some(Sign::ToCoda));
        for text in [
            "D",
            "d",
            "dolce",
            "D.J. Fontana",
            "fine tune",
            "%",
            "D.C. Smith",
            "x",
            "3",
            "1x",
            "300x",
            "times",
            "-3x",
            "",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(Sign::read("d", true), Some(Sign::FromSegno(Any)));
        assert_eq!(Sign::read("f", true), None);
    }

    /// Capital Regiment March has a segno, a sign to go to the coda, D.S. and the coda.
    #[test]
    fn a_march_goes_to_its_coda() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/17_capital_regiment_march.ngl"
        );
        let e = crate::edit::editor::Editor::open(&std::fs::read(path).unwrap()).unwrap();
        // And so it does after it was MusicXML.
        let xml = e.to_musicxml("March");
        for sound in ["sound segno=", "tocoda=", "dalsegno=", "sound coda="] {
            assert_eq!(xml.matches(sound).count(), 1, "{sound}");
        }
        let again = crate::edit::editor::Editor::open_musicxml(xml.as_bytes()).unwrap();
        for e in [e, again.0] {
            let bars = bars(e.score());
            let number = |t: i64| bars.iter().position(|b| b.start == t).map(|i| i + 1);
            let order = order(&bars, 0).into_iter();
            let played: Vec<_> = order.map(|r| (number(r.start), number(r.end))).collect();
            let to = |from, to| (Some(from), Some(to));
            assert_eq!(
                played,
                [
                    to(1, 48),
                    to(40, 46),
                    to(48, 50),
                    to(6, 34),
                    to(50, 60),
                    to(52, 58),
                    (Some(60), None)
                ]
            );
        }
    }

    /// From MusicXML to a score, to MusicXML and Guitar Pro and back
    #[test]
    fn more_than_twice_goes_there_and_back() {
        use crate::edit::editor::Editor;
        let bar = |n: usize, step: char, left: &str, right: &str| {
            let first = "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4\
                         </beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>";
            let line = |place: &str, inside: &str| match inside {
                "" => String::new(),
                inside => format!(r#"<barline location="{place}">{inside}</barline>"#),
            };
            format!(
                r#"<measure number="{n}">{}{}<note><pitch><step>{step}</step><octave>4</octave>
</pitch><duration>4</duration><type>whole</type></note>{}</measure>"#,
                line("left", left),
                if n == 1 { first } else { "" },
                line("right", right)
            )
        };
        let forward = r#"<repeat direction="forward"/>"#;
        let ending = |numbers: &str, kind: &str| {
            let text = numbers.replace(", ", ". ");
            format!(r#"<ending number="{numbers}" type="{kind}">{text}.</ending>"#)
        };
        let back = |times: &str| format!(r#"<repeat direction="backward"{times}/>"#);
        let music = [
            bar(1, 'C', forward, &back(r#" times="3""#)),
            bar(2, 'D', forward, ""),
            bar(
                3,
                'E',
                &ending("1, 3", "start"),
                &(ending("1, 3", "stop") + &back("")),
            ),
            bar(
                4,
                'F',
                &ending("2, 4", "start"),
                &(ending("2, 4", "stop") + &back("")),
            ),
            bar(5, 'G', "", ""),
        ];
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1">{}</part></score-partwise>"#,
            music.concat()
        );
        let open = |xml: &str| Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let first = open(&xml);
        let xml = first.to_musicxml("");
        assert!(xml.contains(r#"times="3""#), "{xml}");
        assert_eq!(xml.matches("3x</words>").count(), 1, "{xml}");
        let song = first.to_guitar_pro("").unwrap();
        // Guitar Pro goes by how often, whatever the endings say.
        let bars_there = crate::guitar_pro::read(&song).unwrap().bars;
        let times: Vec<_> = bars_there.iter().map(|b| b.repeat_ends).collect();
        assert_eq!(times, [Some(3), None, Some(4), Some(4), None]);
        for e in [open(&xml), Editor::open_guitar_pro(&song).unwrap().0, first] {
            let bars = bars(e.score());
            let order = order(&bars, 0).into_iter();
            let end = bars.last().unwrap().start;
            let starts = bars.iter().map(|b| b.start).filter(|s| *s < end);
            let starts: Vec<i64> = starts.collect();
            let played: String = order
                .flat_map(|r| {
                    starts
                        .iter()
                        .enumerate()
                        .filter(move |(_, s)| r.contains(s))
                })
                .map(|(i, _)| ['C', 'D', 'E', 'F', 'G'][i])
                .collect();
            assert_eq!(played, "CCCDEDFDEDFG");
        }
    }

    /// Prelude C says so at the barline where its second repeat begins.
    #[test]
    fn a_barline_can_be_the_start() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wedding_17_prelude_c.ngl"
        );
        let e = crate::edit::editor::Editor::open(&std::fs::read(path).unwrap()).unwrap();
        let bars = bars(e.score());
        let order = order(&bars, 0);
        let times = |i: usize| order.iter().filter(|r| r.contains(&bars[i].start)).count();
        let first = bars.iter().position(|b| b.right).unwrap();
        let from = bars.iter().rposition(|b| b.left).unwrap();
        let to = bars.iter().rposition(|b| b.right).unwrap();
        assert!(first < from && from < to);
        let expected = |i: usize| match i <= first || (from..=to).contains(&i) {
            true => 4,
            false => 1,
        };
        for i in 0..bars.len() {
            assert_eq!(times(i), expected(i), "{i}");
        }
    }

    /// Prelude A says "4 x total" at the start of its repeat.
    #[test]
    fn as_often_as_a_score_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wedding_16_prelude_a.ngl"
        );
        let e = crate::edit::editor::Editor::open(&std::fs::read(path).unwrap()).unwrap();
        let xml = e.to_musicxml("");
        assert!(xml.contains(r#"times="4""#));
        let again = crate::edit::editor::Editor::open_musicxml(xml.as_bytes()).unwrap();
        for e in [e, again.0] {
            let bars = bars(e.score());
            let times = |b: &Bar| {
                order(&bars, 0)
                    .iter()
                    .filter(|r| r.contains(&b.start))
                    .count()
            };
            let from = bars.iter().position(|b| b.left).unwrap();
            let to = bars.iter().position(|b| b.right).unwrap();
            assert!(bars[from..=to].iter().all(|b| times(b) == 4));
            assert_eq!(times(&bars[from - 1]), 1);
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
