//! Notes under a feathered beam, which get faster or slower. OG doesn't draw these, and plays them evenly.
//!
//! How much is what the beams show. Where they meet, notes are as fast as with one beam, and where they
//! are apart as with all of them, so three beams go from eighths to 32nds or back. All together are as long
//! as they are written.

use super::performance::sync_times;
use crate::basic_types::Link;
use crate::draw::draw_beam::{is_feathered, FEATHER_LEFT};
use crate::edit::place::notes_of;
use crate::edit::spans::{members, other_half};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::time_stamps::calc_note_l_dur;
use crate::utility::nflags;
use std::collections::HashMap;

/// By voice: for each group its times in ticks, as they are written and as they are played
#[derive(Debug, Default)]
pub struct Feathers(HashMap<i8, Vec<Vec<(f64, f64)>>>);

impl Feathers {
    pub fn of(score: &InterpretedScore) -> Self {
        let mut new = Self::default();
        if !crate::prefs::with(|p| p.expression) {
            return new;
        }
        let beams = score.walk().filter_map(|o| match &o.data {
            // The second half of one on two systems is with the first.
            ObjData::BeamSet(b) if is_feathered(b) && b.grace == 0 => {
                (b.cross_system == 0 || b.first_system != 0).then_some((o.index, b))
            }
            _ => None,
        });
        let mut beams = beams.peekable();
        if beams.peek().is_none() {
            return new;
        }
        let times: HashMap<Link, i64> = sync_times(score).collect();
        for (beam, set) in beams {
            let mut syncs = members(score, beam);
            syncs.extend(
                other_half(score, beam)
                    .into_iter()
                    .flat_map(|b| members(score, b)),
            );
            let group = group(
                score,
                &syncs,
                set.voice,
                set.feather == FEATHER_LEFT,
                &times,
            );
            new.0.entry(set.voice).or_default().extend(group);
        }
        new
    }

    /// When something in a voice is played that is written at a time
    pub fn played(&self, voice: i8, ticks: i64) -> i64 {
        let at = ticks as f64;
        let groups = self.0.get(&voice).into_iter().flatten();
        let mut pieces = groups.flat_map(|g| g.windows(2));
        let piece = pieces.find(|p| (p[0].0..p[1].0).contains(&at));
        piece.map_or(ticks, |p| {
            let done = (at - p[0].0) / (p[1].0 - p[0].0);
            (p[0].1 + done * (p[1].1 - p[0].1)).round() as i64
        })
    }
}

fn group(
    score: &InterpretedScore,
    syncs: &[Link],
    voice: i8,
    gets_faster: bool,
    times: &HashMap<Link, i64>,
) -> Option<Vec<(f64, f64)>> {
    let starts: Option<Vec<f64>> = syncs.iter().map(|s| Some(*times.get(s)? as f64)).collect();
    let starts = starts?;
    let note = |s: Link| notes_of(score, s).iter().find(|n| n.voice == voice);
    let (first, last) = (*starts.first()?, *starts.last()?);
    let last_sync = *syncs.last()?;
    let end = last + calc_note_l_dur(score, note(last_sync)?, last_sync) as f64;
    if last <= first || end <= last {
        return None;
    }
    let ends = starts.iter().skip(1).copied().chain([end]);
    let lengths = starts
        .iter()
        .zip(ends)
        .zip(syncs)
        .map(|((start, end), sync)| {
            let done = (start - first) / (last - first);
            // What is left of the distance between the beams there
            let apart = if gets_faster { done } else { 1.0 - done };
            let beams = note(*sync).map_or(1, |n| nflags(n.header.sub_type)).max(1);
            let slower = 2f64.powf((beams - 1) as f64 * (1.0 - apart));
            (end - start) * slower
        });
    let lengths: Vec<f64> = lengths.collect();
    let scale = (end - first) / lengths.iter().sum::<f64>();
    let mut at = first;
    let mut group = Vec::new();
    for (start, length) in starts.iter().zip(&lengths) {
        group.push((*start, at));
        at += length * scale;
    }
    group.push((end, end));
    Some(group)
}
