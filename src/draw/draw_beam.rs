//! Beam drawing: port of `DrawBEAMSET`, `AnalyzeBeamset`, `BuildBeamDrawTable` (OG
//! CFilesBoth/Beam.cp) and `DrawGRBEAMSET` (GRBeam.cp).
//!
//! Which notes the beams of a set go between is in its subobjects: how many start or end at a
//! note, and how many fractional ones it has.

use super::helpers::{d2r_sum, lnspace_for_staff};
use crate::basic_types::{Ddist, Link};
use crate::context::ContextState;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, ANoteBeam, BeamSet};
use crate::render::types::ddist_to_render;
use crate::render::MusicRenderer;
use crate::utility::nflags;

/// How far a beam goes on towards the other system, in quarters of a space:
/// `config.crossStaffBeamExt`
const CROSS_SYSTEM_EXTENSION: f32 = 5.0;

/// `feather` of a set whose beams come from one point at the left, for an accelerando
pub(crate) const FEATHER_LEFT: u8 = 1;
/// They go to one at the right, for a ritardando.
pub(crate) const FEATHER_RIGHT: u8 = 2;
/// Its rests have stemlets, for which OG has a setting of the whole program (`config.drawStemlets`).
pub(crate) const STEMLETS: u8 = 3;

/// One line of a beam set: `BEAMINFO`. Levels are from the ends of the stems.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    start: usize,
    stop: usize,
    start_level: i32,
    stop_level: i32,
    /// If it starts and stops at the same note
    go_left: bool,
}

/// How the beams of a set are arranged: `AnalyzeBeamset`
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stacking {
    pub(crate) primary: i32,
    /// How many secondary beams there are above and below the primary ones at each note
    pub(crate) above: Vec<i32>,
    pub(crate) below: Vec<i32>,
    /// 1 if all stems are up, -1 if all are down, 0 if there are both, so that it is a center
    /// beam
    pub(crate) way: i32,
}

/// `AnalyzeBeamset`
pub(crate) fn analyze(subs: &[ANoteBeam], stems_up: &[bool]) -> Stacking {
    let last = subs.len() - 1;
    let mut nest = subs[0].startend as i32;
    let mut primary = nest;
    for sub in &subs[1..last] {
        nest += sub.startend as i32;
        primary = primary.min(nest);
    }
    let way = match stems_up {
        all if all.iter().all(|&up| up) => 1,
        all if all.iter().any(|&up| up) => 0,
        _ => -1,
    };

    let mut starts: Vec<i32> = subs.iter().map(|s| (s.startend as i32).max(0)).collect();
    let mut ends: Vec<i32> = subs.iter().map(|s| (-(s.startend as i32)).max(0)).collect();
    starts[0] -= primary;
    ends[last] -= primary;

    // Each goes on the side of the stem of its last note, or of its first if it ends with the
    // set, which avoids corners.
    let (mut above, mut below) = (vec![0; subs.len()], vec![0; subs.len()]);
    for i in 0..subs.len() {
        for _ in 0..ends[i].max(0) {
            let start = (1..=i).rev().find(|&j| starts[j] != 0).unwrap_or(0);
            starts[start] -= 1;
            let up = stems_up[if i == last { start } else { i }];
            let side = if up { &mut below } else { &mut above };
            side[start..=i].iter_mut().for_each(|n| *n += 1);
        }
    }
    Stacking {
        primary,
        above,
        below,
        way,
    }
}

