//! Dragging with the arrow and the Option key, and double-clicking (OG `DoSymbolDrag` and
//! `DoOpenSymbol`).
//!
//! While something is dragged, the score is drawn as it would be if it were let go there. OG
//! shows only the symbol.

use super::info::{ask_reach, reach_of};
use super::settings::alert;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::{Link, NILINK};
use crate::chord_frame::ChordFrame;
use crate::defs::{FIRSTHAIRPIN_DYNAM, FONT_THISITEMONLY};
use crate::draw::draw_object::ENDING_LABELS;
use crate::draw::draw_pedal::{self, PedalLook};
use crate::edit::drag::{self, Axis, Grip, Thing};
use crate::edit::form::{Answers, Form};
use crate::edit::place::{self, PagePoint};
use crate::edit::select::{self, Selected};
use crate::edit::signs::{self, SignPlace};
use crate::edit::texts::equated_beat;
use crate::edit::{harmonics, marks};
use crate::edit::{note_at, remove_all, texts, EditError, MarkRef, SignRef};
use crate::harp::pedals_of;
use crate::meter;
use crate::ngl::interpret::{InterpretedScore, ObjData, TextStyle};
use crate::obj_types::{ArpeggioType, GraphicType};
use crate::ornaments::{
    is_artificial, is_bar, is_bend, usual_data, GUITAR_SIGNS, MOD_ARTIFICIAL, MOD_BEND, MOD_DOIT,
    MOD_FALL, MOD_GHOST, MOD_PLUCK, MOD_TRILL, OTHER_BENDS, OTHER_TECHNIQUES, PLUCKS,
};
use crate::ui::tools::{palette, ToolKind};

/// What a dynamic mark can be, in OG's order from its code 1 on
const DYNAMICS: [&str; 21] = [
    "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "piu p", "meno p", "meno f",
    "piu f", "sf", "fz", "sfz", "rf", "rfz", "fp", "sfp",
];
/// Beats of tempo marks, from the breve's code 1 on
const BEATS: [&str; 9] = [
    "Breve", "Whole", "Half", "Quarter", "Eighth", "16th", "32nd", "64th", "128th",
];
/// Time signatures: how they look, and their codes
const TIMES: [(&str, i8); 9] = [
    ("Numerator over denominator", 1),
    ("Common time", 2),
    ("Cut time", 3),
    ("Numerator only", 4),
    ("Numerator over a quarter note", 6),
    ("Numerator over an eighth note", 7),
    ("Numerator over a half note", 8),
    ("Numerator over a dotted quarter note", 9),
    ("Numerator over a dotted eighth note", 10),
];

/// The dialog of whatever was double-clicked
pub mod code {
    pub const OPEN_SYMBOL: i32 = 10001;
}

/// Something that is being dragged
#[derive(Debug, Clone)]
pub(super) struct Dragging {
    thing: Thing,
    grip: Grip,
    from: PagePoint,
    /// Which way it goes, once the mouse has moved
    axis: Option<Axis>,
    /// What the score would be
    score: Option<InterpretedScore>,
}

/// What came of moving the mouse
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pulled {
    /// It isn't a drag yet.
    Nothing,
    /// Something on this page moved.
    Page(usize),
    /// It is a note that goes up or down, which `click` with the dragging tool does.
    Pitch,
}

/// How many sharps, or flats if less than 0, a key signature has on a staff
fn sharps_of(score: &InterpretedScore, link: Link) -> Vec<(i8, i32)> {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let subs = score.keysigs.get(&key).into_iter().flatten();
    let sharps = |k: &crate::basic_types::KsInfo| match k.n_ks_items {
        1.. if k.ks_item[0].sharp != 0 => k.n_ks_items as i32,
        n => -(n.max(0) as i32),
    };
    subs.map(|s| (s.header.staffn, sharps(&s.ks_info)))
        .collect()
}

const PEDALS: [(PedalLook, &str); 3] = [
    (PedalLook::Signs, "Signs for down and up"),
    (PedalLook::SignAndLine, "A sign and a line"),
    (PedalLook::Line, "A line"),
];

