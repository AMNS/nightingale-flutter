//! From a click on a page to the note there, or the place to enter one.
//!
//! Port of the parts of OG `InsertNote` (CFilesEditor/Insert.cp:264) and
//! Utilities/InsUtils.cp that decide where a new note goes. OG works in screen
//! pixels; here points on the page take their place, so zooming changes nothing.

use super::notes::pitch_at;
use super::signs::SignPlace;
use super::texts::{NewEnding, TextPlace};
use super::{find_insert_pt, EditOp, NewNote, NoteRef};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::ContextState;
use crate::defs::{AC_DBLFLAT, AC_DBLSHARP, AC_FLAT, AC_NATURAL, AC_SHARP, NOONE};
use crate::draw::draw_nrgr::{find_stem_down, graph_width_pt};
use crate::draw::draw_tab::{fret_box, mark_place, top_of};
use crate::draw::draw_technique::draw_technique;
use crate::draw::view::GraphMode;
use crate::midi::performance::transposition;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, Context};
use crate::ornaments::*;
use crate::render::{CommandRenderer, RenderCommand};
use crate::time_stamps::{calc_note_l_dur, measure_of, object_times};
use std::collections::HashMap;

/// `config.maxSyncTolerance` in the 5.6 application's CNFG resource: how near a
/// click must be to a sync to add to it, in percent of a notehead's width.
const MAX_SYNC_TOLERANCE: f32 = 40.0;
/// `MAX_LEDGERS` (NLimits.h).
const MAX_LEDGERS: i16 = 22;
/// `ACC_STEP` (TrackVMove.cp): screen pixels dragged between accidentals.
const ACC_STEP: f32 = 3.0;
/// `GRACESIZE`.
const GRACE_SIZE: f32 = 0.7;

/// A place on a page, in points from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PagePoint {
    /// Counting from 0.
    pub page: usize,
    pub x: f32,
    pub y: f32,
}

/// A rectangle on a page, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageRect {
    pub page: usize,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl PageRect {
    #[cfg(test)]
    pub(crate) fn middle(&self) -> PagePoint {
        PagePoint {
            page: self.page,
            x: (self.left + self.right) / 2.0,
            y: (self.top + self.bottom) / 2.0,
        }
    }

    pub(super) fn contains(&self, p: PagePoint) -> bool {
        self.page == p.page
            && (self.left..self.right).contains(&p.x)
            && (self.top..self.bottom).contains(&p.y)
    }
}

fn pt(d: Ddist) -> f32 {
    d as f32 / 16.0
}

fn ln_space(ctx: &Context) -> f32 {
    pt(ctx.staff_height) / (ctx.staff_lines as f32 - 1.0).max(1.0)
}

/// The system under a point, and what is needed to work in it.
pub(super) struct SystemHere {
    pub(super) link: Link,
    /// Each staff's place on the page.
    pub(super) context: ContextState,
    /// Absolute left edges of the objects from the first barline on, in order.
    /// Those attached to others are left out (`J_D` objects in OG).
    lefts: Vec<(Link, f32)>,
    /// The object after the system.
    pub(super) end: Link,
}

impl SystemHere {
    fn staves(&self) -> impl Iterator<Item = (i8, &Context)> {
        let all =
            (1..=self.context.num_staves() as i8).filter_map(|s| Some((s, self.context.get(s)?)));
        all.filter(|(_, c)| c.staff_visible && c.staff_height > 0)
    }

    /// `FindSymRight`: the first object to the right of `x`, or the end.
    fn sym_right(&self, x: f32) -> Link {
        let found = self.lefts.iter().find(|(_, left)| *left > x);
        found.map_or(self.end, |(l, _)| *l)
    }
}

pub(super) fn is_system_end(data: &ObjData) -> bool {
    matches!(
        data,
        ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_)
    )
}

/// The page an object is on, counting from 0.
pub fn page_of(score: &InterpretedScore, link: Link) -> usize {
    let up_to = score.walk().take_while(|o| o.index != link);
    let pages = up_to.filter(|o| matches!(o.data, ObjData::Page(_)));
    pages.count().saturating_sub(1)
}

/// `SetCurrentSystem`.
pub(super) fn system_at(score: &InterpretedScore, p: PagePoint) -> Option<SystemHere> {
    let mut context = ContextState::of(score);
    let mut page = None;
    let mut objects = score.walk();
    let link = objects.by_ref().find_map(|obj| {
        context.update_from_object(obj, score);
        match &obj.data {
            ObjData::Page(_) => page = Some(page.map_or(0, |n: usize| n + 1)),
            ObjData::System(s) if page.unwrap_or(0) == p.page && obj.header.visible => {
                let r = &s.system_rect;
                let inside = (pt(r.left)..pt(r.right)).contains(&p.x)
                    && (pt(r.top)..pt(r.bottom)).contains(&p.y);
                return inside.then_some(obj.index);
            }
            _ => {}
        }
        None
    })?;

    let mut lefts = Vec::new();
    let mut end = NILINK;
    for obj in objects {
        if is_system_end(&obj.data) {
            end = obj.index;
            break;
        }
        context.update_from_object(obj, score);
        let started = !lefts.is_empty() || matches!(obj.data, ObjData::Measure(_));
        if let Some(left) = object_left(score, &context, obj).filter(|_| started) {
            lefts.push((obj.index, left));
        }
    }
    Some(SystemHere {
        link,
        context,
        lefts,
        end,
    })
}

/// Put an object in a measure at a horizontal place on the page, in points.
pub(super) fn move_to(score: &mut InterpretedScore, link: Link, x: f32) {
    let left = crate::context::get_context_at(score, link, 1).measure_left;
    if let Some(o) = score.get_mut(link) {
        o.header.xd = ((x * 16.0) as i32 - left as i32).clamp(0, i16::MAX as i32) as Ddist;
    }
}

/// Left edge of an object (`LinkOBJRECT(pL).left`), if it is not one that is
/// attached to others.
fn object_left(
    score: &InterpretedScore,
    context: &ContextState,
    obj: &InterpretedObject,
) -> Option<f32> {
    let ctx = context.get(1)?;
    match &obj.data {
        ObjData::Sync(_) => {
            let notes = score.get_notes(obj.header.first_sub_obj);
            let lefts = notes.iter().filter(|n| n.header.visible).filter_map(|n| {
                let ctx = context.get(n.header.staffn)?;
                Some(head_rect(obj, n, &notes, ctx, 0).left)
            });
            let origin = pt(ctx.measure_left) + pt(obj.header.xd);
            Some(lefts.reduce(f32::min).unwrap_or(origin))
        }
        ObjData::Measure(_) => Some(pt(ctx.measure_left)),
        ObjData::GrSync(_)
        | ObjData::Clef(_)
        | ObjData::KeySig(_)
        | ObjData::TimeSig(_)
        | ObjData::PsMeas(_)
        | ObjData::RptEnd(_)
        | ObjData::Spacer(_) => Some(pt(ctx.measure_left) + pt(obj.header.xd)),
        _ => None,
    }
}

/// Where a notehead or rest is drawn; see `draw_sync`.
pub(super) fn head_rect(
    sync: &InterpretedObject,
    note: &ANote,
    notes: &[ANote],
    ctx: &Context,
    page: usize,
) -> PageRect {
    let is_grace = matches!(sync.data, ObjData::GrSync(_));
    let space = ln_space(ctx) * if is_grace { GRACE_SIZE } else { 1.0 };
    let width = 1.125 * space;
    let mut left = pt(ctx.measure_left) + pt(sync.header.xd) + pt(note.xd);
    if note.other_stem_side && !note.rest {
        left += if find_stem_down(note, notes) {
            -width
        } else {
            width
        };
    }
    let y = pt(ctx.staff_top) + pt(note.yd);
    let half_height = if note.rest { space } else { space / 2.0 };
    PageRect {
        page,
        left,
        top: y - half_height,
        right: left + width,
        bottom: y + half_height,
    }
}

