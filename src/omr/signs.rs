//! Clefs, key and time signatures, and what belongs to notes: accidentals, slurs, dynamics and so on.

use super::layout::{System, View};
use super::net::{Area, Found, Symbol};
use super::notes::{is_head, step_at, Event};
use super::staves::SPACE;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clef {
    pub sign: char,
    /// The line that it is on, from 1 at the bottom
    pub line: i32,
    pub octave: i32,
}

impl Clef {
    pub const TREBLE: Self = Self {
        sign: 'G',
        line: 2,
        octave: 0,
    };

    /// The note on the middle line, in steps from C0
    pub fn middle(&self) -> i32 {
        let step = (self.line - 3) * 2;
        let note = match self.sign {
            'F' => 24,
            'C' => 28,
            'P' => return 34,
            _ => 32,
        };
        note - step + 7 * self.octave
    }
}

/// Something at a place on a staff of a system
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct At<T> {
    pub staff: usize,
    pub x: f32,
    pub is: T,
}

pub fn clefs(system: &System, symbols: &[(Found, usize)]) -> Vec<At<Clef>> {
    let clefs = symbols.iter().filter_map(|(f, staff)| {
        let step = step_at(&system.staves[*staff], f.x, f.y);
        // Nearly all are at the start. Another one should be clear to see.
        let starts = f.x < system.staves[*staff].left() + 5.0 * SPACE;
        let most = if f.what == Symbol::ClefPerc { 1 } else { 5 };
        if step.abs() > most || !starts && f.sure < 0.6 {
            return None;
        }
        let (sign, line) = match f.what {
            Symbol::ClefG => ('G', if step <= -4 { 1 } else { 2 }),
            Symbol::ClefF => ('F', if step <= 0 { 3 } else { 4 }),
            // On any line
            Symbol::ClefC => ('C', ((step as f32 / 2.0).round() as i32 + 3).clamp(1, 5)),
            Symbol::ClefPerc => ('P', 2),
            _ => return None,
        };
        let eight = symbols.iter().find(|(e, s)| {
            let (dx, dy) = ((e.x - f.x).abs(), (e.y - f.y).abs());
            e.what == Symbol::Clef8 && s == staff && dx < 1.6 * SPACE && dy < 7.0 * SPACE
        });
        let octave = eight.map_or(0, |(e, _)| if e.y > f.y { -1 } else { 1 });
        Some(At {
            staff: *staff,
            x: f.x,
            is: Clef { sign, line, octave },
        })
    });
    clefs.collect()
}

/// In the order that sharps come in, by steps from C. Flats come the other way round.
const SHARPS: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];

/// The key signature that these accidentals would be: how many sharps, or flats if less than 0, and how
/// well that fits
fn key_of(all: &[(Symbol, i32)]) -> Option<(i32, f32)> {
    let count = |s: Symbol| all.iter().filter(|a| a.0 == s).count();
    let (sharps, flats, naturals) = (
        count(Symbol::Sharp),
        count(Symbol::Flat),
        count(Symbol::Natural),
    );
    if sharps + flats == 0 {
        return (naturals > 0).then_some((0, naturals as f32));
    }
    let (what, way) = if sharps >= flats {
        (Symbol::Sharp, 1)
    } else {
        (Symbol::Flat, -1)
    };
    let letters: Vec<i32> = all.iter().filter(|a| a.0 == what).map(|a| a.1).collect();
    let order = |i: usize| if way > 0 { SHARPS[i] } else { SHARPS[6 - i] };
    // Those that are right, without what has to be changed for the rest
    let fit = |n: usize| {
        let mut row: Vec<f32> = (0..=letters.len()).map(|j| -(j as f32)).collect();
        for i in 0..n {
            let mut next = vec![row[0] - 0.9];
            for (j, letter) in letters.iter().enumerate() {
                let same = row[j] + if *letter == order(i) { 1.0 } else { -1.0 };
                next.push(same.max(row[j + 1] - 0.9).max(next[j] - 1.0));
            }
            row = next;
        }
        row[letters.len()]
    };
    let best = (1..=7).max_by(|a, b| fit(*a).total_cmp(&fit(*b)))?;
    Some((best as i32 * way, fit(best)))
}