const ARPEGGIOS: [(ArpeggioType, &str); 4] = [
    (ArpeggioType::Arp, "Arpeggio"),
    (ArpeggioType::Up, "Arpeggio up, with an arrow"),
    (ArpeggioType::Down, "Arpeggio down, with an arrow"),
    (ArpeggioType::NonArp, "Non-arpeggio"),
];

/// Codes of the modifiers and what they are called
fn modifiers() -> Vec<(u8, String)> {
    let tools = palette().into_iter().filter_map(|c| c.0);
    let all = tools.filter_map(|t| match t.kind {
        ToolKind::Modifier(code) => Some((code, t.name.to_string())),
        _ => None,
    });
    let mut all: Vec<_> = all.collect();
    if let Some(bend) = all.iter().position(|m| m.0 == MOD_BEND) {
        let others = OTHER_BENDS.map(|(code, name)| (code, name.to_string()));
        all.splice(bend + 1..bend + 1, others);
    }
    if let Some(ghost) = all.iter().position(|m| m.0 == MOD_GHOST) {
        let others = OTHER_TECHNIQUES.map(|(code, name)| (code, name.to_string()));
        let signs = GUITAR_SIGNS.map(|s| (s.code, s.name.to_string()));
        all.splice(ghost + 1..ghost + 1, others.into_iter().chain(signs));
    }
    let after = all
        .iter()
        .position(|m| m.0 == 5)
        .map_or(all.len(), |i| i + 1);
    let plucks = PLUCKS.iter().zip(MOD_PLUCK..);
    all.splice(
        after..after,
        plucks.map(|(p, code)| (code, p.1.to_string())),
    );
    all
}

/// What kind of modifier it is, and how far it goes if that can be chosen
fn modifier_kind_form(code: u8, data: i8) -> Option<Form> {
    let all = modifiers();
    let now = all.iter().position(|m| m.0 == code)?;
    let names = all.into_iter().map(|m| m.1).collect();
    let form = Form::new("Modifier").menu("Change it to", names, now);
    Some(ask_reach(form.refreshes(), code, data))
}

/// What is around a text
const ENCLOSURES: [&str; 3] = ["No box", "Box", "Circle"];

/// How a text looks now
fn look_of(score: &InterpretedScore, g: &crate::obj_types::Graphic) -> TextStyle {
    let font = score.font_names.get(g.font_ind.max(0) as usize);
    TextStyle {
        font_name: font.cloned().unwrap_or_default(),
        rel_f_size: g.rel_f_size != 0,
        font_size: g.font_size,
        font_style: g.font_style,
        lyric: false,
        enclosure: g.enclosure,
    }
}

impl Editor {
    /// The arrow keys with the Command key: move the one thing that is selected by a pixel,
    /// or a tuplet or octave sign that is being shaped. The error is for a beep.
    pub fn nudge(&mut self, right: i32, down: i32, zoom: f64) -> Result<Done, PasteProblem> {
        self.doing("Nudge");
        let things: Vec<Thing> = match self.shaping {
            Some(thing) => vec![thing],
            None => {
                let all = self.selected.iter();
                all.map(|s| drag::thing_of(self.score(), *s)).collect()
            }
        };
        let one = things.windows(2).all(|t| t[0].link() == t[1].link());
        if self.mode() != 0
            || self.is_stepping()
            || self.is_taking()
            || self.is_flowing()
            || things.is_empty()
            || !one
        {
            return Ok(Done::default());
        }
        let pixel = (16.0 / zoom.max(0.1)).round().max(1.0) as i32;
        let by = ((right * pixel) as i16, (down * pixel) as i16);
        let mut score = self.score().clone();
        let moved = drag::nudge(&mut score, &things, by);
        if !moved.map_err(|e| PasteProblem::Alert(self.alert(e)))? {
            return Ok(Done::default());
        }
        let shaping = self.shaping;
        let done = self.change_selected(|old| {
            *old = score;
            Ok(String::new())
        });
        self.shaping = shaping;
        done
    }

    pub(super) fn dragged_score(&self) -> Option<&InterpretedScore> {
        self.dragging.as_ref()?.score.as_ref()
    }

