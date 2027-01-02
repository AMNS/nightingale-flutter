//! Playing along with a recording (#190): where the barlines of a score are in it. What is between two of
//! them is spaced as in the score.
//!
//! What is kept is the recording's address and these points, as text at the end of the score's file: see
//! `Recording::parse` and `ngl::reader::RECORDING`. There is no sound in it.

use super::performance::{Performance, PlayedControl, PlayedNote};
use crate::basic_types::Link;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::HashMap;
use std::fmt;

/// The beginning of a measure as it is played, in a performance with its repeats
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// Which measure of the score it is, from 1, whatever number it shows
    pub measure: usize,
    /// The first time that it is played, or the second, ...
    pub time: usize,
    /// When it begins in the performance, in milliseconds
    pub start: f64,
}

/// The notes and rests of each measure. The barline at the end of a system has none after it, and is no measure.
pub(super) fn measures(score: &InterpretedScore) -> Vec<Vec<Link>> {
    let mut all: Vec<Vec<Link>> = Vec::new();
    let mut is_new = true;
    for o in score.walk() {
        match &o.data {
            ObjData::Measure(_) => is_new = true,
            ObjData::Sync(_) if is_new => {
                all.push(vec![o.index]);
                is_new = false;
            }
            ObjData::Sync(_) => all.last_mut().unwrap().push(o.index),
            _ => {}
        }
    }
    all
}

/// Where the barlines are when a score is played, and last of all the one at its end.
pub fn bars(score: &InterpretedScore, performance: &Performance) -> Vec<Bar> {
    let measures = measures(score);
    let measure = measures.len();
    let syncs = (1..).zip(&measures);
    let syncs = syncs.flat_map(|(m, syncs)| syncs.iter().map(move |s| (*s, m)));
    let places = syncs.enumerate().map(|(n, (s, m))| (s, (m, n + 1)));
    let places: HashMap<Link, (usize, usize)> = places.collect();
    let mut all: Vec<Bar> = Vec::new();
    let mut times: HashMap<usize, usize> = HashMap::new();
    let mut last = (0, 0);
    for s in &performance.syncs {
        let Some(&here) = places.get(&s.sync) else {
            continue;
        };
        if here.0 != last.0 || here.1 <= last.1 {
            let time = times.entry(here.0).or_default();
            *time += 1;
            all.push(Bar {
                measure: here.0,
                time: *time,
                start: s.start,
            });
        }
        last = here;
    }
    let end = performance.notes.iter().map(|n| n.end);
    let end = end.chain(performance.syncs.iter().map(|s| s.start));
    if let Some(end) = end.reduce(f64::max).filter(|_| !all.is_empty()) {
        all.push(Bar {
            measure: measure + 1,
            time: 1,
            start: end,
        });
    }
    all
}

/// Where a barline is in a recording
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub measure: usize,
    pub time: usize,
    /// In milliseconds
    pub at: f64,
}

/// A recording of a score, which is somewhere else
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recording {
    pub address: String,
    /// In the order they are heard
    pub points: Vec<Point>,
}

const TITLE: &str = "Nightingale recording 1";

impl Recording {
    /// A first line with what it is, then `address https://...`, and for each barline its measure and when
    /// that is: `5 0:12.345`, or `5 x2 1:10.000` for the second time that it is played.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = (1..).zip(text.lines().map(str::trim));
        if lines.next().is_none_or(|(_, first)| first != TITLE) {
            return Err(format!(
                "This isn't a recording: it has to begin with \"{TITLE}\"."
            ));
        }
        let mut new = Self::default();
        for (n, line) in lines.filter(|(_, l)| !l.is_empty()) {
            if let Some(address) = line.strip_prefix("address ") {
                new.address = check_address(address)?;
                continue;
            }
            let point = read_point(line).ok_or(format!(
                "Line {n} isn't a barline, such as \"5 0:12.345\" or \"5 x2 1:10.000\": {line}"
            ))?;
            if new.points.last().is_some_and(|p| p.at >= point.at) {
                return Err(format!(
                    "Line {n} isn't later than the one before it: {line}"
                ));
            }
            new.points.push(point);
        }
        if new.address.is_empty() {
            return Err("The address of the recording is missing.".into());
        }
        Ok(new)
    }

    /// Mark where a barline is. Points that can't be right any more go: those before it that are later
    /// in the recording, and those after it that are earlier. `bars` has all barlines.
    pub fn mark(&mut self, bars: &[Bar], bar: usize, at: f64) {
        let Some(new) = bars.get(bar) else {
            return;
        };
        let place = |p: &Point| {
            let is_it = |b: &Bar| (b.measure, b.time) == (p.measure, p.time);
            bars.iter().position(is_it)
        };
        self.points.retain(|p| match place(p) {
            Some(i) => i < bar && p.at < at || i > bar && p.at > at,
            None => false,
        });
        self.points.push(Point {
            measure: new.measure,
            time: new.time,
            at: at.max(0.0),
        });
        self.points.sort_by(|a, b| a.at.total_cmp(&b.at));
    }

    /// How the score's own time goes with that of the recording, if any barline of `bars` is marked.
    ///
    /// If one and that of the next measure of the score are marked, and not those of repeats that are
    /// played between them, the recording is without these.
    pub fn along(&self, bars: &[Bar]) -> Option<Along> {
        let mut marked: Vec<(usize, f64)> = Vec::new();
        for p in &self.points {
            let is_it = |b: &Bar| (b.measure, b.time) == (p.measure, p.time);
            // Those of measures that are gone, or are played earlier now, don't count.
            let Some(i) = bars.iter().position(is_it) else {
                continue;
            };
            if marked.last().is_none_or(|l| i > l.0 && p.at > l.1) {
                marked.push((i, p.at));
            }
        }
        let one = |&(i, at): &(usize, f64)| Piece {
            score: (bars[i].start, bars[i].start + 1.0),
            recording: (at, at + 1.0),
        };
        let pieces = marked.windows(2).map(|w| {
            let ((i, from), (j, to)) = (w[0], w[1]);
            let without = j > i + 1 && bars[j].measure == bars[i].measure + 1;
            let end = if without { i + 1 } else { j };
            Piece {
                score: (bars[i].start, bars[end].start),
                recording: (from, to),
            }
        });
        let mut pieces: Vec<Piece> = pieces.collect();
        if pieces.is_empty() {
            pieces.extend(marked.first().map(one));
        }
        let ends = marked.last().is_some_and(|m| m.0 + 1 == bars.len());
        (!pieces.is_empty()).then_some(Along { pieces, ends })
    }
}

