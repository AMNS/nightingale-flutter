//! When things are in a score, by its tempo marks, and by what musicians make of the words and signs
//! for tempo.
//!
//! OG follows only metronome marks. Here, the tempo also changes little by little after `rit.`,
//! `rall.`, `accel.` and the like, and a fermata holds what it is on. A gradual change goes on as
//! far as the next tempo mark, `a tempo`, fermata or double bar, but for no more than four
//! measures. Then the tempo is what it was.

use super::performance::{time_scale, DEFAULT_TEMPO, QUARTER};
use crate::basic_types::Link;
use crate::defs::{BAR_LAST, BAR_SINGLE};
use crate::draw::line_look::LineLook;
use crate::edit::marks::MOD_FERMATA;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::GraphicType;
use crate::time_stamps::calc_note_l_dur;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How often a gradual change goes on, in ticks: at each sixteenth
const STEP: i64 = QUARTER / 4;
/// The most measures that a gradual change is for
const MOST_MEASURES: usize = 4;
/// How long a fermata holds: what it is on is twice as long, as far as this goes
const HELD: i64 = 2 * QUARTER;

/// Converts PDUR ticks to milliseconds (`MakeTConvertTable` and `PDur2RealTime`).
#[derive(Debug)]
struct Clock {
    /// From this many ticks, which are this many milliseconds, this is the tempo.
    tempi: Vec<(i64, f64, i64)>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            tempi: vec![(0, 0.0, DEFAULT_TEMPO as i64 * QUARTER)],
        }
    }
}

impl Clock {
    fn milliseconds(&self, ticks: i64) -> f64 {
        let at = self.tempi.iter().rposition(|(t, _, _)| *t <= ticks);
        let (from, ms, scale) = self.tempi[at.unwrap_or(0)];
        ms + (ticks - from) as f64 * 60_000.0 / scale as f64
    }

    fn change(&mut self, ticks: i64, scale: i64) {
        let ms = self.milliseconds(ticks);
        self.tempi.push((ticks, ms, scale));
    }
}

/// What a word says about the tempo
#[derive(Debug, Clone, Copy, PartialEq)]
enum Word {
    /// A gradual change, to this many times the tempo
    Gradual(f64),
    /// Back to what it was, or to that of the start
    ATempo,
    TempoPrimo,
}

impl Word {
    fn read(text: &str) -> Option<Self> {
        let text = text.to_lowercase();
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
        match words.as_slice() {
            ["a", "tempo"] | ["in", "tempo"] | ["tempo"] => return Some(Self::ATempo),
            ["tempo", "i" | "1" | "primo"] | ["tempo", "1o" | "1º" | "iº"] => {
                return Some(Self::TempoPrimo)
            }
            _ => {}
        }
        let mut slower = None;
        let mut much = 0;
        for word in words {
            match word {
                "rit" | "ritard" | "ritardando" | "riten" | "ritenuto" | "rall" | "rallent"
                | "rallentando" | "allarg" | "allargando" | "calando" | "slowing" => {
                    slower = Some(true)
                }
                "accel" | "accelerando" | "stringendo" | "affrett" | "affrettando" => {
                    slower = Some(false)
                }
                "poco" => much = -1,
                "molto" => much = 1,
                "a" | "un" | "e" | "ed" | "dim" | "cresc" | "sempre" | "down" => {}
                _ => return None,
            }
        }
        Some(Self::Gradual(match (slower?, much) {
            (true, -1) => 0.85,
            (true, 0) => 0.7,
            (true, _) => 0.5,
            (false, -1) => 1.15,
            (false, 0) => 1.3,
            (false, _) => 1.6,
        }))
    }
}

/// A gradual change between two times
#[derive(Debug, Clone, Copy, PartialEq)]
struct Change {
    start: i64,
    end: i64,
    from: f64,
    to: f64,
}

/// What a score has about tempo, all by times in ticks
#[derive(Debug, Default)]
struct Marks {
    /// Metronome marks, in ticks per minute
    scales: BTreeMap<i64, i64>,
    words: Vec<(i64, Word)>,
    /// Until when dashed lines and the like go, by when they begin
    lines: BTreeMap<i64, i64>,
    measures: BTreeSet<i64>,
    /// Double bars and the like
    sections: BTreeSet<i64>,
    /// From when until when fermatas hold
    held: Vec<(i64, i64)>,
    end: i64,
}

