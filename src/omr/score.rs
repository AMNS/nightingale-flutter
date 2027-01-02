//! Puts what was read on all pages together, and writes it as MusicXML.

use super::layout::{self, System, View};
use super::meter::{self, Bar, Solved};
use super::net::{Area, Found, Symbol};
use super::notes::{self, Event, QUARTER};
use super::rhythm::Place;
use super::signs::{self, At, Clef};
use super::staves::{Staff, SPACE};
use crate::defs::{BAR_DOUBLE, BAR_FINALDBL, BAR_RPT_L, BAR_RPT_LR, BAR_RPT_R, BAR_SINGLE};
use crate::musicxml::xml::{el, text, El};
use std::collections::HashMap;

/// What a system of a page has
pub struct Line {
    system: System,
    events: Vec<Event>,
    clefs: Vec<At<Clef>>,
    keys: Vec<At<i32>>,
    times: Vec<At<(i32, i32)>>,
    dynamics: Vec<(At<&'static str>, f32)>,
    hairpins: Vec<signs::Hairpin>,
    marks: HashMap<usize, Marks>,
}

/// What a chord has besides its notes
#[derive(Debug, Clone, Default)]
struct Marks {
    /// By the place of the head in the chord
    accidentals: HashMap<usize, Symbol>,
    signs: Vec<Symbol>,
    /// Numbers of the slurs that begin and end here
    slurs: Vec<(u32, bool)>,
    /// The heads that are tied to and from
    ties: Vec<(usize, bool)>,
}

impl Line {
    /// Read one system. `before` are the clefs that its staves had at the end of the one before.
    fn read(view: &View, system: System, before: &[Clef]) -> Self {
        let symbols = notes::clear_up(&view.seen.symbols);
        let n = system.staves.len();
        let bounds = (system.top, system.bottom);
        let ours = symbols.into_iter().filter(|f| system.has(f.y));
        let symbols: Vec<(Found, usize)> = ours
            .filter_map(|f| Some((f, notes::staff_of(view, &system, &f)?)))
            .collect();
        let clefs = signs::clefs(&system, &symbols);
        let first = system.bars.first().map_or(f32::MAX, |b| b.x);
        let starting: Vec<Clef> = (0..n)
            .map(|s| {
                let own = clefs.iter().find(|c| c.staff == s && c.x < first);
                own.map(|c| c.is)
                    .or(before.get(s).copied())
                    .unwrap_or(Clef::TREBLE)
            })
            .collect();
        let (keys, accidentals) = signs::accidentals(&system, &symbols, &clefs, &starting);
        let times = signs::times(&system, &symbols);
        let mut events = notes::events(view, &system, &symbols);
        triplets(view, &mut events, &symbols, &system.staves);
        let mut line = Self {
            dynamics: signs::dynamics(&symbols),
            hairpins: signs::hairpins(view, bounds),
            system,
            events,
            clefs,
            keys,
            times,
            marks: HashMap::new(),
        };
        line.attach(&symbols, &accidentals);
        line.curves(view, bounds);
        line
    }

    fn attach(&mut self, symbols: &[(Found, usize)], accidentals: &[(usize, Symbol)]) {
        for (head, what) in accidentals {
            let f = &symbols[*head].0;
            for (i, e) in self.events.iter().enumerate() {
                if let Some(h) = e.heads.iter().position(|h| h.x == f.x && h.y == f.y) {
                    self.marks
                        .entry(i)
                        .or_default()
                        .accidentals
                        .insert(h, *what);
                }
            }
        }
        for (f, staff) in symbols {
            use Symbol::*;
            if !matches!(
                f.what,
                Staccato | Accent | Tenuto | Marcato | Fermata | Trill | Mordent | Turn
            ) {
                continue;
            }
            if let Some(i) = signs::chord_at(&self.events, *staff, f.x, f.y) {
                let signs = &mut self.marks.entry(i).or_default().signs;
                if !signs.contains(&f.what) {
                    signs.push(f.what);
                }
            }
        }
    }