    /// The mouse button went down with the arrow: take what is there to drag it. Without the
    /// Option key, that is only what is being shaped. Returns whether there was anything.
    pub fn grab(&mut self, at: PagePoint, option: bool) -> bool {
        self.dragging = None;
        if self.mode() != 0 || self.is_stepping() || self.is_taking() || self.is_flowing() {
            return false;
        }
        let items = select::items(self.score(), Some(at.page));
        let mut found = None;
        if let Some(thing) = self.shaping {
            found = drag::grip_at(self.score(), &items, thing, at).map(|grip| (thing, grip));
            if found.is_none() {
                self.shaping = None;
            }
        }
        if found.is_none() && option {
            let thing = drag::thing_at(self.score(), &items, at);
            found = thing.map(|t| (t, Grip::Whole));
        }
        self.dragging = found.map(|(thing, grip)| Dragging {
            thing,
            grip,
            from: at,
            axis: None,
            score: None,
        });
        self.dragging.is_some()
    }

    /// The mouse moved with something in hand.
    pub fn pull(&mut self, to: PagePoint, shift: bool, option: bool) -> Pulled {
        let score = self.session.score();
        let Some(d) = self.dragging.as_mut() else {
            return Pulled::Nothing;
        };
        // Pages are side by side: it stays on its own.
        if to.page != d.from.page {
            return Pulled::Nothing;
        }
        let by = (to.x - d.from.x, to.y - d.from.y);
        let axis = match d.axis {
            Some(axis) => axis,
            None if by.0.abs() < drag::SLOP && by.1.abs() < drag::SLOP => return Pulled::Nothing,
            None => {
                let Some(axis) = drag::axis(score, d.thing, d.grip, by, shift) else {
                    self.dragging = None;
                    return Pulled::Pitch;
                };
                *d.axis.insert(axis)
            }
        };
        let mut new = score.clone();
        let symmetric = option && d.grip != Grip::Whole;
        if drag::drag(&mut new, d.thing, d.grip, axis, (d.from, to), symmetric).is_err() {
            return Pulled::Nothing;
        }
        d.score = Some(new);
        Pulled::Page(d.from.page)
    }

    /// The mouse button came up: what was dragged stays there, as one change for Undo.
    pub fn let_go(&mut self) -> Result<Done, PasteProblem> {
        self.doing("Drag");
        let Some(d) = self.dragging.take() else {
            return Ok(Done::default());
        };
        let page = d.from.page;
        if self.shaping.is_none() {
            self.selected = match d.thing {
                Thing::Item(what) => vec![what],
                _ => Vec::new(),
            };
        }
        let Some(mut score) = d.score else {
            return Ok(Done::default());
        };
        if let Thing::Beam(beam) = d.thing {
            drag::settle_beam(&mut score, beam);
        }
        let shaping = self.shaping;
        self.replace(score, page)?;
        self.shaping = shaping;
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }

    /// Put what is being dragged back where it was.
    pub fn drop_it(&mut self) {
        self.dragging = None;
    }

    /// Where the handles are of what is being shaped.
    pub fn handles(&self) -> Vec<PagePoint> {
        let Some(thing) = self.shaping.filter(|_| self.mode() == 0) else {
            return Vec::new();
        };
        let all = drag::handles(self.score(), thing).into_iter();
        all.map(|h| h.1).collect()
    }

    /// `DoOpenSymbol`: a double click. Slurs, hairpins, lines and beams get handles to shape
    /// them with, and most other things have a dialog, which is `take_next`.
    pub fn open_symbol(&mut self, at: PagePoint) -> Result<Done, PasteProblem> {
        self.shaping = None;
        self.opened = None;
        if self.mode() != 0 {
            return Ok(Done::default());
        }
        let items = select::items(self.score(), Some(at.page));
        let Some(thing) = drag::thing_at(self.score(), &items, at) else {
            return Ok(Done::default());
        };
        if !drag::handles(self.score(), thing).is_empty() {
            self.selected.clear();
            self.shaping = Some(thing);
            return Ok(Done::default());
        }
        if let Thing::Item(what) = thing {
            self.selected = vec![what];
        }
        self.opened = Some(thing);
        let clicked = place::clicked_staff(self.score(), at);
        self.clicked_tab = clicked.is_some_and(|s| crate::tablature::is_tab(self.score(), s));
        if self.symbol_form().is_some() {
            self.next = Some(code::OPEN_SYMBOL);
        } else if self.takes_frets() {
            self.next = Some(super::tab::code::FRET);
        } else if self.is_tab_clef(thing) {
            self.next = Some(super::tab::code::TUNING);
        }
        Ok(Done::default())
    }