/// Where to click a note, which is wider than a notehead if it is shown as a graph.
pub(super) fn click_rect(
    score: &InterpretedScore,
    (sync, note, notes): (&InterpretedObject, &ANote, &[ANote]),
    context: &ContextState,
    page: usize,
) -> Option<PageRect> {
    /// `WIDEN_GRAPH_SEL`
    const MORE: f32 = 1.0;
    let ctx = context.get(note.header.staffn)?;
    if let Some(tuning) = context.tuning(note.header.staffn).filter(|_| !note.rest) {
        let [left, right, top, bottom] = fret_box(score, (sync, note, notes), (ctx, tuning));
        return Some(PageRect {
            page,
            left,
            top,
            right,
            bottom,
        });
    }
    let mut rect = head_rect(sync, note, notes, ctx, page);
    let is_sync = matches!(sync.data, ObjData::Sync(_));
    if is_sync && !note.rest && GraphMode::of(score) != GraphMode::Normal {
        let width = graph_width_pt(note.header.sub_type, ln_space(ctx));
        rect.right = rect.left + width + MORE;
    }
    Some(rect)
}

/// `FindStaffSetSys`: the staff whose half of the space between staves this is.
pub(super) fn staff_at(system: &SystemHere, score: &InterpretedScore, y: f32) -> Option<i8> {
    let ObjData::System(s) = &score.get(system.link)?.data else {
        return None;
    };
    let staves: Vec<_> = system.staves().collect();
    let bottom = |c: &Context| pt(c.staff_top) + pt(c.staff_height);
    staves.iter().enumerate().find_map(|(i, (staffn, ctx))| {
        let above = i.checked_sub(1).and_then(|i| staves.get(i));
        let top_limit = above.map_or(pt(s.system_rect.top), |(_, a)| {
            (bottom(a) + pt(ctx.staff_top)) / 2.0
        });
        let bottom_limit = staves
            .get(i + 1)
            .map_or(pt(s.system_rect.bottom), |(_, b)| {
                (pt(b.staff_top) + bottom(ctx)) / 2.0
            });
        (top_limit..bottom_limit).contains(&y).then_some(*staffn)
    })
}

/// `CalcPitchLevel`: the half-line nearest to `y`, 0 for the staff's top line and
/// increasing downwards, as far as `GetPitchLim` allows.
///
/// OG puts a note on a line only if the head of the cursor, whose size is fixed,
/// touches it. Here the note goes to whichever line or space is nearest.
fn pitch_level(system: &SystemHere, score: &InterpretedScore, staffn: i8, y: f32) -> Option<i16> {
    let ctx = system.context.get(staffn)?;
    let ObjData::System(s) = &score.get(system.link)?.data else {
        return None;
    };
    let half_space = ln_space(ctx) / 2.0;
    let staves: Vec<_> = system.staves().collect();
    let at = staves.iter().position(|(n, _)| *n == staffn)?;
    let limit = |away: f32| ((away / half_space) as i16 - 1).min(MAX_LEDGERS * 2);

    let above = at.checked_sub(1).map(|i| staves[i].1.staff_top);
    let top = above.unwrap_or(s.system_rect.top);
    let highest = -limit(pt(ctx.staff_top) - pt(top));
    let lowest = 2 * (ctx.staff_lines as i16 - 1)
        + match staves.get(at + 1) {
            Some((_, below)) => limit(pt(below.staff_top) - pt(ctx.staff_top)),
            None => limit(pt(s.system_rect.bottom) - pt(ctx.staff_top) - pt(ctx.staff_height)),
        };
    let level = ((y - pt(ctx.staff_top)) / half_space).round() as i16;
    Some(level.max(highest).min(lowest))
}

/// The level that notes can be at: any line or space, but on tablature only lines
fn note_level(system: &SystemHere, score: &InterpretedScore, staffn: i8, y: f32) -> Option<i16> {
    let level = pitch_level(system, score, staffn, y)?;
    let Some(tuning) = system.context.tuning(staffn) else {
        return Some(level);
    };
    let ctx = system.context.get(staffn)?;
    let string = ((y - pt(ctx.staff_top)) / ln_space(ctx)).round() as i16;
    // The basses of a lute are below the staff, one after the other.
    Some(2 * string.clamp(0, tuning.strings() as i16 - 1))
}

/// `CalcAccidental`: the accidental for a vertical drag of `dy` screen pixels (downwards
/// positive) with the Shift key down.
pub fn drag_accidental(dy: f32) -> u8 {
    let center = (ACC_STEP / 2.0).floor();
    if dy <= -2.0 * ACC_STEP + center {
        AC_DBLSHARP
    } else if dy <= -ACC_STEP + center {
        AC_SHARP
    } else if dy <= center {
        AC_NATURAL
    } else if dy < ACC_STEP + center {
        AC_FLAT
    } else {
        AC_DBLFLAT
    }
}

fn is_sync(score: &InterpretedScore, link: Link) -> bool {
    matches!(score.get(link).map(|o| &o.data), Some(ObjData::Sync(_)))
}

/// The notes of a sync, or the grace notes of a grace sync.
pub(crate) fn notes_of(score: &InterpretedScore, sync: Link) -> &[ANote] {
    let Some(obj) = score.get(sync) else {
        return &[];
    };
    let key = &obj.header.first_sub_obj;
    let notes = match obj.data {
        ObjData::Sync(_) => score.notes.get(key),
        ObjData::GrSync(_) => score.grnotes.get(key),
        _ => None,
    };
    notes.map_or(&[], |v| v)
}

fn is_grace_sync(score: &InterpretedScore, link: Link) -> bool {
    super::grace::is_grace(score, link)
}

/// `FindSync`, or `FindGRSync` for grace notes: the existing sync a click is meant
/// for, if it is close to one.
fn find_sync(
    system: &SystemHere,
    score: &InterpretedScore,
    x: f32,
    staffn: i8,
    by_position: bool,
    grace: bool,
) -> Option<Link> {
    let head_width = 1.125 * ln_space(system.context.get(staffn)?);
    let has_note = |l: Link| notes_of(score, l).iter().any(|n| n.header.staffn == staffn);
    let split = system
        .lefts
        .iter()
        .position(|(_, left)| *left > x - head_width / 2.0)
        .unwrap_or(system.lefts.len());
    let sync = |&&(l, _): &&(Link, f32)| {
        if grace {
            is_grace_sync(score, l)
        } else {
            is_sync(score, l)
        }
    };

    let distance = |left: f32| (x - (left + head_width / 2.0)).abs();
    let right = system.lefts[split..]
        .iter()
        .find(sync)
        .map(|&(l, left)| (l, distance(left)));
    let left = system.lefts[..split]
        .iter()
        .rev()
        .find(sync)
        .map(|&(l, at)| {
            // Heads on the other side of a stem count too.
            let other_side = !grace && notes_of(score, l).iter().any(|n| n.other_stem_side);
            let shifted = if other_side { at + head_width } else { at };
            (l, distance(at).min(distance(shifted)))
        });

    let size = if grace { GRACE_SIZE } else { 1.0 };
    let one_way = size * MAX_SYNC_TOLERANCE * head_width / 100.0;
    let nearer = |l: (Link, f32), r: (Link, f32)| if l.1 <= r.1 { l.0 } else { r.0 };
    let usable = |s: &(Link, f32)| by_position || has_note(s.0);
    match (left.filter(usable), right.filter(usable)) {
        (Some(l), Some(r)) => {
            let limit = ((l.1 + r.1) / 3.0).min(one_way);
            match (l.1 <= limit, r.1 <= limit) {
                (false, false) => None,
                (false, true) => Some(r.0),
                (true, false) => Some(l.0),
                (true, true) if by_position && !has_note(l.0) => Some(r.0),
                (true, true) => Some(nearer(l, r)),
            }
        }
        (Some(s), None) | (None, Some(s)) => (s.1 <= one_way).then_some(s.0),
        (None, None) => None,
    }
}

