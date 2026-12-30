//! Clarify Rhythm (OG CFilesBoth/RhythmDur.cp): divide notes, chords and rests that hide the
//! beat into shorter ones, and tie them. The rules are from section 4.4.1 of Don Byrd's
//! dissertation.

use super::spans::{for_voice, main_note, remove_beam, spans_at, voice_notes};
use super::tuplets::{new_sync, SAME_TIME};
use super::{find_insert_pt, notes, set_n_entries, signs, slurs, EditError, NoteRef};
use crate::basic_types::{Link, NILINK};
use crate::defs::UNKNOWN_L_DUR;
use crate::duration::{simple_l_dur, PDURUNIT};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::time_stamps::{end_meas_search, measure_of, object_times, time_sig_at, time_sig_dur};

/// The code of the shortest duration, a 128th
const MAX_L_DUR: i8 = 9;
/// The strength of a downbeat: `SUPERBEAT`
const DOWNBEAT: i32 = 10;
/// Fewer pieces than this from one note: `MAXPIECES`
const MAX_PIECES: usize = 20;

/// `BeatStrength`: the metric strength of a beat, from 0, in a measure with `beats` of them.
fn beat_strength(beat: i32, beats: i32) -> i32 {
    const TABLE: [[i32; 10]; 10] = [
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        [0, 1, 0, 1, 0, 0, 0, 0, 0, 0],
        [0, 1, 0, 2, 0, 1, 0, 0, 0, 0],
        [0, 0, 1, 0, 0, 1, 0, 0, 0, 0],
        [0, 1, 0, 0, 2, 0, 1, 0, 0, 0],
        [0, 1, 0, 0, 2, 0, 0, 1, 0, 0],
    ];
    match beat % beats.max(1) {
        0 => DOWNBEAT,
        _ if !(2..=11).contains(&beats) => 0,
        beat => TABLE[beats as usize - 2][beat as usize - 1],
    }
}

#[derive(Clone, Copy)]
pub(super) struct Meter {
    pub num: i32,
    pub denom: i32,
}

impl Meter {
    /// `COMPOUND`, by guess
    fn compound(self) -> bool {
        self.num % 3 == 0 && self.num > 3
    }

    /// `CalcBeatDur`
    fn beat(self) -> i32 {
        1920 / self.denom.max(1) * if self.compound() { 3 } else { 1 }
    }

    /// `MetricStrength`: more than 0 for strong beats, and less for levels below the beat.
    fn strength(self, time: i32) -> i32 {
        const SLOP: i32 = PDURUNIT - 1;
        let (beat, compound) = (self.beat(), self.compound());
        let mut rest = time % beat;
        if rest < SLOP {
            let beats = if compound { self.num / 3 } else { self.num };
            return beat_strength(time / beat, beats);
        }
        let mut part = beat / if compound { 3 } else { 2 };
        let mut level = -1;
        while part > 1 {
            if rest >= part {
                rest -= part;
            }
            if compound && rest >= part {
                rest -= part;
            }
            if rest < SLOP {
                break;
            }
            level -= 1;
            part /= 2;
        }
        level - compound as i32
    }

    /// Which way a fractional beam points that could point both ways: the four steps of
    /// section 4.4.2 of Don Byrd's dissertation, that OG's `FillSlantBeam` calls much better
    /// than its own rule. The times are of the note before, the note itself and the one after.
    pub fn fraction_goes_left(self, times: [i32; 3]) -> bool {
        let [before, own, after] = times;
        let [s1, s2, s3] = times.map(|t| self.strength(t));
        let least = s1.max(s2).min(s2.max(s3));
        let whole = time_sig_dur(self.num as i8, self.denom as i8);
        let shortest = simple_l_dur(MAX_L_DUR, 0) as usize;
        for least in least..=DOWNBEAT {
            let strong = |t: &i32| self.strength(*t) >= least;
            let earlier = (0..own).step_by(shortest).rfind(strong);
            let later = (0..=whole).step_by(shortest);
            let mut later = later.filter(|t| *t >= own && strong(t));
            let points = [earlier, later.next(), later.next()];
            // Which of the four parts of the time that the three points make
            let part = |t: i32| points.iter().flatten().filter(|&&p| p <= t).count();
            match [part(before), part(own), part(after)] {
                [1, 1, 2] | [0, 1, 2] => return true,
                [1, 2, 2] => return false,
                _ => {}
            }
        }
        true
    }