fn is_accidental(s: Symbol) -> bool {
    use Symbol::*;
    matches!(s, Sharp | Flat | Natural | DoubleSharp | DoubleFlat)
}

/// The head that an accidental is for: the next one at the same height
fn head_of(system: &System, symbols: &[(Found, usize)], a: &(Found, usize)) -> Option<usize> {
    let step = |f: &Found| (system.staves[a.1].y_at(f.x) - f.y) / (system.staves[a.1].space / 2.0);
    let all = symbols.iter().enumerate().filter(|(_, (f, staff))| {
        let wide = if a.0.what == Symbol::DoubleFlat {
            42.0
        } else {
            38.0
        };
        let dx = f.x - a.0.x;
        is_head(f.what)
            && *staff == a.1
            && dx > 5.0
            && dx < wide
            && (step(f) - step(&a.0)).abs() < 0.85
    });
    all.min_by(|(_, (a, _)), (_, (b, _))| a.x.total_cmp(&b.x))
        .map(|(i, _)| i)
}

/// Key signatures, and the accidentals of notes: which symbol each is for
pub fn accidentals(
    system: &System,
    symbols: &[(Found, usize)],
    clefs: &[At<Clef>],
    starting: &[Clef],
) -> (Vec<At<i32>>, Vec<(usize, Symbol)>) {
    let mut keys = Vec::new();
    let mut of_notes = Vec::new();
    for staff in 0..system.staves.len() {
        let all: Vec<&(Found, usize)> = symbols
            .iter()
            .filter(|(f, s)| *s == staff && is_accidental(f.what))
            .collect();
        // Runs of them, not far from each other
        let mut runs: Vec<Vec<&(Found, usize)>> = Vec::new();
        for a in &all {
            let on_staff = step_at(&system.staves[staff], a.0.x, a.0.y).abs() <= 6;
            let between = |from: f32| {
                symbols
                    .iter()
                    .any(|(f, s)| *s == staff && is_head(f.what) && f.x > from && f.x < a.0.x)
            };
            let with = runs.last().is_some_and(|r| {
                let last = r[r.len() - 1].0.x;
                a.0.x - last < 2.6 * SPACE && a.0.x - last > 0.3 * SPACE && !between(last)
            });
            match runs.last_mut().filter(|_| with && on_staff) {
                Some(run) => run.push(a),
                None => runs.push(vec![a]),
            }
        }
        for run in runs {
            let first = run[0].0.x;
            // A key signature is after a clef or a barline, or at the start.
            let clef = clefs.iter().rfind(|c| c.staff == staff && c.x < first);
            let after_clef = clef.is_some_and(|c| first - c.x < 4.2 * SPACE);
            let bars = system.bars.iter().filter(|b| b.right < first);
            let after_bar = bars.last().is_some_and(|b| first - b.right < 3.0 * SPACE);
            let clef = clef.map_or(starting[staff], |c| c.is);
            let letter = |f: &Found| {
                let step = step_at(&system.staves[staff], f.x, f.y);
                (clef.middle() + step).rem_euclid(7)
            };
            let signature = (1..=run.len()).rev().find(|n| {
                if !(after_clef || after_bar) {
                    return false;
                }
                let some: Vec<(Symbol, i32)> =
                    run[..*n].iter().map(|a| (a.0.what, letter(&a.0))).collect();
                let Some((_, fit)) = key_of(&some) else {
                    return false;
                };
                // The last one isn't right before a note of its own.
                let last = run[n - 1];
                let head = head_of(system, symbols, last).map(|i| symbols[i].0.x - last.0.x);
                let near = head.is_some_and(|dx| dx < 1.75 * SPACE);
                let any = symbols
                    .iter()
                    .filter(|(f, s)| *s == staff && is_head(f.what) && f.x > last.0.x + 4.0);
                let any = any.map(|(f, _)| f.x - last.0.x).fold(f32::MAX, f32::min);
                // Naturals before notes look just like those that end a signature.
                let naturals = run[..*n].iter().all(|a| a.0.what == Symbol::Natural);
                fit > 0.55 * *n as f32
                    && !(naturals && head.is_some())
                    && !(near && (*n == 1 || fit < *n as f32 - 0.1))
                    && any > 1.3 * SPACE
            });
            let n = signature.unwrap_or(0);
            if n > 0 {
                let some: Vec<(Symbol, i32)> =
                    run[..n].iter().map(|a| (a.0.what, letter(&a.0))).collect();
                if let Some((key, _)) = key_of(&some) {
                    keys.push(At {
                        staff,
                        x: first,
                        is: key,
                    });
                }
            }
            for a in &run[n..] {
                of_notes.extend(head_of(system, symbols, a).map(|i| (i, a.0.what)));
            }
        }
    }
    (keys, of_notes)
}

