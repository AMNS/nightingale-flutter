//! Get Info and Modifier Info (OG CFilesEditor/InfoDialog.cp): the numbers behind a symbol.

use super::settings::alert;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::{Ddist, NILINK};
use crate::context::get_context_at;
use crate::draw::line_look::LineLook;
use crate::edit::form::{Answers, Form};
use crate::edit::notes::part_and_voice;
use crate::edit::place::notes_of;
use crate::edit::select::Selected;
use crate::edit::{note_at, MarkRef, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::noteheads::{self, LAST};
use crate::obj_types::{AModNr, ANote, GraphicType};
use crate::ornaments::*;

/// `XSTD_OFFSET`
const NO_OFFSET: i32 = 16;
/// The last of the colours of notehead graphs, which is white
const NHGRAPH_COLORS: i32 = 8;

/// A distance that can be changed: what it is called, and where it is
type Distance = (
    &'static str,
    for<'a, 'b> fn(&'a mut Place<'b>) -> Option<&'a mut Ddist>,
);

/// What has the distances of something selected
struct Place<'a> {
    object: Option<&'a mut crate::obj_types::ObjectHeader>,
    sub: Sub<'a>,
}

enum Sub<'a> {
    None,
    Note(&'a mut ANote),
    Two(&'a mut Ddist, &'a mut Ddist),
    One(&'a mut Ddist),
    Dynamic(&'a mut crate::obj_types::ADynamic),
    Slur(&'a mut crate::obj_types::ASlur),
}

/// The colours of a note's graph
fn segments(asked: &mut Answers) -> [u8; 6] {
    std::array::from_fn(|_| asked.number().clamp(0, NHGRAPH_COLORS) as u8)
}

fn group<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    p.object.as_mut().map(|o| &mut o.xd)
}

fn group_down<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    p.object.as_mut().map(|o| &mut o.yd)
}

fn across<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    match &mut p.sub {
        Sub::Note(n) => Some(&mut n.xd),
        Sub::Two(x, _) | Sub::One(x) => Some(x),
        Sub::Slur(s) => Some(&mut s.seg.knot.h),
        _ => None,
    }
}

fn down<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    match &mut p.sub {
        Sub::Note(n) => Some(&mut n.yd),
        Sub::Two(_, y) => Some(y),
        Sub::Dynamic(d) => Some(&mut d.yd),
        Sub::Slur(s) => Some(&mut s.seg.knot.v),
        _ => None,
    }
}

fn end_across<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    match &mut p.sub {
        Sub::Dynamic(d) => Some(&mut d.endxd),
        Sub::Slur(s) => Some(&mut s.end_knot.h),
        _ => None,
    }
}

fn end_down<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    match &mut p.sub {
        Sub::Dynamic(d) => Some(&mut d.endyd),
        Sub::Slur(s) => Some(&mut s.end_knot.v),
        _ => None,
    }
}

fn stem<'a>(p: &'a mut Place<'_>) -> Option<&'a mut Ddist> {
    match &mut p.sub {
        Sub::Note(n) if !n.rest => Some(&mut n.ystem),
        _ => None,
    }
}

const ALL: [Distance; 7] = [
    ("Group Horiz.", group),
    ("Symbol Horiz.", across),
    ("Vertical", down),
    ("RightEnd H", end_across),
    ("RightEnd V", end_down),
    ("Stem vert.", stem),
    ("Vertical", group_down),
];

/// What else there is to see and change about something: numbers, with the least and most
/// they can be, and distances.
trait Details {
    fn number(&mut self, label: &str, value: i32, least: i32, most: i32) -> i32;
    fn distance(&mut self, label: &str, value: &mut Ddist);
}

/// Puts them in a dialog
struct Shown {
    form: Form,
    unit: f64,
}

impl Details for Shown {
    fn number(&mut self, label: &str, value: i32, least: i32, most: i32) -> i32 {
        let form = std::mem::replace(&mut self.form, Form::new(""));
        self.form = form.number(label, value, least, most);
        value
    }

    fn distance(&mut self, label: &str, value: &mut Ddist) {
        let form = std::mem::replace(&mut self.form, Form::new(""));
        let form = form.decimal(label, shown(*value, self.unit), f64::MIN, f64::MAX);
        self.form = form.after("q-s");
    }
}

/// Sets them to the answers
struct Set<'a, 'b> {
    asked: &'a mut Answers<'b>,
    unit: f64,
}

