//! Where the staves of a page are. They can be slanted or bent, as on a scanned page.
//!
//! In many places a staff has nothing but its lines. There, a column of pixels has five short black
//! runs as far from each other. Such places are looked for all over the page and linked to staves.

use super::page::Ink;

/// From one line to the next on the pages that the network sees. tools/omr/pages.py has it too.
pub const SPACE: f32 = 10.0;

/// A staff on a page: how high its middle line is at some places from left to right
#[derive(Debug, Clone, PartialEq)]
pub struct Staff {
    pub middle: Vec<(f32, f32)>,
    /// From one line to the next
    pub space: f32,
}

impl Staff {
    pub fn left(&self) -> f32 {
        self.middle[0].0
    }

    pub fn right(&self) -> f32 {
        self.middle[self.middle.len() - 1].0
    }

    /// How high the middle line is. Beyond the ends it goes on as there.
    pub fn y_at(&self, x: f32) -> f32 {
        let all = &self.middle;
        let i = all.partition_point(|p| p.0 < x).clamp(1, all.len() - 1);
        let ((x0, y0), (x1, y1)) = (all[i - 1], all[i]);
        let part = ((x - x0) / (x1 - x0).max(0.01)).clamp(-3.0, 4.0);
        y0 + (y1 - y0) * part
    }
}

/// The usual distance between lines on a page, and how thick they are, in pixels
pub fn usual_space(ink: &Ink) -> Option<(f32, f32)> {
    const MOST: usize = 200;
    let mut pairs = vec![0u32; MOST];
    let mut thick = vec![[0u32; 40]; MOST];
    for x in (0..ink.width).step_by(3) {
        let runs = runs(ink, x);
        for pair in runs.windows(2) {
            let (black, next) = (pair[0], pair[1]);
            let both = next.0 - black.0;
            let own = black.1 - black.0;
            if both < MOST && own < 40 && own * 2 < both && both >= 5 {
                pairs[both] += 1;
                thick[both][own] += 1;
            }
        }
    }
    // With its neighbors, since lines are between pixels
    let sum = |i: usize| pairs[i - 1] + 2 * pairs[i] + pairs[i + 1];
    let best = (5..MOST - 1).max_by_key(|i| sum(*i))?;
    if sum(best) < 200 {
        return None;
    }
    let near = best - 1..=best + 1;
    let n: u32 = near.clone().map(|i| pairs[i]).sum();
    let space = near
        .clone()
        .map(|i| i as f32 * pairs[i] as f32)
        .sum::<f32>()
        / n as f32;
    let line = (1..40).max_by_key(|t| near.clone().map(|i| thick[i][*t]).sum::<u32>())?;
    Some((space, line as f32))
}

/// The black runs of a column: where each begins and ends
fn runs(ink: &Ink, x: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = None;
    for y in 0..ink.height {
        // A thin line between two rows of pixels is gray in both.
        let black = ink.at[y * ink.width + x] > 0.3;
        match (black, start) {
            (true, None) => start = Some(y),
            (false, Some(s)) => {
                found.push((s, y));
                start = None;
            }
            _ => {}
        }
    }
    found.extend(start.map(|s| (s, ink.height)));
    found
}

/// Somewhere with just five lines: x, the height of the middle one, and how far apart they are
type Sample = (f32, f32, f32);

fn samples(ink: &Ink, space: f32, line: f32) -> Vec<Sample> {
    let mut found = Vec::new();
    let step = (space / 6.0).max(1.0) as usize;
    for x in (0..ink.width).step_by(step) {
        let runs = runs(ink, x);
        let thin = (1.6 * line + 2.0).max(0.3 * space);
        let center = |r: (usize, usize)| (r.0 + r.1) as f32 / 2.0;
        let is_line = |r: &(usize, usize)| (r.1 - r.0) as f32 <= thin;
        for i in 0..runs.len().saturating_sub(4) {
            let five = &runs[i..i + 5];
            if !five.iter().all(is_line) {
                continue;
            }
            let apart = (center(five[4]) - center(five[0])) / 4.0;
            if (apart / space - 1.0).abs() > 0.25 {
                continue;
            }
            let even = (1..4).all(|k| {
                let wanted = center(five[0]) + k as f32 * apart;
                (center(five[k]) - wanted).abs() < 0.16 * apart + 0.6
            });
            // Six lines or more are tablature, or something else.
            let beside = |j: Option<usize>, y: f32| {
                let r = j.and_then(|j| runs.get(j)).copied();
                r.is_some_and(|r| is_line(&r) && (center(r) - y).abs() < 0.16 * apart)
            };
            let more = beside(i.checked_sub(1), center(five[0]) - apart)
                || beside(Some(i + 5), center(five[4]) + apart);
            if even && !more {
                found.push((x as f32, center(five[2]), apart));
            }
        }
    }
    found
}