/// Whether an object has anything on this staff and, if it holds notes, in this
/// voice, if one is given. For `FindLPI`.
fn is_on(score: &InterpretedScore, obj: &InterpretedObject, staffn: i8, voice: Option<i8>) -> bool {
    let in_voice = |n: &ANote| voice.is_none_or(|v| n.voice == v);
    let key = &obj.header.first_sub_obj;
    match obj.data {
        ObjData::Sync(_) | ObjData::GrSync(_) => notes_of(score, obj.index)
            .iter()
            .any(|n| n.header.staffn == staffn && in_voice(n)),
        ObjData::Clef(_) => score
            .clefs
            .get(key)
            .is_some_and(|v| v.iter().any(|s| s.header.staffn == staffn)),
        ObjData::KeySig(_) => score
            .keysigs
            .get(key)
            .is_some_and(|v| v.iter().any(|s| s.header.staffn == staffn)),
        ObjData::TimeSig(_) => score
            .timesigs
            .get(key)
            .is_some_and(|v| v.iter().any(|s| s.header.staffn == staffn)),
        ObjData::Measure(_) | ObjData::PsMeas(_) | ObjData::RptEnd(_) | ObjData::Spacer(_) => true,
        _ => false,
    }
}

/// Where a new note goes: at an existing sync, or before an object.
enum Place {
    At(Link),
    Before(Link),
}

/// What something new follows, if placed by time: the last thing before it in its
/// voice, or on its staff.
struct Following {
    measure: Link,
    /// When the last thing before it in its voice ends.
    time: i32,
    /// The objects after that, and their times.
    after: Vec<(Link, i32)>,
    /// The first object to the right of the click.
    next: Link,
}

impl Following {
    fn find(
        system: &SystemHere,
        score: &InterpretedScore,
        x: f32,
        staffn: i8,
        voice: Option<i8>,
    ) -> Option<Self> {
        let next = system.sym_right(x);
        let before = system.lefts.iter().take_while(|(l, _)| *l != next);
        let last_here = before
            .filter_map(|(l, _)| score.get(*l))
            .filter(|o| is_on(score, o, staffn, voice))
            .last()?;
        let measure = measure_of(score, last_here.index)?;
        let (times, _) = object_times(score, measure);
        let start: HashMap<Link, i32> = times.iter().copied().collect();
        // ObjAtEndTime. A barline is at time 0, and only syncs take up time.
        let in_voice = notes_of(score, last_here.index)
            .iter()
            .filter(|n| match voice {
                Some(v) => n.voice == v,
                None => n.header.staffn == staffn,
            })
            .filter(|_| is_sync(score, last_here.index));
        let dur = in_voice.map(|n| calc_note_l_dur(score, n, last_here.index));
        let time = start.get(&last_here.index).unwrap_or(&0) + dur.max().unwrap_or(0);
        let at = times.iter().position(|(l, _)| *l == last_here.index);
        let after = times[at.map_or(0, |i| i + 1)..].to_vec();
        Some(Self {
            measure,
            time,
            after,
            next,
        })
    }

    /// `TimeSearchRight` for grace syncs: one at exactly this time.
    fn grace_at_time(&self, score: &InterpretedScore) -> Option<Link> {
        let mut graces = self.after.iter().filter(|(l, _)| is_grace_sync(score, *l));
        let first = graces.find(|(_, t)| *t >= self.time);
        first.filter(|(_, t)| *t == self.time).map(|(l, _)| *l)
    }

    /// `TimeSearchRight` for any type: the first object at this time or later, or
    /// the one that ends the measure.
    fn at_or_after(&self, score: &InterpretedScore) -> Link {
        let later = self.after.iter().find(|(_, t)| *t >= self.time);
        later.map_or_else(
            || crate::time_stamps::end_meas_search(score, self.measure),
            |(l, _)| *l,
        )
    }
}

/// The temporal half of `InsertNote`: the note starts when the last thing before
/// it in its voice ends, so it joins any sync at that time.
fn place_by_time(
    system: &SystemHere,
    score: &InterpretedScore,
    x: f32,
    staffn: i8,
    voice: i8,
) -> Option<Place> {
    let following = Following::find(system, score, x, staffn, Some(voice))?;
    let (after, time, next) = (&following.after, following.time, following.next);
    let at_time = after
        .iter()
        .find(|(l, t)| is_sync(score, *l) && *t >= time)
        .filter(|(_, t)| *t == time);
    if let Some(&(sync, _)) = at_time {
        // A clef, signature or grace note between the click and that sync: the
        // note goes before it.
        let between = after
            .iter()
            .skip_while(|(l, _)| *l != next)
            .take_while(|(l, _)| *l != sync);
        let blocked = between.map(|(l, _)| *l).find(|l| {
            matches!(
                score.get(*l).map(|o| &o.data),
                Some(
                    ObjData::Clef(_)
                        | ObjData::KeySig(_)
                        | ObjData::TimeSig(_)
                        | ObjData::GrSync(_)
                )
            )
        });
        if let Some(link) = blocked {
            return Some(Place::Before(link));
        }
        if notes_of(score, sync).iter().any(|n| n.voice == voice) {
            return Some(Place::Before(sync));
        }
        return Some(Place::At(sync));
    }
    Some(Place::Before(following.at_or_after(score)))
}

/// A note or rest being entered with the mouse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteClick {
    /// Where the mouse went down. It decides the staff and the time.
    pub down: PagePoint,
    /// Height of the mouse when it was last moved without the Shift key. It
    /// decides the pitch.
    pub pitch_y: f32,
    /// 0 for none; see [`drag_accidental`].
    pub accident: u8,
    pub l_dur: i8,
    pub rest: bool,
    pub grace: bool,
    /// OG's "Insert By Position" (`doc->insertMode`): place the note by where the
    /// click is, not by when the voice's last note ends.
    pub by_position: bool,
    /// `doc->lookVoice`: the voice being looked at. Otherwise it is the staff's own.
    pub voice: Option<i8>,
}

/// `GetInsRect` allows this much above and below a system, in points.
const INSERT_SLOP: f32 = 8.0;

/// What to show while the mouse button is down with a note or rest tool, from the
/// tracking loop of `InsTrackPitch` (OG TrackVMove.cp). In points on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntryFeedback {
    /// The line or space, 0 for the top line and increasing downwards.
    pub half_ln: i16,
    /// `SetCrossbar`: the bar across that line or space, which OG inverts.
    pub bar: PageRect,
    pub staff_top: f32,
    /// Distance between staff lines.
    pub line_space: f32,
    pub staff_lines: i8,
    /// Whether letting go here enters the note. Away from the system, it cancels.
    pub inside: bool,
}

/// Feedback for a note being entered at `down`, with the mouse now at `mouse` and
/// the pitch taken from the height `pitch_y`. For a rest, which has no pitch, the
/// bar stays on the second space. With no `staffn`, the staff is the one at `down`.
pub fn entry_feedback(
    score: &InterpretedScore,
    down: PagePoint,
    mouse: PagePoint,
    pitch_y: f32,
    rest: bool,
    staffn: Option<i8>,
) -> Option<EntryFeedback> {
    let system = system_at(score, down)?;
    let ObjData::System(s) = &score.get(system.link)?.data else {
        return None;
    };
    let staffn = staffn.or_else(|| staff_at(&system, score, down.y))?;
    let half_ln = if rest {
        3
    } else {
        note_level(&system, score, staffn, pitch_y)?
    };
    let ctx = system.context.get(staffn)?;
    let (staff_top, space) = (pt(ctx.staff_top), ln_space(ctx));
    let level = |half_ln: i16| staff_top + half_ln as f32 * space / 2.0;
    let width = space * (12.0 + 3.0) / 8.0; // LedgerLen + LedgerOtherLen
    let r = &s.system_rect;
    let system_rect = PageRect {
        page: down.page,
        left: pt(r.left),
        top: pt(r.top) - INSERT_SLOP,
        right: pt(r.right),
        bottom: pt(r.bottom) + INSERT_SLOP,
    };
    Some(EntryFeedback {
        half_ln,
        bar: PageRect {
            page: down.page,
            left: down.x - width / 2.0,
            top: level(half_ln - 1),
            right: down.x + width / 2.0,
            bottom: level(half_ln + 1),
        },
        staff_top,
        line_space: space,
        staff_lines: ctx.staff_lines,
        inside: system_rect.contains(mouse),
    })
}

