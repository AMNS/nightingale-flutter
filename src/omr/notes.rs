//! Notes, chords and rests, from noteheads, stems, flags, beams and dots.

use super::layout::{System, View};
use super::net::{Area, Found, Symbol};
use super::staves::{Staff, SPACE};

/// Ticks in a quarter note
pub const QUARTER: i32 = 480;

/// How far up or down something is on a staff: 0 is the middle line, and 1 the space above it.
pub fn step_at(staff: &Staff, x: f32, y: f32) -> i32 {
    ((staff.y_at(x) - y) / (staff.space / 2.0)).round() as i32
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    pub what: Symbol,
    pub x: f32,
    pub y: f32,
    pub step: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stem {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub up: bool,
}

impl Stem {
    /// The end that has no note
    pub fn tip(&self) -> f32 {
        if self.up {
            self.top
        } else {
            self.bottom
        }
    }
}

/// A note, a chord or a rest
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// The staff in its system
    pub staff: usize,
    pub x: f32,
    pub y: f32,
    /// None for a rest
    pub heads: Vec<Head>,
    pub stem: Option<Stem>,
    /// 1 for a whole note, 2 for a half note, 4, 8 and so on
    pub value: i32,
    pub dots: i32,
    pub grace: bool,
    /// How many beams it has on its left and its right
    pub beams: (i32, i32),
    /// Which notes are beamed together
    pub group: Option<usize>,
    /// Three in the time of two
    pub triplet: bool,
}

impl Event {
    pub fn is_rest(&self) -> bool {
        self.heads.is_empty()
    }

    /// How long it is as written, in ticks
    pub fn ticks(&self) -> i32 {
        let whole = 4 * QUARTER / self.value;
        let dots = (1..=self.dots).map(|d| whole >> d).sum::<i32>();
        whole + dots
    }
}

/// Of symbols on top of each other, the one that is most sure
pub fn clear_up(symbols: &[Found]) -> Vec<Found> {
    let mut all: Vec<Found> = symbols
        .iter()
        .filter(|f| f.sure > least(f.what))
        .copied()
        .collect();
    all.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    let mut kept: Vec<Found> = Vec::new();
    for f in all {
        let tiny = |s: Symbol| matches!(s, Symbol::Dot | Symbol::Staccato | Symbol::RepeatDot);
        let over = kept.iter().any(|k| {
            let (dx, dy) = ((k.x - f.x).abs(), (k.y - f.y).abs());
            let head = |s| is_head(s);
            let room = match () {
                _ if tiny(f.what) && tiny(k.what) => (0.35, 0.35),
                _ if tiny(f.what) != tiny(k.what) => (0.2, 0.2),
                // Heads a step apart can touch.
                _ if head(f.what) && head(k.what) => (0.6, 0.38),
                _ => (0.55, 0.55),
            };
            dx < room.0 * SPACE && dy < room.1 * SPACE
        });
        if !over {
            kept.push(f);
        }
    }
    kept.sort_by(|a, b| a.x.total_cmp(&b.x));
    kept
}

/// How sure it has to be
fn least(what: Symbol) -> f32 {
    match what {
        Symbol::Black | Symbol::Half | Symbol::Whole => 0.35,
        Symbol::Small | Symbol::X | Symbol::Breve => 0.45,
        _ => 0.35,
    }
}

pub fn is_head(s: Symbol) -> bool {
    use Symbol::*;
    matches!(s, Black | Half | Whole | Breve | X | Small)
}

