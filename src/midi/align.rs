//! Finding the barlines of a score in a recording of it (#190).
//!
//! How strong each of the twelve pitch classes is, and where notes begin, is compared with the notes of the
//! score. Dynamic time warping finds the best way through both, whatever the tempo does. Repeats may be
//! left out by the players, so each way of doing that is tried. Then each barline goes to where the notes
//! near it begin.

use super::performance::{Performance, PlayedNote};
use super::recording::Bar;
use rustfft::{num_complex::Complex32, FftPlanner};

/// Samples per second that are looked at
const RATE: f32 = 22_050.0;
/// Of a spectrum, in samples. Long ones tell low notes apart, and short ones when a note begins.
const LONG: usize = 4096;
const SHORT: usize = 2048;
/// From one to the next, in samples: about 46 and 12 milliseconds
const COARSE: usize = 1024;
const FINE: usize = 256;
/// MIDI notes that are told apart
const LOWEST: usize = 36;
const PITCHES: usize = 72;
/// How many repeats may be left out or not, each by itself
const MOST_REPEATS: usize = 4;

/// A barline that was found
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// Which of the bars it is
    pub bar: usize,
    /// In milliseconds
    pub at: f64,
    /// How clearly notes begin there: from 0 for not at all. Below 1 it is worth a look.
    pub sure: f64,
}

/// Find the barlines of `bars`, where `performance` has the notes, in a recording with one channel. `None` if
/// there is nothing to compare.
pub fn find(
    performance: &Performance,
    bars: &[Bar],
    sound: &[f32],
    rate: u32,
) -> Option<Vec<Found>> {
    let sound = at_rate(sound, rate as f32);
    let heard = classes(&strengths(&sound, LONG, COARSE));
    if heard.len() < 8 || bars.len() < 2 || performance.notes.is_empty() {
        return None;
    }
    let ways = without_repeats(bars);
    let ways = ways.into_iter().map(|played| {
        let line = Line::of(performance, bars, played);
        let (cost, way) = warp(&line.classes(), &heard);
        (cost, line, way)
    });
    let (_, line, way) = ways.min_by(|a, b| a.0.total_cmp(&b.0))?;
    let mut found = refine(&line, &way, &sound);
    // The end of what is played is that of the piece, whatever repeats there were.
    if let Some(end) = found.last_mut() {
        end.bar = bars.len() - 1;
    }
    Some(found)
}

/// To `RATE`, by the nearest samples after smoothing
fn at_rate(sound: &[f32], rate: f32) -> Vec<f32> {
    let step = rate / RATE;
    if (step - 1.0).abs() < 1e-6 {
        return sound.to_vec();
    }
    let count = (sound.len() as f32 / step) as usize;
    let one = |i: usize| {
        let (from, to) = (i as f32 * step, (i + 1) as f32 * step);
        let all = &sound[(from as usize).min(sound.len() - 1)..];
        let n = ((to - from).ceil() as usize).clamp(1, all.len());
        all[..n].iter().sum::<f32>() / n as f32
    };
    (0..count).map(one).collect()
}

/// How strong each pitch is, every `hop` samples, as loudness is heard
fn strengths(sound: &[f32], size: usize, hop: usize) -> Vec<[f32; PITCHES]> {
    let fft = FftPlanner::new().plan_fft_forward(size);
    let window: Vec<f32> = (0..size)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
        .collect();
    // Which bins are of a pitch: those nearest it, or at least one
    let bins: Vec<(usize, usize)> = (0..PITCHES)
        .map(|p| {
            let bin = |semitones: f32| {
                let key = (LOWEST + p) as f32 + semitones;
                440.0 * 2f32.powf((key - 69.0) / 12.0) * size as f32 / RATE
            };
            let from = bin(-0.4).round() as usize;
            (from, (bin(0.4).round() as usize).max(from))
        })
        .collect();
    let mut all: Vec<[f32; PITCHES]> = Vec::with_capacity(sound.len() / hop + 1);
    let mut buffer = vec![Complex32::default(); size];
    for middle in (0..sound.len()).step_by(hop) {
        for (i, b) in buffer.iter_mut().enumerate() {
            let sample = (middle + i)
                .checked_sub(size / 2)
                .and_then(|i| sound.get(i));
            *b = Complex32::new(sample.copied().unwrap_or(0.0) * window[i], 0.0);
        }
        fft.process(&mut buffer);
        let of = |p: usize| {
            let (from, to) = bins[p];
            let power = buffer[from..=to].iter().map(|c| c.norm_sqr());
            power.fold(0.0, f32::max).sqrt()
        };
        all.push(std::array::from_fn(of));
    }
    // By the usual strength, so that soft and loud recordings are alike
    let mut each: Vec<f32> = all.iter().flatten().copied().filter(|s| *s > 0.0).collect();
    let middle = each.len() / 2;
    let usual = match each.is_empty() {
        true => 1.0,
        false => *each.select_nth_unstable_by(middle, f32::total_cmp).1,
    };
    for s in all.iter_mut().flatten() {
        *s = (1.0 + 3.0 * *s / usual).ln();
    }
    all
}