/// `InsertNote`: the edit a click with a note or rest tool calls for. `None` if
/// it is not in a system. `USEVOICE`: with "Look at All Voices", the voice is the staff.
pub fn note_entry(score: &InterpretedScore, click: &NoteClick) -> Option<EditOp> {
    let system = system_at(score, click.down)?;
    let clicked = staff_at(&system, score, click.down.y)?;
    // What is entered on tablature that shows the notes of another staff goes there.
    let staffn = crate::follow::source_of(score, clicked);
    let voice = click.voice.unwrap_or(staffn);
    // ForceInMeasure: not before the system's first, invisible barline.
    let x = click.down.x.max(system.lefts.first()?.1 + 1.0);
    let note = NewNote {
        staffn,
        voice,
        half_ln: if click.rest {
            0
        } else {
            note_level(&system, score, clicked, click.pitch_y)?
        },
        accident: if click.rest { 0 } else { click.accident },
        l_dur: click.l_dur,
        ndots: 0,
        rest: click.rest,
    };
    if click.grace {
        return grace_entry(&system, score, x, click.by_position, note);
    }
    let place = match find_sync(&system, score, x, staffn, click.by_position, false) {
        Some(sync) => Place::At(sync),
        None if click.by_position => Place::Before(system.sym_right(x)),
        None => place_by_time(&system, score, x, staffn, voice)?,
    };
    Some(match place {
        Place::At(sync) => EditOp::AddNoteToSync { sync, note },
        Place::Before(before) => EditOp::InsertSync { before, note },
    })
}

/// The staff and the MIDI number of the note that a click with a note tool enters.
pub fn entry_pitch(score: &InterpretedScore, click: &NoteClick) -> Option<(i8, i16)> {
    let (at, is_there, note) = match note_entry(score, click)? {
        EditOp::AddNoteToSync { sync, note } | EditOp::AddToGrace { sync, note } => {
            (sync, true, note)
        }
        EditOp::InsertSync { before, note } | EditOp::InsertGrace { before, note } => {
            (find_insert_pt(score, before), false, note)
        }
        _ => return None,
    };
    if note.rest {
        return None;
    }
    let on_tab = crate::tablature::is_tab(score, clicked_staff(score, click.down)?);
    let open = on_tab.then(|| super::tab::open_string(score, &note, (at, is_there)));
    let pitch = match open.flatten() {
        Some(pitch) => pitch as i16 - transposition(score, note.staffn),
        None => pitch_at(score, at, is_there, &note),
    };
    Some((note.staffn, pitch))
}

/// The staff and the MIDI number of the note at `down` when it is dragged to the height
/// `y`, with an accidental or 0.
pub fn dragged_pitch(
    score: &InterpretedScore,
    down: PagePoint,
    y: f32,
    accident: u8,
) -> Option<(i8, i16)> {
    let (at, staffn) = draggable(score, down)?;
    let old = notes_of(score, at.sync).get(at.index)?;
    if crate::tablature::is_tab(score, staffn) {
        // It goes to another string and sounds the same.
        return Some((staffn, old.note_num as i16));
    }
    let note = NewNote {
        staffn,
        voice: old.voice,
        half_ln: half_line_at(score, down, staffn, y)?,
        accident,
        l_dur: old.header.sub_type,
        ndots: old.ndots,
        rest: false,
    };
    Some((staffn, pitch_at(score, at.sync, true, &note)))
}

/// Where each sync with a visible note or rest is: from the first to the last of them, and
/// from the top to the bottom of the system. That is what OG shows while it is played.
pub fn sync_rects(score: &InterpretedScore) -> HashMap<Link, PageRect> {
    let mut found: HashMap<Link, PageRect> = HashMap::new();
    for item in super::select::items(score, None) {
        let super::select::Selected::Note(note) = item.what else {
            continue;
        };
        let Some(ObjData::System(s)) = score.get(item.system).map(|o| &o.data) else {
            continue;
        };
        let new = PageRect {
            top: pt(s.system_rect.top),
            bottom: pt(s.system_rect.bottom),
            ..item.rect
        };
        let old = found.entry(note.sync).or_insert(new);
        old.left = old.left.min(new.left);
        old.right = old.right.max(new.right);
    }
    found
}

/// `InsertGRNote` and `AddNewGRSync`: where a grace note at `x` goes. In time order,
/// it goes just before whatever its voice has next, joining the grace notes that
/// are there if the click is on them and its voice is not.
fn grace_entry(
    system: &SystemHere,
    score: &InterpretedScore,
    x: f32,
    by_position: bool,
    note: NewNote,
) -> Option<EditOp> {
    let (staffn, voice) = (note.staffn, note.voice);
    if let Some(sync) = find_sync(system, score, x, staffn, by_position, true) {
        return Some(EditOp::AddToGrace { sync, note });
    }
    let before = if by_position {
        system.sym_right(x)
    } else {
        let following = Following::find(system, score, x, staffn, Some(voice))?;
        match find_sync(system, score, x, staffn, true, true) {
            Some(sync) if notes_of(score, sync).iter().any(|n| n.voice == voice) => sync,
            Some(sync) => return Some(EditOp::AddToGrace { sync, note }),
            None => following
                .grace_at_time(score)
                .unwrap_or_else(|| following.at_or_after(score)),
        }
    };
    Some(EditOp::InsertGrace { before, note })
}

/// `FindStaffSetSys`: the staff a click is on.
pub fn clicked_staff(score: &InterpretedScore, p: PagePoint) -> Option<i8> {
    staff_at(&system_at(score, p)?, score, p.y)
}

/// `InsertClef`, `InsertKeySig` and `InsertTimeSig`: where a sign for this staff, or
/// for all, goes. OG puts one for all staves right where the click is, and one for a
/// single staff when the last thing before it there ends. `None` if it can't go
/// there, or a clef for this staff is there already.
pub fn sign_place(
    score: &InterpretedScore,
    p: PagePoint,
    staffn: Option<i8>,
    clef: bool,
) -> Option<SignPlace> {
    let system = system_at(score, p)?;
    let first_barline = system.lefts.first()?.1;
    if p.x < first_barline {
        // LinkBefFirstMeas. Only the first system's can be replaced.
        let ObjData::System(s) = &score.get(system.link)?.data else {
            return None;
        };
        return (s.system_num == 1).then_some(SignPlace::Opening);
    }
    let Some(staffn) = staffn else {
        return Some(SignPlace::Before(system.sym_right(p.x)));
    };
    let following = Following::find(&system, score, p.x, staffn, None)?;
    if clef {
        let is_clef = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Clef(_)));
        let later = following.after.iter().filter(|(l, _)| is_clef(*l));
        let mut later = later.skip_while(|(_, t)| *t < following.time);
        if let Some((link, _)) = later.next().filter(|(_, t)| *t == following.time) {
            let there = score
                .get(*link)
                .is_some_and(|o| is_on(score, o, staffn, None));
            return (!there).then_some(SignPlace::With(*link));
        }
    }
    Some(SignPlace::Before(following.at_or_after(score)))
}

/// `InsertMeasure` and `InsertPseudoMeas`: the object a barline at `p` goes before.
pub fn barline_place(score: &InterpretedScore, p: PagePoint) -> Option<Link> {
    let system = system_at(score, p)?;
    staff_at(&system, score, p.y)?;
    Some(system.sym_right(p.x.max(system.lefts.first()?.1 + 1.0)))
}

/// `CheckSYNC` and `CheckGRSYNC`: the note, rest or grace note at a point.
pub fn note_at_point(score: &InterpretedScore, p: PagePoint) -> Option<NoteRef> {
    note_on_staff(score, p).map(|n| n.0)
}

/// The same with the staff that it is shown on. Tablature can show the notes of another.
fn note_on_staff(score: &InterpretedScore, p: PagePoint) -> Option<(NoteRef, i8)> {
    let shown = crate::follow::shown(score);
    let at = shown_note_at(&shown, p)?;
    let staffn = notes_of(&shown, at.sync).get(at.index)?.header.staffn;
    Some((crate::follow::real(score, at), staffn))
}