/// Which staff of a system each symbol is for. Notes between two staves are on the one that their
/// ledger lines go to.
pub fn staff_of(view: &View, system: &System, f: &Found) -> Option<usize> {
    let off = |s: &Staff| ((f.y - s.y_at(f.x)).abs() - 2.0 * s.space).max(0.0);
    let inside = |s: &&Staff| f.x > s.left() - 2.0 * SPACE && f.x < s.right() + 2.0 * SPACE;
    let all = system.staves.iter().enumerate().filter(|(_, s)| inside(s));
    let nearest = all.min_by(|a, b| off(a.1).total_cmp(&off(b.1)))?;
    if !is_head(f.what) || off(nearest.1) < 0.9 * SPACE {
        return Some(nearest.0);
    }
    // Part of the ledger lines that there should be
    let ledgers = |s: &Staff| {
        let step = step_at(s, f.x, f.y);
        let (mut all, mut there) = (0, 0);
        let wide = match f.what {
            Symbol::Whole | Symbol::Breve => 9.5,
            Symbol::Small => 5.0,
            _ => 7.5,
        };
        let mut k = 6;
        while k <= step.abs() {
            let y = s.y_at(f.x) - (k * step.signum()) as f32 * s.space / 2.0;
            let black =
                |x: f32| (-1..=1).any(|d| view.ink.get(x as i32, y.round() as i32 + d) > 0.3);
            // Its ends are beside the head, if it goes through that.
            let wide = if k == step.abs() { wide } else { 4.0 };
            all += 2;
            there += black(f.x - wide) as i32 + black(f.x + wide) as i32;
            k += 2;
        }
        if all == 0 {
            return 1.0;
        }
        there as f32 / all as f32
    };
    let (i, staff) = nearest;
    let other = match f.y < staff.y_at(f.x) {
        true => i.checked_sub(1),
        false => Some(i + 1).filter(|i| *i < system.staves.len()),
    };
    let here = ledgers(staff);
    let there = other.map_or(0.0, |o| ledgers(&system.staves[o]));
    match other {
        // Without any, it is a letter or something else.
        _ if here.max(there) < 0.3 => None,
        Some(o) if there > here + 0.3 => Some(o),
        _ => Some(i),
    }
}

/// All stems of a system
fn stems(view: &View, system: &System) -> Vec<Stem> {
    let first = &system.staves[0];
    let (left, right) = (first.left(), first.right());
    let (top, bottom) = (system.top, system.bottom);
    let mut found: Vec<Stem> = Vec::new();
    let mut x = left;
    while x < right {
        let mut y = top.max(0.0);
        while y < bottom {
            if view.seen.area(x, y) != Area::Stem || !view.is_upright(x, y) {
                y += 2.0;
                continue;
            }
            // As far as it goes, with small gaps
            let (mut from, mut to) = (y, y);
            for way in [-1.0, 1.0] {
                let mut at = y;
                let mut gap = 0;
                while gap < 3 {
                    at += way;
                    if view.is_upright(x, at) {
                        gap = 0;
                        if way < 0.0 {
                            from = at;
                        } else {
                            to = at;
                        }
                    } else {
                        gap += 1;
                    }
                }
            }
            let long = to - from;
            let (_, ours) = view.upright(x, from, to, Area::Stem);
            if long > 1.6 * SPACE && ours > 0.3 {
                // The longest of those beside each other
                let same = found.iter_mut().rev().take(12).find(|s| {
                    let both = s.bottom.min(to) - s.top.max(from);
                    (s.x - x).abs() < 3.5 && both > 0.5 * long.min(s.bottom - s.top)
                });
                let darkness = |x: f32| {
                    let mid = (from + to) / 2.0;
                    (-8..8)
                        .map(|d| {
                            view.ink
                                .get(x as i32, (mid + d as f32 * long / 20.0) as i32)
                        })
                        .sum::<f32>()
                };
                match same {
                    Some(s)
                        if long > s.bottom - s.top + 2.0
                            || (long - s.bottom + s.top).abs() <= 2.0
                                && darkness(x) > darkness(s.x) =>
                    {
                        (s.x, s.top, s.bottom) = (x, from, to);
                    }
                    Some(_) => {}
                    None => found.push(Stem {
                        x,
                        top: from,
                        bottom: to,
                        up: true,
                    }),
                }
            }
            y = to + 3.0;
        }
        x += 1.0;
    }
    found
}

/// How many beams cross a place beside a stem, from its tip on
fn beams_at(view: &View, x: f32, stem: &Stem, room: f32) -> (i32, Option<f32>) {
    let way = if stem.up { 1.0 } else { -1.0 };
    let (mut count, mut first) = (0, None);
    let mut run = 0.0;
    let mut ours = 0.0;
    let mut d = -4.0;
    // What is between them is white, but their edges can be gray.
    while d < room + 1.0 {
        let y = stem.tip() + way * d;
        let black = d < room && view.ink.get(x as i32, y.round() as i32) > 0.5;
        if black {
            run += 1.0;
            ours += view.is_near(Area::Beam, x, y) as i32 as f32;
        } else if run > 0.0 {
            if run >= 2.5 && ours > 0.5 * run {
                count += (((run + 2.5) / 7.5f32).round() as i32).max(1);
                first.get_or_insert(y - way * (run / 2.0 + 0.5));
            }
            (run, ours) = (0.0, 0.0);
        }
        d += 1.0;
    }
    (count, first)
}

