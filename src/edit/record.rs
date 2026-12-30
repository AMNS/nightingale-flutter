//! Notes from a MIDI keyboard (OG CFilesEditor/MIDIRecord.cp and Utilities/MIDIRecUtils.cp):
//! how they are written, and where they go.

use super::notes::pitch_at;
use super::settings::read_headers;
use super::{
    add_note_to_sync, find_insert_pt, insert_sync, place, signs, EditError, NewNote, NoteRef,
};
use crate::basic_types::{Link, NILINK};
use crate::context::get_context_at;
use crate::defs::BREVE_L_DUR;
use crate::midi::performance;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::prefs;
use crate::time_stamps::measure_of;
use std::collections::BTreeMap;

const DOUBLE_FLAT: i16 = 1;
const NATURAL: i16 = 3;

/// A key that was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// MIDI note number
    pub number: u8,
    pub velocity: u8,
}

/// What a MIDI message says of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    Down(Key),
    Up(u8),
}

/// The notes in a MIDI message, on any channel. Anything else is left out.
pub fn key_event(message: &[u8]) -> Option<KeyEvent> {
    let &[status, number, velocity] = message else {
        return None;
    };
    if number > 127 || velocity > 127 {
        return None;
    }
    match status >> 4 {
        // "Real" Note Ons only: with no velocity, they are Note Offs.
        9 if velocity > 0 => Some(KeyEvent::Down(Key { number, velocity })),
        8 | 9 => Some(KeyEvent::Up(number)),
        _ => None,
    }
}

/// Where recorded notes go in the score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub staffn: i8,
    pub voice: i8,
}

/// Where in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Into this sync
    Sync(Link),
    /// Into a new one before this object
    Before(Link),
}

/// How long notes are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub l_dur: i8,
    pub ndots: u8,
}

/// `SetRecordFlats`: whether black keys are written with flats. The key signature before
/// `at` says, and if it has nothing, the score's setting.
pub fn uses_flats(score: &InterpretedScore, at: Link, staffn: i8) -> bool {
    let key = get_context_at(score, at, staffn).ks_info;
    if key.n_ks_items > 0 {
        return key.ks_item[0].sharp == 0;
    }
    settings(score).1
}

/// `doc->deflamTime` and `doc->recordFlats`: notes that start within this many milliseconds
/// are a chord, and without a key signature, whether black keys are written with flats.
pub fn settings(score: &InterpretedScore) -> (i32, bool) {
    let header = read_headers(score).map(|(_, h)| h);
    let time = header.as_ref().map_or(0, |h| h.deflam_time as i32);
    let flats = header.is_some_and(|h| h.record_flats != 0);
    (if (1..1000).contains(&time) { time } else { 50 }, flats)
}

/// The accidental that makes the note this many steps above middle C sound as `key`, if
/// there is one.
fn accidental_on(step: i16, key: i16) -> Option<i16> {
    const SEMITONES: [i16; 7] = [0, 2, 4, 5, 7, 9, 11];
    let natural = 60 + 12 * step.div_euclid(7) + SEMITONES[step.rem_euclid(7) as usize];
    let accident = NATURAL + key - natural;
    (DOUBLE_FLAT..=NATURAL + 2)
        .contains(&accident)
        .then_some(accident)
}

/// `MIDI2HalfLn`: how many steps above middle C a key is written.
fn step_of(key: i16, flats: bool) -> i16 {
    const STEPS: [i16; 12] = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6];
    let class = key.rem_euclid(12) as usize;
    let black = class > 0 && STEPS[class] == STEPS[class - 1];
    7 * (key.div_euclid(12) - 5) + STEPS[class] + (black && flats) as i16
}

/// How the keys of a chord are written, in steps above middle C, from the lowest up. As in
/// `AvoidUnisons`, two on the same line or space are moved apart if they can be: first the
/// lower one down, or else the higher one up.
fn spell(keys: &[i16], flats: bool) -> Vec<(i16, i16)> {
    let mut notes: Vec<(i16, i16)> = keys.iter().map(|&k| (step_of(k, flats), k)).collect();
    notes.sort_by_key(|n| n.1);
    notes.dedup();
    // Double accidentals would be hard to read.
    let simple = |step, key| accidental_on(step, key).is_some_and(|a| (a - NATURAL).abs() < 2);
    for i in 1..notes.len() {
        let ((low, low_key), (high, high_key)) = (notes[i - 1], notes[i]);
        if low != high {
            continue;
        }
        let below = i.checked_sub(2).map(|j| notes[j].0);
        let above = notes.get(i + 1).map(|n| n.0);
        if below != Some(low - 1) && simple(low - 1, low_key) {
            notes[i - 1].0 -= 1;
        } else if above != Some(high + 1) && simple(high + 1, high_key) {
            notes[i].0 += 1;
        }
    }
    notes
}