fn shown_note_at(score: &InterpretedScore, p: PagePoint) -> Option<NoteRef> {
    let system = system_at(score, p)?;
    let mut context = system.context;
    let mut found = None;
    let mut cur = score.get(system.link)?.header.right;
    while let Some(obj) = score.get(cur).filter(|o| !is_system_end(&o.data)) {
        context.update_from_object(obj, score);
        if matches!(obj.data, ObjData::Sync(_) | ObjData::GrSync(_)) {
            let notes = notes_of(score, cur);
            for (index, n) in notes.iter().enumerate().filter(|(_, n)| n.header.visible) {
                let Some(mut r) = click_rect(score, (obj, n, notes), &context, p.page) else {
                    continue;
                };
                // OG makes noteheads a pixel wider on each side, to be easier to hit.
                r.left -= 1.0;
                r.right += 1.0;
                if found.is_none() && r.contains(p) {
                    found = Some(NoteRef { sync: cur, index });
                }
            }
        }
        cur = obj.header.right;
    }
    found
}

/// The note a drag that starts at `p` moves, and its staff. Rests are left out.
pub fn draggable(score: &InterpretedScore, p: PagePoint) -> Option<(NoteRef, i8)> {
    let (at, staffn) = note_on_staff(score, p)?;
    let note = notes_of(score, at.sync).get(at.index)?;
    (!note.rest).then_some((at, staffn))
}

/// The line or space at height `y` on a staff of the system at `p`.
pub fn half_line_at(score: &InterpretedScore, p: PagePoint, staffn: i8, y: f32) -> Option<i16> {
    note_level(&system_at(score, p)?, score, staffn, y)
}

/// The note a slur drawn from `p` starts at. OG looks a pixel lower, to make up for
/// the shape of the slur cursor.
pub fn slur_start(score: &InterpretedScore, p: PagePoint) -> Option<NoteRef> {
    let found = note_at_point(score, PagePoint { y: p.y + 1.0, ..p });
    found.filter(|n| is_sync(score, n.sync))
}

/// Whether a slur from this note curves up: if its stem goes down, or, next to another voice on the
/// staff, if it is in the upper one.
pub fn slur_curves_up(score: &InterpretedScore, note: NoteRef) -> bool {
    let notes = notes_of(score, note.sync);
    let Some(n) = notes.get(note.index) else {
        return false;
    };
    let next = super::slurs::next_in_voice(score, note.sync, n.voice).unwrap_or(note.sync);
    let side = super::slurs::voice_side(score, n.voice, n.header.staffn, note.sync, next);
    side.unwrap_or_else(|| find_stem_down(n, notes))
}

/// `ValidSlurEndpt`: the sync nearest to `p` on the staff there, with nothing but
/// attached symbols in between.
pub fn slur_end(score: &InterpretedScore, p: PagePoint) -> Option<Link> {
    let system = system_at(score, p)?;
    // Of a note clicked on exactly, its own staff.
    let hit = note_at_point(score, p);
    let hit_staff = hit.and_then(|n| Some(notes_of(score, n.sync).get(n.index)?.header.staffn));
    let staffn = hit_staff.or_else(|| staff_at(&system, score, p.y))?;
    let here = |link: Link| match score.get(link).map(|o| &o.data) {
        Some(ObjData::Sync(_)) => notes_of(score, link)
            .iter()
            .any(|n| n.header.staffn == staffn),
        Some(_) => score
            .get(link)
            .is_some_and(|o| is_on(score, o, staffn, Some(staffn))),
        None => false,
    };
    let split = system.lefts.iter().position(|(_, left)| *left > p.x);
    let (before, after) = system.lefts.split_at(split.unwrap_or(system.lefts.len()));
    let left = before.iter().rev().find(|(l, _)| here(*l));
    let right = after.iter().find(|(l, _)| here(*l));
    let nearest =
        |a: &&(Link, f32), b: &&(Link, f32)| (a.1 - p.x).abs().total_cmp(&(b.1 - p.x).abs());
    let found = [left, right]
        .into_iter()
        .flatten()
        .filter(|(l, _)| is_sync(score, *l))
        .min_by(nearest);
    found.map(|(l, _)| *l)
}

/// A clef, signature or bar, on some of its staves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SignRef {
    pub link: Link,
    /// The first and last staves.
    pub staves: (i8, i8),
}