/// Notes, chords, rests and grace notes of a system, from left to right
pub fn events(view: &View, system: &System, symbols: &[(Found, usize)]) -> Vec<Event> {
    let mut stems = stems(view, system);
    let heads: Vec<(Head, usize)> = symbols
        .iter()
        .filter(|(f, _)| is_head(f.what))
        .map(|(f, staff)| {
            let step = step_at(&system.staves[*staff], f.x, f.y);
            let head = Head {
                what: f.what,
                x: f.x,
                y: f.y,
                step,
            };
            (head, *staff)
        })
        .collect();

    // Which heads each stem has. They are on its left if it goes up, and on its right if it goes down.
    let mut of_stem: Vec<Vec<usize>> = Vec::new();
    for stem in &mut stems {
        let beside = |up: bool, stem: &Stem| {
            let side = if up { -1.0 } else { 1.0 };
            let all = heads.iter().enumerate().filter(|(_, (h, _))| {
                let wide = if h.what == Symbol::Small { 4.0 } else { 6.0 };
                let off = (h.x - stem.x) * side - wide;
                let needs = !matches!(h.what, Symbol::Whole | Symbol::Breve);
                needs && off.abs() < 4.0 && h.y > stem.top - 6.0 && h.y < stem.bottom + 6.0
            });
            all.map(|(i, _)| i).collect::<Vec<_>>()
        };
        // One of them is at the end that isn't the tip.
        let at_end = |up: bool, all: &[usize], stem: &Stem| {
            let end = if up { stem.bottom } else { stem.top };
            all.iter().any(|i| (heads[*i].0.y - end).abs() < 8.0)
        };
        let free = |up: bool, all: &[usize], stem: &Stem| {
            let far = all.iter().map(|i| match up {
                true => heads[*i].0.y - stem.top,
                false => stem.bottom - heads[*i].0.y,
            });
            far.fold(f32::MAX, f32::min)
        };
        let (ups, downs) = (beside(true, stem), beside(false, stem));
        let goes = |up: bool, all: &[usize]| {
            !all.is_empty() && at_end(up, all, stem) && free(up, all, stem) > 10.0
        };
        stem.up = match (goes(true, &ups), goes(false, &downs)) {
            (true, false) => true,
            (false, true) => false,
            (true, true) => free(true, &ups, stem) >= free(false, &downs, stem),
            _ => {
                !ups.is_empty()
                    && (downs.is_empty() || free(true, &ups, stem) >= free(false, &downs, stem))
            }
        };
        let mut own = if stem.up { ups } else { downs };
        // Of two a step apart, one is on the other side.
        for i in beside(!stem.up, stem) {
            let y = heads[i].0.y;
            if own.iter().any(|j| (heads[*j].0.y - y).abs() < 7.0) {
                own.push(i);
            }
        }
        of_stem.push(own);
    }
    // A head with two stems has one of each way, and is for two voices. Otherwise it is for the nearer one.
    for i in 0..heads.len() {
        let all: Vec<usize> = (0..stems.len())
            .filter(|s| of_stem[*s].contains(&i))
            .collect();
        if all.len() < 2 {
            continue;
        }
        let off = |s: usize| {
            let wide = if heads[i].0.what == Symbol::Small {
                4.0
            } else {
                6.0
            };
            ((heads[i].0.x - stems[s].x).abs() - wide).abs()
        };
        let best = |up: bool| {
            let some = all.iter().copied().filter(|s| stems[*s].up == up);
            some.min_by(|a, b| off(*a).total_cmp(&off(*b)))
        };
        let (up, down) = (best(true), best(false));
        let normal = |s: usize| (heads[i].0.x < stems[s].x) == stems[s].up;
        let keep: Vec<usize> = match (up, down) {
            (Some(a), Some(b)) if normal(a) && normal(b) => {
                // It is the lowest of one and the highest of the other.
                let y = heads[i].0.y;
                let ends = (stems[a].bottom - y).abs() < 8.0 && (stems[b].top - y).abs() < 8.0;
                match ends {
                    true => vec![a, b],
                    false => vec![if off(a) <= off(b) { a } else { b }],
                }
            }
            (Some(a), Some(b)) => vec![if normal(a) { a } else { b }],
            (a, b) => a.or(b).into_iter().collect(),
        };
        for s in all {
            if !keep.contains(&s) {
                of_stem[s].retain(|h| *h != i);
            }
        }
    }

    let mut events = Vec::new();
    let mut used = vec![false; heads.len()];
    for (stem, own) in stems.iter().zip(&of_stem) {
        if own.is_empty() {
            continue;
        }
        own.iter().for_each(|i| used[*i] = true);
        let on: Vec<(Head, usize)> = own.iter().map(|i| heads[*i]).collect();
        // A chord on two staves is where most of it is.
        let staff = on.iter().map(|h| h.1).min_by_key(|s| {
            let n = on.iter().filter(|h| h.1 == *s).count();
            (std::cmp::Reverse(n), *s)
        });
        let Some(staff) = staff else { continue };
        let mut own: Vec<Head> = on.iter().map(|h| h.0).collect();
        for (h, was) in own.iter_mut().zip(on.iter().map(|h| h.1)) {
            if was != staff {
                h.step = step_at(&system.staves[staff], h.x, h.y);
            }
        }
        events.push(stemmed(view, *stem, own, staff, symbols));
    }
    // Whole notes, and others whose stems weren't found
    let mut rest: Vec<(Head, usize)> = Vec::new();
    for (h, used) in heads.iter().zip(&used) {
        if !used {
            rest.push(*h);
        }
    }
    while let Some(&(head, staff)) = rest.first() {
        // One above the other, or beside it if they are a step apart
        let mut own = vec![head];
        rest.remove(0);
        while let Some(i) = rest.iter().position(|(h, s)| {
            *s == staff
                && h.what == head.what
                && own.iter().any(|o| {
                    let (dx, dy) = ((h.x - o.x).abs(), (h.y - o.y).abs());
                    dx < 4.0 && dy < 6.0 * SPACE || dx < 15.0 && dy < 7.0
                })
        }) {
            own.push(rest.remove(i).0);
        }
        let value = match head.what {
            Symbol::Half => 2,
            Symbol::Whole | Symbol::Breve => 1,
            _ => 4,
        };
        let x = own.iter().map(|h| h.x).fold(f32::MAX, f32::min);
        events.push(Event {
            staff,
            x,
            y: head.y,
            dots: dots_of(&own, symbols),
            heads: own,
            stem: None,
            value,
            grace: head.what == Symbol::Small,
            beams: (0, 0),
            group: None,
            triplet: false,
        });
    }
    for (f, staff) in symbols {
        let value = match f.what {
            Symbol::RestWhole => 1,
            Symbol::RestHalf => 2,
            Symbol::Rest4 => 4,
            Symbol::Rest8 => 8,
            Symbol::Rest16 => 16,
            Symbol::Rest32 => 32,
            Symbol::Rest64 => 64,
            _ => continue,
        };
        // Nothing far from a staff is one. A sign for a down-bow looks like a half rest.
        let most = if value < 4 { 7 } else { 12 };
        if step_at(&system.staves[*staff], f.x, f.y).abs() > most {
            continue;
        }
        let dots = symbols.iter().filter(|(d, _)| {
            let (dx, dy) = (d.x - f.x, d.y - f.y);
            matches!(d.what, Symbol::Dot | Symbol::Staccato)
                && dx > 4.0
                && dx < 18.0
                && dy > -11.0
                && dy < 6.0
        });
        events.push(Event {
            staff: *staff,
            x: f.x,
            y: f.y,
            heads: Vec::new(),
            stem: None,
            value,
            dots: dots.count().min(2) as i32,
            grace: false,
            beams: (0, 0),
            group: None,
            triplet: false,
        });
    }
    events.sort_by(|a, b| a.x.total_cmp(&b.x));
    join_beams(view, &mut events);
    events
}

