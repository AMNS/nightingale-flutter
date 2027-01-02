//! Which staves are played together, and where measures begin.

use super::net::{Area, Found, Seen, Symbol};
use super::page::Ink;
use super::staves::{Staff, SPACE};
use crate::defs::{BAR_DOUBLE, BAR_FINALDBL, BAR_RPT_L, BAR_RPT_LR, BAR_RPT_R, BAR_SINGLE};

/// A page and what has been seen on it
pub struct View<'a> {
    pub ink: &'a Ink,
    pub seen: &'a Seen,
}

impl View<'_> {
    /// Whether a thin upright line goes through here, also between two pixels
    pub fn is_upright(&self, x: f32, y: f32) -> bool {
        let (x, y) = (x.round() as i32, y.round() as i32);
        self.ink.get(x - 1, y) + self.ink.get(x, y) + self.ink.get(x + 1, y) > 0.4
    }

    /// Whether any place beside this is of some kind
    pub fn is_near(&self, area: Area, x: f32, y: f32) -> bool {
        let around = [(0.0, 0.0), (-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)];
        around
            .iter()
            .any(|(dx, dy)| self.seen.area(x + dx, y + dy) == area)
    }

    /// How much of an upright line there is between two heights, and how much of that is of some kind
    pub fn upright(&self, x: f32, from: f32, to: f32, area: Area) -> (f32, f32) {
        let (mut all, mut black, mut ours) = (0, 0, 0);
        let mut y = from;
        while y <= to {
            all += 1;
            if self.is_upright(x, y) {
                black += 1;
                ours += self.is_near(area, x, y) as i32;
            }
            y += 1.0;
        }
        (
            black as f32 / all.max(1) as f32,
            ours as f32 / black.max(1) as f32,
        )
    }
}

/// A barline over all staves of a system
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Barline {
    pub x: f32,
    /// Its left and right edges, with the dots of a repeat sign
    pub left: f32,
    pub right: f32,
    /// `BAR_SINGLE` and so on
    pub kind: u8,
}

#[derive(Debug, Clone, Default)]
pub struct System {
    pub staves: Vec<Staff>,
    /// For each staff but the last, whether barlines go on to the next
    pub joined: Vec<bool>,
    /// The same for whether a brace has both
    pub braced: Vec<bool>,
    pub bars: Vec<Barline>,
    /// From where to where on the page things are its own, and not of the system above or below
    pub top: f32,
    pub bottom: f32,
}

impl System {
    /// Where its first and last lines are, about
    fn edges(&self) -> (f32, f32) {
        let middle = |s: &Staff| s.y_at((s.left() + s.right()) / 2.0);
        let (first, last) = (&self.staves[0], &self.staves[self.staves.len() - 1]);
        (
            middle(first) - 2.0 * first.space,
            middle(last) + 2.0 * last.space,
        )
    }

    pub fn has(&self, y: f32) -> bool {
        y >= self.top && y < self.bottom
    }
}

pub fn systems(view: &View, staves: Vec<Staff>) -> Vec<System> {
    let mut all: Vec<System> = Vec::new();
    for staff in staves {
        let with = all.last().and_then(|s| s.staves.last());
        let with = with.is_some_and(|above| begin_together(view, above, &staff));
        match all.last_mut().filter(|_| with) {
            Some(system) => system.staves.push(staff),
            None => all.push(System {
                staves: vec![staff],
                ..Default::default()
            }),
        }
    }
    let edges: Vec<(f32, f32)> = all.iter().map(System::edges).collect();
    for (i, system) in all.iter_mut().enumerate() {
        let (top, bottom) = edges[i];
        let above = i.checked_sub(1).map(|i| (edges[i].1 + top) / 2.0);
        let below = edges.get(i + 1).map(|e| (e.0 + bottom) / 2.0);
        // Nothing is farther away than this.
        system.top = above.unwrap_or(0.0).max(top - 10.0 * SPACE);
        system.bottom = below.unwrap_or(f32::MAX).min(bottom + 10.0 * SPACE);
        system.bars = barlines(view, system);
        for pair in system.staves.windows(2) {
            let (top, bottom) = gap(&pair[0], &pair[1]);
            let through = system.bars.iter().filter(|b| {
                let (black, _) = view.upright(b.x, top(b.x), bottom(b.x), Area::Barline);
                black > 0.85
            });
            system.joined.push(through.count() * 2 > system.bars.len());
            system.braced.push(is_braced(view, &pair[0], &pair[1]));
        }
    }
    all
}

/// Where the space between two staves begins and ends
fn gap<'a>(
    above: &'a Staff,
    below: &'a Staff,
) -> (impl Fn(f32) -> f32 + 'a, impl Fn(f32) -> f32 + 'a) {
    (
        |x| above.y_at(x) + 2.0 * above.space + 1.0,
        |x| below.y_at(x) - 2.0 * below.space - 1.0,
    )
}

/// Whether a line at the left goes from one staff to the other
fn begin_together(view: &View, above: &Staff, below: &Staff) -> bool {
    if (above.left() - below.left()).abs() > 4.0 * SPACE {
        return false;
    }
    let (top, bottom) = gap(above, below);
    let left = above.left().min(below.left());
    (-12..=12).any(|d| {
        let x = left + d as f32;
        view.upright(x, top(x), bottom(x), Area::Barline).0 > 0.93
    })
}