/// Where a clef, signature or bar can be clicked, as staves and rectangles.
/// `context` must be up to date with `obj`.
pub(super) fn sign_rects(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    context: &ContextState,
    page: usize,
) -> Vec<(i8, PageRect)> {
    let key = &obj.header.first_sub_obj;
    let xd = pt(obj.header.xd);
    // How wide things are, in staff spaces, and how far to the left they reach.
    let on_staff = |staffn: i8, last: i8, xd: f32, left: f32, width: f32| {
        let (ctx, below) = (context.get(staffn)?, context.get(last)?);
        let space = ln_space(ctx);
        let origin = match obj.data {
            ObjData::Measure(_) => pt(ctx.measure_left),
            _ if ctx.measure_left > 0 => pt(ctx.measure_left) + xd,
            _ => pt(ctx.staff_left) + xd,
        };
        let rect = PageRect {
            page,
            left: origin - left * space,
            top: pt(ctx.staff_top),
            right: origin + width * space,
            bottom: pt(below.staff_top) + pt(below.staff_height),
        };
        (ctx.staff_visible && ctx.staff_height > 0).then_some((staffn, rect))
    };
    // Bars reach down to the last staff they are connected to.
    let bar = |staffn: i8, above: bool, connected: i8, width: f32| {
        let last = if connected > 0 { connected } else { staffn };
        on_staff(staffn, last, xd, 0.4, width).filter(|_| !above)
    };
    match &obj.data {
        ObjData::Clef(_) => {
            let subs = score.clefs.get(key).into_iter().flatten();
            let subs = subs.filter(|c| c.header.visible);
            subs.filter_map(|c| {
                let width = if c.small != 0 { 2.1 } else { 2.8 };
                on_staff(c.header.staffn, c.header.staffn, xd + pt(c.xd), 0.0, width)
            })
            .collect()
        }
        ObjData::KeySig(_) => {
            let subs = score.keysigs.get(key).into_iter().flatten();
            let subs = subs.filter(|k| k.header.visible);
            subs.filter_map(|k| {
                let n = match k.ks_info.n_ks_items {
                    n if n > 0 => n,
                    _ => k.header.sub_type.max(1),
                };
                let width = 9.0 / 8.0 * n as f32;
                on_staff(k.header.staffn, k.header.staffn, xd + pt(k.xd), 0.0, width)
            })
            .collect()
        }
        ObjData::TimeSig(_) => {
            let subs = score.timesigs.get(key).into_iter().flatten();
            let subs = subs.filter(|t| t.header.visible);
            subs.filter_map(|t| {
                let wide = t.numerator >= 10 || t.denominator >= 10;
                let width = match crate::meter::groups(t) {
                    Some(_) => crate::meter::width(t) as f32 / 8.0,
                    None if wide => 3.2,
                    None => 1.8,
                };
                on_staff(t.header.staffn, t.header.staffn, xd + pt(t.xd), 0.0, width)
            })
            .collect()
        }
        ObjData::Measure(_) => {
            let subs = score.measures.get(key).into_iter().flatten();
            let width = |kind: i8| if kind == 1 { 0.4 } else { 1.2 };
            subs.filter_map(|m| {
                let kind = m.header.sub_type;
                bar(m.header.staffn, m.conn_above, m.conn_staff, width(kind))
            })
            .collect()
        }
        ObjData::PsMeas(_) => {
            let subs = score.psmeas_subs.get(key).into_iter().flatten();
            subs.filter_map(|m| bar(m.header.staffn, m.conn_above, m.conn_staff, 0.8))
                .collect()
        }
        ObjData::RptEnd(_) => {
            let subs = score.rptend_subs.get(key).into_iter().flatten();
            subs.filter_map(|m| bar(m.header.staffn, m.conn_above != 0, m.conn_staff, 1.2))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether an object is a bar, which goes for all staves at once.
pub(super) fn is_bar(data: &ObjData) -> bool {
    matches!(
        data,
        ObjData::Measure(_) | ObjData::PsMeas(_) | ObjData::RptEnd(_)
    )
}

/// `CheckCLEF`, `CheckKEYSIG`, `CheckMEASURE` and their like: the clef, signature or
/// bar at a point. Those that only show what is in effect at the start of a system
/// can't be selected, nor can a system's first, invisible barline.
pub fn sign_at_point(score: &InterpretedScore, p: PagePoint) -> Option<SignRef> {
    let system = system_at(score, p)?;
    let ObjData::System(s) = &score.get(system.link)?.data else {
        return None;
    };
    let first_system = s.system_num == 1;
    // As it is at the system, not at its end.
    let mut context = ContextState::of(score);
    let mut inside = false;
    let mut started = false;
    for obj in score.walk() {
        context.update_from_object(obj, score);
        if obj.index == system.link {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if is_system_end(&obj.data) {
            break;
        }
        let first_bar = !started && matches!(obj.data, ObjData::Measure(_));
        started |= first_bar;
        if first_bar || !started && !first_system {
            continue;
        }
        let rects = sign_rects(score, obj, &context, p.page);
        if let Some((staffn, _)) = rects.iter().find(|(_, r)| r.contains(p)) {
            let staves = if is_bar(&obj.data) {
                (1, context.num_staves() as i8)
            } else {
                (*staffn, *staffn)
            };
            return Some(SignRef {
                link: obj.index,
                staves,
            });
        }
    }
    None
}

/// Points to DDIST.
fn ddist(points: f32) -> Ddist {
    (points * 16.0).round() as Ddist
}

/// Where a new dynamic mark goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicPlace {
    /// The sync it is attached to.
    pub sync: Link,
    pub staffn: i8,
    /// From the left edge of the staff.
    pub x: Ddist,
    /// Half-lines from the top of the staff.
    pub half_ln: i16,
    /// For a hairpin, where it ends.
    pub end: Option<super::marks::HairpinEnd>,
    /// Whether a hairpin was drawn from right to left, which turns it around.
    pub backwards: bool,
}

/// The staff a dynamic at `p` is for: that of the note there, or the nearest.
pub fn dynamic_staff(score: &InterpretedScore, p: PagePoint) -> Option<i8> {
    let on = note_at_point(score, p)
        .and_then(|n| Some(notes_of(score, n.sync).get(n.index)?.header.staffn));
    on.or_else(|| clicked_staff(score, p))
}

/// The visible syncs of a system with something on this staff, and their left edges.
fn syncs_on<'a>(
    system: &'a SystemHere,
    score: &'a InterpretedScore,
    staffn: i8,
) -> impl DoubleEndedIterator<Item = (Link, f32)> + 'a {
    let on_staff = move |l: Link| {
        let notes = notes_of(score, l).iter();
        let mut notes = notes.filter(|n| n.header.visible);
        is_sync(score, l) && notes.any(|n| n.header.staffn == staffn)
    };
    system
        .lefts
        .iter()
        .copied()
        .filter(move |(l, _)| on_staff(*l))
}

/// `InsertDynamic`: a mark is attached to the first sync to the right of the click,
/// give or take three points.
pub fn dynamic_place(score: &InterpretedScore, down: PagePoint, y: f32) -> Option<DynamicPlace> {
    const SLOP: f32 = 3.0;
    let system = system_at(score, down)?;
    let staffn = dynamic_staff(score, down)?;
    let x = down.x.max(system.lefts.first()?.1 + 1.0);
    let (sync, _) = syncs_on(&system, score, staffn).find(|(_, left)| *left > x - SLOP)?;
    let ctx = system.context.get(staffn)?;
    Some(DynamicPlace {
        sync,
        staffn,
        x: ddist(x) - ctx.staff_left,
        half_ln: pitch_level(&system, score, staffn, y)?,
        end: None,
        backwards: false,
    })
}

/// `InsertHairpin` and `TrackAndAddHairpin`: a hairpin drawn from `down` to `up`, in
/// one system. It starts at the last sync before its left end, if that is in the same
/// measure, else at the measure's first, and ends at the last one before its right end.
pub fn hairpin_place(
    score: &InterpretedScore,
    down: PagePoint,
    up: PagePoint,
) -> Option<DynamicPlace> {
    let system = system_at(score, down)?;
    let staffn = dynamic_staff(score, down)?;
    let ctx = system.context.get(staffn)?;
    let down_x = down.x.max(system.lefts.first()?.1 + 1.0);
    let last_before = |x: f32| {
        let before = syncs_on(&system, score, staffn).take_while(|(_, left)| *left <= x);
        before.last().map(|(l, _)| l)
    };
    let position = |l: Link| system.lefts.iter().position(|(o, _)| *o == l);

    // The sync at the button press.
    let first_on_staff = syncs_on(&system, score, staffn).next()?.0;
    let mut here = last_before(down_x).unwrap_or(first_on_staff);
    let bars = system.lefts.iter().take_while(|(_, left)| *left <= down_x);
    let bars =
        bars.filter(|(l, _)| matches!(score.get(*l).map(|o| &o.data), Some(ObjData::Measure(_))));
    let measure = bars.last().map_or(system.lefts[0].0, |(l, _)| *l);
    if position(here) < position(measure) {
        let mut after = syncs_on(&system, score, staffn);
        here = after.find(|(l, _)| position(*l) > position(measure))?.0;
    }
    let there = last_before(up.x).unwrap_or(first_on_staff);

    let backwards = up.x <= down_x;
    let (left_x, right_x) = if backwards {
        (up.x, down_x)
    } else {
        (down_x, up.x)
    };
    let (first, last) = if backwards {
        (there, here)
    } else {
        (here, there)
    };
    // The end is never before the start.
    let (first, last) = match position(last) < position(first) {
        true if backwards => (last, last),
        true => (first, first),
        false => (first, last),
    };
    let half = ln_space(ctx) / 2.0;
    Some(DynamicPlace {
        sync: first,
        staffn,
        x: ddist(left_x) - ctx.staff_left,
        half_ln: ((down.y - pt(ctx.staff_top)) / half).round() as i16,
        end: Some(super::marks::HairpinEnd {
            sync: last,
            x: ddist(right_x) - ctx.staff_left,
        }),
        backwards,
    })
}

/// Whether moving the mouse from `down.y` to `y` reaches another line or space, and if
/// so which. As in OG, without that a modifier goes to its usual place.
pub fn moved_to(score: &InterpretedScore, down: PagePoint, staffn: i8, y: f32) -> Option<i16> {
    let system = system_at(score, down)?;
    let from = pitch_level(&system, score, staffn, down.y)?;
    let to = pitch_level(&system, score, staffn, y)?;
    (from != to).then_some(to)
}

/// The staff of the note or rest at `p`, but not of a grace note, which can't have
/// modifiers.
pub fn modifiable(score: &InterpretedScore, p: PagePoint) -> Option<(NoteRef, i8)> {
    let at = note_at_point(score, p).filter(|n| is_sync(score, n.sync))?;
    let note = notes_of(score, at.sync).get(at.index)?;
    Some((at, note.header.staffn))
}

/// Something attached to notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkRef {
    Dynamic(Link),
    /// A note, and which of its modifiers.
    Modifier(NoteRef, usize),
    /// Text, a tempo mark, an ending, a line or an arpeggio sign.
    Text(Link),
    /// A slur, or which of a set of ties.
    Slur(Link, usize),
    /// A space
    Space(Link),
    /// A tuplet, octave sign or beam. These are selected only by a click right on them, as
    /// what else is done to notes is done to them too.
    Span(Link),
}