impl Marks {
    /// `all` is whether to look for more than metronome marks.
    fn of(score: &InterpretedScore, all: bool) -> Self {
        let mut marks = Self::default();
        let mut places = HashMap::<Link, i64>::new();
        let mut texts = Vec::new();
        let mut lines = Vec::new();
        let mut syncs = BTreeSet::new();
        // Until when the notes with fermatas are, by when they begin
        let mut fermatas = BTreeMap::<i64, i64>::new();
        let mut measure = 0;
        // A tempo is in effect from the next sync on.
        let (mut next, mut next_words) = (None, Vec::new());
        for obj in score.walk() {
            let key = &obj.header.first_sub_obj;
            match &obj.data {
                ObjData::Measure(m) => {
                    measure = m.l_time_stamp.max(0) as i64;
                    places.insert(obj.index, measure);
                    marks.measures.insert(measure);
                    let sub = score.measures.get(key).and_then(|s| s.first());
                    let kind = sub.map_or(BAR_SINGLE, |s| s.header.sub_type as u8);
                    if (BAR_SINGLE + 1..=BAR_LAST).contains(&kind) {
                        marks.sections.insert(measure);
                    }
                }
                ObjData::Tempo(t) => {
                    next = time_scale(t).or(next);
                    let verbal = score.tempo_strings.get(&obj.index).map(|s| &s.0);
                    next_words.extend(verbal.and_then(|v| Word::read(v)));
                }
                ObjData::Graphic(g) if g.graphic_type == GraphicType::GrString as i8 => {
                    let word = score.graphic_strings.get(key).and_then(|t| Word::read(t));
                    texts.extend(word.map(|w| (g.first_obj, w)));
                }
                ObjData::Graphic(g)
                    if g.graphic_type == GraphicType::GrDraw as i8
                        && LineLook::of(g) != LineLook::Solid =>
                {
                    lines.push((g.first_obj, g.last_obj));
                }
                ObjData::Sync(s) => {
                    let now = measure + s.time_stamp as i64;
                    places.insert(obj.index, now);
                    syncs.insert(now);
                    if let Some(scale) = next.take() {
                        marks.scales.insert(now, scale);
                    }
                    marks.words.extend(next_words.drain(..).map(|w| (now, w)));
                    for n in score.notes.get(key).into_iter().flatten().filter(|_| all) {
                        let end = now + calc_note_l_dur(score, n, obj.index).max(0) as i64;
                        marks.end = marks.end.max(end);
                        let mods = score.modnrs.get(&n.first_mod);
                        let mut mods = mods.filter(|_| n.first_mod != 0).into_iter().flatten();
                        if mods.any(|m| m.visible && m.mod_code == MOD_FERMATA) {
                            let until = fermatas.entry(now).or_insert(end);
                            *until = end.max(*until);
                        }
                    }
                }
                _ => {}
            }
        }
        let texts = texts.into_iter();
        marks
            .words
            .extend(texts.filter_map(|(at, word)| Some((*places.get(&at)?, word))));
        marks.words.sort_by_key(|w| w.0);
        for (from, to) in lines {
            if let (Some(&from), Some(&to)) = (places.get(&from), places.get(&to)) {
                let end = syncs.range(to + 1..).next().copied().unwrap_or(marks.end);
                marks.lines.insert(from, end);
            }
        }
        // Not what others play meanwhile, but the last of it
        marks.held = fermatas
            .into_iter()
            .filter_map(|(start, end)| {
                let last = *syncs.range(start..end).next_back()?;
                Some((last.max(end - HELD), end))
            })
            .collect();
        marks
    }