    fn is_tab_clef(&self, thing: Thing) -> bool {
        let is_clef = |link| {
            matches!(
                self.score().get(link).map(|o| &o.data),
                Some(ObjData::Clef(_))
            )
        };
        matches!(thing, Thing::Item(Selected::Sign(s)) if self.clicked_tab && is_clef(s.link))
    }

    /// The styles that text can have, by name
    fn text_styles(&self) -> Vec<(u8, String)> {
        let names = super::settings::styles();
        let name = |s: u8| names.iter().find(|n| n.1 == s).map(|n| n.0.clone());
        let all = texts::regular_styles();
        all.filter_map(|s| Some((s, name(s)?))).collect()
    }

    /// The code and `data` of the modifier that was double-clicked
    fn opened_modifier(&self) -> Option<(u8, i8)> {
        let Thing::Item(Selected::Mark(MarkRef::Modifier(at, which))) = self.opened? else {
            return None;
        };
        let note = note_at(self.score(), at).ok()?;
        let m = self.score().modnrs.get(&note.first_mod)?.get(which)?;
        Some((m.mod_code, m.data))
    }

    /// The form after another kind of modifier is chosen in it: how far that one goes
    pub(super) fn changed_symbol_form(&self, mut asked: Answers, changed: usize) -> Option<Form> {
        let (now, data) = self.opened_modifier().filter(|_| changed == 0)?;
        let code = modifiers().get(asked.choice())?.0;
        let same = code == now || is_bend(code) && is_bend(now);
        let data = if same { data } else { usual_data(code) };
        modifier_kind_form(code, data)
    }