impl Details for Set<'_, '_> {
    fn number(&mut self, _: &str, _: i32, least: i32, most: i32) -> i32 {
        self.asked.number().clamp(least, most)
    }

    fn distance(&mut self, _: &str, value: &mut Ddist) {
        set_distance(value, self.asked.decimal(), self.unit);
    }
}

/// In quarter-spaces, as it is shown
fn shown(d: Ddist, unit: f64) -> f64 {
    (d as f64 / unit * 100.0).round() / 100.0
}

/// Set a distance, unless it is still as it was shown: that is rounded.
fn set_distance(d: &mut Ddist, new: f64, unit: f64) {
    if (new - shown(*d, unit)).abs() > 0.001 {
        let most = i16::MAX as f64;
        *d = (new * unit).round().clamp(-most, most) as Ddist;
    }
}

/// The parts of `GenInfoDialog` and `ExtendInfoDialog` that are different for each kind of
/// object
fn details(score: &mut InterpretedScore, what: &Selected, with: &mut dyn Details) {
    let link = what.link();
    let Some(at) = score.objects.iter().position(|o| o.index == link) else {
        return;
    };
    let key = score.objects[at].header.first_sub_obj;
    let staffn = match what {
        Selected::Note(_) | Selected::Mark(MarkRef::Modifier(..)) => return,
        Selected::Sign(s) => s.staves.0,
        Selected::Mark(_) => 0,
    };
    let is_on = |on: bool| on as i32;
    match &mut score.objects[at].data {
        ObjData::Measure(_) => {
            let subs = score.measures.get_mut(&key).into_iter().flatten();
            let mut subs: Vec<_> = subs.collect();
            let Some(first) = subs.first() else { return };
            let kind = first.header.sub_type;
            let (x, y) = (first.x_mn_std_offset as i32, first.y_mn_std_offset as i32);
            let new = with.number("Barline type", kind as i32, 1, 7) as i8;
            // BAR_HEAVYDBL is not supported.
            let new = if new == 4 { kind } else { new };
            let x = with.number("MeasNum H", x, -128, 127);
            let y = with.number("MeasNum V", y, -128, 127);
            subs.iter_mut().for_each(|m| m.header.sub_type = new);
            (subs[0].x_mn_std_offset, subs[0].y_mn_std_offset) = (x as _, y as _);
        }
        ObjData::Clef(_) => {
            let mut subs = score.clefs.get_mut(&key).into_iter().flatten();
            if let Some(c) = subs.find(|c| c.header.staffn == staffn) {
                c.small = with.number("Small", c.small as i32, 0, 1) as _;
            }
        }
        ObjData::TimeSig(_) => {
            let mut subs = score.timesigs.get_mut(&key).into_iter().flatten();
            if let Some(t) = subs.find(|t| t.header.staffn == staffn) {
                let kind = t.header.sub_type as i32;
                t.header.sub_type = with.number("Time sig. type", kind, 1, 10) as i8;
            }
        }
        ObjData::Dynamic(d) => {
            let hairpin = d.last_sync_l != NILINK;
            for d in score.dynamics.get_mut(&key).into_iter().flatten().take(1) {
                if hairpin {
                    d.mouth_width = with.number("Mouth width", d.mouth_width as i32, 0, 31) as _;
                    d.other_width = with.number("Other width", d.other_width as i32, 0, 31) as _;
                } else {
                    d.small = with.number("Small", d.small as i32, 0, 1) as _;
                }
            }
        }
        ObjData::Graphic(g) if g.graphic_type == GraphicType::GrArpeggio as i8 => {
            g.info = with.number("Height", g.info as i32, 1, 999) as i16;
        }
        ObjData::Graphic(g) if g.graphic_type == GraphicType::GrDraw as i8 => {
            g.gu_thickness = with.number("Thickness", g.gu_thickness as i32, 1, 127) as _;
            with.distance("Right end H", &mut g.info);
            with.distance("Right end V", &mut g.info2);
            // Solid, dashed, dotted, wavy
            let look = with.number("Look", LineLook::of(g) as i32, 0, 3);
            LineLook::ALL[look.clamp(0, 3) as usize].0.set(g);
        }
        ObjData::BeamSet(b) => {
            b.thin = with.number("Thin", b.thin as i32, 0, 1) as _;
            b.feather = with.number("Feathered", b.feather as i32, 0, 2) as _;
        }
        ObjData::Slur(_) => {
            let Selected::Mark(MarkRef::Slur(_, i)) = what else {
                return;
            };
            let sub = score.slurs.get_mut(&key).and_then(|s| s.get_mut(*i));
            if let Some(s) = sub {
                s.dashed = with.number("Dashed", is_on(s.dashed), 0, 1) != 0;
            }
        }
        ObjData::Spacer(s) => {
            s.sp_width = with.number("Space width", s.sp_width as i32, 1, 999) as _
        }
        ObjData::Ending(e) => {
            with.distance("Right End H", &mut e.endxd);
            let most = crate::draw::draw_object::ENDING_LABELS.len() as i32 - 1;
            e.end_num = with.number("String number", e.end_num as i32, 0, most) as _;
        }
        ObjData::Ottava(o) => {
            with.distance("Left Horiz.", &mut o.xd_first);
            with.distance("Vertical", &mut o.yd_first);
            o.yd_last = o.yd_first;
            with.distance("Right Horiz.", &mut o.xd_last);
            o.no_cutoff = with.number("noCutoff", o.no_cutoff as i32, 0, 1) as _;
        }
        ObjData::Tuplet(t) => {
            with.distance("Left Horiz.", &mut t.xd_first);
            with.distance("Left Vert.", &mut t.yd_first);
            with.distance("Right Horiz.", &mut t.xd_last);
            with.distance("Right Vert.", &mut t.yd_last);
            t.num_vis = with.number("accNum vis?", t.num_vis as i32, 0, 1) as _;
            t.brack_vis = with.number("Bracket vis?", t.brack_vis as i32, 0, 1) as _;
        }
        _ => {}
    }
}