    /// Slurs and ties. Ties are numbered 0 until they are known to be one.
    fn curves(&mut self, view: &View, bounds: (f32, f32)) {
        let mut number = 0;
        for c in signs::curves(view, bounds) {
            let near = |(x, y): (f32, f32), right: bool| {
                let all = self.events.iter().enumerate().filter(|(_, e)| {
                    let dx = if right { e.x - x } else { x - e.x };
                    !e.is_rest() && dx > -1.3 * SPACE && dx < 1.9 * SPACE
                });
                let all = all.filter_map(|(i, e)| {
                    let ys = e.heads.iter().map(|h| h.y).chain(e.stem.map(|s| s.tip()));
                    let dy = ys.map(|h| (h - y).abs()).fold(f32::MAX, f32::min);
                    (dy < 4.0 * SPACE).then_some((i, (e.x - x).abs() + 0.7 * dy))
                });
                all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
            };
            let (from, to) = (near(c.from, false), near(c.to, true));
            let (Some(a), Some(b)) = (from, to) else {
                continue;
            };
            if a == b || self.events[a].x >= self.events[b].x {
                continue;
            }
            match self.tie_of(&c, a, b) {
                Some((h, k)) => {
                    self.marks.entry(a).or_default().ties.push((h, true));
                    self.marks.entry(b).or_default().ties.push((k, false));
                }
                None if c.to.0 - c.from.0 > 1.3 * SPACE => {
                    number += 1;
                    self.marks.entry(a).or_default().slurs.push((number, true));
                    self.marks.entry(b).or_default().slurs.push((number, false));
                }
                None => {}
            }
        }
    }

    /// The heads that a curve ties, if it does: they are at the same height, and nothing of the same
    /// voice is between them.
    fn tie_of(&self, c: &signs::Curve, a: usize, b: usize) -> Option<(usize, usize)> {
        let (from, to) = (&self.events[a], &self.events[b]);
        if from.staff != to.staff {
            return None;
        }
        let between = self.events.iter().any(|e| {
            let same = match (e.stem, from.stem) {
                (Some(x), Some(y)) => x.up == y.up,
                _ => true,
            };
            e.staff == from.staff
                && !e.grace
                && same
                && e.x > from.x + 0.9 * SPACE
                && e.x < to.x - 0.9 * SPACE
        });
        if between {
            return None;
        }
        let pairs = from.heads.iter().enumerate().flat_map(|(i, h)| {
            let all = to.heads.iter().enumerate();
            all.filter(|(_, k)| k.step == h.step)
                .map(move |(j, k)| (i, j, h.y, k.y))
        });
        // The end of a tie is beside the note.
        let near = pairs.filter_map(|(i, j, y, z)| {
            let off = (c.from.1 - y).abs().max((c.to.1 - z).abs());
            (off < 1.7 * SPACE).then_some((i, j, off))
        });
        near.min_by(|a, b| a.2.total_cmp(&b.2)).map(|n| (n.0, n.1))
    }

    /// Its measures, with what is in each
    fn bars(&self) -> Vec<Bar<'_>> {
        let first = self
            .events
            .iter()
            .find(|e| !e.grace)
            .map_or(f32::MAX, |e| e.x);
        let measures = self.measures().into_iter().enumerate();
        let bars = measures.map(|(m, (from, to, end))| {
            let inside = |x: f32| x > from - 0.5 && x < to + 0.5;
            let events: Vec<usize> = (0..self.events.len())
                .filter(|i| inside(self.events[*i].x))
                .collect();
            // A time signature for the next system is at the end of this one.
            let last = events.last().map_or(f32::MAX, |i| self.events[*i].x);
            let times = self.times.iter();
            let time = { times }.rfind(|t| (inside(t.x) || m == 0 && t.x < first) && t.x < last);
            let staves = (0..self.system.staves.len()).map(|s| {
                let own = events.iter().map(|i| &self.events[*i]);
                own.filter(|e| e.staff == s && !e.grace).collect()
            });
            Bar {
                from,
                to,
                end,
                staves: staves.collect(),
                events,
                time: time.map(|t| t.is),
            }
        });
        bars.collect()
    }

    /// From where to where each measure goes, and how it ends
    fn measures(&self) -> Vec<(f32, f32, u8)> {
        let end = self
            .system
            .staves
            .iter()
            .map(Staff::right)
            .fold(0.0, f32::max);
        let mut all = Vec::new();
        let mut from = 0.0;
        for b in &self.system.bars {
            all.push((from, b.left, b.kind));
            from = b.right;
        }
        // Without a barline at the end, there is one if there are notes.
        if self.events.iter().any(|e| e.x > from && e.x < end) {
            all.push((from, end + SPACE, BAR_SINGLE));
        }
        // What is before the first barline can be a repeat sign.
        let first = all
            .first()
            .is_some_and(|(from, to, _)| !self.events.iter().any(|e| e.x > *from && e.x < *to));
        if first && all.len() > 1 {
            let begin = all.remove(0);
            if begin.2 == BAR_RPT_L {
                all[0].0 = begin.1 - 1.0;
            }
        }
        all
    }
}