/// Put a note where a key is written, this many steps above middle C, at the object `at` or if it
/// isn't `is_there` before that.
fn write_key(
    score: &InterpretedScore,
    note: &mut NewNote,
    (at, is_there): (Link, bool),
    (step, key): (i16, i16),
) {
    let clef = get_context_at(score, at, note.staffn).clef_type;
    note.half_ln = clef_middle_c_half_ln(clef as u8) - step;
    note.accident = accidental_on(step, key).unwrap_or(NATURAL) as u8;
    // In an octave sign it is written an octave or two away.
    let off = key - pitch_at(score, at, is_there, note);
    note.half_ln -= off / 12 * 7;
    // `DelRedundantAccs`
    let accident = std::mem::take(&mut note.accident);
    let leave_out = prefs::with(|p| p.recording.delete_redundant);
    if !leave_out || pitch_at(score, at, is_there, note) != key {
        note.accident = accident;
    }
}

/// Let a note sound like this, written as recorded ones are.
pub(super) fn set_sound(
    score: &InterpretedScore,
    note: &mut NewNote,
    (at, is_there): (Link, bool),
    pitch: u8,
) {
    let key = pitch as i16 - performance::transposition(score, note.staffn);
    let step = step_of(key, uses_flats(score, at, note.staffn));
    write_key(score, note, (at, is_there), (step, key));
}

/// `StepMIDI2Night`: enter the keys as a note or a chord, or a rest if there are none.
/// Returns the new notes.
pub fn enter(
    score: &mut InterpretedScore,
    at: At,
    to: Target,
    keys: &[Key],
    written: Written,
) -> Result<Vec<NoteRef>, EditError> {
    let Written { l_dur, ndots } = written;
    let mut note = NewNote {
        staffn: to.staffn,
        voice: to.voice,
        half_ln: 0,
        accident: 0,
        l_dur,
        ndots,
        rest: keys.is_empty(),
    };
    let put = |score: &mut InterpretedScore, at: At, note: NewNote| match at {
        At::Sync(sync) => add_note_to_sync(score, sync, note),
        At::Before(before) => insert_sync(score, before, &note),
    };
    if keys.is_empty() {
        return Ok(vec![put(score, at, note)?]);
    }

    let (context_at, is_there) = match at {
        At::Sync(l) => (l, true),
        At::Before(l) => (l, false),
    };
    let flats = uses_flats(score, context_at, to.staffn);
    let transpose = performance::transposition(score, to.staffn);
    let numbers: Vec<i16> = keys.iter().map(|k| k.number as i16 - transpose).collect();
    let mut place = (at, context_at, is_there);
    let mut entered = Vec::new();
    for (step, key) in spell(&numbers, flats) {
        write_key(score, &mut note, (place.1, place.2), (step, key));
        let new = put(score, place.0, note)?;
        entered.push(new);
        place = (At::Sync(new.sync), new.sync, true);
    }
    Ok(entered)
}

/// What `AvoidUnisonsInRange` says about chords that still have two notes on a line or space,
/// if any do
pub fn unisons_left(score: &InterpretedScore, new: &[NoteRef]) -> String {
    let mut chords: BTreeMap<(i8, Link), Vec<i16>> = BTreeMap::new();
    for at in new {
        if let Some(n) = place::notes_of(score, at.sync).get(at.index) {
            let chord = chords.entry((n.header.staffn, at.sync)).or_default();
            chord.push(n.yqpit.into());
        }
    }
    let mut problems: BTreeMap<i8, usize> = BTreeMap::new();
    for ((staffn, _), mut places) in chords {
        let all = places.len();
        places.sort_unstable();
        places.dedup();
        if places.len() < all {
            *problems.entry(staffn).or_default() += 1;
        }
    }
    let on_staff = |(staffn, n)| {
        format!("Nightingale couldn't avoid unisons in {n} chord(s) on staff {staffn}.")
    };
    let all: Vec<String> = problems.into_iter().map(on_staff).collect();
    all.join(" ")
}

/// Give notes the velocities they were played with. `enter` gives them those of the dynamic
/// marks.
pub fn set_velocities(score: &mut InterpretedScore, notes: &[NoteRef], keys: &[Key]) {
    for at in notes {
        let staffn = place::notes_of(score, at.sync).get(at.index);
        let staffn = staffn.map_or(1, |n| n.header.staffn);
        let transpose = performance::transposition(score, staffn);
        let Some(list) = super::clipboard::notes_mut(score, at.sync) else {
            continue;
        };
        let Some(note) = list.get_mut(at.index).filter(|n| !n.rest) else {
            continue;
        };
        let number = note.note_num as i16 + transpose;
        if let Some(key) = keys.iter().find(|k| k.number as i16 == number) {
            note.on_velocity = key.velocity;
        }
    }
}