/// Which of them something has
fn distances(score: &InterpretedScore, what: &Selected) -> &'static [usize] {
    match (what, score.get(what.link()).map(|o| &o.data)) {
        (Selected::Note(_), _) => &[0, 1, 2, 5],
        (Selected::Mark(MarkRef::Slur(..)), _) => &[1, 2, 3, 4],
        (Selected::Mark(MarkRef::Span(_)), _) => &[],
        (Selected::Mark(MarkRef::Space(_)), _) => &[0],
        (Selected::Mark(MarkRef::Dynamic(_)), Some(ObjData::Dynamic(d))) => {
            match d.last_sync_l != NILINK {
                true => &[0, 2, 3, 4],
                false => &[0, 2],
            }
        }
        (_, Some(ObjData::Clef(_))) => &[0, 1, 2],
        (_, Some(ObjData::TimeSig(_))) => &[0, 1, 2],
        (_, Some(ObjData::KeySig(_))) => &[0, 1],
        (_, Some(ObjData::Measure(_) | ObjData::PsMeas(_) | ObjData::RptEnd(_))) => &[0],
        _ => &[0, 6],
    }
}

fn place<'a>(score: &'a mut InterpretedScore, what: &Selected) -> Option<Place<'a>> {
    let link = what.link();
    let at = score.objects.iter().position(|o| o.index == link)?;
    let key = score.objects[at].header.first_sub_obj;
    let staffn = match what {
        Selected::Sign(s) => s.staves.0,
        _ => 0,
    };
    let sub = match (what, &score.objects[at].data) {
        (Selected::Note(n), ObjData::GrSync(_)) => {
            Sub::Note(score.grnotes.get_mut(&key)?.get_mut(n.index)?)
        }
        (Selected::Note(n), _) => Sub::Note(score.notes.get_mut(&key)?.get_mut(n.index)?),
        (Selected::Mark(MarkRef::Slur(_, i)), _) => {
            Sub::Slur(score.slurs.get_mut(&key)?.get_mut(*i)?)
        }
        (Selected::Mark(MarkRef::Dynamic(_)), _) => {
            Sub::Dynamic(score.dynamics.get_mut(&key)?.first_mut()?)
        }
        (_, ObjData::Clef(_)) => {
            let mut subs = score.clefs.get_mut(&key)?.iter_mut();
            let s = subs.find(|s| s.header.staffn == staffn)?;
            Sub::Two(&mut s.xd, &mut s.yd)
        }
        (_, ObjData::TimeSig(_)) => {
            let mut subs = score.timesigs.get_mut(&key)?.iter_mut();
            let s = subs.find(|s| s.header.staffn == staffn)?;
            Sub::Two(&mut s.xd, &mut s.yd)
        }
        (_, ObjData::KeySig(_)) => {
            let mut subs = score.keysigs.get_mut(&key)?.iter_mut();
            let s = subs.find(|s| s.header.staffn == staffn)?;
            Sub::One(&mut s.xd)
        }
        _ => Sub::None,
    };
    let o = &mut score.objects[at];
    Some(Place {
        object: Some(&mut o.header),
        sub,
    })
}