    /// `FindStrongPoint`: the first time from `start` on and before `end` that is at least
    /// this strong, or else the end of the measure; and how strong it is.
    fn strong_point(self, start: i32, end: i32, least: i32) -> Option<(i32, i32)> {
        let step = (self.beat() >> (-least).clamp(0, 16)).max(1);
        let first = start.div_euclid(step) * step;
        let first = if first < start { first + step } else { first };
        let mut time = first;
        while time < end {
            let strength = self.strength(time);
            if strength >= least {
                return Some((time, strength));
            }
            time += step;
        }
        let whole = time_sig_dur(self.num as i8, self.denom as i8).max(1);
        let next = (start / whole + 1) * whole;
        (end > next).then_some((next, DOWNBEAT))
    }
}

/// `LDur2Code`, with one dot at most: the duration code and dots, and whether they are all of
/// it or the beginning.
fn notatable(duration: i32) -> Option<(i8, u8, bool)> {
    const SLOP: i32 = PDURUNIT - 1;
    let codes = (UNKNOWN_L_DUR + 1..=MAX_L_DUR).map(|c| (c, simple_l_dur(c, 0)));
    let (code, whole) = codes.into_iter().find(|(_, d)| *d <= duration)?;
    let rest = duration - whole;
    if rest == 0 {
        return Some((code, 0, true));
    }
    // A dot, if it is needed
    let dot = whole / 2;
    let dotted = code < MAX_L_DUR && rest >= dot;
    let left = if dotted { rest - dot } else { rest };
    Some((code, dotted as u8, dotted && left <= SLOP))
}

/// `MakeClarifyList`: when the pieces of a note begin, and their durations and dots. Just one
/// if it is clear as it is.
fn pieces(start: i32, duration: i32, meter: (i8, i8)) -> Option<Vec<(i32, i8, u8)>> {
    let meter = Meter {
        num: meter.0 as i32,
        denom: meter.1 as i32,
    };
    let end = start + duration;
    let (mut strength, end_strength) = (meter.strength(start), meter.strength(end));
    let mut times = vec![start];
    let (mut from, mut stronger) = (start, false);
    while let Some((at, there)) = meter.strong_point(from + 1, end, strength + 1) {
        if times.len() > MAX_PIECES {
            return None;
        }
        if there == DOWNBEAT || there >= strength + 2 || stronger || end_strength < strength {
            times.push(at);
            (strength, stronger) = (there, false);
        } else {
            stronger = true;
        }
        from = at;
    }
    times.push(end);
    let mut found = Vec::new();
    for span in times.windows(2) {
        let mut at = span[0];
        loop {
            let (code, dots, all) = notatable(span[1] - at)?;
            found.push((at, code, dots));
            if all {
                break;
            }
            at += simple_l_dur(code, dots);
        }
    }
    (found.len() <= MAX_PIECES).then_some(found)
}

/// What came of it for one note, chord or rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clarified {
    /// Its duration is unknown, or whole measures.
    BadDuration,
    InTuplet,
    TooManyPieces,
    /// Into so many. One is as it was.
    Pieces(usize),
}

