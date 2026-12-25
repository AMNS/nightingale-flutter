//! Flow In Text (OG CFilesEditor/FlowInText.cp): words, syllable by syllable, under the notes
//! that are clicked.

use super::commands::code;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::edit::form::{Answers, Form};
use crate::edit::place::PagePoint;
use crate::edit::texts::{self, NewText, TextPlace};
use crate::edit::{place, reformat, slurs, EditError, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData, TextStyle};
use crate::obj_types::GraphicType;
use crate::render::text_width::text_width;

use crate::time_stamps::measure_of;
use std::collections::HashSet;

/// The widest space for one hyphen, in points
const HYPHEN_EVERY: f32 = 36.0;

/// `GetSyllable`: the syllables of a text, which spaces or hyphens end. The hyphens stay.
fn syllables(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    for word in text.split_whitespace() {
        let mut syllable = String::new();
        for c in word.chars() {
            syllable.push(c);
            if c == '-' && syllable.len() > 1 {
                all.push(std::mem::take(&mut syllable));
            }
        }
        if !syllable.is_empty() {
            all.push(syllable);
        }
    }
    all
}

/// A syllable that goes on
struct Hyphen {
    from: (Link, Link),
    to: (Link, Link),
    staffn: i8,
    voice: i8,
    half_ln: i16,
}

/// The text, and which syllable comes next: `lyricBlk` and `currWord`. They stay when it is
/// done, to go on later.
pub(super) type Words = (String, usize);

/// `DEFAULT_VPOS`: how high text goes at first, in half-spaces below the top of the staff
const DEFAULT_HALF_LN: i16 = 14;

/// A syllable that was flowed in
struct Placed {
    text: Link,
    sync: Link,
    staffn: i8,
    voice: i8,
    half_ln: i16,
    /// Which one it is
    word: usize,
    /// Which one was to come next before
    before: usize,
    /// Whether a hyphen is to come after it
    goes_on: bool,
}

/// `FlowInTextObjects`, which goes on until it is stopped
pub(super) struct Flow {
    /// The score with what has been flowed in so far
    score: InterpretedScore,
    words: Vec<String>,
    next: usize,
    half_ln: i16,
    style: u8,
    look: TextStyle,
    placed: Vec<Placed>,
}

impl Flow {
    /// `InsertSyllable`. With `again` it is the last one once more, and what comes next stays.
    fn place(
        &mut self,
        (sync, staffn, voice): (Link, i8, i8),
        again: bool,
        centered: bool,
    ) -> Result<bool, EditError> {
        let last = self.placed.last().filter(|_| again);
        let which = last.map_or(self.next, |p| p.word);
        let Some(word) = self.words.get(which) else {
            return Ok(false);
        };
        let goes_on = self.look.lyric && word.len() > 1 && word.ends_with('-');
        let text = match goes_on {
            true => &word[..word.len() - 1],
            false => word,
        };
        let half_ln = self.half_ln;
        let place = TextPlace::Object {
            link: sync,
            staffn,
            voice,
            half_ln,
        };
        let link = insert(&mut self.score, place, text, self.style, &self.look)?;
        if !centered {
            if let Some(o) = self.score.get_mut(link) {
                o.header.xd = 0;
            }
        }
        self.placed.push(Placed {
            text: link,
            sync,
            staffn,
            voice,
            half_ln,
            word: which,
            before: self.next,
            goes_on,
        });
        self.next = self.next.max(which + 1);
        Ok(true)
    }

    /// What comes after the last syllable: `RespaceBars` and `AddHyphens`
    fn finish(mut self) -> Result<InterpretedScore, EditError> {
        if !self.look.lyric {
            return Ok(self.score);
        }
        let score = &mut self.score;
        let syncs: HashSet<Link> = self.placed.iter().map(|p| p.sync).collect();
        // All measures from the first to the last with any
        let mut measures = Vec::new();
        let (mut measure, mut seen) = (None, 0);
        for o in score.walk() {
            if matches!(o.data, ObjData::Measure(_)) {
                measure = Some(o.index);
                if seen > 0 && seen < syncs.len() {
                    measures.push(o.index);
                }
            } else if syncs.contains(&o.index) {
                if seen == 0 {
                    measures.extend(measure);
                }
                seen += 1;
            }
        }
        for measure in measures {
            crate::respace::respace_measure(score, measure);
        }
        // Each ends at the next syllable of its voice.
        for (i, from) in self.placed.iter().enumerate().filter(|(_, p)| p.goes_on) {
            let mut later = self.placed[i + 1..].iter();
            let Some(to) = later.find(|to| to.voice == from.voice) else {
                continue;
            };
            if !is_after(score, from.sync, to.sync) {
                continue;
            }
            let hyphen = Hyphen {
                from: (from.text, from.sync),
                to: (to.text, to.sync),
                staffn: from.staffn,
                voice: from.voice,
                half_ln: from.half_ln,
            };
            add_hyphens(score, &hyphen, self.style, &self.look)?;
        }
        Ok(self.score)
    }
}