/// The twelve pitch classes, and how much louder each has got
type Classes = [f32; 24];

fn classes(strengths: &[[f32; PITCHES]]) -> Vec<Classes> {
    let fold = |s: &[f32; PITCHES]| {
        let mut all = [0.0; 12];
        for (p, s) in s.iter().enumerate() {
            all[(LOWEST + p) % 12] += s;
        }
        all
    };
    let folded: Vec<[f32; 12]> = strengths.iter().map(fold).collect();
    let with_rise = |i: usize| {
        let before = folded[i.saturating_sub(1)];
        (
            folded[i],
            std::array::from_fn(|c| (folded[i][c] - before[c]).max(0.0)),
        )
    };
    even((0..folded.len()).map(with_rise).collect())
}

/// Each as long as the others, and the rises by how large they usually are where notes begin
fn even(all: Vec<([f32; 12], [f32; 12])>) -> Vec<Classes> {
    let most = |r: &[f32; 12]| r.iter().copied().fold(0.0, f32::max);
    let mut rises: Vec<f32> = all.iter().map(|a| most(&a.1)).collect();
    rises.sort_by(f32::total_cmp);
    let large = rises
        .get(rises.len() * 19 / 20)
        .copied()
        .unwrap_or(1.0)
        .max(1e-6);
    let one = |(now, rise): ([f32; 12], [f32; 12])| {
        let least = now.iter().copied().fold(f32::MAX, f32::min);
        let now = now.map(|n| n - least);
        let length = now.iter().map(|n| n * n).sum::<f32>().sqrt().max(1e-6);
        let mut new: Classes = [0.0; 24];
        for c in 0..12 {
            new[c] = now[c] / length;
            new[12 + c] = 0.7 * (rise[c] / large).min(1.5);
        }
        let length = new.iter().map(|n| n * n).sum::<f32>().sqrt().max(1e-6);
        new.map(|n| n / length)
    };
    all.into_iter().map(one).collect()
}

/// The ways to play a piece: with all its repeats, and without one or more of them. Each has the bars that
/// are played, without the last, which is the end.
fn without_repeats(bars: &[Bar]) -> Vec<Vec<usize>> {
    let all: Vec<usize> = (0..bars.len() - 1).collect();
    // Bars in a row that were all played before
    let runs: Vec<&[usize]> = all
        .chunk_by(|a, b| (bars[*a].time > 1) == (bars[*b].time > 1))
        .filter(|run| bars[run[0]].time > 1)
        .collect();
    let many = 1usize << runs.len().min(MOST_REPEATS);
    let way = |without: usize| {
        let is_out = |bar: &usize| {
            let run = runs.iter().position(|r| r.contains(bar));
            run.is_some_and(|r| without >> r.min(MOST_REPEATS - 1) & 1 == 1)
        };
        all.iter().copied().filter(|b| !is_out(b)).collect()
    };
    (0..many).map(way).collect()
}

/// A way to play the piece: its bars and notes one after the other, in seconds
struct Line {
    /// Each bar, and when it begins
    bars: Vec<(usize, f64)>,
    notes: Vec<(u8, f64, f64)>,
    end: f64,
}

impl Line {
    fn of(performance: &Performance, bars: &[Bar], played: Vec<usize>) -> Self {
        let mut new = Self {
            bars: Vec::new(),
            notes: Vec::new(),
            end: 0.0,
        };
        for bar in played {
            let (from, to) = (bars[bar].start, bars[bar + 1].start);
            new.bars.push((bar, new.end));
            let is_in = |n: &&PlayedNote| (from - 1.0..to - 1.0).contains(&n.start);
            new.notes
                .extend(performance.notes.iter().filter(is_in).map(|n| {
                    let start = new.end + (n.start - from) / 1000.0;
                    (n.key, start, start + (n.end - n.start) / 1000.0)
                }));
            new.end += (to - from).max(0.0) / 1000.0;
        }
        new
    }