/// `BuildBeamDrawTable`. Nothing if the subobjects contradict each other.
fn segments(subs: &[ANoteBeam], stems_up: &[bool], s: &Stacking) -> Option<Vec<Segment>> {
    let mut direction = if s.way != 0 { s.way } else { -1 };
    let mut found: Vec<(Segment, bool)> = Vec::new();
    let segment = |start: usize, stop: usize, level: i32, go_left: bool| Segment {
        start,
        stop,
        start_level: level,
        stop_level: level,
        go_left,
    };
    for i in 0..s.primary {
        found.push((segment(0, 0, i * direction, false), false));
    }
    let (mut lowest, mut highest) = match direction > 0 {
        true => (0, s.primary - 1),
        false => (1 - s.primary, 0),
    };
    for (i, sub) in subs.iter().enumerate() {
        let startend = sub.startend as i32 - if i == 0 { s.primary } else { 0 };
        if startend > 0 {
            let before = |side: &[i32]| i.checked_sub(1).map_or(0, |j| side[j]);
            if s.above[i] > before(&s.above) {
                direction = -1;
            } else if s.below[i] > before(&s.below) {
                direction = 1;
            }
            for _ in 0..startend {
                let level = if direction > 0 {
                    highest += 1;
                    highest
                } else {
                    lowest -= 1;
                    lowest
                };
                found.push((segment(i, i, level, false), false));
            }
        }
        for n in 1..=sub.fracs as i32 {
            direction = if stems_up[i] { 1 } else { -1 };
            let level = if stems_up[i] { highest + n } else { lowest - n };
            found.push((segment(i, i, level, sub.frac_go_left != 0), true));
        }
        for _ in 0..-startend {
            let (open, done) = found.iter_mut().rev().find(|(_, done)| !done)?;
            match open.start_level >= 0 {
                true => highest -= 1,
                false => lowest += 1,
            }
            (open.stop, *done) = (i, true);
        }
    }

    // From the top primary beam to the ends of the stems
    let offset = |i: usize| match stems_up[i] {
        true => s.above[i],
        false => -s.below[i],
    };
    let done = found.into_iter().filter(|(_, done)| *done);
    let done = done.map(|(s, _)| Segment {
        start_level: s.start_level + offset(s.start),
        stop_level: s.stop_level + offset(s.stop),
        ..s
    });
    Some(done.collect())
}

/// `FlagLeading`: from one beam to the next
pub(crate) fn flag_leading(space: Ddist) -> Ddist {
    3 * space * 4 / 16
}

/// Where a beam meets a stem
struct StemEnd {
    x: f32,
    y: f32,
    up: bool,
}

/// `DrawBEAMSET` and `DrawGRBEAMSET`
pub(crate) fn is_feathered(set: &BeamSet) -> bool {
    matches!(set.feather, FEATHER_LEFT | FEATHER_RIGHT)
}