    fn changes(&self) -> Vec<Change> {
        let mut changes: Vec<Change> = Vec::new();
        for &(start, word) in &self.words {
            let Word::Gradual(times) = word else {
                continue;
            };
            // On many staves
            if changes.last().is_some_and(|c| c.start == start) {
                continue;
            }
            let after = start + 1..;
            // A line after it says how long it is.
            let line = self.lines.get(&start).copied();
            let most = self.measures.range(after.clone()).nth(MOST_MEASURES - 1);
            let ends = [
                self.scales.range(after.clone()).next().map(|s| *s.0),
                self.words.iter().map(|w| w.0).find(|t| *t > start),
                self.sections.range(after).next().copied(),
                self.held.iter().map(|h| h.1).find(|t| *t > start),
                most.filter(|_| line.is_none()).copied(),
                Some(self.end),
                line,
            ];
            let end = ends.into_iter().flatten().min().unwrap_or(start);
            if end <= start {
                continue;
            }
            // It can go on from another.
            let before = changes.last().filter(|c| c.end == start);
            let before = before.filter(|_| !self.scales.contains_key(&start));
            let from = before.map_or(1.0, |c| c.to);
            changes.push(Change {
                start,
                end,
                from,
                to: from * times,
            });
        }
        changes
    }

    fn clock(mut self) -> Clock {
        let usual = DEFAULT_TEMPO as i64 * QUARTER;
        let first = self.scales.first_key_value().map(|s| *s.1);
        for (time, word) in &self.words {
            if *word == Word::TempoPrimo {
                self.scales.entry(*time).or_insert(first.unwrap_or(usual));
            }
        }
        let changes = self.changes();
        let mut times: BTreeSet<i64> = self.scales.keys().copied().collect();
        for c in &changes {
            times.extend((c.start..c.end).step_by(STEP as usize));
            times.insert(c.end);
        }
        times.extend(self.held.iter().flat_map(|h| [h.0, h.1]));
        let mut clock = Clock::default();
        let mut last = usual;
        for time in times {
            let scale = self.scales.range(..=time).next_back();
            let scale = scale.map_or(usual, |s| *s.1) as f64;
            let change = changes.iter().rfind(|c| c.start <= time && time < c.end);
            let change = change.map_or(1.0, |c| {
                let middle = (time + STEP / 2 - c.start).min(c.end - c.start) as f64;
                c.from + (c.to - c.from) * middle / (c.end - c.start) as f64
            });
            let is_held = self.held.iter().any(|h| (h.0..h.1).contains(&time));
            let held = if is_held { 0.5 } else { 1.0 };
            let scale = (scale * change * held).round() as i64;
            if scale != last {
                clock.change(time, scale.max(1));
                last = scale;
            }
        }
        clock
    }
}

/// When things are in a score
#[derive(Debug)]
pub(crate) struct Tempi(Clock);

impl Tempi {
    /// With these tempi, in ticks per minute from some ticks on
    pub(crate) fn from_changes(changes: &[(i64, i64)]) -> Self {
        let mut clock = Clock::default();
        for (time, scale) in changes {
            clock.change(*time, *scale);
        }
        Self(clock)
    }

    /// The tempi between two times in ticks, with the one at the first
    pub(crate) fn changes(&self, from: i64, to: i64) -> Vec<(i64, i64)> {
        let later = self.0.tempi.iter().map(|t| (t.0, t.2));
        let later = later.filter(|t| t.0 > from && t.0 < to);
        std::iter::once((from, self.scale_at(from)))
            .chain(later)
            .collect()
    }

    /// As it is played
    pub(crate) fn of(score: &InterpretedScore) -> Self {
        let all = crate::prefs::with(|p| p.expression);
        Self(match all {
            true => Marks::of(score, true).clock(),
            false => return Self::marked(score),
        })
    }

    /// By metronome marks alone
    pub(crate) fn marked(score: &InterpretedScore) -> Self {
        let mut marks = Marks::of(score, false);
        marks.words.clear();
        Self(marks.clock())
    }

    /// Milliseconds from the start of the score to a time in ticks
    pub(crate) fn milliseconds(&self, ticks: i64) -> f64 {
        self.0.milliseconds(ticks)
    }

    /// And the other way around
    pub(crate) fn ticks(&self, ms: f64) -> f64 {
        let at = self.0.tempi.iter().rposition(|(_, t, _)| *t <= ms);
        let (from, start, scale) = self.0.tempi[at.unwrap_or(0)];
        from as f64 + (ms - start) * scale as f64 / 60_000.0
    }

