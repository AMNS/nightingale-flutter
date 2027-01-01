//! The recording that goes with a score while it is edited. Its text has numbers of measures, which change when
//! others are added or removed before them. So here each barline goes with the notes after it.

use super::recording::{measures, Point, Recording};
use crate::basic_types::Link;
use crate::ngl::interpret::InterpretedScore;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct Barline {
    /// The notes and rests of its measure when it was marked, or none for the end of the score
    syncs: Vec<Link>,
    time: usize,
    at: f64,
}

#[derive(Debug, Clone)]
pub struct KeptRecording {
    address: String,
    barlines: Vec<Barline>,
}

impl KeptRecording {
    pub fn new(recording: &Recording, score: &InterpretedScore) -> Self {
        let measures = measures(score);
        let barline = |p: &Point| {
            // One past the last is the end.
            let is_end = p.measure == measures.len() + 1;
            let syncs = measures.get(p.measure.checked_sub(1)?);
            Some(Barline {
                syncs: match is_end {
                    true => Vec::new(),
                    false => syncs?.clone(),
                },
                time: p.time,
                at: p.at,
            })
        };
        Self {
            address: recording.address.clone(),
            barlines: recording.points.iter().filter_map(barline).collect(),
        }
    }

    /// With the numbers that its measures have now. Those that are gone are left out, but come back if undo
    /// brings them back.
    pub fn recording(&self, score: &InterpretedScore) -> Recording {
        let measures = measures(score);
        let syncs = (1..).zip(&measures);
        let syncs = syncs.flat_map(|(m, syncs)| syncs.iter().map(move |s| (*s, m)));
        let measure_of: HashMap<Link, usize> = syncs.collect();
        let mut seen = HashSet::new();
        let point = |b: &Barline| {
            let measure = match b.syncs.is_empty() {
                true => measures.len() + 1,
                false => *b.syncs.iter().find_map(|s| measure_of.get(s))?,
            };
            // Of two measures that are one now, the first
            seen.insert((measure, b.time)).then_some(Point {
                measure,
                time: b.time,
                at: b.at,
            })
        };
        Recording {
            address: self.address.clone(),
            points: self.barlines.iter().filter_map(point).collect(),
        }
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