    /// What should be heard, as `classes` has it
    fn classes(&self) -> Vec<Classes> {
        let step = COARSE as f64 / RATE as f64;
        let count = (self.end / step).ceil().max(1.0) as usize;
        let mut all = vec![([0.0f32; 12], [0.0f32; 12]); count];
        for &(key, start, end) in &self.notes {
            let from = (start / step).round() as usize;
            let to = ((end / step).round() as usize).clamp(from + 1, count.max(from + 1));
            // A note has its octave, and the fifth above that.
            for (up, part) in [(0, 1.0), (7, 0.3)] {
                let class = (key as usize + up) % 12;
                for frame in all.iter_mut().take(to).skip(from) {
                    frame.0[class] += part;
                }
                for frame in all.iter_mut().skip(from).take(2) {
                    frame.1[class] += part;
                }
            }
        }
        even(all)
    }
}

/// The best way through both, by frames, and how well they go together. A step takes one frame of each, or
/// two of one of them, so neither can be more than twice as fast.
fn warp(score: &[Classes], heard: &[Classes]) -> (f32, Vec<(usize, usize)>) {
    let (rows, columns) = (score.len(), heard.len());
    let far = |i: usize, j: usize| {
        let same: f32 = score[i].iter().zip(&heard[j]).map(|(a, b)| a * b).sum();
        1.0 - same
    };
    // The recording can have silence at both ends.
    const SILENCE: f32 = 0.3;
    let steps = [(1, 1), (1, 2), (2, 1)];
    let mut came = vec![u8::MAX; rows * columns];
    // Costs are for each frame of the recording, so that ways of different lengths can be compared.
    let mut before = vec![vec![f32::INFINITY; columns]; 3];
    for i in 0..rows {
        let mut now = vec![f32::INFINITY; columns];
        for j in 0..columns {
            let here = far(i, j);
            if i == 0 {
                now[j] = here + SILENCE * j as f32;
                continue;
            }
            for (which, (up, along)) in steps.into_iter().enumerate() {
                if up > i || along > j {
                    continue;
                }
                let cost = before[up - 1][j - along] + here * along as f32;
                if cost < now[j] {
                    (now[j], came[i * columns + j]) = (cost, which as u8);
                }
            }
        }
        before.rotate_right(1);
        before[0] = now;
    }
    let ends = before[0].iter().enumerate();
    let ends = ends.map(|(j, cost)| (cost + SILENCE * (columns - 1 - j) as f32, j));
    let (cost, mut j) = ends
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((f32::INFINITY, 0));
    let mut i = rows - 1;
    let mut way = vec![(i, j)];
    while let Some((up, along)) = steps.get(came[i * columns + j] as usize) {
        (i, j) = (i - up, j - along);
        way.push((i, j));
    }
    way.reverse();
    (cost / columns as f32, way)
}

/// A straight line from point to point
fn follow(points: &[(f64, f64)], x: f64) -> f64 {
    let after = points.partition_point(|p| p.0 <= x);
    let i = after.clamp(1, points.len().max(2) - 1);
    let [Some(a), Some(b)] = [points.get(i - 1), points.get(i)] else {
        return points.first().map_or(0.0, |p| p.1 + x - p.0);
    };
    a.1 + (x - a.0) * (b.1 - a.1) / (b.0 - a.0).max(1e-9)
}

