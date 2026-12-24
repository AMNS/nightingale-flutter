//! Step Record Insert and Step Record Merge (OG `StepRecord`): the MIDI keyboard says which
//! notes, and the computer's how long they are.
//!
//! OG shows the last few notes in a box, and puts them into the score at the end. Here they
//! are in the score at once. It is all one change for Undo.

use super::super::record::{self, At, Key, KeyEvent, Target, Timeline, Written};
use super::settings::alert;
use super::{Caret, Done, Editor, PasteProblem};
use crate::basic_types::Link;
use crate::duration::code_to_l_dur;
use crate::edit::select::Selected;
use crate::edit::{place, EditError, NoteRef};
use crate::ngl::interpret::InterpretedScore;
use crate::time_stamps::MAX_SAFE_MEASDUR;
use crate::ui::tools::ToolKind;

const QUARTER: i8 = 4;
/// `MAX_MEASNODES`: so many chords and rests can be recorded at a time.
const MOST: usize = 250;

/// The last note, chord or rest, whose duration can still be changed
#[derive(Debug, Clone)]
struct Last {
    keys: Vec<Key>,
    at: At,
    time: i32,
    /// `noteDur` when it was entered, how many times that it lasts, and its dots
    l_dur: i8,
    clocks: u32,
    dots: u8,
    /// The score before it, and how many notes had been entered
    before: InterpretedScore,
    entered: usize,
}

#[derive(Debug, Clone)]
pub(super) struct Step {
    score: InterpretedScore,
    /// The insertion point
    before: Link,
    target: Target,
    /// What to merge with
    timeline: Option<Timeline>,
    /// When the next note is, from the start of the score if it is to be merged
    time: i32,
    start: i32,
    l_dur: i8,
    rest: bool,
    paused: bool,
    /// Keys that others may still come to, for a chord, and when they were pressed
    waiting: Vec<(f64, Key)>,
    last: Option<Last>,
    entered: Vec<NoteRef>,
    count: usize,
    left_out: usize,
}

impl Step {
    /// Enter `keys`, or a rest, after what there is already.
    fn enter(&mut self, keys: Vec<Key>) -> Result<(), EditError> {
        let keys = if self.rest { Vec::new() } else { keys };
        let at = match &self.timeline {
            Some(t) => t.place(&self.score, self.time, self.target.voice),
            None => At::Before(self.before),
        };
        let last = Last {
            keys,
            at,
            time: self.time,
            l_dur: self.l_dur,
            clocks: 1,
            dots: 0,
            before: self.score.clone(),
            entered: self.entered.len(),
        };
        self.put(last)?;
        self.count += 1;
        Ok(())
    }

    /// `MRSetNRCDur`
    fn put(&mut self, last: Last) -> Result<(), EditError> {
        let mut written = record::clocks_to_dur(last.clocks, last.l_dur);
        if last.dots > 0 {
            written.ndots = last.dots;
        }
        // What is shorter than a 128th can't be.
        while written.ndots > 0 && written.l_dur + written.ndots as i8 > super::MAX_L_DUR {
            written.ndots -= 1;
        }
        let mut score = last.before.clone();
        let (notes, left_out) =
            record::enter(&mut score, last.at, self.target, &last.keys, written)?;
        record::set_velocities(&mut score, &notes, &last.keys);
        self.score = score;
        self.left_out += left_out;
        let Written { l_dur, ndots } = written;
        self.time = last.time + code_to_l_dur(l_dur, ndots);
        self.entered.truncate(last.entered);
        self.entered.extend(&notes);
        self.last = Some(last);
        Ok(())
    }

    /// `FindDeflamGap`: enter the chords that are complete.
    fn take_chords(&mut self, now: f64) -> Result<bool, EditError> {
        let gap = record::settings(&self.score).0 as f64;
        let mut any = false;
        while let Some(&(latest, _)) = self.waiting.last() {
            let pairs = self.waiting.windows(2);
            let mut gaps = pairs.map(|w| w[1].0 - w[0].0);
            let split = match gaps.position(|g| g >= gap) {
                Some(i) => i + 1,
                None if now - latest > gap => self.waiting.len(),
                None => break,
            };
            let keys = self.waiting.drain(..split).map(|k| k.1).collect();
            self.enter(keys)?;
            any = true;
        }
        Ok(any)
    }