impl fmt::Display for Recording {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "{TITLE}\naddress {}", self.address)?;
        for p in &self.points {
            let ms = p.at.round() as u64;
            let again = match p.time {
                1 => String::new(),
                n => format!(" x{n}"),
            };
            let (minutes, seconds) = (ms / 60_000, ms % 60_000);
            let (seconds, ms) = (seconds / 1000, seconds % 1000);
            writeln!(f, "{}{again} {minutes}:{seconds:02}.{ms:03}", p.measure)?;
        }
        Ok(())
    }
}

/// An address on the web, and nothing else
pub fn check_address(text: &str) -> Result<String, String> {
    let text = text.trim();
    let host = text.strip_prefix("https://").unwrap_or_default();
    let host = host.split(['/', '?', '#']).next().unwrap_or_default();
    let is_host = host.contains('.') && !host.contains('@');
    if !is_host
        || text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "\"<>".contains(c))
    {
        return Err(format!(
            "An address begins with https://, and this isn't one: {text}"
        ));
    }
    Ok(text.to_string())
}

fn read_point(line: &str) -> Option<Point> {
    let mut words = line.split_whitespace();
    let measure = words.next()?.parse().ok().filter(|m| *m > 0)?;
    let mut when = words.next()?;
    let mut time = 1;
    if let Some(n) = when.strip_prefix('x') {
        time = n.parse().ok().filter(|t| *t > 0)?;
        when = words.next()?;
    }
    let (minutes, seconds) = when.split_once(':')?;
    let (minutes, seconds): (u32, f64) = (minutes.parse().ok()?, seconds.parse().ok()?);
    let is_right = (0.0..60.0).contains(&seconds) && words.next().is_none();
    is_right.then_some(Point {
        measure,
        time,
        at: minutes as f64 * 60_000.0 + seconds * 1000.0,
    })
}

/// From one barline that is marked to the next: when it begins and ends, in milliseconds
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    score: (f64, f64),
    recording: (f64, f64),
}

/// How the time of a score goes with that of a recording
#[derive(Debug, Clone, PartialEq)]
pub struct Along {
    pieces: Vec<Piece>,
    /// Whether the end of the score is the last of them
    ends: bool,
}

impl Along {
    /// When in the score's own time the recording is at `ms`. Before the first barline that is marked, and
    /// after the last one, it goes on as fast as next to it.
    pub fn in_score(&self, ms: f64) -> f64 {
        let i = self.pieces.partition_point(|p| p.recording.0 <= ms);
        let p = self.pieces[i.saturating_sub(1)];
        between(ms, p.recording, p.score)
    }

    /// The other way round. What the recording is without is where it goes on after that.
    pub fn in_recording(&self, ms: f64) -> f64 {
        let (p, next) = self.piece(ms);
        match next {
            Some(next) if ms >= p.score.1 => next.recording.0,
            _ => between(ms, p.score, p.recording),
        }
    }

    /// The one that a time of the score is in, or after, and the next
    fn piece(&self, ms: f64) -> (Piece, Option<&Piece>) {
        let i = self.pieces.partition_point(|p| p.score.0 <= ms);
        let i = i.saturating_sub(1);
        (self.pieces[i], self.pieces.get(i + 1))
    }

    /// The notes of the score, when the recording has them. Those of repeats that it is without are left out.
    pub fn retimed(&self, performance: &Performance) -> Performance {
        let note = |n: &PlayedNote| {
            let (p, next) = self.piece(n.start);
            let is_left_out = n.start >= p.score.1 && (next.is_some() || self.ends);
            // To the end of what is played there, if it goes on elsewhere after that
            let goes_on = next.is_none_or(|next| next.score.0 == p.score.1);
            let end = match goes_on {
                true => self.in_recording(n.end),
                false => between(n.end.min(p.score.1), p.score, p.recording),
            };
            let speed = (p.recording.1 - p.recording.0) / (p.score.1 - p.score.0).max(0.001);
            (!is_left_out).then(|| PlayedNote {
                start: between(n.start, p.score, p.recording),
                end,
                early: n.early * speed,
                ..*n
            })
        };
        Performance {
            notes: performance.notes.iter().filter_map(note).collect(),
            controls: performance
                .controls
                .iter()
                .map(|c| PlayedControl {
                    start: self.in_recording(c.start),
                    ..*c
                })
                .collect(),
            syncs: Vec::new(),
        }
    }
}

fn between(x: f64, (x0, x1): (f64, f64), (y0, y1): (f64, f64)) -> f64 {
    y0 + (x - x0) * (y1 - y0) / (x1 - x0).max(0.001)
}

#[cfg(test)]
#[path = "recording_tests.rs"]
mod tests;