/// Time signatures, as numbers, on any staff
pub fn times(system: &System, symbols: &[(Found, usize)]) -> Vec<At<(i32, i32)>> {
    let digit = |s: Symbol| {
        let n = s as i32 - Symbol::D0 as i32;
        (0..10).contains(&n).then_some(n)
    };
    let mut found: Vec<At<(i32, i32)>> = Vec::new();
    for staff in 0..system.staves.len() {
        let mut groups: Vec<Vec<(f32, i32, i32)>> = Vec::new();
        for (f, s) in symbols {
            if *s != staff {
                continue;
            }
            let step = step_at(&system.staves[staff], f.x, f.y);
            match f.what {
                Symbol::Common | Symbol::Cut if step.abs() < 2 => found.push(At {
                    staff,
                    x: f.x,
                    is: if f.what == Symbol::Cut {
                        (2, 2)
                    } else {
                        (4, 4)
                    },
                }),
                _ => {}
            }
            let Some(n) = digit(f.what) else { continue };
            if !(1..=3).contains(&step.abs()) {
                continue;
            }
            match groups
                .last_mut()
                .filter(|g| f.x - g[g.len() - 1].0 < 2.0 * SPACE)
            {
                Some(g) => g.push((f.x, step.signum(), n)),
                None => groups.push(vec![(f.x, step.signum(), n)]),
            }
        }
        for g in groups {
            let number = |side: i32| {
                let all = g.iter().filter(|d| d.1 == side);
                all.fold(0, |sum, d| sum * 10 + d.2)
            };
            let (beats, kind) = (number(1), number(-1));
            if (1..=32).contains(&beats) && [1, 2, 4, 8, 16, 32].contains(&kind) {
                found.push(At {
                    staff,
                    x: g[0].0,
                    is: (beats, kind),
                });
            }
        }
    }
    found.sort_by(|a, b| a.x.total_cmp(&b.x));
    // All staves have the same. What most say is right.
    let mut together: Vec<Vec<At<(i32, i32)>>> = Vec::new();
    for t in found {
        match together.last_mut().filter(|g| t.x - g[0].x < 2.5 * SPACE) {
            Some(g) => g.push(t),
            None => together.push(vec![t]),
        }
    }
    let most = together.into_iter().filter_map(|g| {
        let count = |t: &At<(i32, i32)>| g.iter().filter(|o| o.is == t.is).count();
        // One of many staves isn't enough.
        let best = *g.iter().max_by_key(|t| count(t))?;
        (count(&best) * 3 >= system.staves.len()).then_some(best)
    });
    most.collect()
}

/// A slur or tie, or one of them that goes on from or to another system
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub above: bool,
}