    pub(super) fn symbol_form(&self) -> Option<Form> {
        let score = self.score();
        let thing = self.opened?;
        let link = thing.link();
        let obj = score.get(link)?;
        let key = obj.header.first_sub_obj;
        if let Thing::Item(Selected::Mark(MarkRef::Modifier(..))) = thing {
            let (code, data) = self.opened_modifier()?;
            return modifier_kind_form(code, data);
        }
        Some(match (&obj.data, thing) {
            (ObjData::Dynamic(d), _) if d.dynamic_type < FIRSTHAIRPIN_DYNAM as i8 => {
                let names = DYNAMICS.map(String::from).to_vec();
                let now = (d.dynamic_type - 1).max(0) as usize;
                Form::new("Dynamic").menu("Change it to", names, now)
            }
            (ObjData::Graphic(_), _) if draw_pedal::pair(score, link).is_some() => {
                let first = draw_pedal::pair(score, link).and_then(|p| score.get(p.0));
                let look = first.and_then(|o| match &o.data {
                    ObjData::Graphic(g) => Some(PedalLook::of(g)),
                    _ => None,
                });
                let names = PEDALS.map(|p| p.1.to_owned()).to_vec();
                let now = PEDALS.iter().position(|p| Some(p.0) == look);
                Form::new("Pedal").menu("Show it with", names, now.unwrap_or(0))
            }
            (ObjData::Graphic(g), _) if g.graphic_type == GraphicType::GrArpeggio as i8 => {
                let names = ARPEGGIOS.map(|a| a.1.to_owned()).to_vec();
                let now = ArpeggioType::of(g.info2);
                let now = ARPEGGIOS.iter().position(|a| a.0 == now);
                Form::new("Arpeggio").menu("Change it to", names, now.unwrap_or(0))
            }
            (ObjData::Graphic(g), _) => {
                let text = score.graphic_strings.get(&key).cloned().unwrap_or_default();
                let text = text.replace('\r', "\n");
                let is = |kind: GraphicType| g.graphic_type == kind as i8;
                if is(GraphicType::GrString) || is(GraphicType::GrLyric) {
                    let styles = self.text_styles();
                    let now = styles.iter().position(|s| s.0 as i16 == g.info);
                    let mut names: Vec<String> = styles.into_iter().map(|s| s.1).collect();
                    let count = names.len();
                    names.push("This Item Only".into());
                    let form = Form::new("Text")
                        .text("Text", &text)
                        .menu("Style", names, now.unwrap_or(count))
                        .check("Lyric", is(GraphicType::GrLyric))
                        .check("Expanded", g.info2 != 0)
                        .note("The rest is for This Item Only.");
                    self.look_fields(form, &look_of(score, g)).radio(
                        "",
                        &ENCLOSURES,
                        g.enclosure.min(2) as usize,
                    )
                } else if is(GraphicType::GrRehearsal) {
                    Form::new("Rehearsal Mark")
                        .text("Rehearsal mark", &text)
                        .radio("", &ENCLOSURES, g.enclosure.min(2) as usize)
                } else if is(GraphicType::GrMidiPatch) {
                    let now = g.info as i32;
                    Form::new("MIDI Patch Change").number("Change to patch", now, 1, 128)
                } else if is(GraphicType::GrMidiPan) {
                    Form::new("MIDI Pan").number("Pan Setting", g.info as i32, 0, 127)
                } else if is(GraphicType::GrChordSym) {
                    Form::new("Chord Symbol").text("Chord symbol", &text)
                } else if let Some((pedals, ..)) = score.get(link).and_then(|o| pedals_of(score, o))
                {
                    super::tab::harp_fields(&pedals)
                } else if is(GraphicType::GrChordFrame) {
                    Form::new("Chord Frame")
                        .text("Frets", &text)
                        .note("A fret for each string, 0 if it is open, x if it isn't played: x32010.")
                        .note("With spaces from fret 10 on. After that, a barre: 133211 b1.")
                } else {
                    return None;
                }
            }
            (ObjData::Tempo(t), _) => {
                let (text, metronome) = score.tempo_strings.get(&link).cloned()?;
                let beats = BEATS.map(String::from).to_vec();
                Form::new("Tempo Mark")
                    .text("Tempo", &text)
                    .check("Expanded", t.expanded)
                    .check(
                        "Use metronome mark for playback",
                        // An equation is shown though it sets no speed.
                        !t.ignores_mm() || equated_beat(&metronome).is_some(),
                    )
                    .check("Show it", !t.hide_mm)
                    .menu("Beat", beats, (t.sub_type - 1).clamp(0, 8) as usize)
                    .check("Dotted", t.dotted)
                    .text("=", &metronome)
            }
            (ObjData::Ending(e), _) => {
                let labels = ENDING_LABELS.iter().map(|l| match *l {
                    "" => "(none)".to_string(),
                    l => l.to_string(),
                });
                let label = (e.end_num as usize).min(ENDING_LABELS.len() - 1);
                Form::new("Ending")
                    .menu("Label", labels.collect(), label)
                    .check("Closed at the left", e.no_l_cutoff == 0)
                    .check("Closed at the right", e.no_r_cutoff == 0)
            }
            (ObjData::KeySig(_), Thing::Item(Selected::Sign(s))) => {
                let all = sharps_of(score, link);
                let now = all.iter().find(|k| k.0 == s.staves.0)?.1;
                let same = all.len() > 1 && all.iter().all(|k| k.1 == now);
                let form = Form::new("Key Signature")
                    .number("Number of sharps or flats", now.abs(), 0, 7)
                    .radio("", &["Sharps", "Flats"], (now < 0) as usize);
                match all.len() {
                    1 => form,
                    _ => form.check("On all staves that have one here", same),
                }
            }
            (ObjData::TimeSig(_), Thing::Item(Selected::Sign(s))) => {
                let subs = score.timesigs.get(&key)?;
                let now = subs.iter().find(|t| t.header.staffn == s.staves.0)?;
                let kinds = TIMES.iter().map(|t| t.0.to_string()).collect();
                let kind = TIMES.iter().position(|t| t.1 == now.header.sub_type);
                let same = |t: &crate::obj_types::ATimeSig| {
                    (
                        t.header.sub_type,
                        t.numerator,
                        t.denominator,
                        meter::groups(t),
                    ) == (
                        now.header.sub_type,
                        now.numerator,
                        now.denominator,
                        meter::groups(now),
                    )
                };
                let groups = meter::groups(now).map_or(String::new(), |g| meter::text(&g));
                let form = Form::new("Time Signature")
                    .menu("Kind", kinds, kind.unwrap_or(0))
                    .number("Numerator", now.numerator as i32, 1, 99)
                    .number("Denominator", now.denominator as i32, 1, 64)
                    .text("Beats in groups", &groups)
                    .note(
                        "Such as 3+2+2, or nothing. They have to add up to the numerator, which can be \
                         left as it was. For eighth notes, the denominator is 8.",
                    );
                match subs.len() {
                    1 => form,
                    _ => form.check("On all staves that have one here", subs.iter().all(same)),
                }
            }
            (ObjData::Tuplet(t), _) => {
                let numerals = match (t.num_vis != 0, t.denom_vis != 0) {
                    (true, true) => 0,
                    (true, false) => 1,
                    _ => 2,
                };
                Form::new("Tuplet")
                    .note(format!("{} in the time of {}", t.acc_num, t.acc_denom))
                    .radio(
                        "Show",
                        &["Both numbers", "The first number", "No numbers"],
                        numerals,
                    )
                    .check("Bracket", t.brack_vis != 0)
            }
            _ => return None,
        })
    }