    /// `Tempo2TimeScale`: ticks per minute at a time
    pub(crate) fn scale_at(&self, ticks: i64) -> i64 {
        let at = self.0.tempi.iter().rfind(|(t, _, _)| *t <= ticks);
        at.map_or(DEFAULT_TEMPO as i64 * QUARTER, |t| t.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Word::*;

    #[test]
    fn words_are_read() {
        for (text, word) in [
            ("rit.", Gradual(0.7)),
            ("rit.     -     -     -", Gradual(0.7)),
            ("poco rall.", Gradual(0.85)),
            ("Molto ritardando", Gradual(0.5)),
            ("poco a poco accel.", Gradual(1.15)),
            ("dim. e rit.", Gradual(0.7)),
            ("a tempo", ATempo),
            ("Tempo I", TempoPrimo),
            ("Tempo primo", TempoPrimo),
        ] {
            assert_eq!(Word::read(text), Some(word), "{text}");
        }
        for text in [
            "",
            "a",
            "poco",
            "Tempo di valse",
            "Ritz",
            "rit. until letter B",
            "dim.",
        ] {
            assert_eq!(Word::read(text), None, "{text}");
        }
    }

    /// Measures of four quarters, at 100 of them a minute: 600 ms each
    fn marks(words: &[(i64, Word)]) -> Marks {
        Marks {
            words: words.to_vec(),
            measures: (0..8).map(|i| i * 4 * QUARTER).collect(),
            end: 32 * QUARTER,
            ..Marks::default()
        }
    }

    /// How long each quarter of a measure is, in ms
    fn quarters(clock: &Clock, measure: i64) -> [i32; 4] {
        let ms = |q: i64| clock.milliseconds((4 * measure + q) * QUARTER);
        [0, 1, 2, 3].map(|q| (ms(q + 1) - ms(q)).round() as i32)
    }

    #[test]
    fn a_ritardando_goes_on_to_a_tempo() {
        let bar = 4 * QUARTER;
        let clock = marks(&[(bar, Gradual(0.5)), (2 * bar, ATempo)]).clock();
        assert_eq!(quarters(&clock, 0), [600; 4]);
        assert_eq!(quarters(&clock, 2), [600; 4]);
        let slower = quarters(&clock, 1);
        assert!(
            slower.is_sorted() && slower[0] > 620 && slower[3] < 1200,
            "{slower:?}"
        );
        // Without anything after it, for four measures
        let clock = marks(&[(bar, Gradual(0.5))]).clock();
        assert!(quarters(&clock, 4)[3] > 1100);
        assert_eq!(quarters(&clock, 5), [600; 4]);
        // As far as a double bar, and to the end of the piece
        let mut section = marks(&[(bar, Gradual(0.5)), (6 * bar, Gradual(0.5))]);
        section.sections.insert(3 * bar);
        let clock = section.clock();
        assert!(quarters(&clock, 2)[3] > 1100 && quarters(&clock, 7)[3] > 1100);
        assert_eq!(quarters(&clock, 3), [600; 4]);
    }

    #[test]
    fn tempo_marks_end_changes() {
        let bar = 4 * QUARTER;
        let mut faster = marks(&[(bar, Gradual(1.3)), (4 * bar, TempoPrimo)]);
        faster.scales = [(0, 60 * QUARTER), (2 * bar, 120 * QUARTER)].into();
        let clock = faster.clock();
        assert_eq!(quarters(&clock, 0), [1000; 4]);
        assert!(quarters(&clock, 1)[3] < 800);
        assert_eq!(quarters(&clock, 3), [500; 4]);
        assert_eq!(quarters(&clock, 4), [1000; 4]);
    }

    #[test]
    fn fermatas_hold() {
        let mut held = marks(&[]);
        held.held = vec![(2 * QUARTER, 4 * QUARTER)];
        let clock = held.clock();
        assert_eq!(quarters(&clock, 0), [600, 600, 1200, 1200]);
        assert_eq!(quarters(&clock, 1), [600; 4]);
    }
}