/// Move each chord to where its notes get louder, near where it was found, but so that the tempo stays even.
fn refine(line: &Line, way: &[(usize, usize)], sound: &[f32]) -> Vec<Found> {
    let step = COARSE as f64 / RATE as f64;
    let way: Vec<(f64, f64)> = way
        .iter()
        .map(|(i, j)| (*i as f64 * step, *j as f64 * step))
        .collect();
    let strong = strengths(sound, SHORT, FINE);
    let frame = |seconds: f64| (seconds * RATE as f64 / FINE as f64).round() as i64;
    // How much louder a pitch is just after a time than before it
    let rise = |key: u8, at: f64| {
        let Some(p) = (key as usize).checked_sub(LOWEST).filter(|p| *p < PITCHES) else {
            return 0.0;
        };
        let mean = |from: f64, to: f64| {
            let (from, to) = (
                frame(at + from).max(0),
                frame(at + to).clamp(0, strong.len() as i64),
            );
            let all = strong.get(from as usize..to as usize).unwrap_or_default();
            all.iter().map(|s| s[p]).sum::<f32>() / all.len().max(1) as f32
        };
        mean(0.03, 0.16) - mean(-0.16, -0.03)
    };
    let mut chords: Vec<(f64, Vec<u8>)> = Vec::new();
    let mut notes = line.notes.clone();
    notes.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (key, start, _) in notes {
        match chords.last_mut().filter(|c| start - c.0 < 0.01) {
            Some(chord) => chord.1.push(key),
            None => chords.push((start, vec![key])),
        }
    }
    let shifts: Vec<f64> = (-30..=30).map(|s| s as f64 * 0.02).collect();
    let mut at: Vec<f64> = chords.iter().map(|c| follow(&way, c.0)).collect();
    let mut sure = vec![0.0; chords.len()];
    // What is moved as far as it can go is moved again.
    for _ in 0..4 {
        let scores: Vec<Vec<f32>> = chords
            .iter()
            .zip(&at)
            .map(|((_, keys), at)| {
                let all = shifts.iter().map(|s| {
                    let rises = keys.iter().map(|k| rise(*k, at + s));
                    rises.sum::<f32>() / keys.len() as f32
                });
                let all: Vec<f32> = all.collect();
                let mean = all.iter().sum::<f32>() / all.len() as f32;
                let spread = all.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / all.len() as f32;
                let scale = (keys.len() as f32).sqrt() / spread.sqrt().max(1e-6);
                all.iter().map(|a| (a - mean) * scale).collect()
            })
            .collect();
        let chosen = smooth(&chords, &scores, &shifts);
        let mut moved = 0.0f64;
        let mut last = f64::MIN;
        for (i, s) in chosen.into_iter().enumerate() {
            moved = moved.max(shifts[s].abs());
            sure[i] = scores[i][s] as f64;
            at[i] = (at[i] + shifts[s]).max(last + 0.02);
            last = at[i];
        }
        if moved < 0.021 {
            break;
        }
    }
    let found: Vec<(f64, f64)> = chords.iter().map(|c| c.0).zip(at).collect();
    let one = |&(bar, start): &(usize, f64)| {
        let chord = chords.iter().position(|c| (c.0 - start).abs() < 0.03);
        Found {
            bar,
            at: 1000.0 * follow(&found, start).max(0.0),
            sure: chord.map_or(0.0, |c| sure[c].max(0.0)),
        }
    };
    let mut all: Vec<Found> = line.bars.iter().map(one).collect();
    let end = follow(&found, line.end);
    all.push(Found {
        bar: line.bars.last().map_or(0, |b| b.0 + 1),
        at: 1000.0 * end.min(sound.len() as f64 / RATE as f64),
        sure: 0.0,
    });
    all
}

/// For each chord one of the shifts, where its notes begin, and not far from that of the chord before
fn smooth(chords: &[(f64, Vec<u8>)], scores: &[Vec<f32>], shifts: &[f64]) -> Vec<usize> {
    const STIFF: f64 = 6.0;
    let mut best = scores[0].clone();
    let mut came: Vec<Vec<usize>> = Vec::new();
    for i in 1..chords.len() {
        let apart = (chords[i].0 - chords[i - 1].0).max(0.25);
        let from = |to: usize| {
            let all = best.iter().enumerate().map(|(s, b)| {
                let bent = STIFF * (shifts[s] - shifts[to]).abs() / apart;
                (b - bent as f32, s)
            });
            all.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, to))
        };
        let all: Vec<(f32, usize)> = (0..shifts.len()).map(from).collect();
        best = all.iter().zip(&scores[i]).map(|(a, s)| a.0 + s).collect();
        came.push(all.into_iter().map(|a| a.1).collect());
    }
    let last = (0..best.len()).max_by(|a, b| best[*a].total_cmp(&best[*b]));
    let mut all = vec![last.unwrap_or(0)];
    for c in came.iter().rev() {
        all.push(c[all[all.len() - 1]]);
    }
    all.reverse();
    all
}

#[cfg(test)]
#[path = "align_tests.rs"]
mod tests;