/// `IsAfter`
fn is_after(score: &InterpretedScore, first: Link, second: Link) -> bool {
    let mut from = score.walk().skip_while(|o| o.index != first).skip(1);
    from.any(|o| o.index == second)
}

impl Editor {
    /// `FlowInDialog`
    pub(super) fn flow_form(&self) -> Form {
        let score = self.score();
        let lyric = |s: u8| {
            let style = score.text_styles.get(s as usize - 1);
            style.is_some_and(|s| s.lyric)
        };
        let styles = texts::regular_styles().enumerate();
        let names = styles.map(|(i, s)| match lyric(s) {
            true => format!("Style {} (Lyric Style)", i + 1),
            false => format!("Style {}", i + 1),
        });
        let first = texts::regular_styles().position(lyric).unwrap_or(0);
        let (text, next) = self.words.clone();
        let mut form = Form::new("Flow In Text")
            .menu("Flow-in Text in Style", names.collect(), first)
            .lines("", &text);
        // In OG, it begins where the cursor is in the text.
        if let Some(word) = syllables(&text).get(next).filter(|_| next > 0) {
            form = form.check(&format!("Go on from \u{201c}{word}\u{201d}"), true);
        }
        form.note(
            "Click a note for each word, or syllable that ends with a hyphen: \
             \u{201c}hal-le-lu-jah\u{201d}. Drag up or down to change the height. Tab goes to \
             the next note, and Backspace takes the last one back. With the Option key the last \
             one is repeated; with Shift it isn't centered.",
        )
        .ok("Flow")
    }

    /// `DoTextFlowIn`, up to the first click
    pub(super) fn flow_in(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let style = texts::regular_styles().nth(asked.choice()).unwrap_or(4);
        let text = asked.text().to_string();
        let words = syllables(&text);
        let look = self.score().text_styles.get(style as usize - 1).cloned();
        let look =
            look.ok_or_else(|| PasteProblem::Alert("This score has no text styles.".into()))?;
        let (before, reached) = &self.words;
        let asked_to_go_on = (1..syllables(before).len()).contains(reached);
        let goes_on = asked_to_go_on && asked.is_on();
        let next = match goes_on && *reached < words.len() {
            true => *reached,
            false => 0,
        };
        self.words = (text, next);
        if words.is_empty() {
            return Ok(Done::default());
        }
        let mut score = self.score().clone();
        score.heaps_raw = None;
        self.flow = Some(Flow {
            score,
            words,
            next,
            half_ln: DEFAULT_HALF_LN,
            style,
            look,
            placed: Vec::new(),
        });
        Ok(Done::default())
    }

    pub fn is_flowing(&self) -> bool {
        self.flow.is_some()
    }

    pub(super) fn flowed_score(&self) -> Option<&InterpretedScore> {
        self.flow.as_ref().map(|f| &f.score)
    }

    pub(super) fn has_flowed(&self) -> bool {
        self.flow.as_ref().is_some_and(|f| !f.placed.is_empty())
    }

    /// `FlowDrawMsgBox`
    pub(super) fn flow_message(&self) -> Option<[String; 2]> {
        let flow = self.flow.as_ref()?;
        let word = flow.words.get(flow.next).cloned();
        let word = word.unwrap_or_else(|| "[end of text]".into());
        Some([word, "CMD-. TO EXIT".into()])
    }

    /// A click on a note or rest: it gets the next syllable. If the mouse was dragged, that
    /// goes as high as it went, `to`, and otherwise as high as the last one.
    pub fn flow_click(
        &mut self,
        down: PagePoint,
        to: Option<f32>,
        again: bool,
        centered: bool,
    ) -> Result<Done, PasteProblem> {
        let Some(flow) = self.flow.as_mut() else {
            return Ok(Done::default());
        };
        let on_note = place::note_at_point(&flow.score, down);
        let is_sync = |at: &NoteRef| matches!(flow.score.get(at.sync), Some(o) if matches!(o.data, ObjData::Sync(_)));
        if on_note.filter(is_sync).is_none() {
            return Ok(Done::default());
        }
        let TextPlace::Object {
            link,
            staffn,
            voice,
            half_ln,
        } = place::text_place(&flow.score, down, to.unwrap_or(down.y))
        else {
            return Ok(Done::default());
        };
        if to.is_some() {
            flow.half_ln = half_ln;
        }
        self.flow_to((link, staffn, voice), again, centered)
    }

    /// Tab: the next note or rest of the voice gets the next syllable.
    pub fn flow_next(&mut self, again: bool, centered: bool) -> Result<Done, PasteProblem> {
        let to = self.flow.as_ref().and_then(|flow| {
            let last = flow.placed.last()?;
            let sync = slurs::next_in_voice(&flow.score, last.sync, last.voice)?;
            let mut notes = place::notes_of(&flow.score, sync).iter();
            let note = notes.find(|n| n.voice == last.voice)?;
            Some((sync, note.header.staffn, last.voice))
        });
        match to {
            Some(to) => self.flow_to(to, again, centered),
            None => Ok(Done::default()),
        }
    }