/// Mark the notes that a small 3 can be for. It can be a fingering too.
fn triplets(view: &View, events: &mut [Event], symbols: &[(Found, usize)], staves: &[Staff]) {
    for (f, _) in symbols.iter().filter(|(f, _)| f.what == Symbol::Small3) {
        let bracket = [-9.0, 9.0].iter().any(|dx| {
            let near = (-3..=3).map(|dy| view.seen.area(f.x + dx, f.y + dy as f32 * 2.0));
            { near }.any(|a| a == Area::Bracket)
        });
        let mut best: Option<(f32, Vec<usize>)> = None;
        for (staff, lines) in staves.iter().enumerate() {
            let apart = |e: &Event| {
                let ys = e.heads.iter().map(|h| h.y).chain([e.y]);
                ys.map(|y| (y - f.y).abs()).fold(f32::MAX, f32::min)
            };
            let near = |e: &Event| e.staff == staff && !e.grace && apart(e) < 8.0 * SPACE;
            // Of one voice, whose stems go the same way, or of all
            let middle = lines.y_at(f.x);
            let goes = |e: &Event| match e.stem {
                Some(s) => Some(s.up),
                None => e.is_rest().then_some(e.y < middle),
            };
            let of = |up: Option<bool>| {
                let all = (0..events.len())
                    .filter(|i| near(&events[*i]) && (up.is_none() || goes(&events[*i]) == up));
                all.collect::<Vec<usize>>()
            };
            for voice in [of(None), of(Some(true)), of(Some(false))] {
                for w in (2..=6).flat_map(|n| voice.windows(n)) {
                    let all: Vec<&Event> = w.iter().map(|i| &events[*i]).collect();
                    let ticks: i32 = all.iter().map(|e| e.ticks()).sum();
                    let (a, b) = (all[0], all[all.len() - 1]);
                    let off = ((a.x + b.x) / 2.0 - f.x).abs();
                    let unit = ticks / 3;
                    let fits = ticks % 3 == 0 && [60, 120, 240, 480, 960].contains(&unit);
                    if !fits || off > 1.5 * SPACE || b.x - a.x > 25.0 * SPACE {
                        continue;
                    }
                    let mut cost =
                        off + 0.15 * all.iter().map(|e| apart(e)).fold(f32::MAX, f32::min);
                    // Best are all the notes of a beam.
                    let whole = a.group.is_some()
                        && all.iter().all(|e| e.group == a.group)
                        && voice
                            .iter()
                            .filter(|i| events[**i].group == a.group)
                            .count()
                            == w.len();
                    cost += match (whole, bracket) {
                        (true, _) => 0.0,
                        (false, true) => 4.0,
                        (false, false) => 14.0,
                    };
                    if all.iter().any(|e| e.ticks() != a.ticks()) {
                        cost += 6.0;
                    }
                    if best.as_ref().is_none_or(|b| cost < b.0) {
                        best = Some((cost, w.to_vec()));
                    }
                }
            }
        }
        if let Some((_, all)) = best.filter(|b| b.0 < 30.0) {
            all.into_iter().for_each(|i| events[i].triplet = true);
        }
    }
}

/// Everything that was read, system by system
#[derive(Default)]
pub struct Reading {
    lines: Vec<Line>,
    /// Measures that couldn't be understood quite, by their numbers from 1
    pub doubtful: Vec<usize>,
}

impl Reading {
    pub fn add_page(&mut self, view: &View, staves: Vec<Staff>) {
        for system in layout::systems(view, staves) {
            let before = self
                .lines
                .last()
                .filter(|l| l.system.staves.len() == system.staves.len());
            let clefs: Vec<Clef> = before.map_or(Vec::new(), |l| {
                let last = |s| {
                    l.clefs
                        .iter()
                        .rfind(|c| c.staff == s)
                        .map_or(Clef::TREBLE, |c| c.is)
                };
                (0..l.system.staves.len()).map(last).collect()
            });
            self.lines.push(Line::read(view, system, &clefs));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.events.is_empty())
    }

    /// The staves of the score, as the parts that they are in: how many each has
    fn parts(&self) -> Vec<usize> {
        let fullest = self
            .lines
            .iter()
            .map(|l| l.system.staves.len())
            .max()
            .unwrap_or(1);
        // What most systems with all staves have
        let full = self
            .lines
            .iter()
            .filter(|l| l.system.staves.len() == fullest);
        let full: Vec<&Line> = full.collect();
        let braced = |i: usize| full.iter().filter(|l| l.system.braced[i]).count() * 2 > full.len();
        let mut parts = vec![1];
        for i in 0..fullest - 1 {
            match parts.last_mut().filter(|p| **p < 3 && braced(i)) {
                Some(p) => *p += 1,
                None => parts.push(1),
            }
        }
        parts
    }

