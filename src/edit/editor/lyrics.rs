//! Flow In Text (OG CFilesEditor/FlowInText.cp): words, syllable by syllable, under notes. In
//! OG, each click on a note takes the next one; here they go to the notes that are selected.

use super::{Done, Editor, PasteProblem};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::edit::form::{Answers, Form};
use crate::edit::texts::{self, NewText, TextPlace};
use crate::edit::{note_at, EditError};
use crate::ngl::interpret::{InterpretedScore, ObjData, TextStyle};
use crate::obj_types::GraphicType;
use crate::render::text_width::text_width;
use crate::time_stamps::measure_of;
use std::collections::BTreeMap;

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
}

impl Editor {
    /// `FlowInDialog`
    pub(super) fn flow_form(&self) -> Form {
        let names = (1..=9).map(|n| format!("Style {n}")).collect();
        let score = self.score();
        let lyric = |&s: &u8| {
            let style = score.text_styles.get(s as usize - 1);
            style.is_some_and(|s| s.lyric)
        };
        let first = texts::regular_styles().position(|s| lyric(&s)).unwrap_or(0);
        Form::new("Flow In Text")
            .menu("Flow-in Text in Style", names, first)
            .number("Distance below the staff", 6, -40, 60)
            .after("half-spaces")
            .text("Text", "")
            .note(
                "Each note or chord selected gets a word, or a syllable that ends with a hyphen: \
                 \u{201c}hal-le-lu-jah\u{201d}. Notes tied to the one before get none.",
            )
            .ok("Flow")
    }

    /// `DoTextFlowIn`
    pub(super) fn flow_in(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let style = texts::regular_styles().nth(asked.choice()).unwrap_or(4);
        let below = asked.number().clamp(-40, 40) as i16;
        let words = syllables(asked.text());
        let score = self.score();
        let look = score.text_styles.get(style as usize - 1).cloned();
        let look =
            look.ok_or_else(|| PasteProblem::Alert("This score has no text styles.".into()))?;
        // The syncs of each voice, in order
        let mut syncs: BTreeMap<i8, Vec<(Link, i8)>> = BTreeMap::new();
        for (voice, all) in self.selected_syncs(false) {
            for sync in all {
                let mut here = self.selected_notes().into_iter();
                let note = here.find_map(|n| {
                    let note = note_at(score, n).ok()?;
                    (n.sync == sync && note.voice == voice).then_some(note)
                });
                if let Some(n) = note.filter(|n| !n.rest && !n.tied_l) {
                    syncs
                        .entry(voice)
                        .or_default()
                        .push((sync, n.header.staffn));
                }
            }
        }
        // One voice after the other, as with several clicks
        let places: Vec<(Link, i8, i8)> = syncs
            .into_iter()
            .flat_map(|(voice, all)| all.into_iter().map(move |(l, s)| (l, s, voice)))
            .collect();
        if words.is_empty() || places.is_empty() {
            return Ok(Done::default());
        }
        let left = words.len().saturating_sub(places.len());
        self.change_selected(|score| {
            flow(score, &places, &words, style, &look, below)?;
            Ok(match left {
                0 => String::new(),
                n => format!(
                    "There were not enough notes selected for the last {n} syllable(s), from \
                     \u{201c}{}\u{201d} on.",
                    words[places.len()]
                ),
            })
        })
    }
}

fn flow(
    score: &mut InterpretedScore,
    places: &[(Link, i8, i8)],
    words: &[String],
    style: u8,
    look: &TextStyle,
    below: i16,
) -> Result<(), EditError> {
    let mut hyphens: Vec<Hyphen> = Vec::new();
    let mut before: Option<(Link, Link, i8)> = None;
    let mut measures = Vec::new();
    for (&(sync, staffn, voice), word) in places.iter().zip(words) {
        let goes_on = look.lyric && word.len() > 1 && word.ends_with('-');
        let text = match goes_on {
            true => &word[..word.len() - 1],
            false => word,
        };
        let text = insert(score, sync, staffn, voice, below, text, style, look)?;
        if let Some((from, at, _)) = before.filter(|b| b.2 == voice) {
            hyphens.push(Hyphen {
                from: (from, at),
                to: (text, sync),
                staffn,
                voice,
            });
        }
        before = goes_on.then_some((text, sync, voice));
        measures.extend(measure_of(score, sync));
    }
    if !look.lyric {
        return Ok(());
    }
    measures.dedup();
    for measure in measures {
        crate::respace::respace_measure(score, measure);
    }
    for h in hyphens {
        add_hyphens(score, &h, style, look, below)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn insert(
    score: &mut InterpretedScore,
    sync: Link,
    staffn: i8,
    voice: i8,
    below: i16,
    text: &str,
    style: u8,
    look: &TextStyle,
) -> Result<Link, EditError> {
    let lines = get_context_at(score, sync, staffn).staff_lines as i16;
    let place = TextPlace::Object {
        link: sync,
        staffn,
        voice,
        half_ln: 2 * (lines - 1) + below,
    };
    let new = NewText {
        kind: GraphicType::GrString,
        text: text.to_string(),
        style,
        look: look.clone(),
        expanded: false,
    };
    texts::insert_text(score, place, &new)?;
    Ok(score.get(sync).map_or(NILINK, |o| o.header.left))
}

/// `AddHyphens`: hyphens in the space between two syllables; if they are in different systems,
/// one after the first.
fn add_hyphens(
    score: &mut InterpretedScore,
    h: &Hyphen,
    style: u8,
    look: &TextStyle,
    below: i16,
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
        let new = insert(score, h.from.1, h.staffn, h.voice, below, "-", style, look)?;
        if let Some(o) = score.get_mut(new) {
            o.header.xd = (at * 16.0) as Ddist;
        }
    }
    Ok(())
}
