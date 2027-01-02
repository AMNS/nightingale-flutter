//! A recording that is played along with the score in front (#190): its barlines while they are found,
//! tapped and moved.

use super::align;
use super::performance::Performance;
use super::recording::{bars, check_address, Along, Bar, Recording};
use crate::basic_types::Link;
use crate::ngl::interpret::InterpretedScore;

/// Barlines that are tapped are at least this far apart, in milliseconds.
const APART: f64 = 400.0;

/// A barline as it is shown
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// Which it is, for `Live::mark`
    pub bar: usize,
    /// Which measure begins there, and the how manyeth time that is played. The last is the end.
    pub measure: usize,
    pub time: usize,
    /// When it is in the recording, if that is known
    pub at: Option<f64>,
    /// Found, but so unclearly that it is worth a look
    pub unsure: bool,
}

pub struct Live {
    recording: Recording,
    performance: Performance,
    bars: Vec<Bar>,
    /// Without those that the players leave out
    without: Vec<usize>,
    unsure: Vec<usize>,
    along: Option<Along>,
}

impl Live {
    /// Begin with the address of a recording, or with what `text` gave.
    pub fn new(
        score: &InterpretedScore,
        performance: Performance,
        from: &str,
    ) -> Result<Self, String> {
        let recording = match from.trim().starts_with("https://") {
            true => Recording {
                address: check_address(from)?,
                points: Vec::new(),
            },
            false => Recording::parse(from)?,
        };
        let bars = bars(score, &performance);
        if bars.len() < 2 {
            return Err("There is nothing to play in this score.".into());
        }
        let mut new = Self {
            recording,
            performance,
            bars,
            without: Vec::new(),
            unsure: Vec::new(),
            along: None,
        };
        let marked: Vec<usize> = new
            .rows()
            .iter()
            .filter(|r| r.at.is_some())
            .map(|r| r.bar)
            .collect();
        for two in marked.windows(2) {
            let (a, b) = (two[0], two[1]);
            if new.bars[b].measure == new.bars[a].measure + 1 {
                new.without.extend(a + 1..b);
            }
        }
        new.settle();
        Ok(new)
    }

    fn settle(&mut self) {
        self.along = self.recording.along(&self.bars);
    }

    pub fn address(&self) -> &str {
        &self.recording.address
    }

    pub fn performance(&self) -> &Performance {
        &self.performance
    }

    /// To be kept, and to begin with another time
    pub fn recording(&self) -> &Recording {
        &self.recording
    }

    /// The barlines that are played
    pub fn rows(&self) -> Vec<Row> {
        let all = self.bars.iter().enumerate();
        let played = all.filter(|(i, _)| !self.without.contains(i));
        let row = |(i, b): (usize, &Bar)| {
            let mut points = self.recording.points.iter();
            let at = points.find(|p| (p.measure, p.time) == (b.measure, b.time));
            Row {
                bar: i,
                measure: b.measure,
                time: b.time,
                at: at.map(|p| p.at),
                unsure: self.unsure.contains(&i),
            }
        };
        played.map(row).collect()
    }

    /// Whether the score has repeats, and whether they are left out
    pub fn repeats(&self) -> (bool, bool) {
        let again = |i: &usize| self.bars[*i].time > 1;
        let has = (0..self.bars.len()).any(|i| again(&i));
        (has, self.without.iter().any(again))
    }

    /// Have the recording be without repeats, or with all of them. Barlines of those go.
    pub fn leave_out_repeats(&mut self, leave_out: bool) {
        let again = |i: &usize| leave_out && self.bars[*i].time > 1;
        self.without = (0..self.bars.len()).filter(again).collect();
        if leave_out {
            self.recording.points.retain(|p| p.time == 1);
        }
        self.settle();
    }

    /// A barline was tapped: the next one after those that are marked before. Returns which it was.
    pub fn tap(&mut self, at: f64) -> Option<usize> {
        let rows = self.rows();
        let before = rows
            .iter()
            .rposition(|r| r.at.is_some_and(|a| a < at - APART));
        let next = rows.get(before.map_or(0, |b| b + 1))?.bar;
        self.mark(next, at);
        Some(next)
    }

    /// Say where a barline is. Others that can't be right then go.
    pub fn mark(&mut self, bar: usize, at: f64) {
        self.recording.mark(&self.bars, bar, at);
        self.unsure.retain(|b| *b != bar);
        self.settle();
    }

    /// Move a barline by some milliseconds, but not past its neighbours.
    pub fn nudge(&mut self, bar: usize, by: f64) {
        const LEAST: f64 = 20.0;
        let rows = self.rows();
        let Some(i) = rows.iter().position(|r| r.bar == bar) else {
            return;
        };
        let Some(now) = rows[i].at else { return };
        let before = rows[..i].iter().rev().find_map(|r| r.at);
        let after = rows[i + 1..].iter().find_map(|r| r.at);
        let least = before.map_or(0.0, |b| b + LEAST);
        let most = after.map_or(f64::MAX, |a| a - LEAST);
        self.mark(bar, (now + by).min(most).max(least));
    }

    /// Find the barlines in the sound of the recording, which isn't kept.
    pub fn find(&mut self, sound: &[f32], rate: u32) -> Result<(), String> {
        /// As in `align::Found`
        const SURE: f64 = 1.5;
        let found = align::find(&self.performance, &self.bars, sound, rate);
        let found = found.ok_or("There is too little in this file to compare with the score.")?;
        self.recording.points.clear();
        for f in &found {
            self.recording.mark(&self.bars, f.bar, f.at);
        }
        let is_found = |b: &usize| found.iter().any(|f| f.bar == *b);
        self.without = (0..self.bars.len()).filter(|b| !is_found(b)).collect();
        let unsure = found
            .iter()
            .filter(|f| f.sure < SURE && f.bar + 1 < self.bars.len());
        self.unsure = unsure.map(|f| f.bar).collect();
        self.settle();
        Ok(())
    }

    /// When in the performance the recording is at `ms`, if any barline is marked
    pub fn in_score(&self, ms: f64) -> Option<f64> {
        Some(self.along.as_ref()?.in_score(ms))
    }

    /// The other way round
    pub fn in_recording(&self, ms: f64) -> Option<f64> {
        Some(self.along.as_ref()?.in_recording(ms))
    }

    /// What our instruments play along with the recording from `ms` in it on
    pub fn along_from(&self, ms: f64) -> Performance {
        let Some(along) = &self.along else {
            return Performance::default();
        };
        let mut all = along.retimed(&self.performance);
        all.notes.retain(|n| n.start >= ms);
        for n in &mut all.notes {
            n.start -= ms;
            n.end -= ms;
        }
        // Their sounds and pedals, as they are by then
        for c in &mut all.controls {
            c.start = (c.start - ms).max(0.0);
        }
        all
    }

    /// When these notes are first heard in the recording
    pub fn at_sync(&self, sync: Link) -> Option<f64> {
        let mut syncs = self.performance.syncs.iter();
        let start = syncs.find(|s| s.sync == sync)?.start;
        Some(self.in_recording(start)?.max(0.0))
    }

    /// From when to when the recording is to be played to hear this, which is played from notes of the score
    pub fn range(&self, what: &Performance) -> Option<(f64, f64)> {
        let first = what.syncs.first()?;
        let start = self
            .performance
            .syncs
            .iter()
            .find(|s| s.sync == first.sync)?;
        let end = what.notes.iter().map(|n| n.end).reduce(f64::max)?;
        let end = start.start + (end - first.start);
        Some((self.at_sync(first.sync)?, self.in_recording(end)?))
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