    /// "You've reached the time limit" and "the limit of new notes/chords"
    fn is_full(&self) -> bool {
        self.time - self.start > MAX_SAFE_MEASDUR || self.count >= MOST
    }

    /// Whether anything has been recorded.
    pub(super) fn any(&self) -> bool {
        !self.entered.is_empty()
    }

    fn page(&self) -> usize {
        let last = self.entered.last();
        last.map_or(0, |n| place::page_of(&self.score, n.sync))
    }
}

impl Editor {
    pub(super) fn stepped_score(&self) -> Option<&InterpretedScore> {
        self.step.as_ref().map(|s| &s.score)
    }

    /// Whether Step Record is going on.
    pub fn is_stepping(&self) -> bool {
        self.step.is_some()
    }

    /// Whether keys were pressed that others may still come to, for a chord.
    pub fn step_is_waiting(&self) -> bool {
        self.step.as_ref().is_some_and(|s| !s.waiting.is_empty())
    }

    /// What to show meanwhile (`RecordMessage`), or empty.
    pub fn step_message(&self) -> &'static str {
        match &self.step {
            None if self.is_taking() => "RECORDING. Click or press any key to stop.",
            None => "",
            Some(s) if s.paused => "PAUSED. Type Esc to go on, or click to stop recording.",
            Some(_) => {
                "RECORDING. Type a note or rest to set the duration, space to lengthen the last \
                 note, period to dot it, Esc to pause. Click to stop."
            }
        }
    }

    /// Where recorded notes go, if there is an insertion point.
    pub(super) fn record_target(&self) -> Option<(Caret, Target)> {
        let caret = self.caret.filter(|_| self.selected.is_empty())?;
        let voice = self.look.map_or(caret.staffn, |l| l.voice);
        let staffn = caret.staffn;
        Some((caret, Target { staffn, voice }))
    }

    /// `OKToRecord`: with a voice looked at, only onto staves of its part.
    pub(super) fn check_record_part(&self, staffn: i8) -> Result<(), PasteProblem> {
        let part =
            |p: &crate::obj_types::PartInfo| (p.first_staff..=p.last_staff).contains(&staffn);
        let here = self.score().part_infos.iter().skip(1).position(part);
        match self.look {
            Some(l) if here.map(|p| p + 1) != Some(l.part) => Err(alert(
                "You can't Record onto a staff in one part while Looking at a voice in another \
                 part.",
            )),
            _ => Ok(()),
        }
    }

    /// Begin Step Record, with the durations of this tool, if it has one.
    pub fn start_step(
        &mut self,
        merge: bool,
        tool: Option<ToolKind>,
    ) -> Result<Done, PasteProblem> {
        let Some((caret, target)) = self.record_target() else {
            return Err(alert("Can't Step Record without an insertion point."));
        };
        self.check_record_part(target.staffn)?;
        let score = self.score().clone();
        let before = super::super::signs::insert_point(&score, caret.before)
            .map_err(|e| alert(self.alert(e)))?;
        // With nothing after it there is nothing to merge with.
        let timeline = merge.then(|| Timeline::from(&score, before)).flatten();
        let start = timeline.as_ref().map_or(0, |t| t.start());
        let mut step = Step {
            score,
            before,
            target,
            timeline,
            time: start,
            start,
            l_dur: QUARTER,
            rest: false,
            paused: false,
            waiting: Vec::new(),
            last: None,
            entered: Vec::new(),
            count: 0,
            left_out: 0,
        };
        step.score.heaps_raw = None;
        self.step = Some(step);
        if let Some(tool) = tool {
            self.step_tool(tool);
        }
        Ok(Done::default())
    }

    /// Messages from the MIDI keyboard, and when they came, in milliseconds, and what time it
    /// is now.
    pub fn step_midi(
        &mut self,
        now: f64,
        messages: &[(f64, Vec<u8>)],
    ) -> Result<Done, PasteProblem> {
        let Some(step) = self.step.as_mut() else {
            return Ok(Done::default());
        };
        if !step.paused {
            for (time, message) in messages {
                if let Some(KeyEvent::Down(key)) = record::key_event(message) {
                    step.waiting.push((*time, key));
                }
            }
        }
        let entered = step.take_chords(now);
        self.after_step(entered)
    }

    fn after_step(&mut self, entered: Result<bool, EditError>) -> Result<Done, PasteProblem> {
        let Some(step) = self.step.as_ref() else {
            return Ok(Done::default());
        };
        match entered {
            Ok(any) if step.is_full() => {
                let mut done = self.stop_step()?;
                done.note = "You've reached the limit of what can be recorded at a time. What \
                             you have recorded is in the score."
                    .into();
                done.page = done.page.filter(|_| any);
                Ok(done)
            }
            Ok(any) => Ok(Done {
                page: any.then(|| step.page()),
                note: String::new(),
            }),
            Err(e) => {
                // What came before is kept.
                let why = self.alert(e);
                if let Some(step) = self.step.as_mut() {
                    step.waiting.clear();
                }
                let mut done = self.stop_step()?;
                done.note = why;
                Ok(done)
            }
        }
    }

    /// `SRKeyDown` for a note or rest: what comes next has this duration.
    pub fn step_tool(&mut self, tool: ToolKind) {
        let Some(step) = self.step.as_mut() else {
            return;
        };
        match tool {
            ToolKind::Note(l_dur) if l_dur > 0 => (step.l_dur, step.rest) = (l_dur, false),
            ToolKind::Rest(l_dur) if l_dur > 0 => (step.l_dur, step.rest) = (l_dur, true),
            _ => {}
        }
    }

    /// `CLOCK_CHAR`: make the last note, chord or rest longer by the duration it was entered
    /// with.
    pub fn step_lengthen(&mut self) -> Result<Done, PasteProblem> {
        self.change_last(|last| {
            last.clocks += 1;
            last.dots = record::clocks_to_dur(last.clocks, last.l_dur).ndots.min(2);
        })
    }

    /// `AUGDOT_CHAR`: give it one more dot, or none after two.
    pub fn step_dot(&mut self) -> Result<Done, PasteProblem> {
        self.change_last(|last| {
            // `PowerOf2Floor`
            last.clocks = 1 << last.clocks.ilog2();
            last.dots = (last.dots + 1) % 3;
        })
    }

    fn change_last(&mut self, change: impl FnOnce(&mut Last)) -> Result<Done, PasteProblem> {
        let Some(step) = self.step.as_mut() else {
            return Ok(Done::default());
        };
        // Those that are still waiting come first.
        let mut changed = step.take_chords(f64::INFINITY);
        if changed.is_ok() {
            if let Some(mut last) = step.last.clone() {
                change(&mut last);
                changed = step.put(last).map(|_| true);
            }
        }
        self.after_step(changed)
    }

    /// `PAUSE_CHAR`
    pub fn step_pause(&mut self) {
        if let Some(step) = self.step.as_mut() {
            step.paused ^= true;
        }
    }

    /// End Step Record. What was recorded is selected.
    pub fn stop_step(&mut self) -> Result<Done, PasteProblem> {
        self.doing("Step Record");
        let waiting = self.step.as_mut().map(|s| s.take_chords(f64::INFINITY));
        let Some(step) = self.step.take() else {
            return Ok(Done::default());
        };
        let mut note = match step.left_out {
            0 => String::new(),
            n => format!(
                "Nightingale can't handle chords containing unisons, so {n} of the notes \
                 couldn't be entered."
            ),
        };
        if let Some(Err(e)) = waiting {
            note = self.alert(e);
        }
        if step.entered.is_empty() {
            return Ok(Done { page: None, note });
        }
        let page = step.page();
        self.replace(step.score, page)?;
        self.selected = step.entered.into_iter().map(Selected::Note).collect();
        Ok(Done {
            page: Some(page),
            note,
        })
    }

    /// Where the next note goes, for the insertion point.
    pub(super) fn step_caret(&self) -> Option<Caret> {
        let step = self.step.as_ref()?;
        let staffn = step.target.staffn;
        let before = match &step.timeline {
            None => step.before,
            Some(t) => match t.place(&step.score, step.time, step.target.voice) {
                At::Sync(l) | At::Before(l) => l,
            },
        };
        Some(Caret { before, staffn })
    }
}

#[cfg(test)]
impl Editor {
    /// Set the insertion point, as clicking with the arrow does.
    pub(in crate::edit) fn put_caret(&mut self, before: Link, staffn: i8) {
        self.selected.clear();
        self.caret = Some(Caret { before, staffn });
    }
}