/// Ask how far an ornament of ours goes, if it can go farther or less far.
pub(super) fn ask_reach(form: Form, code: u8, data: i8) -> Form {
    match code {
        MOD_FALL | MOD_DOIT => {
            let lengths = ["Short", "Medium", "Long"].map(String::from).to_vec();
            form.menu("Length", lengths, data.clamp(0, 2) as usize)
        }
        code if is_bend(code) => {
            let data = data.max(1);
            let all = (1..=BENDS.max(data)).map(bend_label).collect();
            form.menu("Up by, in whole steps", all, data as usize - 1)
        }
        code if is_bar(code) => {
            // Up first, from the highest, and then down
            let all = (-PULLS..=DIVES.max(data)).filter(|d| *d != 0);
            let all: Vec<i8> = all.collect();
            let now = if data == 0 { 1 } else { data.max(-PULLS) };
            let now = all.iter().position(|d| *d == now).unwrap_or(0);
            form.menu(
                "How far, in whole steps",
                all.into_iter().map(bar_label).collect(),
                now,
            )
        }
        code if is_artificial(code) => form
            .number("Touched", touched(data) as i32, 1, 24)
            .after("frets above"),
        MOD_WAVY => {
            let length = if data > 0 { data } else { USUAL_WAVY };
            form.number("Length", length as i32, 1, 127)
                .after("half-spaces")
        }
        code if mordent_waves(code, data).is_some() => {
            let waves = mordent_waves(code, data).unwrap_or(2);
            form.number("Waves", waves as i32, 2, WAVES as i32)
        }
        MOD_TRILL => {
            let all = ["None", "Flat", "Natural", "Sharp"].map(String::from);
            let now = trill_accidental(code, data).map_or(0, |a| a as usize - 1);
            form.menu("Accidental", all.to_vec(), now)
        }
        _ => form,
    }
}

/// The `data` of a modifier for an answer to that
pub(super) fn reach_of(code: u8, answer: i32) -> i8 {
    // 0 is the length of the sign for a mordent.
    if mordent_waves(code, 0).is_some_and(|usual| usual as i32 == answer) {
        return 0;
    }
    if is_bar(code) {
        let data = answer - PULLS as i32;
        return (data + (data >= 0) as i32).clamp(-128, 127) as i8;
    }
    // The first bend in the menu is up by 1.
    let is_accidental = code == MOD_TRILL && answer > 0;
    let data = answer + (is_bend(code) || is_accidental) as i32;
    data.clamp(-128, 127) as i8
}

impl Editor {
    /// What Get Info is about: the first thing selected.
    fn info_about(&self) -> Option<Selected> {
        let (first, _) = self.selected_range()?;
        let mut all = self.selected.iter();
        all.find(|s| s.link() == first)
            .copied()
            .filter(|s| !matches!(s, Selected::Mark(MarkRef::Modifier(..))))
    }

    pub(super) fn has_info(&self) -> bool {
        self.info_about().is_some()
    }

    fn staff_of_selected(&self, what: &Selected) -> i8 {
        if let Selected::Mark(MarkRef::Span(link)) = what {
            let staffn = match self.score().get(*link).map(|o| &o.data) {
                Some(ObjData::Tuplet(t)) => t.ext_header.staffn,
                Some(ObjData::Ottava(o)) => o.ext_header.staffn,
                Some(ObjData::BeamSet(b)) => b.ext_header.staffn,
                _ => 1,
            };
            return staffn.max(1);
        }
        let items = crate::edit::select::items(self.score(), None);
        let item = items.iter().find(|i| i.what == *what);
        item.map_or(1, |i| i.staffn).max(1)
    }

    /// Quarter-spaces on the staff of something
    fn unit(&self, what: &Selected) -> f64 {
        let staffn = self.staff_of_selected(what);
        let ctx = get_context_at(self.score(), what.link(), staffn);
        let lines = (ctx.staff_lines as f64 - 1.0).max(1.0);
        (ctx.staff_height as f64 / lines / 4.0).max(1.0)
    }