/// A note or chord with a stem
fn stemmed(
    view: &View,
    stem: Stem,
    heads: Vec<Head>,
    staff: usize,
    symbols: &[(Found, usize)],
) -> Event {
    let way = if stem.up { 1.0 } else { -1.0 };
    let nearest = heads
        .iter()
        .map(|h| (h.y - stem.tip()) * way)
        .fold(f32::MAX, f32::min);
    let small = heads.iter().all(|h| h.what == Symbol::Small);
    let room = (nearest - if small { 4.0 } else { 7.0 }).max(0.0);
    let side = |dx: f32| {
        let all = [3.0, 5.0, 7.0].map(|d| beams_at(view, stem.x + dx * d, &stem, room).0);
        // Most say so
        let mut all = all;
        all.sort();
        all[1]
    };
    let beams = (side(-1.0), side(1.0));
    let black = heads
        .iter()
        .any(|h| matches!(h.what, Symbol::Black | Symbol::X | Symbol::Small));
    let flag = symbols.iter().filter_map(|(f, _)| {
        let n = match f.what {
            Symbol::Flag8 => 1,
            Symbol::Flag16 => 2,
            Symbol::Flag32 => 3,
            _ => return None,
        };
        let (dx, dy) = (f.x - stem.x, (f.y - stem.tip()) * way);
        (dx > -4.0 && dx < 15.0 && dy > -6.0 && dy < 32.0).then_some((n, f.sure))
    });
    let flag = flag.max_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0);
    let n = match (beams.0.max(beams.1), flag) {
        (0, flag) => flag.unwrap_or(0),
        (n, _) => n,
    };
    let value = match black {
        true => 4 << n.min(5),
        false if heads[0].what == Symbol::Half => 2,
        false => 1,
    };
    let on_side = heads.iter().filter(|h| (h.x < stem.x) == stem.up);
    let x = on_side.map(|h| h.x).next().unwrap_or(heads[0].x);
    Event {
        staff,
        x,
        y: stem.tip(),
        dots: dots_of(&heads, symbols),
        heads,
        stem: Some(stem),
        value,
        grace: small,
        beams: if black { beams } else { (0, 0) },
        group: None,
        triplet: false,
    }
}