    /// Change what was double-clicked as its dialog says.
    pub(super) fn set_symbol(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some(thing) = self.opened else {
            return Ok(Done::default());
        };
        let asked = &mut asked;
        let link = thing.link();
        let page = place::page_of(self.score(), link);
        let styles = self.text_styles();
        let mut score = self.score().clone();
        let new = &mut score;
        let Some(obj) = new.get(link).cloned() else {
            return Ok(Done::default());
        };
        let key = obj.header.first_sub_obj;
        let changed: Result<(), EditError> = match (&obj.data, thing) {
            (_, Thing::Item(Selected::Mark(MarkRef::Modifier(at, which)))) => {
                let code = modifiers().get(asked.choice()).map(|m| m.0);
                let staffn = note_at(new, at).map_or(0, |n| n.header.staffn);
                // With a diamond, as the tool writes it
                let needs_diamond = code == Some(MOD_ARTIFICIAL)
                    && harmonics::has_diamonds(new, staffn)
                    && harmonics::touched_note(new, at).is_none();
                if needs_diamond {
                    marks::remove_modifier(new, at, which)
                        .and_then(|()| harmonics::toggle(new, &[at]))
                } else {
                    let first = note_at(new, at).map(|n| n.first_mod).unwrap_or(NILINK);
                    let m = new.modnrs.get_mut(&first).and_then(|m| m.get_mut(which));
                    if let (Some(m), Some(code)) = (m, code) {
                        if m.mod_code != code {
                            m.data = usual_data(code);
                        }
                        m.mod_code = code;
                        let has_reach = [is_bend, is_bar, is_artificial].iter().any(|is| is(code));
                        if matches!(code, MOD_FALL | MOD_DOIT | MOD_TRILL) || has_reach {
                            m.data = reach_of(code, asked.number());
                        }
                    }
                    Ok(())
                }
            }
            (ObjData::Dynamic(_), _) => {
                let kind = asked.choice().min(DYNAMICS.len() - 1) as i8 + 1;
                marks::change_dynamic(new, link, kind);
                Ok(())
            }
            (ObjData::Graphic(_), _) if draw_pedal::pair(new, link).is_some() => {
                let look = PEDALS.get(asked.choice()).map_or(PedalLook::Signs, |p| p.0);
                let first = draw_pedal::pair(new, link).map_or(link, |p| p.0);
                if let Some(ObjData::Graphic(g)) = new.get_mut(first).map(|o| &mut o.data) {
                    g.info2 = look as i16;
                }
                Ok(())
            }
            (ObjData::Graphic(g), _) if g.graphic_type == GraphicType::GrArpeggio as i8 => {
                let kind = ARPEGGIOS
                    .get(asked.choice())
                    .map_or(ArpeggioType::Arp, |a| a.0);
                if let Some(ObjData::Graphic(g)) = new.get_mut(link).map(|o| &mut o.data) {
                    g.info2 = kind.info();
                }
                Ok(())
            }
            (ObjData::Graphic(_), _)
                if new.get(link).is_some_and(|o| pedals_of(new, o).is_some()) =>
            {
                texts::set_text(new, link, &super::tab::harp_answers(asked).to_string())
            }
            (ObjData::Graphic(g), _) => {
                let mut text = asked.text().replace("\r\n", "\r").replace('\n', "\r");
                if text.trim().is_empty() {
                    return Err(alert("There has to be some text. Use Clear to delete it."));
                }
                if g.graphic_type == GraphicType::GrChordFrame as i8 {
                    text = ChordFrame::parse(&text).map_err(alert)?.to_string();
                }
                let kinds = [GraphicType::GrString as i8, GraphicType::GrLyric as i8];
                let mut result = texts::set_text(new, link, &text);
                if kinds.contains(&g.graphic_type) && result.is_ok() {
                    let style = styles.get(asked.choice()).map(|s| s.0);
                    let (lyric, expanded) = (asked.is_on(), asked.is_on());
                    let old = look_of(self.score(), g);
                    let look = self.asked_look(asked, old.clone());
                    let enclosure = asked.choice() as u8;
                    match style {
                        // Another box makes the style this text's own, as in the dialog for a new one.
                        Some(style)
                            if style as i16 == g.info && enclosure != old.enclosure.min(2) =>
                        {
                            let look = TextStyle { enclosure, ..old };
                            texts::set_style(new, link, FONT_THISITEMONLY, &look);
                        }
                        Some(style) if style as i16 == g.info => {}
                        Some(style) => match new.text_styles.get(style as usize - 1).cloned() {
                            Some(look) => texts::set_style(new, link, style, &look),
                            None => result = Err(EditError::NoSuchPlace),
                        },
                        None => {
                            let look = TextStyle { enclosure, ..look? };
                            texts::set_style(new, link, FONT_THISITEMONLY, &look);
                        }
                    }
                    if let Some(ObjData::Graphic(g)) = new.get_mut(link).map(|o| &mut o.data) {
                        g.graphic_type = kinds[lyric as usize];
                        g.info2 = expanded as i16;
                        g.multi_line = text.contains('\r') as u8;
                    }
                }
                if let Some(ObjData::Graphic(g)) = new.get_mut(link).map(|o| &mut o.data) {
                    if g.graphic_type == GraphicType::GrRehearsal as i8 {
                        g.enclosure = asked.choice() as u8;
                    }
                    let numbers = [GraphicType::GrMidiPatch as i8, GraphicType::GrMidiPan as i8];
                    if numbers.contains(&g.graphic_type) {
                        g.info = text.parse().unwrap_or(0);
                    }
                }
                result
            }
            (ObjData::Tempo(_), _) => {
                let text = asked.text().to_string();
                let expanded = asked.is_on();
                let (use_mm, show_mm) = (asked.is_on(), asked.is_on());
                let beat = asked.choice().min(8) as i8 + 1;
                let dotted = asked.is_on();
                let metronome = asked.text().to_string();
                let tempo = texts::NewTempo {
                    text,
                    metronome,
                    beat,
                    dotted,
                    use_mm,
                    show_mm,
                    expanded,
                };
                texts::change_tempo(new, link, &tempo)
            }
            (ObjData::Ending(_), _) => {
                let label = asked.choice().min(ENDING_LABELS.len() - 1) as u8;
                let (left, right) = (asked.is_on(), asked.is_on());
                if let Some(ObjData::Ending(e)) = new.get_mut(link).map(|o| &mut o.data) {
                    e.end_num = label;
                    (e.no_l_cutoff, e.no_r_cutoff) = (!left as u8, !right as u8);
                }
                Ok(())
            }
            (ObjData::KeySig(_), Thing::Item(Selected::Sign(s))) => {
                let count = asked.number().clamp(0, 7) as i8;
                let sharps = if asked.choice() == 1 { -count } else { count };
                let several = new.keysigs.get(&key).is_some_and(|k| k.len() > 1);
                let all = !several || asked.is_on();
                let now = sharps_of(new, link);
                let mut now = now.iter().filter(|k| all || k.0 == s.staves.0);
                if now.all(|k| k.1 == sharps as i32) {
                    return Ok(Done::default());
                }
                again(new, s, all, |score, place, staffn| {
                    signs::insert_key_sig(score, place, staffn, sharps)
                })
            }
            (ObjData::TimeSig(_), Thing::Item(Selected::Sign(s))) => {
                let kind = TIMES[asked.choice().min(TIMES.len() - 1)].1;
                let (num, denom) = (asked.number(), asked.number());
                if ![1, 2, 4, 8, 16, 32, 64].contains(&denom) || !(1..=99).contains(&num) {
                    return Err(alert("Nightingale can't handle that time signature."));
                }
                // Those that are only a sign
                let (num, denom) = match kind {
                    2 => (4, 4),
                    3 => (2, 2),
                    _ => (num as i8, denom as i8),
                };
                let was = new.timesigs.get(&key).and_then(|t| t.first());
                let was = was.map_or(num as i32, |t| t.numerator as i32);
                let asked_groups = meter::asked(asked.text(), kind, num as i32, was);
                let groups = asked_groups.map_err(|e| alert(&e))?;
                let several = new.timesigs.get(&key).is_some_and(|k| k.len() > 1);
                let all = !several || asked.is_on();
                again(new, s, all, |score, place, staffn| match &groups {
                    Some(g) => signs::insert_additive_time_sig(score, place, staffn, g, denom),
                    None => signs::insert_time_sig(score, place, staffn, kind, num, denom),
                })
            }
            (ObjData::Tuplet(_), _) => {
                let (numbers, bracket) = (asked.choice(), asked.is_on());
                if let Some(ObjData::Tuplet(t)) = new.get_mut(link).map(|o| &mut o.data) {
                    (t.num_vis, t.denom_vis) = ((numbers < 2) as u8, (numbers == 0) as u8);
                    t.brack_vis = bracket as u8;
                }
                Ok(())
            }
            _ => return Ok(Done::default()),
        };
        changed.map_err(|e| alert(self.alert(e)))?;
        let still = |l: Link| score.walk().any(|o| o.index == l);
        self.selected.retain(|s| still(s.link()));
        self.replace(score, page)?;
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }
}