/// The staves of a page from the top down
pub fn find(ink: &Ink) -> Vec<Staff> {
    let Some((space, line)) = usual_space(ink) else {
        return Vec::new();
    };
    let samples = samples(ink, space, line);
    // Link those that go on from each other.
    let mut open: Vec<Vec<Sample>> = Vec::new();
    for s in samples {
        let fits = |track: &Vec<Sample>| {
            let last = track[track.len() - 1];
            // As slanted as it was, if that is known
            let first = track.iter().rev().find(|p| last.0 - p.0 > 12.0 * space);
            let slant = first.map_or(0.0, |f| ((last.1 - f.1) / (last.0 - f.0)).clamp(-0.1, 0.1));
            let along = s.0 - last.0;
            let off = (s.1 - last.1 - slant * along).abs();
            let close = off < 0.3 * space + 0.02 * along.min(20.0 * space);
            (close && along < 60.0 * space && (s.2 / last.2 - 1.0).abs() < 0.12).then_some(off)
        };
        let best = open.iter().enumerate();
        let best = best.filter_map(|(i, t)| Some((i, fits(t)?)));
        match best.min_by(|a, b| a.1.total_cmp(&b.1)) {
            Some((i, _)) => open[i].push(s),
            None => open.push(vec![s]),
        }
    }
    let mut staves = Vec::new();
    for track in open {
        let (first, last) = (track[0], track[track.len() - 1]);
        if track.len() < 8 || last.0 - first.0 < 8.0 * space {
            continue;
        }
        let mut each: Vec<f32> = track.iter().map(|s| s.2).collect();
        each.sort_by(f32::total_cmp);
        let space = each[each.len() / 2];
        // Smoother: the middle of those near each place
        let mut middle = Vec::new();
        let mut from = first.0;
        while from <= last.0 {
            let to = from + 4.0 * space;
            let mut near: Vec<(f32, f32)> = track
                .iter()
                .filter(|s| s.0 >= from && s.0 < to)
                .map(|s| (s.1, s.0))
                .collect();
            if !near.is_empty() {
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                let x = near.iter().map(|n| n.1).sum::<f32>() / near.len() as f32;
                middle.push((x, near[near.len() / 2].0));
            }
            from = to;
        }
        if middle.len() > 1 {
            let mut staff = Staff { middle, space };
            extend(ink, &mut staff);
            staves.push((staff, track.len()));
        }
    }
    join(staves)
}

/// How black four of the five lines are at least at a place, as something can be over one, and all five
/// together
fn lines_at(ink: &Ink, x: f32, y: f32, space: f32) -> (f32, f32) {
    let line = |k: i32| {
        let y = y + k as f32 * space;
        let (row, part) = (y.floor() as i32, y - y.floor());
        ink.get(x as i32, row) * (1.0 - part) + ink.get(x as i32, row + 1) * part
    };
    let mut all = [-2, -1, 0, 1, 2].map(line);
    all.sort_by(f32::total_cmp);
    (all[1], all.iter().sum())
}

/// To where its lines end on both sides
fn extend(ink: &Ink, staff: &mut Staff) {
    let space = staff.space;
    // The height near `y` that the lines are at best
    let best = |x: f32, y: f32| {
        let most = (0.12 * space).max(1.0);
        let places = (-4..=4).map(|d| y + d as f32 / 4.0 * most);
        let all = places.map(|y| (lines_at(ink, x, y, space), y));
        all.max_by(|a, b| (a.0 .1).total_cmp(&b.0 .1))
            .expect("there are nine")
    };
    // Thin lines can be gray everywhere.
    let mut usual: Vec<f32> = staff.middle.iter().map(|p| best(p.0, p.1).0 .0).collect();
    usual.sort_by(f32::total_cmp);
    let enough = 0.6 * usual[usual.len() / 2].min(1.0);
    for way in [-1.0f32, 1.0] {
        let (mut x, mut y) = staff.middle[if way < 0.0 { 0 } else { staff.middle.len() - 1 }];
        let (mut missing, mut since) = (0.0, 0.0);
        let mut new = Vec::new();
        let mut end = (x, y);
        // What comes after a gap belongs to it only if there are just lines. It can be a brace.
        let mut after_gap = false;
        while x > 0.0 && x < ink.width as f32 && missing < 1.5 * space {
            let (black, at) = best(x, y);
            if black.0 > enough {
                // It can be bent a little.
                y += 0.1 * (at - y);
                missing = 0.0;
                since += 1.0;
                after_gap &= [-1.5, -0.5, 0.5, 1.5]
                    .iter()
                    .any(|k| ink.get(x as i32, (y + k * space) as i32) > 0.3);
                if !after_gap {
                    end = (x, y);
                }
                if since > 2.0 * space && !after_gap {
                    new.push((x, y));
                    since = 0.0;
                }
            } else {
                missing += 1.0;
                after_gap |= missing > 1.0;
            }
            x += way;
        }
        if new
            .last()
            .is_none_or(|p: &(f32, f32)| (p.0 - end.0).abs() > 1.0)
        {
            new.push(end);
        }
        if way < 0.0 {
            new.reverse();
            new.append(&mut staff.middle);
            staff.middle = new;
        } else {
            staff.middle.append(&mut new);
        }
    }
}