    /// `SyncInfoDialog`, `ExtendInfoDialog` and `GenInfoDialog`
    pub(super) fn info_form(&self) -> Option<Form> {
        let what = self.info_about()?;
        let mut score = self.score().clone();
        let unit = self.unit(&what);
        let kind = match (&what, &score.get(what.link())?.data) {
            (Selected::Note(n), data) => {
                let rest = notes_of(&score, n.sync)
                    .get(n.index)
                    .is_some_and(|n| n.rest);
                match (rest, data) {
                    (true, _) => "Rest",
                    (_, ObjData::GrSync(_)) => "Grace Note",
                    _ => "Note",
                }
            }
            (_, ObjData::Slur(s)) if s.tie => "Tie",
            (_, data) => match data {
                ObjData::Slur(_) => "Slur",
                ObjData::Dynamic(_) => "Dynamic",
                ObjData::Clef(_) => "Clef",
                ObjData::KeySig(_) => "Key Signature",
                ObjData::TimeSig(_) => "Time Signature",
                ObjData::Measure(_) => "Barline",
                ObjData::Tempo(_) => "Tempo Mark",
                ObjData::Ending(_) => "Ending",
                ObjData::Tuplet(_) => "Tuplet",
                ObjData::Ottava(_) => "Octave Sign",
                ObjData::BeamSet(_) => "Beamset",
                ObjData::Spacer(_) => "Spacer",
                _ => "Graphic",
            },
        };
        let mut form = Form::new("Get Info")
            .note(format!("Type: {kind}"))
            .note(format!("Staff no. {}", self.staff_of_selected(&what)));
        if let Some(voice) = self.voice_of(&what) {
            let number = part_and_voice(&score, voice).map_or(voice, |v| v.1);
            form = form.note(format!("Voice no. {number}"));
        }
        let which = distances(&score, &what);
        let mut at = place(&mut score, &what)?;
        for &i in which {
            let (name, get) = ALL[i];
            let value = get(&mut at).map_or(0, |d| *d);
            let now = shown(value, unit);
            form = form.decimal(name, now, f64::MIN, f64::MAX).after("q-s");
        }
        let mut all = Shown { form, unit };
        details(&mut score, &what, &mut all);
        form = all.form;
        if let Selected::Note(n) = what {
            let n = notes_of(self.score(), n.sync).get(n.index)?;
            let number = |form: Form, name: &str, value: i32, min: i32, max: i32| {
                form.number(name, value, min, max)
            };
            form = form.check("Small?", n.small);
            if !n.rest {
                form = number(form, "Accidental H-", n.xmove_acc as i32, 0, 31);
                form = number(form, "Shape", n.head_shape as i32, 0, LAST as i32);
                let own = noteheads::character(self.score(), n);
                let own = own.and_then(crate::smufl::name_of).unwrap_or_default();
                form = form.text("or SMuFL", own);
                form = number(form, "MIDI note no.", n.note_num as i32, 1, 127);
                form = number(form, "Velocity: On", n.on_velocity as i32, 0, 127);
                form = number(form, "Velocity: Off", n.off_velocity as i32, 0, 127);
                for (i, &segment) in n.nh_segment.iter().enumerate() {
                    let label = if i == 0 { "Segments" } else { "" };
                    form = number(form, label, segment as i32, 0, NHGRAPH_COLORS);
                }
            }
            form = number(form, "Aug. dots H", n.x_move_dots as i32, 0, 7);
            form = number(form, "Aug. dots V", n.y_move_dots as i32, 0, 3);
            form = number(form, "Play delay", n.play_time_delta as i32, -32767, 32767);
            form = number(form, "Play dur.", n.play_dur as i32, 1, 32767);
        }
        Some(form.note("q-s: quarter-spaces"))
    }