pub fn draw_beamset(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    let ObjData::BeamSet(set) = &obj.data else {
        return;
    };
    let subs = score.notebeams.get(&obj.header.first_sub_obj);
    let subs = subs.map_or(&[][..], |s| s);
    let staffn = set.ext_header.staffn;
    let (Some(staff), true) = (ctx.get(staffn), subs.len() > 1) else {
        return;
    };
    // N105 files don't always say that a beam is one of grace notes.
    let is_grace =
        |link: Link| matches!(score.get(link).map(|o| &o.data), Some(ObjData::GrSync(_)));
    let grace = set.grace != 0 || is_grace(subs[0].bp_sync);

    // Stems on the lower staff of a cross-staff beam: `Staff2TopStaff`
    let other = ctx.get(staffn + 1).filter(|_| set.cross_staff != 0);
    let down = other.map_or(0, |c| c.staff_top - staff.staff_top);

    let tab = super::draw_tab::Stems::of(score, ctx, staffn, set.voice);
    let lnspace = match tab {
        Some(stems) => stems.space,
        None => lnspace_for_staff(staff.staff_height, staff.staff_lines),
    };
    let size = if grace { 0.7 } else { 1.0 };
    let head_width = 1.125 * lnspace * size;
    let stem_end = |sync: Link| {
        let key = &score.get(sync)?.header.first_sub_obj;
        let notes = if grace {
            score.grnotes.get(key)?
        } else {
            score.notes.get(key)?
        };
        let of_voice = |n: &&ANote| n.voice == set.voice;
        let stemmed = notes.iter().find(|n| of_voice(n) && n.ystem != n.yd);
        let n = stemmed.or_else(|| notes.iter().find(of_voice))?;
        let up = n.ystem < n.yd;
        let down = if n.header.staffn == staffn { 0 } else { down };
        let x = ddist_to_render(staff.staff_left)
            + (score.sys_rel_xd(sync) + n.xd as i32) as f32 / 16.0;
        if let Some(stems) = tab {
            return Some(StemEnd {
                x: x + head_width / 2.0,
                y: stems.far,
                up: stems.above,
            });
        }
        // `SMALLSIZE`
        let head_width = head_width * if n.small { 0.75 } else { 1.0 };
        Some(StemEnd {
            x: x + if up { head_width } else { 0.0 },
            y: d2r_sum(staff.staff_top, n.ystem + down),
            up,
        })
    };
    let ends: Option<Vec<StemEnd>> = subs.iter().map(|s| stem_end(s.bp_sync)).collect();
    let Some(ends) = ends else { return };

    let stems_up: Vec<bool> = ends.iter().map(|e| e.up).collect();
    let stacking = analyze(subs, &stems_up);
    let Some(all) = segments(subs, &stems_up, &stacking) else {
        return;
    };
    let mut thick = lnspace * 0.5 * size;
    if set.thin != 0 {
        thick /= 2.0;
    }
    let leading = lnspace * 0.75;
    // Stems of a center beam overlap: `ExtendStems` made those that go up longer.
    let one_way = stacking.way != 0;
    let extension = match one_way {
        true => 0.0,
        false => thick + (stacking.primary - 1) as f32 * leading,
    };
    let (from, to) = (ends[0].x, ends[ends.len() - 1].x);
    // How far apart the beams are there, as a part of the usual: those of a feathered beam come
    // from one point, or go to one. Between stems that go both ways, there is no point for that.
    let spread = |end: &StemEnd| {
        if !is_feathered(set) || !one_way || to <= from {
            return 1.0;
        }
        let mut done = (end.x - from) / (to - from);
        if set.cross_system != 0 {
            // Each system has half of it.
            done = (done + if set.first_system != 0 { 0.0 } else { 1.0 }) / 2.0;
        }
        match set.feather {
            FEATHER_LEFT => done,
            _ => 1.0 - done,
        }
    };
    let y_of = |end: &StemEnd, level: i32| {
        let extension = if end.up { extension } else { 0.0 };
        end.y + extension + leading * level as f32 * spread(end)
    };
    let mut draw = |x0: f32, y0: f32, x1: f32, y1: f32, start_up: bool, stop_up: bool| {
        // Beams hang from stems that go up, and sit on others.
        let above = if stop_up && one_way { 0.0 } else { thick };
        renderer.beam(x0, y0 - above, x1, y1 - above, thick, start_up, stop_up);
    };

    let last = subs.len() - 1;
    let mut slope = 0.0;
    for s in all.iter().filter(|s| s.start != s.stop) {
        let (start, stop) = (&ends[s.start], &ends[s.stop]);
        let (mut x0, mut x1) = (start.x, stop.x);
        let is_primary = (s.start, s.stop) == (0, last);
        if set.cross_system != 0 && is_primary {
            let more = CROSS_SYSTEM_EXTENSION * lnspace / 4.0;
            match set.first_system != 0 {
                true => x1 += more,
                false => x0 -= more,
            }
        }
        let (y0, y1) = (y_of(start, s.start_level), y_of(stop, s.stop_level));
        if is_primary && x1 != x0 {
            slope = (y1 - y0) / (x1 - x0);
        }
        draw(x0, y0, x1, y1, start.up, stop.up);
    }
    for s in all.iter().filter(|s| s.start == s.stop) {
        let end = &ends[s.start];
        let y = y_of(end, s.start_level);
        // `FracBeamWidth`
        let length = if s.go_left { -lnspace } else { lnspace };
        draw(end.x, y, end.x + length, y + length * slope, end.up, end.up);
    }
    if set.feather == STEMLETS && one_way && tab.is_none() {
        // Rests within the beam aren't always members of it.
        let (first, last) = (subs[0].bp_sync, subs[last].bp_sync);
        let all = std::iter::successors(score.get(first), |o| score.get(o.header.right));
        let inside =
            all.take_while(|o| o.header.left != last && !matches!(o.data, ObjData::Tail(_)));
        let inside = inside.filter(|o| matches!(o.data, ObjData::Sync(_)));
        for sync in inside {
            let notes = score.notes.get(&sync.header.first_sub_obj);
            let rest = |n: &&ANote| n.voice == set.voice && n.rest;
            let Some(rest) = notes.and_then(|n| n.iter().find(rest)) else {
                continue;
            };
            let x = ddist_to_render(staff.staff_left)
                + (score.sys_rel_xd(sync.index) + rest.xd as i32) as f32 / 16.0
                + head_width / 2.0;
            let y = ends[0].y + slope * (x - from);
            // `REST_STEMLET_LEN`: it reaches past the beams, but not to the rest.
            let length = (2 * nflags(rest.header.sub_type) + 3) as f32 * lnspace / 4.0;
            let down = if rest.header.staffn == staffn {
                0
            } else {
                down
            };
            let clear = if stacking.way > 0 { 0.9 } else { 1.15 } * lnspace;
            let to_rest = (d2r_sum(staff.staff_top, rest.yd + down) - y).abs() - clear;
            let length = length.min(to_rest);
            let beams = thick + (nflags(rest.header.sub_type) - 1).max(0) as f32 * leading;
            if length > beams {
                let to = y + if stacking.way > 0 { length } else { -length };
                renderer.line(x, y, x, to, 0.08 * lnspace);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subs(of: &[(i8, u8)]) -> Vec<ANoteBeam> {
        let sub = |&(startend, fracs): &(i8, u8)| ANoteBeam {
            next: 0,
            bp_sync: 0,
            startend,
            fracs,
            frac_go_left: 1,
            filler: 0,
        };
        of.iter().map(sub).collect()
    }

    fn table(of: &[(i8, u8)], stems_up: &[bool]) -> Vec<(usize, usize, i32, i32)> {
        let subs = subs(of);
        let stacking = analyze(&subs, stems_up);
        let all = segments(&subs, stems_up, &stacking).unwrap();
        let all = all.iter();
        all.map(|s| (s.start, s.stop, s.start_level, s.stop_level))
            .collect()
    }

    #[test]
    fn beams_of_one_direction() {
        // An eighth and two sixteenths, stems up, then down
        let notes = [(1, 0), (1, 0), (-2, 0)];
        let up = table(&notes, &[true; 3]);
        assert_eq!(up, [(0, 2, 0, 0), (1, 2, 1, 1)]);
        let down = table(&notes, &[false; 3]);
        assert_eq!(down, [(0, 2, 0, 0), (1, 2, -1, -1)]);
        // A dotted eighth and a sixteenth: a fractional beam
        let dotted = table(&[(1, 0), (-1, 1)], &[true; 2]);
        assert_eq!(dotted, [(0, 1, 0, 0), (1, 1, 1, 1)]);
        // Four sixteenths, the secondary beam broken in the middle
        let broken = table(&[(2, 0), (-1, 0), (1, 0), (-2, 0)], &[true; 4]);
        assert_eq!(broken, [(0, 3, 0, 0), (0, 1, 1, 1), (2, 3, 1, 1)]);
    }

    #[test]
    fn beams_between_stems_of_both_directions() {
        let s = analyze(&subs(&[(1, 0), (1, 0), (-2, 0)]), &[false, true, true]);
        assert_eq!((s.primary, s.way), (1, 0));
        assert_eq!((s.above, s.below), (vec![0; 3], vec![0, 1, 1]));
        // The secondary beam is below the primary one, on the side that stems that go up have
        // their notes.
        let all = table(&[(1, 0), (1, 0), (-2, 0)], &[false, true, true]);
        assert_eq!(all, [(0, 2, 0, 0), (1, 2, 1, 1)]);
    }
}