/// What belongs together of an area: its bounds and the ends at its left and right, in pixels of the page
fn pieces(view: &View, area: Area, (top, bottom): (f32, f32)) -> Vec<Vec<(i32, i32)>> {
    let (map, width, height) = view.seen.map();
    let (top, bottom) = (
        (top / 2.0).max(0.0) as usize,
        ((bottom / 2.0) as usize).min(height),
    );
    let mut done = vec![false; map.len()];
    let mut found = Vec::new();
    for y in top..bottom {
        for x in 0..width {
            if map[y * width + x] != area || done[y * width + x] {
                continue;
            }
            let mut piece = Vec::new();
            let mut open = vec![(x as i32, y as i32)];
            done[y * width + x] = true;
            while let Some((x, y)) = open.pop() {
                piece.push((x, y));
                for dy in -1..=1 {
                    for dx in -2..=2 {
                        let (nx, ny) = (x + dx, y + dy);
                        let inside = nx >= 0
                            && ny >= top as i32
                            && (nx as usize) < width
                            && (ny as usize) < bottom;
                        if !inside {
                            continue;
                        }
                        let i = ny as usize * width + nx as usize;
                        if map[i] == area && !done[i] {
                            done[i] = true;
                            open.push((nx, ny));
                        }
                    }
                }
            }
            if piece.len() > 4 {
                found.push(piece);
            }
        }
    }
    found
}

/// The place at the left or right end of a piece
fn end_of(piece: &[(i32, i32)], right: bool) -> (f32, f32) {
    let xs = piece.iter().map(|p| p.0);
    let x = if right { xs.max() } else { xs.min() }.unwrap_or(0);
    let near: Vec<i32> = piece
        .iter()
        .filter(|p| (p.0 - x).abs() <= 1)
        .map(|p| p.1)
        .collect();
    let y = near.iter().sum::<i32>() as f32 / near.len().max(1) as f32;
    (x as f32 * 2.0, y * 2.0)
}

pub fn curves(view: &View, bounds: (f32, f32)) -> Vec<Curve> {
    let mut all = pieces(view, Area::Slur, bounds);
    // Staff lines, stems and notes can cut them.
    loop {
        let mut joined = None;
        'search: for i in 0..all.len() {
            let (ax, ay) = end_of(&all[i], true);
            for (j, other) in all.iter().enumerate() {
                let (bx, by) = end_of(other, false);
                if i != j
                    && bx - ax > -6.0
                    && bx - ax < 1.8 * SPACE
                    && (by - ay).abs() < 0.3 * SPACE + 0.4 * (bx - ax).max(0.0)
                {
                    joined = Some((i, j));
                    break 'search;
                }
            }
        }
        let Some((i, j)) = joined else { break };
        let other = std::mem::take(&mut all[j]);
        all[i].extend(other);
        all.remove(j);
    }
    let long = all.iter().filter_map(|p| {
        let (from, to) = (end_of(p, false), end_of(p, true));
        if to.0 - from.0 < 0.9 * SPACE {
            return None;
        }
        let middle = (from.0 + to.0) / 4.0;
        let near: Vec<i32> = p
            .iter()
            .filter(|q| (q.0 as f32 - middle).abs() < 3.0)
            .map(|q| q.1)
            .collect();
        let y = near.iter().sum::<i32>() as f32 * 2.0 / near.len().max(1) as f32;
        let above = near.is_empty() || y < (from.1 + to.1) / 2.0;
        Some(Curve { from, to, above })
    });
    long.collect()
}

/// A hairpin: from where to where, how high, and whether it gets louder
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hairpin {
    pub from: f32,
    pub to: f32,
    pub y: f32,
    pub louder: bool,
}