/// About where the marks of an object are.
pub(super) fn mark_rects(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    context: &ContextState,
    page: usize,
) -> Vec<(MarkRef, i8, PageRect)> {
    let key = &obj.header.first_sub_obj;
    if let ObjData::Spacer(space) = &obj.data {
        // `DrawSPACER`
        let staffn = space.ext_header.staffn;
        let rect = context.get(staffn).map(|ctx| {
            let left = pt(ctx.measure_left) + pt(obj.header.xd);
            let top = pt(ctx.staff_top);
            PageRect {
                page,
                left,
                top,
                right: left + space.sp_width as f32 / 8.0 * ln_space(ctx),
                bottom: top + pt(ctx.staff_height),
            }
        });
        let found = rect.filter(|_| obj.header.visible);
        return found
            .map(|r| (MarkRef::Space(obj.index), staffn, r))
            .into_iter()
            .collect();
    }
    match &obj.data {
        ObjData::Dynamic(d) => {
            let sub = score.dynamics.get(key).and_then(|v| v.first());
            let Some((sub, ctx)) = sub
                .filter(|s| s.header.visible)
                .and_then(|s| Some((s, context.get(s.header.staffn)?)))
            else {
                return Vec::new();
            };
            let space = ln_space(ctx);
            let x_of = |sync: Link, xd: i32| {
                (ctx.staff_left as i32 + score.sys_rel_xd(sync) + xd) as f32 / 16.0
            };
            let left = x_of(d.first_sync_l, obj.header.xd as i32 + sub.xd as i32);
            let y = pt(ctx.measure_top) + pt(sub.yd);
            let hairpin = d.dynamic_type >= crate::defs::FIRSTHAIRPIN_DYNAM as i8;
            let (right, above, below) = if hairpin {
                (x_of(d.last_sync_l, sub.endxd as i32), 0.7, 0.7)
            } else {
                let letters = match d.dynamic_type {
                    1 | 10 => 4.0,
                    2 | 9 => 3.0,
                    4 | 7 => 1.0,
                    _ => 2.0,
                };
                (left + 1.5 * letters * space, 1.2, 0.6)
            };
            let rect = PageRect {
                page,
                left: left.min(right),
                top: y - above * space,
                right: left.max(right),
                bottom: y + below * space,
            };
            vec![(MarkRef::Dynamic(obj.index), sub.header.staffn, rect)]
        }
        ObjData::Sync(_) => {
            let notes = notes_of(score, obj.index);
            let mut found = Vec::new();
            for (i, n) in notes.iter().enumerate() {
                let mods = score.modnrs.get(&n.first_mod);
                let Some((mods, ctx)) = mods
                    .filter(|_| n.first_mod != NILINK && n.header.visible)
                    .and_then(|m| Some((m, context.get(n.header.staffn)?)))
                else {
                    continue;
                };
                let space = ln_space(ctx);
                let Some(head) = click_rect(score, (obj, n, notes), context, page) else {
                    continue;
                };
                let on_tab = context.tuning(n.header.staffn).is_some();
                let above =
                    |m: &crate::obj_types::AModNr| m.ystdpit as f32 * space / 8.0 <= pt(n.yd);
                for (index, m) in mods.iter().enumerate().filter(|(_, m)| m.visible) {
                    // Tablature has places of its own for those of OG, or doesn't show them.
                    let on_tab_at = mark_place(score, obj, context, n, index);
                    let is_ornament =
                        (MOD_FALL..MOD_SNAP).contains(&m.mod_code) || is_technique(m.mod_code);
                    if on_tab && !is_ornament && on_tab_at.is_none() {
                        continue;
                    }
                    let note = NoteRef {
                        sync: obj.index,
                        index: i,
                    };
                    if is_technique(m.mod_code) {
                        let size = crate::draw::draw_tab::music_size(context);
                        let mut drawing = CommandRenderer::new();
                        draw_technique(score, obj, context, n, m, &mut drawing);
                        // One that is part of the fret has its place.
                        let rect = match m.mod_code == MOD_GHOST && on_tab {
                            true => Some(head),
                            false => drawn_box(&drawing, size, page),
                        };
                        let new =
                            rect.map(|r| (MarkRef::Modifier(note, index), n.header.staffn, r));
                        found.extend(new);
                        continue;
                    }
                    // Those that OG doesn't have are before the note, or after it.
                    if crate::ornaments::is_beside_note(m.mod_code) {
                        let size = crate::draw::draw_tab::music_size(context);
                        let space = size / 4.0;
                        let x =
                            (m.xstd as f32 - crate::obj_types::XSTD_OFFSET as f32) * space / 8.0;
                        let before = crate::draw::draw_ornament::is_before(m.mod_code) && !on_tab;
                        let accidental = match before {
                            true => crate::draw::draw_nrgr::left_of_head(n, ctx, space),
                            false => 0.0,
                        };
                        let at = crate::draw::draw_ornament::At {
                            left: head.left + x - accidental,
                            right: head.right + x,
                            y: (head.top + head.bottom) / 2.0,
                            top: match on_tab {
                                true => top_of(score, obj, context, ctx, n),
                                false => pt(ctx.staff_top),
                            } - space,
                            space,
                        };
                        let mut drawing = CommandRenderer::new();
                        crate::draw::draw_ornament::draw_ornament(m, &at, &mut drawing);
                        if let Some(rect) = drawn_box(&drawing, size, page) {
                            found.push((MarkRef::Modifier(note, index), n.header.staffn, rect));
                        }
                        continue;
                    }
                    let tremolo = (24..=29).contains(&m.mod_code);
                    let y = if let Some((y, _)) = on_tab_at {
                        y
                    } else if on_tab {
                        top_of(score, obj, context, ctx, n) - space / 2.0
                    } else if tremolo {
                        let along = if n.ystem > n.yd { -1.0 } else { 1.0 };
                        pt(ctx.staff_top) + pt(n.ystem) + along * space
                    } else {
                        // Tall signs reach away from the note.
                        let shift = match m.mod_code {
                            10..=13 | 15 | 17 | 18 | 22 | 23 | 30 | 31 if above(m) => -0.3,
                            _ => 0.0,
                        };
                        pt(ctx.staff_top) + (m.ystdpit as f32 / 8.0 + shift) * space
                    };
                    let half = if m.mod_code == 14 || m.mod_code == 16 {
                        0.4
                    } else {
                        0.8
                    };
                    let (before, after) = match m.mod_code {
                        MOD_WAVY => (0.2, wavy_length(m.data) - 1.0),
                        code if mordent_waves(code, 0).is_some() => {
                            let waves = |data| mordent_waves(code, data).unwrap_or(2) as f32;
                            let more = (waves(m.data) - waves(0)) / 2.0;
                            (0.2 + more, 0.2 + more)
                        }
                        _ => (0.2, 0.2),
                    };
                    let rect = PageRect {
                        page,
                        left: head.left - before * space,
                        top: y - half * space,
                        right: head.right + after * space,
                        bottom: y + half * space,
                    };
                    found.push((MarkRef::Modifier(note, index), n.header.staffn, rect));
                }
            }
            found
        }
        ObjData::Slur(s) if obj.header.visible => {
            // GetSlurBBox
            let curves = crate::draw::draw_object::slur_curves(score, obj, context).into_iter();
            let rects = curves.map(|(index, points, _)| {
                let ends = |of: fn(&crate::render::types::Point) -> f32| {
                    let all = points.iter().map(of);
                    all.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
                };
                let ((left, right), (top, bottom)) = (ends(|p| p.x), ends(|p| p.y));
                let rect = PageRect {
                    page,
                    left,
                    top: top - 1.0,
                    right,
                    bottom: bottom + 1.0,
                };
                (MarkRef::Slur(obj.index, index), s.ext_header.staffn, rect)
            });
            rects.collect()
        }
        _ => {
            let rect = text_rect(score, obj, context, page);
            rect.map(|r| (MarkRef::Text(obj.index), text_staff(&obj.data), r))
                .into_iter()
                .collect()
        }
    }
}

/// `FindRelObject`: what text entered at `p` would be attached to. If nothing is right
/// there, that is the measure or, outside them, the page. `y` is where the mouse is now.
pub fn text_place(score: &InterpretedScore, p: PagePoint, y: f32) -> TextPlace {
    let page = TextPlace::Page {
        page: p.page,
        x: ddist(p.x),
        y: ddist(p.y),
    };
    let Some(system) = system_at(score, p) else {
        return page;
    };
    let on = |link: Link, staffn: i8, voice: i8| {
        let half_ln = pitch_level(&system, score, staffn, y)?;
        Some(TextPlace::Object {
            link,
            staffn,
            voice,
            half_ln,
        })
    };
    let found = note_at_point(score, p).and_then(|at| {
        let note = notes_of(score, at.sync).get(at.index)?;
        on(at.sync, note.header.staffn, note.voice)
    });
    let sign = || {
        let sign = sign_at_point(score, p)?;
        let bar = is_bar(&score.get(sign.link)?.data);
        let staffn = if bar {
            staff_at(&system, score, p.y)?
        } else {
            sign.staves.0
        };
        on(sign.link, staffn, NOONE)
    };
    let measure = || {
        let is_measure =
            |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Measure(_)));
        let lefts = system.lefts.iter().take_while(|(_, left)| *left <= p.x);
        let (link, _) = lefts.filter(|(l, _)| is_measure(*l)).last()?;
        on(*link, staff_at(&system, score, p.y)?, NOONE)
    };
    found.or_else(sign).or_else(measure).unwrap_or(page)
}