/// Dots are in the space that a note is in, or beside its line.
fn dots_of(heads: &[Head], symbols: &[(Found, usize)]) -> i32 {
    let right = heads.iter().map(|h| h.x).fold(0.0, f32::max);
    let of = |h: &Head| {
        let dots = symbols.iter().filter(|(d, _)| {
            let (dx, dy) = (d.x - h.x, d.y - h.y);
            let near = dx > 7.0 && d.x - right < 21.0 && dy > -8.0 && dy < 6.5;
            matches!(d.what, Symbol::Dot) && near
        });
        // Not one that a note between them has
        let n = dots.filter(|(d, _)| {
            let own = symbols.iter().any(|(o, _)| {
                is_head(o.what) && o.x > right + 6.0 && o.x < d.x && (o.y - d.y).abs() < 8.0
            });
            !own
        });
        n.count() as i32
    };
    let mut all: Vec<i32> = heads.iter().map(of).collect();
    all.sort();
    // Notes a step apart can have each other's.
    let middle = all[all.len() / 2];
    middle.min(2)
}

/// Find which notes share a beam.
fn join_beams(view: &View, events: &mut [Event]) {
    let beamed: Vec<usize> = (0..events.len())
        .filter(|i| events[*i].beams != (0, 0) && events[*i].stem.is_some())
        .collect();
    let mut groups = 0;
    for (n, &i) in beamed.iter().enumerate() {
        let (a, stem) = (&events[i], events[i].stem.expect("has one"));
        if a.beams.1 == 0 {
            continue;
        }
        let y_at = |s: &Stem, side: f32| beams_at(view, s.x + side * 4.0, s, 30.0).1;
        let Some(from) = y_at(&stem, 1.0) else {
            continue;
        };
        // The next that the beam goes to. Those of another voice can be between them.
        let next = beamed[n + 1..].iter().take(6).copied().find(|j| {
            let b = &events[*j];
            let other = b.stem.expect("has one");
            if b.beams.0 == 0 || b.grace != a.grace || other.x - stem.x < 4.0 {
                return false;
            }
            let Some(to) = y_at(&other, -1.0) else {
                return false;
            };
            let (x0, x1) = (stem.x + 4.0, other.x - 4.0);
            let steps = ((x1 - x0) / 2.0).max(1.0) as i32;
            let there = (0..=steps).filter(|k| {
                let part = *k as f32 / steps as f32;
                let (x, y) = (x0 + (x1 - x0) * part, from + (to - from) * part);
                (-1..=1).any(|d| view.ink.get(x as i32, y.round() as i32 + d) > 0.5)
            });
            let there = there.count() as f32 / (steps + 1) as f32;
            there > 0.9 && ((to - from) / (x1 - x0).max(1.0)).abs() < 1.0
        });
        if let Some(j) = next {
            let group = events[i].group.unwrap_or_else(|| {
                groups += 1;
                groups
            });
            events[i].group = Some(group);
            events[j].group = Some(group);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Notes as (x, step, value, stem up) and rests without a step
    pub fn event(x: f32, step: Option<i32>, value: i32, up: bool) -> Event {
        let y = 100.0 - step.unwrap_or(0) as f32 * SPACE / 2.0;
        let what = Symbol::Black;
        Event {
            staff: 0,
            x,
            y,
            heads: step
                .map(|step| Head { what, x, y, step })
                .into_iter()
                .collect(),
            stem: step.map(|_| Stem {
                x,
                top: y - 35.0,
                bottom: y,
                up,
            }),
            value,
            dots: 0,
            grace: false,
            beams: (0, 0),
            group: None,
            triplet: false,
        }
    }
}