pub fn hairpins(view: &View, bounds: (f32, f32)) -> Vec<Hairpin> {
    let all = pieces(view, Area::Hairpin, bounds);
    let spread = |p: &[(i32, i32)], from: i32, to: i32| {
        let ys = p.iter().filter(|q| q.0 >= from && q.0 <= to).map(|q| q.1);
        ys.clone().max().unwrap_or(0) - ys.min().unwrap_or(0)
    };
    let found = all.iter().filter_map(|p| {
        let (left, right) = (p.iter().map(|q| q.0).min()?, p.iter().map(|q| q.0).max()?);
        if (right - left) as f32 * 2.0 < 1.5 * SPACE {
            return None;
        }
        let part = ((right - left) / 6).max(1);
        let (a, b) = (spread(p, left, left + part), spread(p, right - part, right));
        let y = p.iter().map(|q| q.1).sum::<i32>() as f32 * 2.0 / p.len() as f32;
        ((a - b).abs() >= 2).then_some(Hairpin {
            from: left as f32 * 2.0,
            to: right as f32 * 2.0,
            y,
            louder: b > a,
        })
    });
    found.collect()
}

/// Dynamics, from their letters
pub fn dynamics(symbols: &[(Found, usize)]) -> Vec<(At<&'static str>, f32)> {
    const ALL: [&str; 20] = [
        "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "sf", "sfz", "fz", "fp",
        "sfp", "rf", "rfz", "sffz", "sfpp", "pf",
    ];
    let letter = |s: Symbol| match s {
        Symbol::DynP => Some('p'),
        Symbol::DynM => Some('m'),
        Symbol::DynF => Some('f'),
        Symbol::DynS => Some('s'),
        Symbol::DynZ => Some('z'),
        _ => None,
    };
    let mut words: Vec<(f32, f32, f32, usize, String)> = Vec::new();
    for (f, staff) in symbols {
        let Some(c) = letter(f.what) else { continue };
        let word = words
            .iter_mut()
            .find(|w| (f.y - w.2).abs() < 0.8 * SPACE && f.x - w.1 < 2.2 * SPACE && f.x > w.1);
        match word {
            Some(w) => {
                w.1 = f.x;
                w.4.push(c);
            }
            None => words.push((f.x, f.x, f.y, *staff, c.to_string())),
        }
    }
    let known = words.into_iter().filter_map(|(x, _, y, staff, word)| {
        let is = ALL.into_iter().find(|a| *a == word)?;
        Some((At { staff, x, is }, y))
    });
    known.collect()
}

/// The chord of a staff that a sign over or under it is for
pub fn chord_at(events: &[Event], staff: usize, x: f32, y: f32) -> Option<usize> {
    let off = |e: &Event| {
        let ys = e.heads.iter().map(|h| h.y).chain([e.y]);
        let dy = ys.map(|h| (h - y).abs()).fold(f32::MAX, f32::min);
        (e.x - x).abs() * 2.0 + dy
    };
    let all = events.iter().enumerate();
    let all = all.filter(|(_, e)| {
        e.staff == staff && !e.is_rest() && !e.grace && (e.x - x).abs() < 1.1 * SPACE
    });
    all.min_by(|a, b| off(a.1).total_cmp(&off(b.1)))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        use Symbol::{Flat, Natural, Sharp};
        // C is 0
        assert_eq!(key_of(&[(Sharp, 3), (Sharp, 0)]).unwrap().0, 2);
        assert_eq!(key_of(&[(Flat, 6), (Flat, 2), (Flat, 5)]).unwrap().0, -3);
        assert_eq!(key_of(&[(Natural, 6), (Natural, 2)]).unwrap().0, 0);
        // One that is a step off
        assert_eq!(
            key_of(&[(Flat, 6), (Flat, 2), (Flat, 4), (Flat, 1)])
                .unwrap()
                .0,
            -4
        );
        // A sharp that belongs to a note
        assert!(key_of(&[(Sharp, 5)]).unwrap().1 < 0.55);
    }

    #[test]
    fn middle_lines() {
        let clef = |sign, line, octave| Clef { sign, line, octave }.middle();
        // B4, D3, C4 and A3
        assert_eq!(Clef::TREBLE.middle(), 34);
        assert_eq!(clef('F', 4, 0), 22);
        assert_eq!(clef('C', 3, 0), 28);
        assert_eq!(clef('C', 4, 0), 26);
        assert_eq!(clef('G', 2, -1), 27);
    }
}