    pub(super) fn set_info(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some(what) = self.info_about() else {
            return Ok(Done::default());
        };
        let unit = self.unit(&what);
        let which = distances(self.score(), &what);
        let is_note = match &what {
            Selected::Note(n) => {
                let note = notes_of(self.score(), n.sync).get(n.index);
                note.is_some_and(|n| !n.rest)
            }
            _ => false,
        };
        let mut character = None;
        if is_note {
            // They come after the distances, whether it is small, and six more. The third of those is
            // a character for the head.
            let mut rest = asked.clone();
            (0..which.len() + 3).for_each(|_| {
                rest.text();
            });
            character = noteheads::asked(rest.text()).map_err(|e| alert(&e))?;
            (0..3).for_each(|_| {
                rest.text();
            });
            if segments(&mut rest)[0] == NHGRAPH_COLORS as u8 {
                return Err(alert(
                    "The first notehead segment value must be less than 8.",
                ));
            }
        }
        self.change_selected(|score| {
            if let Some(mut at) = place(score, &what) {
                for &i in which {
                    let new = asked.decimal();
                    let Some(d) = ALL[i].1(&mut at) else { continue };
                    set_distance(d, new, unit);
                }
                if let Sub::Note(n) = at.sub {
                    n.small = asked.is_on();
                    if !n.rest {
                        n.xmove_acc = asked.number().clamp(0, 31) as u8;
                        n.head_shape = asked.number().clamp(0, LAST as i32) as u8;
                        asked.text();
                        n.note_num = asked.number().clamp(1, 127) as u8;
                        n.on_velocity = asked.number().clamp(0, 127) as u8;
                        n.off_velocity = asked.number().clamp(0, 127) as u8;
                        n.nh_segment = segments(&mut asked);
                    }
                    n.x_move_dots = asked.number().clamp(0, 7) as u8;
                    n.y_move_dots = asked.number().clamp(0, 3) as u8;
                    n.play_time_delta = asked.number().clamp(-32767, 32767) as i16;
                    n.play_dur = asked.number().clamp(1, 32767) as i16;
                }
            }
            if let (Selected::Note(at), true) = (&what, is_note) {
                noteheads::set_all(score, &[*at], character);
            }
            let asked = &mut asked;
            details(score, &what, &mut Set { asked, unit });
            Ok(String::new())
        })
    }

    /// The modifier selected, or the first of a note's.
    fn modifier(&self) -> Option<(NoteRef, usize)> {
        let chosen = self.selected.iter().find_map(|s| match s {
            Selected::Mark(MarkRef::Modifier(n, i)) => Some((*n, *i)),
            _ => None,
        });
        chosen.or_else(|| {
            let notes = self.selected_notes().into_iter();
            let mut notes = notes;
            notes.find_map(|n| {
                let first = note_at(self.score(), n).ok()?.first_mod;
                let mods = self.score().modnrs.get(&first)?;
                // Not a head
                let index = mods.iter().position(|m| !noteheads::is_head(m.mod_code))?;
                Some((n, index))
            })
        })
    }

    fn modifier_at(&self, at: NoteRef, index: usize) -> Option<&AModNr> {
        let first = note_at(self.score(), at).ok()?.first_mod;
        self.score().modnrs.get(&first)?.get(index)
    }

    pub(super) fn has_modifier(&self) -> bool {
        self.modifier().is_some()
    }

    /// `ModNRInfoDialog`
    pub(super) fn modifier_form(&self) -> Option<Form> {
        let (note, index) = self.modifier()?;
        let m = self.modifier_at(note, index)?;
        let form = Form::new("Modifier Info")
            .number(
                "Horiz.",
                m.xstd as i32 - NO_OFFSET,
                -NO_OFFSET,
                NO_OFFSET - 1,
            )
            .after("eighth-spaces");
        // Those beside notes are always as high as the note.
        if is_beside_note(m.mod_code) {
            return Some(ask_reach(form, m.mod_code, m.data));
        }
        let form = form
            .number("Vertical", m.ystdpit as i32, -127, 127)
            .after("eighth-spaces from middle C");
        Some(match m.mod_code {
            code if matches!(code, MOD_WAVY | MOD_TRILL) || mordent_waves(code, 0).is_some() => {
                ask_reach(form, code, m.data)
            }
            _ => form.number("Data", m.data as i32, -128, 127),
        })
    }

    pub(super) fn set_modifier(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some((note, index)) = self.modifier() else {
            return Ok(Done::default());
        };
        let beside = self
            .modifier_at(note, index)
            .is_some_and(|m| is_beside_note(m.mod_code));
        let x = asked.number();
        let y = if beside { None } else { Some(asked.number()) };
        let data = asked.number();
        self.change_selected(|score| {
            let first = note_at(score, note)?.first_mod;
            let all = score.modnrs.get_mut(&first);
            if let Some(m) = all.and_then(|m| m.get_mut(index)) {
                m.xstd = (x + NO_OFFSET).clamp(0, 2 * NO_OFFSET - 1) as u8;
                if let Some(y) = y {
                    m.ystdpit = y.clamp(-127, 127) as i8;
                }
                if !matches!(m.mod_code, MOD_SCOOP | MOD_PLOP) {
                    m.data = reach_of(m.mod_code, data);
                }
            }
            Ok(String::new())
        })
    }
}