    /// Which staff of the score each staff of a system is. Empty ones can be left out.
    fn staves_of(&self, line: &Line, parts: &[usize]) -> Vec<usize> {
        let n = line.system.staves.len();
        let all: usize = parts.iter().sum();
        if n == all {
            return (0..n).collect();
        }
        let clef = |l: &Line, s: usize| l.clefs.iter().find(|c| c.staff == s).map(|c| c.is.sign);
        let full = self.lines.iter().find(|l| l.system.staves.len() == all);
        let wanted = |s: usize| full.and_then(|l| clef(l, s));
        let starts: Vec<bool> = parts.iter().flat_map(|p| (0..*p).map(|i| i == 0)).collect();
        // In the same order, and the best that there is
        let mut best = vec![vec![(f32::MAX, 0usize); all + 1]; n + 1];
        best[0].iter_mut().for_each(|b| b.0 = 0.0);
        for i in 1..=n {
            for j in i..=all {
                let braced = i > 1 && line.system.braced[i - 2];
                let mut cost = (clef(line, i - 1) != wanted(j - 1)) as i32 as f32;
                cost += (braced == starts[j - 1]) as i32 as f32;
                let with = (best[i - 1][j - 1].0 + cost, j);
                best[i][j] = if best[i][j - 1].0 <= with.0 {
                    best[i][j - 1]
                } else {
                    with
                };
            }
        }
        let mut found = vec![0; n];
        let mut j = all;
        for i in (1..=n).rev() {
            let at = best[i][j].1.max(i);
            found[i - 1] = at - 1;
            j = at - 1;
        }
        found
    }

    /// The whole as MusicXML
    pub fn write(&mut self) -> String {
        let parts = self.parts();
        let mut score = Score::new(&parts);
        let keys = self.smooth_keys(&parts);
        let bars: Vec<Vec<Bar>> = self.lines.iter().map(Line::bars).collect();
        let mut meters = meter::find(&bars.iter().flatten().collect::<Vec<_>>()).into_iter();
        for ((line, bars), keys) in self.lines.iter().zip(&bars).zip(&keys) {
            let places = self.staves_of(line, &parts);
            score.add(line, bars, &places, keys, &mut meters);
        }
        self.doubtful = std::mem::take(&mut score.doubtful);
        score.finish()
    }

    /// The keys that systems begin with, without one that is another for a single system. That is rather
    /// a sign that was overlooked.
    fn smooth_keys(&self, parts: &[usize]) -> Vec<HashMap<usize, i32>> {
        let all: usize = parts.iter().sum();
        let mut keys: Vec<HashMap<usize, i32>> =
            self.lines.iter().map(|_| HashMap::new()).collect();
        for (n, line) in self.lines.iter().enumerate() {
            let first = line.events.first().map_or(f32::MAX, |e| e.x);
            for (own, staff) in self.staves_of(line, parts).into_iter().enumerate() {
                let key = line.keys.iter().find(|k| k.staff == own && k.x < first);
                keys[n].insert(staff, key.map_or(0, |k| k.is));
            }
        }
        // Staves of an instrument have the same one. An accidental is overlooked more often than invented.
        for keys in &mut keys {
            let mut first = 0;
            for n in parts {
                let own = first..first + n;
                let most = own
                    .clone()
                    .filter_map(|s| keys.get(&s).copied())
                    .max_by_key(|k| k.abs());
                for s in own {
                    keys.entry(s).and_modify(|k| {
                        if let Some(most) = most.filter(|m| m.signum() == k.signum()) {
                            *k = most;
                        }
                    });
                }
                first += n;
            }
        }
        for s in 0..all {
            let with: Vec<usize> = (0..keys.len())
                .filter(|n| keys[*n].contains_key(&s))
                .collect();
            for k in 0..with.len() {
                let of = |i: usize| with.get(i).map(|n| keys[*n][&s]);
                // A change that was seen before the end of the system above is one.
                let seen = k.checked_sub(1).is_some_and(|i| {
                    let line = &self.lines[with[i]];
                    let first = line.events.first().map_or(f32::MAX, |e| e.x);
                    line.keys.iter().any(|c| c.x > first && Some(c.is) == of(k))
                });
                let (now, before, after) = (of(k), k.checked_sub(1).and_then(of), of(k + 1));
                let other = match (before, now, after) {
                    (Some(a), _, Some(b)) if a == b && !seen => Some(a),
                    // At the start, some of it can have been overlooked.
                    (None, Some(now), Some(b))
                        if of(k + 2) == after && now * b >= 0 && now.abs() < b.abs() =>
                    {
                        after
                    }
                    _ => None,
                };
                if let Some(other) = other {
                    keys[with[k]].insert(s, other);
                }
            }
        }
        keys
    }
}

/// What the score is so far, for each part
struct Score {
    /// How many staves each part has, and the first
    parts: Vec<(usize, usize)>,
    measures: Vec<Vec<El>>,
    clefs: Vec<Clef>,
    keys: Vec<Option<i32>>,
    time: Option<(i32, i32)>,
    count: usize,
    begins_repeat: bool,
    doubtful: Vec<usize>,
}