/// `ClarifyNRCRhythm`, for what a voice has at a sync. The new syncs are added to `syncs`.
pub fn clarify(
    score: &mut InterpretedScore,
    sync: Link,
    voice: i8,
    syncs: &mut Vec<Link>,
) -> Result<Clarified, EditError> {
    let measure = measure_of(score, sync).ok_or(EditError::NotInMeasure(sync))?;
    let Some(main) = main_note(score, sync, voice) else {
        return Ok(Clarified::Pieces(1));
    };
    if main.header.sub_type <= UNKNOWN_L_DUR {
        return Ok(Clarified::BadDuration);
    }
    if main.in_tuplet {
        return Ok(Clarified::InTuplet);
    }
    let (staffn, rest, tied) = (main.header.staffn, main.rest, main.tied_r);
    let duration = simple_l_dur(main.header.sub_type, main.ndots);
    let (mut line, _) = object_times(score, measure);
    let start = line.iter().find(|(l, _)| *l == sync).map_or(0, |(_, t)| *t);
    let meter = time_sig_at(score, sync, staffn).unwrap_or((4, 4));
    let Some(pieces) = pieces(start, duration, meter) else {
        return Ok(Clarified::TooManyPieces);
    };
    if pieces.len() < 2 {
        return Ok(Clarified::Pieces(1));
    }

    // The voice's next notes can be beamed with it. OG leaves the beam as it was.
    let beamed = main_note(score, sync, voice).is_some_and(|n| n.beamed);
    if beamed {
        if let Some(beam) = spans_at(score, sync, voice, staffn, true).beam {
            remove_beam(score, beam);
        }
    }
    let old_tie = tied.then(|| tie_from(score, sync, voice)).flatten();
    let ottava = spans_at(score, sync, voice, staffn, true).ottava;
    let end = end_meas_search(score, measure);
    set_duration(score, sync, voice, (pieces[0].1, pieces[0].2));
    let clefs = signs::clefs_of(score, &[sync], voice);
    let first_new = syncs.len();
    let mut last = sync;
    for &(time, code, dots) in &pieces[1..] {
        // SyncAtTime
        let is_sync = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
        let later = line
            .iter()
            .find(|(l, t)| is_sync(*l) && *t >= time - SAME_TIME)
            .copied();
        let there = later.filter(|(l, t)| {
            (t - time).abs() <= SAME_TIME && voice_notes(score, *l, voice).is_empty()
        });
        let to = match there {
            Some((to, _)) => to,
            None => {
                let before = later.map_or(end, |(l, _)| l);
                let before = find_insert_pt(score, before);
                let to = new_sync(score, before);
                let at = line
                    .iter()
                    .position(|(l, _)| Some(*l) == later.map(|l| l.0));
                line.insert(at.unwrap_or(line.len()), (to, time));
                to
            }
        };
        // DuplicNC, without accidentals and modifiers: ClearAccAndMods
        let from = score.get(last).map_or(NILINK, |o| o.header.first_sub_obj);
        let mut copies: Vec<_> = {
            let all = score.get_notes(from);
            all.iter().filter(|n| n.voice == voice).cloned().collect()
        };
        for n in &mut copies {
            n.accident = 0;
            n.first_mod = NILINK;
            (n.tied_l, n.tied_r) = (false, false);
            (n.slurred_l, n.slurred_r) = (false, false);
        }
        let key = score.get(to).map_or(NILINK, |o| o.header.first_sub_obj);
        let all = score.notes.entry(key).or_default();
        all.extend(copies);
        let n = all.len();
        set_n_entries(score, to, n);
        if let Some(ottava) = ottava.filter(|&o| !rest && !has_ottava(score, to, o)) {
            super::spans::add_to_ottava(score, ottava, to);
        }
        set_duration(score, to, voice, (code, dots));
        if !rest {
            let index = main_index(score, last, voice);
            slurs::add_slur(score, NoteRef { sync: last, index }, to)?;
        }
        syncs.push(to);
        last = to;
    }
    if let Some(tie) = old_tie {
        move_tie(score, tie, last, voice);
    }
    // There can be a clef before some of them. OG leaves them at the height of the first.
    let new = &syncs[first_new..];
    signs::follow_clefs(score, new, voice, &vec![clefs[0].clone(); new.len()]);
    notes::fix_whole_rests(score, sync);
    Ok(Clarified::Pieces(pieces.len()))
}

fn has_ottava(score: &InterpretedScore, sync: Link, ottava: Link) -> bool {
    super::spans::members(score, ottava).contains(&sync)
}

fn main_index(score: &InterpretedScore, sync: Link, voice: i8) -> usize {
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    super::marks::main_note(score, key, voice).unwrap_or(0)
}