/// `FindEndingObject` and `TrackAndAddEnding`: an ending from `down`, which must be at a
/// note or bar, to `up`, on either side of it, as far as the last thing before that.
/// `None` if there is nothing to attach it to.
pub fn ending_place(score: &InterpretedScore, down: PagePoint, up: PagePoint) -> Option<NewEnding> {
    let system = system_at(score, down)?;
    let note = note_at_point(score, down).filter(|n| is_sync(score, n.sync));
    let note = note.and_then(|n| {
        let staffn = notes_of(score, n.sync).get(n.index)?.header.staffn;
        Some((n.sync, staffn))
    });
    let bar = || {
        let sign = sign_at_point(score, down)?;
        let data = &score.get(sign.link)?.data;
        let ok = matches!(data, ObjData::Measure(_) | ObjData::PsMeas(_));
        let staffn = staff_at(&system, score, down.y)?;
        ok.then_some((sign.link, staffn))
    };
    let (here, staffn) = note.or_else(bar)?;
    let left = system.context.get(staffn)?.staff_left;
    let last_before = |x: f32| {
        let before = system.lefts.iter().take_while(|(_, l)| *l <= x);
        let on_staff = |l: Link| score.get(l).is_some_and(|o| is_on(score, o, staffn, None));
        before.filter(|(l, _)| on_staff(*l)).last().map(|(l, _)| *l)
    };
    let there = last_before(up.x).unwrap_or(here);
    let position = |l: Link| system.lefts.iter().position(|(o, _)| *o == l);
    let (first, last, x1, x2) = if up.x > down.x {
        // It can't end before it begins.
        let last = if position(there) < position(here) {
            here
        } else {
            there
        };
        (here, last, down.x, up.x)
    } else {
        (there, here, up.x, down.x)
    };
    Some(NewEnding {
        first,
        first_x: ddist(x1) - left,
        last,
        last_x: ddist(x2) - left,
        staffn,
        label: 1,
        closed_left: true,
        closed_right: true,
    })
}

/// The staff that text, a tempo mark or an ending is on, or 0 if it is on the page.
fn text_staff(data: &ObjData) -> i8 {
    let staffn = match data {
        ObjData::Graphic(g) => g.ext_header.staffn,
        ObjData::Tempo(t) => t.ext_header.staffn,
        ObjData::Ending(e) => e.ext_header.staffn,
        _ => 0,
    };
    staffn.max(0)
}

/// Whether two points are in the same system.
pub fn same_system(score: &InterpretedScore, a: PagePoint, b: PagePoint) -> bool {
    let system = |p| system_at(score, p).map(|s| s.link);
    system(a).is_some() && system(a) == system(b)
}

/// Where text, a tempo mark, an ending, a line or an arpeggio sign is, by drawing it.
/// `context` must be up to date with `obj`.
fn text_rect(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    context: &ContextState,
    page: usize,
) -> Option<PageRect> {
    use crate::draw::draw_object::{draw_ending, draw_graphic, draw_tempo};
    if !obj.header.visible {
        return None;
    }
    let mut drawing = CommandRenderer::new();
    match obj.data {
        ObjData::Graphic(_) => draw_graphic(score, obj, context, &mut drawing),
        ObjData::Tempo(_) => draw_tempo(score, obj, context, &mut drawing),
        ObjData::Ending(_) => draw_ending(score, obj, context, &mut drawing),
        _ => return None,
    }
    let space = ln_space(context.get(1)?).max(1.0);
    drawn_box(&drawing, 4.0 * space, page)
}

/// Where a text ends, from the place of an object in its system, in points
pub(super) fn end_of_text(score: &InterpretedScore, text: Link, from: Link) -> Option<f32> {
    let mut context = ContextState::of(score);
    for obj in score.walk() {
        context.update_from_object(obj, score);
        if obj.index == text {
            let left = context.get(1)?.staff_left as i32 + score.sys_rel_xd(from);
            return Some(text_rect(score, obj, &context, 0)?.right - left as f32 / 16.0);
        }
    }
    None
}

/// Around text, music symbols and lines. `size` is that of the music font.
fn drawn_box(drawing: &CommandRenderer, size: f32, page: usize) -> Option<PageRect> {
    let space = size / 4.0;
    let boxes = drawing.commands().iter().filter_map(|c| {
        Some(match c {
            RenderCommand::TextString { x, y, text, font } => {
                let width = crate::render::text_width::text_width(text, font);
                (*x, y - 0.75 * font.size, x + width, y + 0.2 * font.size)
            }
            RenderCommand::MusicChar {
                x,
                y,
                glyph,
                size_percent,
            } => {
                let size = size * size_percent / 100.0;
                let extent = crate::draw::draw_chord_frame::extent(*glyph)
                    .or_else(|| crate::draw::draw_ornament::extent(*glyph));
                let extent = extent.map(|e| e.map(|e| e * size));
                let usual = [0.0, 1.5 * space, 1.5 * space, 0.5 * space];
                let [left, up, right, down] = extent.unwrap_or(usual);
                (x - left, y - up, x + right, y + down)
            }
            RenderCommand::Slur { p0, c1, p3, .. } => (p0.x, p0.y.min(c1.y), p3.x, p0.y.max(c1.y)),
            RenderCommand::Line { x0, y0, x1, y1, .. } => (
                x0.min(*x1) - 1.0,
                y0.min(*y1) - 1.0,
                x0.max(*x1) + 1.0,
                y0.max(*y1) + 1.0,
            ),
            _ => return None,
        })
    });
    let (left, top, right, bottom) =
        boxes.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    Some(PageRect {
        page,
        left,
        top,
        right,
        bottom,
    })
}

/// `FixEmptySelection`: the insertion point for a click on nothing, as the object that is
/// after it and the staff. It is never before the system's first barline.
pub fn insertion_place(score: &InterpretedScore, p: PagePoint) -> Option<(Link, i8)> {
    let system = system_at(score, p)?;
    let staffn = staff_at(&system, score, p.y)?;
    let mut at = system.sym_right(p.x);
    if system.lefts.first().is_some_and(|(l, _)| *l == at) {
        at = score.get(at)?.header.right;
    }
    Some((find_insert_pt(score, at), staffn))
}

/// `MEAdjustCaret`: where to show the insertion point before an object. It goes from half
/// a staff above the staff to half a staff below it.
pub fn caret_rect(score: &InterpretedScore, before: Link, staffn: i8) -> Option<PageRect> {
    /// `CARET_WIDTH`.
    const WIDTH: f32 = 1.0;
    let rect = |ctx: &Context, page: Option<usize>, x: f32| {
        let (top, height) = (pt(ctx.staff_top), pt(ctx.staff_height));
        PageRect {
            page: page.unwrap_or(0),
            left: x,
            top: top - 0.5 * height,
            right: x + WIDTH,
            bottom: top + 1.5 * height,
        }
    };
    let mut context = ContextState::of(score);
    let mut page = None;
    // Left edge of the last object, and whether the insertion point is behind us
    let mut last = 0.0;
    let mut passed = false;
    for obj in score.walk() {
        passed |= obj.index == before;
        if passed && is_system_end(&obj.data) {
            // OG puts it a fixed distance after the last object.
            let ctx = context.get(staffn)?;
            return Some(rect(ctx, page, last + 2.0 * ln_space(ctx)));
        }
        context.update_from_object(obj, score);
        if matches!(obj.data, ObjData::Page(_)) {
            page = Some(page.map_or(0, |n: usize| n + 1));
        }
        if let Some(left) = object_left(score, &context, obj) {
            if passed {
                let ctx = context.get(staffn)?;
                return Some(rect(ctx, page, left - ln_space(ctx)));
            }
            last = left;
        }
    }
    None
}