impl Score {
    fn new(parts: &[usize]) -> Self {
        let mut first = 0;
        let parts: Vec<(usize, usize)> = parts
            .iter()
            .map(|n| {
                first += n;
                (*n, first - n)
            })
            .collect();
        Self {
            measures: vec![Vec::new(); parts.len()],
            parts,
            clefs: vec![Clef::TREBLE; first],
            keys: vec![None; first],
            time: None,
            count: 0,
            begins_repeat: false,
            doubtful: Vec::new(),
        }
    }

    fn add(
        &mut self,
        line: &Line,
        bars: &[Bar],
        places: &[usize],
        keys: &HashMap<usize, i32>,
        meters: &mut impl Iterator<Item = Solved>,
    ) {
        for (m, bar) in bars.iter().enumerate() {
            let Some(found) = meters.next() else { return };
            let (from, to, end, events) = (bar.from, bar.to, bar.end, &bar.events);
            let inside = |x: f32| x > from - 0.5 && x < to + 0.5;
            let starts = m == 0;
            self.count += 1;
            let last = events.last().map_or(f32::MAX, |i| line.events[*i].x);
            let new_time = Some(found.time).filter(|t| self.time != Some(*t));
            self.time = Some(found.time);
            if found.cost > 3.5 * bar.staves.len().max(1) as f32 {
                self.doubtful.push(self.count);
            }
            for p in 0..self.parts.len() {
                let (n, first) = self.parts[p];
                let mut measure = el("measure").attr("number", self.count);
                if self.begins_repeat {
                    measure.push(barline("left", "heavy-light", Some("forward")));
                }
                let mut attributes = el("attributes");
                if self.count == 1 {
                    attributes.push(text("divisions", QUARTER));
                }
                let of_part = |staff: usize| staff >= first && staff < first + n;
                // The key signature: that at the start of the system, or one in it
                let mut new_key = None;
                for (own, staff) in places.iter().enumerate().filter(|(_, s)| of_part(**s)) {
                    let key = if starts {
                        keys.get(staff).copied()
                    } else {
                        let all = line
                            .keys
                            .iter()
                            .filter(|k| k.staff == own && inside(k.x) && k.x < last);
                        all.last().map(|k| k.is)
                    };
                    let key = key.or(if self.count == 1 { Some(0) } else { None });
                    if let Some(key) = key.filter(|k| self.keys[*staff] != Some(*k)) {
                        self.keys[*staff] = Some(key);
                        new_key.get_or_insert(key);
                    }
                }
                attributes = attributes.with(new_key.map(|k| el("key").with([text("fifths", k)])));
                if let Some((beats, kind)) = new_time {
                    attributes
                        .push(el("time").with([text("beats", beats), text("beat-type", kind)]));
                }
                if self.count == 1 && n > 1 {
                    attributes.push(text("staves", n));
                }
                // Clefs before the first note of the measure
                for staff in first..first + n {
                    let own = places.iter().position(|s| *s == staff);
                    let first_x = own.and_then(|own| {
                        let all = events.iter().map(|i| &line.events[*i]);
                        { all }.find(|e| e.staff == own).map(|e| e.x)
                    });
                    let first_x = first_x.unwrap_or(f32::MAX);
                    let clef = own.and_then(|own| {
                        let all = line
                            .clefs
                            .iter()
                            .filter(|c| c.staff == own && c.x < first_x);
                        all.filter(|c| inside(c.x) || starts && c.x < to).last()
                    });
                    let was = self.clefs[staff];
                    let now = clef.map_or(was, |c| c.is);
                    self.clefs[staff] = now;
                    if now != was || self.count == 1 {
                        attributes.push(clef_el(now, staff - first + 1));
                    }
                }
                if !attributes.inside().is_empty() {
                    measure.push(attributes);
                }
                self.notes(
                    &mut measure,
                    line,
                    places,
                    (first, n),
                    events,
                    &found.places,
                    found.length,
                    (from, to),
                );
                match end {
                    BAR_RPT_R | BAR_RPT_LR => {
                        measure.push(barline("right", "light-heavy", Some("backward")))
                    }
                    BAR_FINALDBL => measure.push(barline("right", "light-heavy", None)),
                    BAR_DOUBLE => measure.push(barline("right", "light-light", None)),
                    _ => {}
                }
                self.measures[p].push(measure);
            }
            self.begins_repeat = matches!(end, BAR_RPT_L | BAR_RPT_LR);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn notes(
        &mut self,
        measure: &mut El,
        line: &Line,
        places: &[usize],
        (first, n): (usize, usize),
        events: &[usize],
        solved: &[Vec<Place>],
        length: i32,
        (from, to): (f32, f32),
    ) {
        let mut written = false;
        for staff in first..first + n {
            let number = staff - first + 1;
            let own = places.iter().position(|s| *s == staff);
            let back = |measure: &mut El, by: i32| {
                if by > 0 {
                    measure.push(el("backup").with([text("duration", by)]));
                }
            };
            let of_staff: Vec<usize> = events
                .iter()
                .copied()
                .filter(|i| Some(line.events[*i].staff) == own)
                .collect();
            let timed: Vec<usize> = of_staff
                .iter()
                .copied()
                .filter(|i| !line.events[*i].grace)
                .collect();
            let places: &[Place] = own.map_or(&[], |o| &solved[o]);
            if written {
                back(measure, length);
            }
            written = true;
            if timed.is_empty() || timed.len() != places.len() {
                let rest =
                    el("note").with([el("rest").attr("measure", "yes"), text("duration", length)]);
                let mut rest = rest.with([text("voice", (number - 1) * 4 + 1)]);
                if n > 1 {
                    rest.push(text("staff", number));
                }
                measure.push(rest);
                continue;
            }
            // Accidentals hold until the barline, for all voices of the staff.
            let pitches = self.pitches(line, own.unwrap_or(0), staff, &of_staff, (from, to));
            let voices = places.iter().map(|p| p.voice).max().unwrap_or(0) + 1;
            let mut any = false;
            for voice in 0..voices {
                let ours: Vec<(usize, &Place)> = timed
                    .iter()
                    .copied()
                    .zip(places)
                    .filter(|(_, p)| p.voice == voice)
                    .collect();
                if ours.is_empty() {
                    continue;
                }
                if any {
                    back(measure, length);
                }
                any = true;
                let tag = (number - 1) * 4 + voice + 1;
                let mut now = 0;
                for (k, (i, place)) in ours.iter().enumerate() {
                    let e = &line.events[*i];
                    if place.start > now {
                        let skip = el("forward")
                            .with([text("duration", place.start - now), text("voice", tag)]);
                        measure.push(if n > 1 {
                            skip.with([text("staff", number)])
                        } else {
                            skip
                        });
                    } else if place.start < now {
                        back(measure, now - place.start);
                    }
                    now = place.start + place.ticks;
                    // What is under it: a dynamic, and the start of a hairpin
                    let next = ours.get(k + 1).map_or(to, |(j, _)| line.events[*j].x);
                    if voice == 0 {
                        for d in self.directions(
                            line,
                            own,
                            e.x,
                            if k == 0 { from } else { e.x - 1.2 * SPACE },
                            next,
                        ) {
                            measure.push(if n > 1 {
                                d.with([text("staff", number)])
                            } else {
                                d
                            });
                        }
                    }
                    // Grace notes right before it
                    let previous = k.checked_sub(1).map_or(from, |k| line.events[ours[k].0].x);
                    let same = |g: &Event| {
                        g.stem.map(|s| s.up) == e.stem.map(|s| s.up) || voices == 1 || voice == 0
                    };
                    for g in of_staff.iter().copied() {
                        let grace = &line.events[g];
                        if grace.grace && grace.x > previous && grace.x < e.x && same(grace) {
                            self.chord(measure, line, g, None, &pitches, (tag, number, n), "");
                        }
                    }
                    let group: Vec<usize> = match e.group {
                        Some(group) => {
                            let all = ours
                                .iter()
                                .filter(|(j, _)| line.events[*j].group == Some(group));
                            all.map(|o| o.0).collect()
                        }
                        None => Vec::new(),
                    };
                    let beam = match group.iter().position(|j| j == i) {
                        Some(_) if group.len() < 2 => "",
                        Some(0) => "begin",
                        Some(p) if p + 1 == group.len() => "end",
                        Some(_) => "continue",
                        None => "",
                    };
                    self.chord(
                        measure,
                        line,
                        *i,
                        Some(place),
                        &pitches,
                        (tag, number, n),
                        beam,
                    );
                }
                if now > length {
                    back(measure, now - length);
                } else if now < length {
                    let skip =
                        el("forward").with([text("duration", length - now), text("voice", tag)]);
                    measure.push(if n > 1 {
                        skip.with([text("staff", number)])
                    } else {
                        skip
                    });
                }
            }
        }
    }

    /// The pitch of each head: step from C0, and how much higher
    fn pitches(
        &mut self,
        line: &Line,
        own: usize,
        staff: usize,
        events: &[usize],
        (from, to): (f32, f32),
    ) -> HashMap<(usize, usize), (i32, i32)> {
        let key = self.keys[staff].unwrap_or(0);
        let mut now: HashMap<i32, i32> = HashMap::new();
        let mut found = HashMap::new();
        let changes: Vec<&At<Clef>> = line
            .clefs
            .iter()
            .filter(|c| c.staff == own && c.x > from && c.x < to)
            .collect();
        for &i in events {
            let e = &line.events[i];
            if let Some(c) = changes.iter().rfind(|c| c.x < e.x) {
                self.clefs[staff] = c.is;
            }
            let marks = line.marks.get(&i);
            let middle = self.clefs[staff].middle();
            for (h, head) in e.heads.iter().enumerate() {
                let step = middle + head.step;
                if let Some(a) = marks.and_then(|m| m.accidentals.get(&h)) {
                    let alter = match a {
                        Symbol::Sharp => 1,
                        Symbol::Flat => -1,
                        Symbol::DoubleSharp => 2,
                        Symbol::DoubleFlat => -2,
                        _ => 0,
                    };
                    now.insert(step, alter);
                }
                let alter = now.get(&step).copied().unwrap_or_else(|| in_key(key, step));
                found.insert((i, h), (step, alter));
            }
        }
        // A clef after the last note is for the next measure.
        if let Some(c) = changes.last() {
            self.clefs[staff] = c.is;
        }
        found
    }

    fn directions(&self, line: &Line, own: Option<usize>, x: f32, from: f32, to: f32) -> Vec<El> {
        let mut found = Vec::new();
        let place = |what: El, y: f32, s: usize| {
            let staff = &line.system.staves[s];
            let above = y < staff.y_at(x);
            let new = el("direction").attr("placement", if above { "above" } else { "below" });
            new.with([el("direction-type").with([what])])
        };
        for (d, y) in &line.dynamics {
            if Some(d.staff) == own && d.x > from && d.x < to - 1.2 * SPACE {
                found.push(place(el("dynamics").with([el(d.is)]), *y, d.staff));
            }
        }
        for h in &line.hairpins {
            let staves = line.system.staves.iter().enumerate();
            // It is for the staff above it, if it is between two.
            let staff = staves
                .filter(|(_, s)| s.y_at(h.from) < h.y)
                .last()
                .map_or(0, |s| s.0);
            if Some(staff) != own {
                continue;
            }
            if h.to > from && h.to <= to - 1.2 * SPACE {
                found.push(place(el("wedge").attr("type", "stop"), h.y, staff));
            }
            if h.from > from && h.from <= to - 1.2 * SPACE {
                let kind = if h.louder { "crescendo" } else { "diminuendo" };
                found.push(place(el("wedge").attr("type", kind), h.y, staff));
            }
        }
        found
    }

    #[allow(clippy::too_many_arguments)]
    fn chord(
        &self,
        measure: &mut El,
        line: &Line,
        i: usize,
        place: Option<&Place>,
        pitches: &HashMap<(usize, usize), (i32, i32)>,
        (voice, number, staves): (usize, usize, usize),
        beam: &str,
    ) {
        let e = &line.events[i];
        let none = Marks::default();
        let marks = line.marks.get(&i).unwrap_or(&none);
        let ticks = place.map(|p| p.ticks);
        // It can have been understood in another way than it looked.
        let (value, dots, triplet) = match ticks {
            Some(t) => looks_of(t).unwrap_or((e.value, e.dots, false)),
            None => (e.value.max(8), 0, false),
        };
        let heads = e
            .heads
            .iter()
            .enumerate()
            .map(Some)
            .chain(e.heads.is_empty().then_some(None));
        for (n, head) in heads.enumerate() {
            let mut note = el("note");
            if place.is_none() {
                note.push(el("grace"));
            }
            if n > 0 {
                note.push(el("chord"));
            }
            match head {
                Some((h, _)) => {
                    let (step, alter) = pitches.get(&(i, h)).copied().unwrap_or((34, 0));
                    let letter = ["C", "D", "E", "F", "G", "A", "B"][step.rem_euclid(7) as usize];
                    let percussion = e.staff < self.clefs.len() && self.clefs[e.staff].sign == 'P';
                    let mut pitch = el(if percussion { "unpitched" } else { "pitch" });
                    pitch.push(text(
                        if percussion { "display-step" } else { "step" },
                        letter,
                    ));
                    if alter != 0 && !percussion {
                        pitch.push(text("alter", alter));
                    }
                    pitch.push(text(
                        if percussion {
                            "display-octave"
                        } else {
                            "octave"
                        },
                        step.div_euclid(7),
                    ));
                    note.push(pitch);
                }
                None => note.push(el("rest")),
            }
            if let Some(t) = ticks {
                note.push(text("duration", t));
            }
            let ties: Vec<bool> = match head {
                Some((h, _)) => marks
                    .ties
                    .iter()
                    .filter(|t| t.0 == h)
                    .map(|t| t.1)
                    .collect(),
                None => Vec::new(),
            };
            let word = |starts: bool| if starts { "start" } else { "stop" };
            for starts in &ties {
                note.push(el("tie").attr("type", word(*starts)));
            }
            note.push(text("voice", voice));
            let name = match value {
                1 => "whole",
                2 => "half",
                4 => "quarter",
                8 => "eighth",
                16 => "16th",
                32 => "32nd",
                64 => "64th",
                _ => "128th",
            };
            note.push(text("type", name));
            for _ in 0..dots {
                note.push(el("dot"));
            }
            if let Some(a) = head.and_then(|(h, _)| marks.accidentals.get(&h)) {
                let name = match a {
                    Symbol::Sharp => "sharp",
                    Symbol::Flat => "flat",
                    Symbol::DoubleSharp => "double-sharp",
                    Symbol::DoubleFlat => "flat-flat",
                    _ => "natural",
                };
                note.push(text("accidental", name));
            }
            if triplet {
                note.push(
                    el("time-modification")
                        .with([text("actual-notes", 3), text("normal-notes", 2)]),
                );
            }
            if let Some(stem) = e.stem {
                note.push(text("stem", if stem.up { "up" } else { "down" }));
            }
            if head.is_some_and(|(_, h)| h.what == Symbol::X) {
                note.push(text("notehead", "x"));
            }
            if staves > 1 {
                note.push(text("staff", number));
            }
            if n == 0 && !beam.is_empty() && value >= 8 {
                note.push(text("beam", beam).attr("number", 1));
            }
            let mut notations = el("notations");
            for starts in &ties {
                notations.push(el("tied").attr("type", word(*starts)));
            }
            if n == 0 {
                for (number, starts) in &marks.slurs {
                    let slur = el("slur").attr("type", word(*starts));
                    notations.push(slur.attr("number", (number - 1) % 6 + 1));
                }
                let of = |all: &[(Symbol, &'static str)]| {
                    let all = all.iter().filter(|(s, _)| marks.signs.contains(s));
                    all.map(|(_, name)| el(name)).collect::<Vec<_>>()
                };
                let ornaments = of(&[
                    (Symbol::Trill, "trill-mark"),
                    (Symbol::Mordent, "inverted-mordent"),
                    (Symbol::Turn, "turn"),
                ]);
                let articulations = of(&[
                    (Symbol::Staccato, "staccato"),
                    (Symbol::Accent, "accent"),
                    (Symbol::Tenuto, "tenuto"),
                    (Symbol::Marcato, "strong-accent"),
                ]);
                for (name, all) in [("ornaments", ornaments), ("articulations", articulations)] {
                    if !all.is_empty() {
                        notations.push(el(name).with(all));
                    }
                }
                notations = notations.with(of(&[(Symbol::Fermata, "fermata")]));
            }
            if !notations.inside().is_empty() {
                note.push(notations);
            }
            measure.push(note);
        }
    }

    fn finish(self) -> String {
        let mut root = el("score-partwise").attr("version", "4.0");
        let encoding = el("encoding").with([text("software", "Nightingale")]);
        root.push(el("identification").with([encoding]));
        let mut list = el("part-list");
        for p in 1..=self.parts.len() {
            let id = format!("P{p}");
            list.push(
                el("score-part")
                    .attr("id", id)
                    .with([text("part-name", format!("Part {p}"))]),
            );
        }
        root.push(list);
        for (p, measures) in self.measures.into_iter().enumerate() {
            root.push(el("part").attr("id", format!("P{}", p + 1)).with(measures));
        }
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        root.write(&mut out, 0);
        out
    }
}

/// The note value, dots and triplet that so many ticks are
fn looks_of(ticks: i32) -> Option<(i32, i32, bool)> {
    let plain = |ticks: i32| {
        let values = (0..8).map(|k| 1 << k);
        let mut all = values.flat_map(|v| (0..3).map(move |d| (v, d)));
        all.find(|(v, dots)| {
            let whole = 4 * QUARTER / v;
            whole + (1..=*dots).map(|d| whole >> d).sum::<i32>() == ticks
        })
    };
    match plain(ticks) {
        Some((v, d)) => Some((v, d, false)),
        None => plain(ticks * 3 / 2).map(|(v, d)| (v, d, true)),
    }
}

/// What a key signature does to a note
fn in_key(key: i32, step: i32) -> i32 {
    const SHARPS: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    let at = SHARPS
        .iter()
        .position(|s| *s == step.rem_euclid(7))
        .unwrap_or(0) as i32;
    if key > at {
        1
    } else if -key > 6 - at {
        -1
    } else {
        0
    }
}

fn clef_el(clef: Clef, number: usize) -> El {
    let sign = match clef.sign {
        'P' => "percussion".to_string(),
        c => c.to_string(),
    };
    let new = el("clef")
        .attr("number", number)
        .with([text("sign", sign), text("line", clef.line)]);
    match clef.octave {
        0 => new,
        n => new.with([text("clef-octave-change", n)]),
    }
}

fn barline(place: &str, style: &str, repeat: Option<&str>) -> El {
    let new = el("barline")
        .attr("location", place)
        .with([text("bar-style", style)]);
    new.with(repeat.map(|r| el("repeat").attr("direction", r)))
}