/// A brace swings out between its staves, and a bracket is straight.
fn is_braced(view: &View, above: &Staff, below: &Staff) -> bool {
    let left = above.left().min(below.left());
    let (top, bottom) = (above.y_at(left) - SPACE, below.y_at(left) + SPACE);
    let mut edges = Vec::new();
    let mut y = top;
    while y < bottom {
        // The middle of what is left of the line at the start
        let is_black = |x: &i32| view.ink.get(*x, y as i32) > 0.3;
        let (from, to) = ((left - 3.5 * SPACE) as i32, (left - 2.0) as i32);
        if let Some(start) = (from..to).find(is_black) {
            let end = (start..to).find(|x| !is_black(x)).unwrap_or(to);
            edges.push((start + end) as f32 / 2.0);
        }
        y += 2.0;
    }
    if (edges.len() as f32) < (bottom - top) / 2.0 * 0.7 {
        return false;
    }
    let of = |part: std::ops::Range<usize>| {
        let n = part.len().max(1) as f32;
        edges[part].iter().sum::<f32>() / n
    };
    let n = edges.len();
    // Its point is in the middle.
    let middle = of(n * 9 / 20..n * 11 / 20 + 1);
    let sides = (of(n / 5..n * 2 / 5) + of(n * 3 / 5..n * 4 / 5)) / 2.0;
    sides - middle > 0.15 * SPACE
}

fn barlines(view: &View, system: &System) -> Vec<Barline> {
    let left = system
        .staves
        .iter()
        .map(|s| s.left())
        .fold(f32::MAX, f32::min);
    let right = system.staves.iter().map(|s| s.right()).fold(0.0, f32::max);
    // Where there is one on most staves
    let mut columns: Vec<f32> = Vec::new();
    let mut x = left + 1.5 * SPACE;
    while x <= right + 2.0 {
        let n = system.staves.len() as f32;
        let (mut covered, mut ours) = (0.0, 0.0);
        for s in &system.staves {
            let y = s.y_at(x);
            let (black, own) = view.upright(x, y - 2.0 * s.space, y + 2.0 * s.space, Area::Barline);
            covered += (black > 0.93) as i32 as f32;
            ours += own * (black > 0.93) as i32 as f32;
        }
        if covered >= 0.7 * n && ours >= 0.45 * covered {
            columns.push(x);
        }
        x += 1.0;
    }
    // Those beside each other are one, or the lines of one.
    let mut groups: Vec<Vec<f32>> = Vec::new();
    for x in columns {
        match groups
            .last_mut()
            .filter(|g| x - g[g.len() - 1] < 1.1 * SPACE)
        {
            Some(group) => group.push(x),
            None => groups.push(vec![x]),
        }
    }
    let dots = |from: f32, to: f32| {
        let is_it = |f: &&Found| {
            let on = system
                .staves
                .iter()
                .any(|s| (f.y - s.y_at(f.x)).abs() < 1.1 * s.space);
            matches!(f.what, Symbol::RepeatDot) && f.sure > 0.3 && f.x > from && f.x < to && on
        };
        view.seen.symbols.iter().filter(is_it).count() > system.staves.len().max(2) - 1
    };
    // The upright parts of a 4 are long enough too, but there is more beside them.
    let beside = |x: f32| {
        let mut black = 0.0;
        for s in &system.staves {
            let rows = [-1.5f32, -0.5, 0.5, 1.5]
                .iter()
                .flat_map(|k| (-2..=2).map(move |d| k * s.space + d as f32));
            black += rows
                .map(|y| view.ink.get(x as i32, (s.y_at(x) + y) as i32))
                .sum::<f32>()
                / 20.0;
        }
        black / system.staves.len() as f32
    };
    let groups = groups.into_iter().filter(|g| {
        let (from, to) = (g[0], g[g.len() - 1]);
        // A repeat sign has dots there.
        let most = |dotted: bool| if dotted { 0.7 } else { 0.3 };
        let (left, right) = (dots(from - 1.6 * SPACE, from), dots(to, to + 1.6 * SPACE));
        beside(from - 3.0) < most(left) && beside(to + 3.0) < most(right)
    });
    let made = groups.map(|group| {
        // How wide each of its lines is
        let mut lines: Vec<(f32, f32)> = Vec::new();
        for x in group {
            match lines.last_mut().filter(|l| x - l.1 < 1.5) {
                Some(line) => line.1 = x,
                None => lines.push((x, x)),
            }
        }
        let (from, to) = (lines[0].0, lines[lines.len() - 1].1);
        let (before, after) = (dots(from - 1.6 * SPACE, from), dots(to, to + 1.6 * SPACE));
        let is_thick = lines.iter().any(|l| l.1 - l.0 > 0.45 * SPACE);
        let kind = match (before, after) {
            (true, true) => BAR_RPT_LR,
            (true, false) => BAR_RPT_R,
            (false, true) => BAR_RPT_L,
            _ if is_thick => BAR_FINALDBL,
            _ if lines.len() > 1 => BAR_DOUBLE,
            _ => BAR_SINGLE,
        };
        Barline {
            x: (from + to) / 2.0,
            left: from - if before { 1.3 * SPACE } else { 0.0 },
            right: to + if after { 1.3 * SPACE } else { 0.0 },
            kind,
        }
    });
    made.collect()
}