/// `Clocks2Dur`: how a note as long as `clocks` notes of the duration `l_dur` is written.
/// Those that there is no single note for get the next shorter one.
pub fn clocks_to_dur(clocks: u32, l_dur: i8) -> Written {
    let clocks = clocks.max(1);
    let highest = clocks.ilog2();
    let ones = (clocks << clocks.leading_zeros()).leading_ones();
    Written {
        l_dur: (l_dur - highest as i8).max(BREVE_L_DUR),
        ndots: (ones - 1) as u8,
    }
}

/// The syncs and barlines from an insertion point on, and when they are, from the start of
/// the score: `FillMergeBuffer`.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    objects: Vec<(Link, i32)>,
}

/// `SyncAbsTime`
fn time_of(score: &InterpretedScore, link: Link) -> Option<i32> {
    match &score.get(link)?.data {
        ObjData::Sync(s) => {
            let measure = score.get(measure_of(score, link)?)?;
            let ObjData::Measure(m) = &measure.data else {
                return None;
            };
            Some(m.l_time_stamp + s.time_stamp as i32)
        }
        ObjData::Measure(m) => Some(m.l_time_stamp),
        _ => None,
    }
}

impl Timeline {
    /// From the first sync at or after `before` on. `None` if there is none.
    pub fn from(score: &InterpretedScore, before: Link) -> Option<Self> {
        let objects = score.walk().skip_while(|o| o.index != before);
        let objects = objects.skip_while(|o| !matches!(o.data, ObjData::Sync(_)));
        let objects: Vec<_> = objects
            .filter_map(|o| Some((o.index, time_of(score, o.index)?)))
            .collect();
        (!objects.is_empty()).then_some(Self { objects })
    }

    /// When the insertion point is.
    pub fn start(&self) -> i32 {
        self.objects.first().map_or(0, |o| o.1)
    }

    /// Where something in `voice` at this time goes (`MRMerge`): with what else there is at
    /// that time, but if that has this voice already, after it.
    pub fn place(&self, score: &InterpretedScore, time: i32, voice: i8) -> At {
        let has_voice = |l: Link| place::notes_of(score, l).iter().any(|n| n.voice == voice);
        let is_sync = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
        let now = self.objects.iter().find(|o| o.1 == time && is_sync(o.0));
        if let Some(&(sync, _)) = now.filter(|o| !has_voice(o.0)) {
            return At::Sync(sync);
        }
        let tail = score.walk().last().map_or(NILINK, |o| o.index);
        let next = self.objects.iter().find(|o| o.1 > time);
        let Some(&(next, _)) = next else {
            return At::Before(tail);
        };
        // Grace notes stay with the note after them.
        let mut at = find_insert_pt(score, next);
        loop {
            let left = signs::left_of(score, at);
            if !matches!(score.get(left).map(|o| &o.data), Some(ObjData::GrSync(_))) {
                return At::Before(at);
            }
            at = find_insert_pt(score, left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_spelled() {
        // C, C sharp or D flat, and D
        assert_eq!(spell(&[60, 61], true), [(0, 60), (1, 61)]);
        // C and C sharp: B sharp and C sharp, as in OG
        assert_eq!(spell(&[61, 60], false), [(-1, 60), (0, 61)]);
        // B flat and B: with A sharp below
        assert_eq!(spell(&[70, 71], true), [(5, 70), (6, 71)]);
        assert_eq!(accidental_on(-1, 60), Some(4));
        assert_eq!(accidental_on(1, 61), Some(2));
        assert_eq!(accidental_on(7, 72), Some(NATURAL));
        for key in 0..128 {
            for flats in [false, true] {
                let accident = accidental_on(step_of(key, flats), key).unwrap();
                assert!((2..=4).contains(&accident));
            }
        }
    }

    #[test]
    fn clocks_make_durations() {
        let quarter = 4;
        let dur = |clocks| {
            let w = clocks_to_dur(clocks, quarter);
            (w.l_dur, w.ndots)
        };
        assert_eq!(dur(1), (4, 0));
        assert_eq!(dur(2), (3, 0));
        assert_eq!(dur(3), (3, 1));
        assert_eq!(dur(4), (2, 0));
        assert_eq!(dur(5), (2, 0));
        assert_eq!(dur(7), (2, 2));
        assert_eq!(dur(16), (1, 0));
    }

    #[test]
    fn messages_are_read() {
        let key = Key {
            number: 60,
            velocity: 9,
        };
        assert_eq!(key_event(&[0x93, 60, 9]), Some(KeyEvent::Down(key)));
        assert_eq!(key_event(&[0x90, 60, 0]), Some(KeyEvent::Up(60)));
        assert_eq!(key_event(&[0x80, 60, 64]), Some(KeyEvent::Up(60)));
        assert_eq!(key_event(&[0xb0, 64, 127]), None);
        assert_eq!(key_event(&[0xfe]), None);
    }
}