/// Put parts of the same staff together, and leave out what can't be staves. Each comes with the number of
/// places where it was seen.
fn join(mut staves: Vec<(Staff, usize)>) -> Vec<Staff> {
    staves.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
    let mut whole: Vec<(Staff, usize)> = Vec::new();
    for (s, n) in staves {
        let same = whole.iter_mut().find(|(w, _)| {
            let x = s.left();
            let level = (w.y_at(x) - s.y_at(x)).abs() < 0.7 * s.space;
            let level = level && (w.space / s.space - 1.0).abs() < 0.15;
            // With a gap between them there are two, such as for a coda.
            level && x - w.right() < 6.0 * s.space
        });
        match same {
            Some((w, m)) => {
                *m += n;
                let right = w.right();
                w.middle
                    .extend(s.middle.iter().filter(|p| p.0 > right + 0.5).copied());
            }
            None => whole.push((s, n)),
        }
    }
    // Of those on top of each other, the one that was seen most. Four lines of a staff with one more, such as
    // a ledger line, can look like another.
    whole.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let mut kept: Vec<Staff> = Vec::new();
    for (s, _) in whole {
        let over = kept.iter().any(|k| {
            let x = s.left().max(k.left());
            let both = s.right().min(k.right()) - x;
            both > 0.0 && (k.y_at(x) - s.y_at(x)).abs() < 3.5 * s.space
        });
        if !over && s.right() - s.left() > 10.0 * s.space {
            kept.push(s);
        }
    }
    kept.sort_by(|a, b| {
        let x = |s: &Staff| (s.left() + s.right()) / 2.0;
        a.y_at(x(a)).total_cmp(&b.y_at(x(b)))
    });
    kept
}

/// A page with its staves as large and as level as the network has learnt them
pub fn level(ink: &Ink) -> Option<(Ink, Vec<Staff>)> {
    let staves = find(ink);
    let longest = staves.iter().map(|s| s.right() - s.left());
    let longest = longest.fold(0.0, f32::max);
    let long = staves
        .iter()
        .filter(|s| s.right() - s.left() > longest / 2.0);
    let long: Vec<&Staff> = long.collect();
    let mut spaces: Vec<f32> = long.iter().map(|s| s.space).collect();
    spaces.sort_by(f32::total_cmp);
    let scale = SPACE / *spaces.get(spaces.len() / 2)?;
    let slant = |s: &&Staff| {
        let ends = (s.middle[0], s.middle[s.middle.len() - 1]);
        (ends.1 .1 - ends.0 .1) / (ends.1 .0 - ends.0 .0)
    };
    let mut slants: Vec<f32> = long.iter().map(slant).collect();
    slants.sort_by(f32::total_cmp);
    let angle = slants[slants.len() / 2].atan();

    // Smaller first, so that nothing is lost between the pixels
    let page = ink.scaled(scale);
    let scale = page.width as f32 / ink.width as f32;
    if angle.abs() < 0.001 {
        let staves = staves.iter().map(|s| Staff {
            middle: s
                .middle
                .iter()
                .map(|p| (p.0 * scale, p.1 * scale))
                .collect(),
            space: s.space * scale,
        });
        return Some((page, staves.collect()));
    }
    let (sin, cos) = angle.sin_cos();
    let (cx, cy) = (page.width as f32 / 2.0, page.height as f32 / 2.0);
    let mut new = Ink::new(page.width, page.height);
    for y in 0..new.height {
        for x in 0..new.width {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            new.at[y * new.width + x] =
                page.between(cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
        }
    }
    let staves = staves.iter().map(|s| Staff {
        middle: (s.middle.iter())
            .map(|p| {
                let (dx, dy) = (p.0 * scale - cx, p.1 * scale - cy);
                (cx + dx * cos + dy * sin, cy - dx * sin + dy * cos)
            })
            .collect(),
        space: s.space * scale,
    });
    Some((new, staves.collect()))
}