    fn flow_to(
        &mut self,
        to: (Link, i8, i8),
        again: bool,
        centered: bool,
    ) -> Result<Done, PasteProblem> {
        let Some(flow) = self.flow.as_mut() else {
            return Ok(Done::default());
        };
        let placed = flow.place(to, again, centered);
        let page = place::page_of(&flow.score, to.0);
        let bring = place::sync_rects(&flow.score).get(&to.0).copied();
        match placed {
            Ok(true) => {
                self.bring = bring;
                Ok(Done {
                    page: Some(page),
                    note: String::new(),
                })
            }
            Ok(false) => Ok(Done::default()),
            Err(e) => Err(PasteProblem::Alert(self.alert(e))),
        }
    }

    /// Backspace: take the last syllable back.
    pub fn flow_back(&mut self) -> Done {
        let Some(flow) = self.flow.as_mut() else {
            return Done::default();
        };
        let Some(last) = flow.placed.pop() else {
            return Done::default();
        };
        flow.next = last.before;
        let page = place::page_of(&flow.score, last.text);
        let after = flow.score.get(last.text).map_or(NILINK, |o| o.header.right);
        reformat::delete_range(&mut flow.score, last.text, after);
        Done {
            page: Some(page),
            note: String::new(),
        }
    }

    /// Command-period, or a click beside the pages. All that was flowed in is one change.
    pub fn stop_flow(&mut self) -> Result<Done, PasteProblem> {
        let Some(flow) = self.flow.take() else {
            return Ok(Done::default());
        };
        self.words.1 = flow.next;
        let Some(first) = flow.placed.first() else {
            return Ok(Done::default());
        };
        let page = place::page_of(&flow.score, first.sync);
        let score = flow.finish();
        let score = score.map_err(|e| PasteProblem::Alert(self.alert(e)))?;
        self.doing_command(code::FLOW_IN);
        let selected = self.selected.clone();
        self.replace(score, page)?;
        self.selected = selected;
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }
}

fn insert(
    score: &mut InterpretedScore,
    place: TextPlace,
    text: &str,
    style: u8,
    look: &TextStyle,
) -> Result<Link, EditError> {
    let new = NewText {
        kind: GraphicType::GrString,
        text: text.to_string(),
        style,
        look: look.clone(),
        expanded: false,
    };
    texts::insert_text(score, place, &new)?;
    let TextPlace::Object { link, .. } = place else {
        return Err(EditError::NoSuchPlace);
    };
    Ok(score.get(link).map_or(NILINK, |o| o.header.left))
}

/// `AddHyphens`: hyphens in the space between two syllables; if they are in different systems,
/// one after the first.
fn add_hyphens(
    score: &mut InterpretedScore,
    h: &Hyphen,
    style: u8,
    look: &TextStyle,
) -> Result<(), EditError> {
    let system = |score: &InterpretedScore, l: Link| {
        measure_of(score, l).and_then(|m| match &score.get(m)?.data {
            ObjData::Measure(m) => Some(m.system_l),
            _ => None,
        })
    };
    // From the start of the system, in points
    let x = |score: &InterpretedScore, sync: Link| {
        let ctx = get_context_at(score, sync, h.staffn);
        let xd = score.get(sync).map_or(0, |o| o.header.xd);
        (ctx.measure_left as f32 + xd as f32) / 16.0
    };
    let ctx = get_context_at(score, h.from.1, h.staffn);
    let space = ctx.staff_height / (ctx.staff_lines as Ddist - 1).max(1);
    let font = crate::draw::draw_object::style_font(look, space);
    let xd =
        |score: &InterpretedScore, l: Link| score.get(l).map_or(0, |o| o.header.xd) as f32 / 16.0;
    let key = score
        .get(h.from.0)
        .map_or(NILINK, |o| o.header.first_sub_obj);
    let width = score
        .graphic_strings
        .get(&key)
        .map_or(0.0, |t| text_width(t, &font));
    let hyphen = text_width("-", &font);
    let start = xd(score, h.from.0) + width;
    let same = system(score, h.from.1) == system(score, h.to.1);
    let mut offsets = Vec::new();
    if same {
        let end = x(score, h.to.1) - x(score, h.from.1) + xd(score, h.to.0);
        let gap = end - start;
        let n = (gap / HYPHEN_EVERY).ceil().max(1.0) as usize;
        if gap > hyphen {
            let each = gap / n as f32;
            offsets.extend((0..n).map(|i| start + each * (i as f32 + 0.5) - hyphen / 2.0));
        }
    } else {
        offsets.push(start + hyphen);
    }
    for at in offsets {
        let place = TextPlace::Object {
            link: h.from.1,
            staffn: h.staffn,
            voice: h.voice,
            half_ln: h.half_ln,
        };
        let new = insert(score, place, "-", style, look)?;
        if let Some(o) = score.get_mut(new) {
            o.header.xd = (at * 16.0) as Ddist;
        }
    }
    Ok(())
}