/// Put another signature in place of one: on its staff, or on `all` that the old one is on.
fn again(
    score: &mut InterpretedScore,
    old: SignRef,
    all: bool,
    insert: impl Fn(&mut InterpretedScore, SignPlace, Option<i8>) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let (in_measure, key) = match score
        .get(old.link)
        .map(|o| (&o.data, o.header.first_sub_obj))
    {
        Some((ObjData::KeySig(k), key)) => (k.in_measure, key),
        Some((ObjData::TimeSig(t), key)) => (t.in_measure, key),
        _ => return Ok(()),
    };
    let mut on: Vec<i8> = match score.get(old.link).map(|o| &o.data) {
        Some(ObjData::KeySig(_)) => {
            let subs = score.keysigs.get(&key).into_iter().flatten();
            subs.map(|s| s.header.staffn).collect()
        }
        _ => {
            let subs = score.timesigs.get(&key).into_iter().flatten();
            subs.map(|s| s.header.staffn).collect()
        }
    };
    let everywhere = on.len() == crate::draw::helpers::count_staves(score);
    if !all {
        on = vec![old.staves.0];
    }
    if !in_measure {
        return match all && everywhere {
            true => insert(score, SignPlace::Opening, None),
            false => on
                .into_iter()
                .try_for_each(|s| insert(score, SignPlace::Opening, Some(s))),
        };
    }
    let after: Vec<Link> = score
        .walk()
        .map(|o| o.index)
        .skip_while(|&l| l != old.link)
        .skip(1)
        .collect();
    let refs = on.iter().map(|&s| {
        Selected::Sign(SignRef {
            link: old.link,
            staves: (s, s),
        })
    });
    remove_all(score, refs.collect())?;
    let next = super::still_there(score, &after).ok_or(EditError::NotInMeasure(old.link))?;
    match all && everywhere {
        true => insert(score, SignPlace::Before(next), None),
        false => on
            .into_iter()
            .try_for_each(|s| insert(score, SignPlace::Before(next), Some(s))),
    }
}