/// `SetNRCDur`
fn set_duration(score: &mut InterpretedScore, sync: Link, voice: i8, (code, dots): (i8, u8)) {
    let played = simple_l_dur(code, dots) * notes::LEGATO_PCT / 100;
    for_voice(score, sync, voice, |n| {
        n.header.sub_type = code;
        n.ndots = dots;
        n.play_dur = played as i16;
        n.x_move_dots = notes::x_move_dots(code);
    });
    notes::fix_sync_voice(score, sync, voice);
    notes::fix_dots(score, sync, voice);
}

/// The tie of a voice that starts at a sync.
fn tie_from(score: &InterpretedScore, sync: Link, voice: i8) -> Option<Link> {
    let mut all = score.walk();
    let found = all.find(|o| match &o.data {
        ObjData::Slur(s) => s.tie && s.voice == voice && s.first_sync_l == sync,
        _ => false,
    });
    found.map(|o| o.index)
}

/// Have a tie start at `to` instead, which has the same notes of the voice in the same order.
fn move_tie(score: &mut InterpretedScore, tie: Link, to: Link, voice: i8) {
    super::reformat::move_before(score, tie, to);
    let key = score.get(tie).map_or(NILINK, |o| o.header.first_sub_obj);
    if let Some(ObjData::Slur(s)) = score.get_mut(tie).map(|o| &mut o.data) {
        s.first_sync_l = to;
    }
    let tied = score.slurs.get(&key).into_iter().flatten();
    let tied: Vec<usize> = tied.map(|s| s.first_ind.max(0) as usize).collect();
    let notes = score.get(to).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get_mut(&notes).into_iter().flatten();
    for (i, n) in notes.filter(|n| n.voice == voice).enumerate() {
        n.tied_r = tied.contains(&i);
    }
    slurs::shape_slur(score, tie);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Examples of section 4.4.1: a note is divided where it hides a stronger beat.
    /// Fig. 10 of the dissertation, but for what other rules decide there
    #[test]
    fn fractional_beams_point_as_the_meter_has_it() {
        let two_four = Meter { num: 2, denom: 4 };
        let six_eight = Meter { num: 6, denom: 8 };
        let twelve_sixteen = Meter { num: 12, denom: 16 };
        // d: the second note of the first beam, and the third of the second one
        assert!(two_four.fraction_goes_left([0, 180, 240]));
        assert!(!two_four.fraction_goes_left([540, 720, 780]));
        // e, f, g
        assert!(!six_eight.fraction_goes_left([0, 240, 360]));
        assert!(twelve_sixteen.fraction_goes_left([0, 240, 360]));
        assert!(six_eight.fraction_goes_left([120, 360, 480]));
        // A sixteenth on the second beat of a beam of two
        assert!(!two_four.fraction_goes_left([240, 480, 600]));
    }

    #[test]
    fn where_notes_are_divided() {
        const QUARTER: i32 = 480;
        let times = |start, duration, meter| -> Vec<(i32, i32)> {
            let all = pieces(start, duration, meter).unwrap().into_iter();
            all.map(|(t, code, dots)| (t, simple_l_dur(code, dots)))
                .collect()
        };
        let (four, six) = ((4, 4), (6, 8));
        // On the beat, or a simple syncopation
        assert_eq!(times(0, 4 * QUARTER, four).len(), 1);
        assert_eq!(times(0, 3 * QUARTER, four).len(), 1);
        assert_eq!(times(QUARTER, 2 * QUARTER, four).len(), 1);
        assert_eq!(times(240, QUARTER, four).len(), 1);
        // A half on the second half of the first beat hides the third beat.
        assert_eq!(times(240, 2 * QUARTER, four), [(240, 720), (960, 240)]);
        // A dotted quarter there is divided at the third beat.
        // Five eighths can't be one note.
        assert_eq!(times(0, 5 * 240, four).len(), 2);
        assert_eq!(times(0, 6 * 240, six).len(), 1);
        assert!(times(480, 2 * QUARTER, six).len() > 1);
    }
}
