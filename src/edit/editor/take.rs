//! Recording in real time: Record Insert (OG `Record`), Transcribe Recording (`DoQuantize`)
//! and Record Merge (`RecTransMerge`).
//!
//! Record Insert makes notes of unknown duration, which Transcribe Recording then works out;
//! Record Merge does both at once. In OG the second begins the moment the first note is
//! played. Here a measure is counted off, so that it can be in time with what is there.

use super::super::record::{self, At, Key, KeyEvent, Target, Written};
use super::settings::alert;
use super::{Caret, Done, Editor, PasteProblem};
use crate::basic_types::{Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{UNKNOWN_L_DUR, WHOLEMR_L_DUR};
use crate::edit::clipboard::{self, Clip};
use crate::edit::form::{Answers, Form};
use crate::edit::reformat::{self, Reformat};
use crate::edit::select::{self, Selected};
use crate::edit::{apply_to, barlines, merge, place, remove_all, signs, EditOp, NoteRef};
use crate::midi::import::{self, Note, Quantum, Recorded};
use crate::midi::performance::{self, Control, Performance, PlayedControl, PlayedNote};
use crate::midi::tempi::Tempi;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::prefs;
use crate::respace::respace_measures;
use crate::time_stamps::{
    end_meas_search, measure_of, time_sig_at, time_sig_dur, MAX_SAFE_MEASDUR,
};

pub mod code {
    pub const RECORD_INSERT: i32 = 809;
    pub const TRANSCRIBE: i32 = 810;
    pub const RECORD_MERGE: i32 = 811;
    pub const METRONOME: i32 = 816;
    /// The second dialog of Record Merge
    pub const MERGE_TRANSCRIBE: i32 = 10810;
}

const QUARTER: i32 = 480;
/// `STARTTIME_SLOP`: how much too early the first note can be, in ticks
const TOO_EARLY: f64 = 25.0 * 5.0;
/// How long the metronome goes on when there is nothing to play along with, in beats
const MANY_BEATS: i32 = 2000;

/// The choices in the dialogs, to begin with the next time. As in OG, not saved.
#[derive(Debug, Clone, Copy)]
struct Choices {
    metronome: bool,
    pub(super) split: bool,
    split_point: i32,
    quantum: Quantum,
    beam: bool,
}

const FIRST: Choices = Choices {
    metronome: true,
    split: false,
    split_point: 60,
    quantum: Quantum {
        grid: 1,
        triplets: false,
    },
    beam: false,
};

#[cfg(not(test))]
fn choices<T>(change: impl FnOnce(&mut Choices) -> T) -> T {
    static LAST: std::sync::Mutex<Choices> = std::sync::Mutex::new(FIRST);
    change(&mut LAST.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Tests run at the same time, so each has its own.
#[cfg(test)]
fn choices<T>(change: impl FnOnce(&mut Choices) -> T) -> T {
    thread_local!(static LAST: std::cell::RefCell<Choices> = const { std::cell::RefCell::new(FIRST) });
    LAST.with_borrow_mut(change)
}

/// What is being recorded
#[derive(Debug, Clone)]
pub(super) struct Take {
    merge: bool,
    before: Link,
    target: Target,
    /// The other staff of the part, and the lowest key for the upper one
    pub(super) split: Option<(i8, u8)>,
    /// Semitones from what is written to what is played
    transpose: i16,
    /// When the insertion point is, in ticks from the start of the score
    start: i32,
    /// Milliseconds until then, and how fast it is played, in percent
    lead: f64,
    percent: f64,
}

/// A note as it was played, in milliseconds
#[derive(Debug, Clone, Copy, PartialEq)]
struct Heard {
    start: f64,
    end: f64,
    key: Key,
}

/// `FillCMMNote`: the notes in messages from a MIDI keyboard. Those still held at the end last
/// until then.
fn heard(messages: &[(f64, Vec<u8>)], end: f64) -> Vec<Heard> {
    let ignore = prefs::with(|p| p.recording);
    let mut notes: Vec<Heard> = Vec::new();
    let mut held: Vec<usize> = Vec::new();
    let let_go = |notes: &mut Vec<Heard>, held: &mut Vec<usize>, number: u8, at: f64| {
        if let Some(i) = held.iter().position(|&n| notes[n].key.number == number) {
            notes[held.remove(i)].end = at;
        }
    };
    for (time, message) in messages {
        match record::key_event(message) {
            Some(KeyEvent::Down(key)) => {
                let_go(&mut notes, &mut held, key.number, *time);
                held.push(notes.len());
                notes.push(Heard {
                    start: *time,
                    end: end.max(*time),
                    key,
                });
            }
            Some(KeyEvent::Up(number)) => let_go(&mut notes, &mut held, number, *time),
            None => {}
        }
    }
    let is_noise = |n: &Heard| {
        n.end - n.start < ignore.shortest as f64 && (n.key.velocity as i32) < ignore.softest
    };
    notes.retain(|n| !is_noise(n));
    notes
}

fn is_sync(score: &InterpretedScore, link: Link) -> bool {
    matches!(score.get(link).map(|o| &o.data), Some(ObjData::Sync(_)))
}

fn measure_time(score: &InterpretedScore, measure: Link) -> i32 {
    match score.get(measure).map(|o| &o.data) {
        Some(ObjData::Measure(m)) => m.l_time_stamp,
        _ => 0,
    }
}

/// The time of the metronome's beats
fn beat_of((num, denom): (i8, i8)) -> i32 {
    let (num, denom) = (num.max(1) as i32, denom.max(1) as i32);
    let one = 4 * QUARTER / denom;
    match denom >= 8 && num % 3 == 0 && num > 3 {
        true => 3 * one,
        false => one,
    }
}

/// Everything recorded, written in measures of these time signatures (when, numerator and
/// denominator), ready to be put into a score.
fn written(
    staves: Vec<Recorded>,
    times: Vec<(f64, i32, i32)>,
    how: Quantum,
    beam: bool,
    most: usize,
) -> Result<Clip, String> {
    let used: Vec<bool> = staves.iter().map(|s| !s.notes.is_empty()).collect();
    let text = import::transcribe(staves, times, how, most);
    let mut new = Editor::open_notelist(text.as_bytes())?;
    if beam {
        new.select_all();
        let _ = new.beam_by_beat(true);
    }
    let score = new.score();
    let items = select::items(score, None);
    let is_measure = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Measure(_)));
    let mut bars = items.iter().map(|i| i.link).filter(|&l| is_measure(l));
    let last = bars.next_back();
    let wanted = items.iter().filter(|i| match i.what {
        Selected::Note(_) => used
            .get((i.staffn - 1).max(0) as usize)
            .copied()
            .unwrap_or(false),
        Selected::Sign(s) => is_measure(s.link) && Some(s.link) != last,
        Selected::Mark(_) => false,
    });
    let wanted: Vec<Selected> = wanted.map(|i| i.what).collect();
    let mut clip = clipboard::copy(score, &wanted).map_err(|e| new.alert(e))?;
    clip.may_nest = true;
    Ok(clip)
}

/// All notes and rests from the object `from` up to `to`
fn notes_between(score: &InterpretedScore, from: Link, to: Link) -> Vec<NoteRef> {
    let links = reformat::range(score, from, to).into_iter();
    let notes = links.filter(|&sync| is_sync(score, sync)).flat_map(|sync| {
        let count = place::notes_of(score, sync).len();
        (0..count).map(move |index| NoteRef { sync, index })
    });
    notes.collect()
}

/// `GDRespAndRfmt`: space new measures, and give them systems enough.
fn lay_out(score: &mut InterpretedScore, first: Link, last: Link) {
    respace_measures(score, first, last);
    let how = Reformat::usual(score);
    // If it can't be done, they are just narrow.
    let mut new = score.clone();
    if reformat::reformat(&mut new, first, last, &how).is_ok() {
        *score = new;
    }
}

impl Editor {
    /// `RecordDialog`
    pub(super) fn record_form(&self, code: i32) -> Option<Form> {
        let (_, target) = self.record_target()?;
        let merge = code == code::RECORD_MERGE;
        if self.check_record(merge, target).is_err() {
            return None;
        }
        let part = self.part_at(target.staffn)?;
        let last = choices(|c| *c);
        let transposed = performance::is_transposed(self.score());
        let name = self.part_to_mute().1;
        let mut form = Form::new(if merge {
            "Record Merge"
        } else {
            "Record Insert"
        })
        .ok("Record")
        .note(format!("Record part \u{201c}{name}\u{201d}:"));
        if part.transpose != 0 {
            let own = format!(
                "Use instrument's transposition of {} semitones",
                part.transpose
            );
            form = form.radio("", &["At concert pitch", &own], transposed as usize);
        }
        if !merge && part.last_staff > part.first_staff {
            form = form.check("Split between staves", last.split).number(
                "below note number",
                last.split_point,
                1,
                127,
            );
        }
        Some(
            form.check("Metronome", last.metronome)
                .note("It ends when you click, or press any key of the computer's keyboard."),
        )
    }

    fn part_at(&self, staffn: i8) -> Option<&crate::obj_types::PartInfo> {
        let has = |p: &&crate::obj_types::PartInfo| {
            p.first_staff > 0 && (p.first_staff..=p.last_staff).contains(&staffn)
        };
        self.score().part_infos.iter().find(has)
    }

    fn check_record(&self, merge: bool, target: Target) -> Result<(), PasteProblem> {
        self.check_record_part(target.staffn)?;
        let score = self.score();
        let before = self.caret.map_or(NILINK, |c| c.before);
        if !merge {
            // The barlines around it couldn't be there. Better to know before playing.
            let across = crate::edit::spans::tuplet_across(score, before);
            let error = across.map(super::EditError::TupletAcross);
            return error.map_or(Ok(()), |e| Err(alert(self.alert(e))));
        }
        if target.voice != target.staffn {
            return Err(alert(
                "You can't Record Merge into a voice other than a staff's default voice. Look \
                 at All Voices, then Record Merge again.",
            ));
        }
        let mut left = signs::left_of(score, before);
        while let Some(obj) = score.get(left) {
            match obj.data {
                ObjData::Measure(_) => {
                    let end = end_meas_search(score, left);
                    let there = notes_between(score, before, end).into_iter();
                    let mut there = there
                        .filter_map(|n| place::notes_of(score, n.sync).get(n.index))
                        .filter(|n| n.voice == target.voice);
                    let empty = there.all(|n| n.rest && n.header.sub_type <= WHOLEMR_L_DUR);
                    return match empty {
                        true => Ok(()),
                        false => Err(voice_is_full()),
                    };
                }
                ObjData::Sync(_) => break,
                _ => left = obj.header.left,
            }
        }
        Err(alert(
            "You can Record Merge only at the start of a measure.",
        ))
    }

    /// Why Record Insert or Record Merge has no form now
    pub(super) fn why_not_record(&self, merge: bool) -> PasteProblem {
        let no_place = || alert("You can't record without an insertion point.");
        match self.record_target() {
            None => no_place(),
            Some((_, target)) => self
                .check_record(merge, target)
                .err()
                .unwrap_or_else(no_place),
        }
    }

    /// Get ready to record with the answers to the form. Then `take_sequence` says what to play
    /// meanwhile, and `start_take` when it has begun. `percent` is how fast to play.
    pub(super) fn prepare_take(
        &mut self,
        merge: bool,
        mut asked: Answers,
        percent: i32,
    ) -> Result<Done, PasteProblem> {
        let problem = self.why_not_record(merge);
        let Some((caret, target)) = self.record_target() else {
            return Err(problem);
        };
        self.check_record(merge, target)?;
        let part = self.part_at(target.staffn).ok_or(problem)?;
        let (own, first, last) = (part.transpose as i16, part.first_staff, part.last_staff);
        let transpose = match own {
            0 => 0,
            _ if asked.choice() == 1 => own,
            _ => 0,
        };
        let mut split = None;
        if !merge && last > first {
            let on = asked.is_on();
            let point = asked.number();
            if on && !(1..=127).contains(&point) {
                return Err(alert("Split point must be from 1 to 127."));
            }
            let other = match target.staffn == first {
                true => target.staffn + 1,
                false => target.staffn - 1,
            };
            split = on.then_some((other, point as u8));
            choices(|c| (c.split, c.split_point) = (on, point.clamp(1, 127)));
        }
        let metronome = asked.is_on();
        choices(|c| c.metronome = metronome);

        let score = self.score();
        let before = signs::insert_point(score, caret.before).map_err(|e| alert(self.alert(e)))?;
        let left = signs::left_of(score, before);
        let measure = measure_of(score, left).unwrap_or(NILINK);
        // The insertion point is at the time of the next sync in its measure.
        let (times, length) = crate::time_stamps::object_times(score, measure);
        let next = reformat::range(score, before, end_meas_search(score, measure));
        let next = next.into_iter().find(|&l| is_sync(score, l));
        let time = times.iter().find(|t| Some(t.0) == next);
        let start = measure_time(score, measure) + time.map_or(length, |t| t.1);

        let tempi = Tempi::marked(score);
        let percent = percent.max(1) as f64 / 100.0;
        let sig = time_sig_at(score, left, target.staffn).unwrap_or((4, 4));
        let one_measure = time_sig_dur(sig.0, sig.1) as f64;
        let lead = match merge && metronome {
            true => one_measure * 60_000.0 / tempi.scale_at(start as i64) as f64 / percent,
            false => 0.0,
        };
        self.take = Some(Take {
            merge,
            before,
            target,
            split,
            transpose,
            start,
            lead,
            percent,
        });
        Ok(Done::default())
    }

    /// Whether Record Insert or Record Merge is going on.
    pub fn is_taking(&self) -> bool {
        self.take.is_some()
    }

    /// What to play while recording: the metronome, and for Record Merge, the score.
    pub fn take_sequence(&self) -> Performance {
        let mut heard = Performance::default();
        let Some(take) = &self.take else {
            return heard;
        };
        let score = self.score();
        // The metronome alone keeps its tempo.
        let tempi = if take.merge {
            Tempi::of(score)
        } else {
            Tempi::marked(score)
        };
        let begin = tempi.milliseconds(take.start as i64);
        let when =
            |ticks: i32| take.lead + (tempi.milliseconds(ticks as i64) - begin) / take.percent;
        if take.merge {
            let played = performance::perform(score, take.before, None, self.muted);
            // Its times are from the first note that is heard.
            let first = played.syncs.first().and_then(|s| {
                let sync = score.get(s.sync)?;
                let ObjData::Sync(data) = &sync.data else {
                    return None;
                };
                Some(measure_time(score, measure_of(score, s.sync)?) + data.time_stamp as i32)
            });
            let from = first.map_or(0.0, when);
            heard
                .controls
                .extend(played.controls.iter().map(|c| PlayedControl {
                    start: from + c.start / take.percent,
                    ..*c
                }));
            heard.notes.extend(played.notes.iter().map(|n| PlayedNote {
                start: from + n.start / take.percent,
                end: from + n.end / take.percent,
                ..*n
            }));
        }
        if !choices(|c| c.metronome) {
            return heard;
        }
        // Like a part after all others
        let part = score.part_infos.len() as u8;
        heard.controls.push(PlayedControl {
            start: 0.0,
            part,
            control: Control::Drums,
        });
        let click = prefs::with(|p| p.recording.metronome);
        let mut add = |at: f64| {
            heard.notes.push(PlayedNote {
                start: at,
                end: at + click.duration.max(1) as f64,
                key: click.key.clamp(1, 127) as u8,
                velocity: click.velocity.clamp(1, 127) as u8,
                glide: Default::default(),
                swell: Default::default(),
                slid: false,
                early: 0.0,
                part,
            })
        };
        let sig = |link: Link| time_sig_at(score, link, take.target.staffn).unwrap_or((4, 4));
        let here = signs::left_of(score, take.before);
        if take.lead > 0.0 {
            let (beat, (num, denom)) = (beat_of(sig(here)), sig(here));
            let beats = time_sig_dur(num, denom) / beat;
            (0..beats).for_each(|i| add(take.lead * i as f64 / beats as f64));
        }
        // The beats of the measures there are, and then as many as may be wanted
        let mut at = take.start;
        let mut beat = beat_of(sig(here));
        if take.merge {
            let mut bars = measures_from(score, here).into_iter().peekable();
            while let Some(bar) = bars.next() {
                let Some(&next) = bars.peek() else { break };
                beat = beat_of(sig(signs::left_of(score, next)));
                let (from, to) = (measure_time(score, bar), measure_time(score, next));
                (from..to)
                    .step_by(beat.max(1) as usize)
                    .for_each(|t| add(when(t)));
                at = to;
            }
        }
        (0..MANY_BEATS).for_each(|i| add(when(at + i * beat)));
        heard
    }

    /// `maxMS`: how long a take can last, in milliseconds, or `None` if there is no limit.
    pub fn take_limit(&self) -> Option<f64> {
        let take = self.take.as_ref().filter(|t| !t.merge)?;
        let scale = Tempi::marked(self.score()).scale_at(take.start as i64) as f64;
        Some(MAX_SAFE_MEASDUR as f64 * 60_000.0 / scale / take.percent)
    }

    /// Give up what is being recorded.
    pub fn cancel_take(&mut self) {
        self.take = None;
    }

    /// End recording. `began` is when what `take_sequence` says began to play, and `now` when
    /// it ended, on the clock of the messages.
    pub fn stop_take(
        &mut self,
        began: f64,
        now: f64,
        messages: &[(f64, Vec<u8>)],
    ) -> Result<Done, PasteProblem> {
        let Some(take) = self.take.take() else {
            return Ok(Done::default());
        };
        self.doing(if take.merge { "Record Merge" } else { "Record" });
        let tempi = Tempi::of(self.score());
        let marked = Tempi::marked(self.score());
        let mut notes = heard(messages, now);
        notes.sort_by(|a, b| a.start.total_cmp(&b.start));
        let Some(first) = notes.first().map(|n| n.start) else {
            return Ok(Done::default());
        };
        // Record Insert begins with the first note.
        let zero = if take.merge { began + take.lead } else { first };
        let begin = tempi.milliseconds(take.start as i64);
        let scale = marked.scale_at(take.start as i64) as f64 / 60_000.0;
        let ticks = |ms: f64| {
            let ms = (ms - zero) * take.percent;
            match take.merge {
                true => tempi.ticks(begin + ms) - take.start as f64,
                false => ms * scale,
            }
        };
        let notes = notes.iter().map(|n| Note {
            start: ticks(n.start),
            end: ticks(n.end),
            key: (n.key.number as i16 - take.transpose).clamp(0, 127) as u8,
            velocity: n.key.velocity,
        });
        let notes: Vec<Note> = notes
            .filter(|n| n.start >= -TOO_EARLY)
            .map(|n| Note {
                start: n.start.max(0.0),
                ..n
            })
            .collect();
        if notes.is_empty() {
            return Ok(Done::default());
        }
        if take.merge {
            self.recorded = Some((take, notes));
            self.next = Some(code::MERGE_TRANSCRIBE);
            return Ok(Done::default());
        }
        self.insert_take(&take, &notes)
    }

    /// `Record`, once the notes are there
    fn insert_take(&mut self, take: &Take, notes: &[Note]) -> Result<Done, PasteProblem> {
        let mut score = self.score().clone();
        let put = put_unknown(
            &mut score,
            take,
            notes,
            record::settings(self.score()).0 as f64,
        );
        let new = put.map_err(|e| alert(self.alert(e)))?;
        let note = record::unisons_left(&score, &new);
        let mut done = self.take_new(score, new)?;
        done.note = note;
        Ok(done)
    }

    fn take_new(
        &mut self,
        score: InterpretedScore,
        new: Vec<NoteRef>,
    ) -> Result<Done, PasteProblem> {
        let page = new.first().map_or(0, |n| place::page_of(&score, n.sync));
        self.replace(score, page)?;
        self.selected = new.into_iter().map(Selected::Note).collect();
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }

    /// `QuantizeDialog`
    pub(super) fn transcribe_form(&self) -> Form {
        let last = choices(|c| *c);
        // "No quantization" is only for files.
        let grids = import::grid_names().into_iter().take(4).collect();
        Form::new("Transcribe Recording")
            .menu("Quantize attacks and releases to", grids, last.quantum.grid)
            .check("Recognize triplets", last.quantum.triplets)
            .check("Beam by beat", last.beam)
    }

    fn take_quantum(asked: &mut Answers) -> (Quantum, bool) {
        let quantum = Quantum {
            grid: asked.choice().min(3),
            triplets: asked.is_on(),
        };
        let beam = asked.is_on();
        choices(|c| (c.quantum, c.beam) = (quantum, beam));
        (quantum, beam)
    }

    /// The measure to transcribe, or why it can't be: the checks of `QuantizeSelDurs`.
    fn measure_to_transcribe(&self) -> Result<Link, String> {
        let score = self.score();
        let range = match self.selected.is_empty() {
            true => self.caret.map(|c| (c.before, c.before)),
            false => self.selected_range(),
        };
        let (first, last) = range.ok_or("Select the notes to transcribe first.")?;
        let before = "The selection can't include an initial clef, key signature, or time \
                      signature, or text attached to the page. You can unselect these items with \
                      command-click and then try again.";
        let left = match self.selected.is_empty() {
            true => signs::left_of(score, first),
            false => first,
        };
        let measure = measure_of(score, left).ok_or(before)?;
        let end = end_meas_search(score, measure);
        let inside = score.get(measure).map_or(NILINK, |o| o.header.right);
        let inside = reformat::range(score, inside, end);
        if !self.selected.is_empty() && !inside.contains(&last) {
            return Err("The selection includes one or more barlines.".into());
        }
        let number = crate::edit::master::measure_number(score, measure);
        let mut any = false;
        for link in inside {
            let Some(obj) = score.get(link) else { continue };
            if !matches!(obj.data, ObjData::Sync(_)) {
                return Err(format!(
                    "Measure {number} contains something other than notes or rests."
                ));
            }
            for n in place::notes_of(score, link) {
                any = true;
                let marked = n.beamed
                    || n.tied_l
                    || n.tied_r
                    || n.slurred_l
                    || n.slurred_r
                    || n.in_tuplet
                    || n.first_mod != NILINK;
                if n.rest || n.header.sub_type != UNKNOWN_L_DUR || marked {
                    return Err(format!(
                        "Measure {number} contains rests; notes that aren't unknown duration; or \
                         beamed/slurred/tied notes."
                    ));
                }
                if n.voice != n.header.staffn {
                    return Err(format!(
                        "Measure {number} contains notes in voices other than their staves' \
                         default voices."
                    ));
                }
            }
        }
        match any {
            true => Ok(measure),
            false => Err(format!("Measure {number} has no notes to transcribe.")),
        }
    }

    pub(super) fn can_transcribe(&self) -> bool {
        self.measure_to_transcribe().is_ok()
    }

    pub(super) fn why_not_transcribe(&self) -> PasteProblem {
        alert(self.measure_to_transcribe().err().unwrap_or_default())
    }

    /// `DoQuantize`
    pub(super) fn transcribe(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let measure = self.measure_to_transcribe().map_err(alert)?;
        let (quantum, beam) = Self::take_quantum(&mut asked);
        let score = self.score();
        let inside = score.get(measure).map_or(NILINK, |o| o.header.right);
        let end = end_meas_search(score, measure);
        let count = crate::draw::helpers::count_staves(score) as i8;
        let mut staves: Vec<Recorded> = (1..=count).map(|s| like(score, end, s)).collect();
        let old = notes_between(score, inside, end);
        for at in &old {
            let Some(ObjData::Sync(s)) = score.get(at.sync).map(|o| &o.data) else {
                continue;
            };
            let Some(n) = place::notes_of(score, at.sync).get(at.index) else {
                continue;
            };
            let start = s.time_stamp as f64;
            staves[(n.header.staffn - 1) as usize].notes.push(Note {
                start,
                end: start + n.play_dur.max(1) as f64,
                key: n.note_num,
                velocity: n.on_velocity,
            });
        }
        let (num, denom) = time_sig_at(score, signs::left_of(score, end), 1).unwrap_or((4, 4));
        let times = vec![(0.0, num as i32, denom as i32)];
        let clip = written(staves, times, quantum, beam, usize::MAX).map_err(alert)?;

        let mut score = score.clone();
        let old = old.into_iter().map(Selected::Note).collect();
        let put = remove_all(&mut score, old).and_then(|_| {
            let end = end_meas_search(&score, measure);
            clipboard::paste(&mut score, &clip, end, 1, false)
        });
        let (first, last) = put.map_err(|e| alert(self.alert(e)))?;
        lay_out(&mut score, measure, last);
        let after = score.get(last).map_or(NILINK, |o| o.header.right);
        let new = notes_between(&score, first, after);
        self.take_new(score, new)
    }

    /// The end of `RecTransMerge`
    pub(super) fn merge_take(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some((take, notes)) = self.recorded.take() else {
            return Ok(Done::default());
        };
        let (quantum, beam) = Self::take_quantum(&mut asked);
        let score = self.score();
        let staffn = take.target.staffn;
        let here = signs::left_of(score, take.before);
        let bars = measures_from(score, here);
        let ends = bars.iter().map(|&b| end_meas_search(score, b));
        let mut times = Vec::new();
        let mut at = 0;
        for end in ends {
            let sig = time_sig_at(score, signs::left_of(score, end), staffn);
            let (num, denom) = sig.unwrap_or((4, 4));
            times.push((at as f64, num as i32, denom as i32));
            at += time_sig_dur(num, denom);
        }
        let too_late = notes.iter().any(|n| n.start >= at as f64);
        let mut staff = like(score, take.before, staffn);
        staff.notes = notes.into_iter().filter(|n| n.start < at as f64).collect();
        let ends = staff.notes.iter().map(|n| n.end);
        let staff_end = ends.fold(0.0, f64::max).ceil() as i32;
        let clip = written(vec![staff], times, quantum, beam, bars.len()).map_err(alert)?;
        let mut score = score.clone();
        // Whole-measure rests make room.
        let until = staff_end + take.start;
        let rests = bars.iter().filter(|&&b| measure_time(&score, b) < until);
        let rests = rests.flat_map(|&b| notes_between(&score, b, end_meas_search(&score, b)));
        let rests: Vec<Selected> = rests
            .filter(|n| {
                let note = place::notes_of(&score, n.sync).get(n.index);
                note.is_some_and(|n| {
                    n.voice == staffn && n.rest && n.header.sub_type == WHOLEMR_L_DUR
                })
            })
            .map(Selected::Note)
            .collect();
        let merged = match rests.is_empty() {
            true => Ok(()),
            false => remove_all(&mut score, rests),
        };
        let merged = merged.and_then(|_| {
            // The insertion point may have been before one of them.
            let before = end_meas_search(&score, bars[0]);
            let first = score.get(bars[0]).map_or(NILINK, |o| o.header.right);
            let before = match score.get(take.before) {
                Some(_) if score.walk().any(|o| o.index == take.before) => take.before,
                _ if first != NILINK => first,
                _ => before,
            };
            merge::merge(&mut score, &clip, before, staffn, true)
        });
        let new = merged.map_err(|e| match e {
            super::EditError::MergeConflict(_) => voice_is_full(),
            e => alert(self.alert(e)),
        })?;
        if let (Some(first), Some(last)) = (new.first(), new.last()) {
            let ends = [first.sync, last.sync].map(|l| measure_of(&score, l).unwrap_or(l));
            lay_out(&mut score, ends[0], ends[1]);
        }
        let mut done = self.take_new(score, new)?;
        if too_late {
            done.note = "What you played after the end of the score was left out. Add measures \
                         first to go on recording there."
                .into();
        }
        Ok(done)
    }

    /// `MetronomeDialog`
    pub(super) fn metronome_form(&self) -> Form {
        let m = prefs::with(|p| p.recording.metronome);
        Form::new("Metronome Preferences")
            .number("Note number", m.key, 1, 127)
            .number("Velocity", m.velocity, 1, 127)
            .number("Duration", m.duration, 1, 999)
            .after("milliseconds")
    }

    pub(super) fn set_metronome(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let mut new = prefs::get();
        new.recording.metronome = prefs::Metronome {
            key: asked.number().clamp(1, 127),
            velocity: asked.number().clamp(1, 127),
            duration: asked.number().clamp(1, 999),
        };
        prefs::set(new).map_err(alert)?;
        Ok(Done::default())
    }

    /// While recording, the insertion point stays where it is.
    pub(super) fn take_caret(&self) -> Option<Caret> {
        let take = self.take.as_ref()?;
        Some(Caret {
            before: take.before,
            staffn: take.target.staffn,
        })
    }
}

fn voice_is_full() -> PasteProblem {
    alert(
        "There is something in this voice already where you are recording. Record Merge needs \
         a staff that has nothing, or only whole-measure rests, there.",
    )
}

/// A staff to write on as at `at` in the score, with nothing recorded for it yet
fn like(score: &InterpretedScore, at: Link, staffn: i8) -> Recorded {
    Recorded {
        notes: Vec::new(),
        clef: get_context_at(score, at, staffn).clef_type as u8,
        flats: record::uses_flats(score, at, staffn),
    }
}

/// The measures from the one that holds `link` on, but for barlines that only end a system
fn measures_from(score: &InterpretedScore, link: Link) -> Vec<Link> {
    let first = measure_of(score, link);
    let all = score.walk().skip_while(|o| Some(o.index) != first);
    let all = all.filter(|o| matches!(o.data, ObjData::Measure(_)));
    all.map(|o| o.index)
        .filter(|&m| Some(m) == first || !barlines::is_fake(score, m))
        .collect()
}

/// `MIDI2Night` and `EncloseSel`: put notes of unknown duration at the insertion point, in a
/// measure of their own.
fn put_unknown(
    score: &mut InterpretedScore,
    take: &Take,
    notes: &[Note],
    chord_ms: f64,
) -> Result<Vec<NoteRef>, super::EditError> {
    const SINGLE: i8 = 1;
    let bar = |score: &mut InterpretedScore, before: Link| {
        let kind = SINGLE;
        apply_to(score, EditOp::InsertBarline { before, kind })?;
        Ok::<Link, super::EditError>(signs::left_of(score, before))
    };
    let left = signs::left_of(score, take.before);
    let measure = measure_of(score, left).ok_or(super::EditError::NotInMeasure(take.before))?;
    let content = score.get(measure).map_or(NILINK, |o| o.header.right);
    let end = end_meas_search(score, measure);
    let is_first = content == take.before;
    let is_last = end == take.before;
    let at_bar = matches!(score.get(end).map(|o| &o.data), Some(ObjData::Measure(_)));
    let end = match is_last && at_bar {
        true => end,
        false => bar(score, take.before)?,
    };
    if !is_first {
        bar(score, end)?;
    }
    let measure = measure_of(score, signs::left_of(score, end));
    let measure = measure.ok_or(super::EditError::NotInMeasure(end))?;
    // A whole-measure rest makes room, as when a note is entered.
    let content = score.get(measure).map_or(NILINK, |o| o.header.right);
    let rests: Vec<Selected> = notes_between(score, content, end)
        .into_iter()
        .filter(|n| {
            let note = place::notes_of(score, n.sync).get(n.index);
            note.is_some_and(|n| n.rest && n.header.sub_type == WHOLEMR_L_DUR)
        })
        .map(Selected::Note)
        .collect();
    if !rests.is_empty() {
        remove_all(score, rests)?;
    }

    let scale = Tempi::marked(score).scale_at(take.start as i64) as f64 / 60_000.0;
    let chord = chord_ms * scale;
    let mut groups: Vec<Vec<Note>> = Vec::new();
    for n in notes {
        match groups.last_mut() {
            Some(g) if n.start - g[g.len() - 1].start < chord => g.push(*n),
            _ => groups.push(vec![*n]),
        }
    }
    let unknown = Written {
        l_dur: UNKNOWN_L_DUR,
        ndots: 0,
    };
    let limit = MAX_SAFE_MEASDUR as f64;
    let mut new = Vec::new();
    for group in &groups {
        let start = group[0].start.min(limit);
        // Which staff each is on: `USESTAFF`
        let staff_of = |n: &Note| match take.split {
            Some((other, point)) if (n.key < point) != (take.target.staffn > other) => other,
            _ => take.target.staffn,
        };
        let mut sync = None;
        for staffn in [Some(take.target.staffn), take.split.map(|s| s.0)] {
            let Some(staffn) = staffn else { continue };
            let here: Vec<&Note> = group.iter().filter(|n| staff_of(n) == staffn).collect();
            if here.is_empty() {
                continue;
            }
            // `enter` takes what is played, not what is written.
            let up = performance::transposition(score, staffn);
            let keys = here.iter().map(|n| Key {
                number: (n.key as i16 + up).clamp(0, 127) as u8,
                velocity: n.velocity,
            });
            let keys: Vec<Key> = keys.collect();
            let voice = match staffn == take.target.staffn {
                true => take.target.voice,
                false => staffn,
            };
            let at = sync.map_or(At::Before(end), At::Sync);
            let to = Target { staffn, voice };
            let entered = record::enter(score, at, to, &keys, unknown)?;
            record::set_velocities(score, &entered, &keys);
            for at in &entered {
                sync = Some(at.sync);
                let list = clipboard::notes_mut(score, at.sync);
                let Some(n) = list.and_then(|l| l.get_mut(at.index)) else {
                    continue;
                };
                let played = here.iter().find(|h| h.key == n.note_num);
                let ticks = played.map_or(QUARTER as f64, |h| h.end - h.start);
                n.play_dur = ticks.round().clamp(1.0, i16::MAX as f64) as i16;
            }
            new.extend(entered);
        }
        let object = sync.and_then(|s| score.get_mut(s));
        if let Some(ObjData::Sync(s)) = object.map(|o| &mut o.data) {
            s.time_stamp = start.round() as u16;
        }
    }
    // The music after it begins when the last note ends.
    let length = notes.iter().map(|n| n.end).fold(0.0, f64::max).min(limit);
    let old = measure_time(score, end) - measure_time(score, measure);
    let change = length.round() as i32 - old;
    let later: Vec<Link> = score
        .walk()
        .map(|o| o.index)
        .skip_while(|&l| l != end)
        .collect();
    for link in later {
        if let Some(ObjData::Measure(m)) = score.get_mut(link).map(|o| &mut o.data) {
            m.l_time_stamp += change;
        }
    }
    lay_out(score, measure, measure);
    Ok(new)
}
