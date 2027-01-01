//! Dragging symbols, and the handles that shape some of them (OG CFilesEditor/Dragging.cp,
//! DragSet.cp, DragAccModNR.cp, DragDynamic.cp, HairpinEdit.cp, DrawingEdit.cp, DragBeam.cp and
//! CFilesBoth/Slurs.cp).
//!
//! Notes go up and down with `EditOp::SetNotePitch`, not here.

use super::clipboard::notes_mut;
use super::place::{notes_of, system_at, PagePoint, PageRect};
use super::select::{self, Selected};
use super::{signs, spans, EditError, MarkRef, NoteRef, SignRef};
use crate::basic_types::{DPoint, Ddist, Link, NILINK};
use crate::context::{get_context_at, ContextState};
use crate::defs::FIRSTHAIRPIN_DYNAM;
use crate::edit::cross_system::crosses_system;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ClefType, Context, GraphicType};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::render::{CommandRenderer, RenderCommand};
use crate::respace::respace_measures;
use crate::time_stamps::measure_of;

/// How far the mouse must move before it is a drag, in points
pub const SLOP: f32 = 2.0;
/// `SAMEPT_SLOP` and `SLURDPOINT_SLOP`: how close to a handle is on it
const HANDLE_SLOP: f32 = 3.0;
/// Grace notes, next to others
const GRACE_SIZE: f32 = 0.7;
/// How far above or below its system something can go: `SYSHT_SLOP`
const OUTSIDE: f32 = 8.0;

/// Something that can be dragged: what can be selected, and more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thing {
    Item(Selected),
    Accidental(NoteRef),
    Tuplet(Link),
    Ottava(Link),
    Beam(Link),
}

/// Part of something that can be dragged by itself
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    Whole,
    /// Its left end, or the start of a slur
    First,
    /// The control points of a slur
    C0,
    C1,
    Last,
}

/// Which way something goes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Both,
    Across,
    Down,
}

impl Thing {
    pub fn link(&self) -> Link {
        match *self {
            Thing::Item(s) => s.link(),
            Thing::Accidental(n) => n.sync,
            Thing::Tuplet(l) | Thing::Ottava(l) | Thing::Beam(l) => l,
        }
    }
}

fn is_hairpin(score: &InterpretedScore, link: Link) -> bool {
    matches!(score.get(link).map(|o| &o.data),
        Some(ObjData::Dynamic(d)) if d.dynamic_type >= FIRSTHAIRPIN_DYNAM as i8)
}

fn is_line(score: &InterpretedScore, link: Link) -> bool {
    matches!(score.get(link).map(|o| &o.data),
        Some(ObjData::Graphic(g)) if g.graphic_type == GraphicType::GrDraw as i8)
}

fn space_of(ctx: &Context) -> f32 {
    ctx.staff_height as f32 / 16.0 / (ctx.staff_lines as f32 - 1.0).max(1.0)
}

/// Around everything that is drawn for a tuplet or octave sign
fn drawn_rect(score: &InterpretedScore, obj: &InterpretedObject, page: usize) -> Option<PageRect> {
    let context = ContextState::at(score, obj.index);
    let mut drawing = CommandRenderer::new();
    match obj.data {
        ObjData::Tuplet(_) => {
            crate::draw::draw_tuplet::draw_tuplet(score, obj, &context, &mut drawing)
        }
        ObjData::Ottava(_) => {
            crate::draw::draw_object::draw_ottava(score, obj, &context, &mut drawing)
        }
        _ => return None,
    }
    let space = space_of(context.get(1)?).max(1.0);
    let boxes = drawing.commands().iter().filter_map(|c| match c {
        RenderCommand::MusicChar { x, y, .. } => {
            Some((*x, y - 1.2 * space, x + 1.2 * space, y + 0.2 * space))
        }
        RenderCommand::TextString { x, y, text, font } => {
            let width = crate::render::text_width::text_width(text, font);
            Some((*x, y - 0.75 * font.size, x + width, y + 0.2 * font.size))
        }
        RenderCommand::Line { x0, y0, x1, y1, .. } => {
            Some((x0.min(*x1), y0.min(*y1), x0.max(*x1), y0.max(*y1)))
        }
        _ => None,
    });
    let all = boxes.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    Some(PageRect {
        page,
        left: all.0 - 1.0,
        top: all.1 - 1.0,
        right: all.2 + 1.0,
        bottom: all.3 + 1.0,
    })
}

/// The ends of a beam: of its first and last notes' stems
fn beam_ends(score: &InterpretedScore, beam: Link) -> Option<[(f32, f32); 2]> {
    let ObjData::BeamSet(b) = &score.get(beam)?.data else {
        return None;
    };
    let syncs = beamed(score, beam);
    let ctx = get_context_at(score, *syncs.first()?, b.ext_header.staffn);
    let size = if b.grace != 0 { GRACE_SIZE } else { 1.0 };
    let width = 1.125 * space_of(&ctx) * size;
    let end = |sync: Link| {
        let mut own = notes_of(score, sync).iter().filter(|n| n.voice == b.voice);
        let n = own.clone().find(|n| n.ystem != n.yd).or(own.next())?;
        let x = (ctx.staff_left as i32 + score.sys_rel_xd(sync) + n.xd as i32) as f32 / 16.0;
        let right = if n.ystem < n.yd { width } else { 0.0 };
        Some((x + right, n.ystem))
    };
    let (first, last) = (end(*syncs.first()?)?, end(*syncs.last()?)?);
    let (y0, y1) = match b.grace {
        0 => spans::beam_line(score, beam)?,
        _ => (first.1, last.1),
    };
    let y = |y: Ddist| (ctx.staff_top + y) as f32 / 16.0;
    Some([(first.0, y(y0)), (last.0, y(y1))])
}

fn beamed(score: &InterpretedScore, beam: Link) -> Vec<Link> {
    let key = score.get(beam).map_or(NILINK, |o| o.header.first_sub_obj);
    let subs = score.notebeams.get(&key).into_iter().flatten();
    subs.map(|b| b.bp_sync).collect()
}

/// Whether `p` is on a line, or `slop` above or below it: `PtInBeam`
fn on_line(p: PagePoint, [a, b]: [(f32, f32); 2], slop: f32) -> bool {
    if p.x < a.0.min(b.0) || p.x > a.0.max(b.0) || a.0 == b.0 {
        return false;
    }
    let y = a.1 + (b.1 - a.1) * (p.x - a.0) / (b.0 - a.0);
    (p.y - y).abs() <= slop
}

/// What there is at a point to be dragged or opened.
pub fn thing_at(score: &InterpretedScore, items: &[select::Item], p: PagePoint) -> Option<Thing> {
    let found = select::at_point(items, p);
    // There can be anything under a slur.
    let slur = found.filter(|f| matches!(f, Selected::Mark(MarkRef::Slur(..))));
    let space = found.filter(|f| matches!(f, Selected::Mark(MarkRef::Space(_))));
    if let Some(found) = found.filter(|_| slur.is_none() && space.is_none()) {
        return Some(Thing::Item(found));
    }
    let heads = items.iter().filter_map(|i| match i.what {
        Selected::Note(n) => Some((n, i.rect)),
        _ => None,
    });
    for (at, rect) in heads {
        let Some(n) = notes_of(score, at.sync).get(at.index) else {
            continue;
        };
        if n.accident == 0 || n.rest {
            continue;
        }
        let ctx = get_context_at(score, at.sync, n.header.staffn);
        let offset = crate::utility::acc_x_offset(
            n.xmove_acc as i16,
            ctx.staff_height,
            ctx.staff_lines as i16,
        );
        let space = space_of(&ctx);
        let left = rect.left - offset as f32 / 16.0;
        let middle = (ctx.staff_top + n.yd) as f32 / 16.0;
        let across = left - 1.0..=(left + space).min(rect.left);
        if across.contains(&p.x) && (p.y - middle).abs() <= 1.4 * space {
            return Some(Thing::Accidental(at));
        }
    }
    let system = system_at(score, p)?;
    let mut inside = score.walk().skip_while(|o| o.index != system.link);
    inside.next();
    for obj in inside.take_while(|o| o.index != system.end) {
        match &obj.data {
            ObjData::Tuplet(_) | ObjData::Ottava(_) if obj.header.visible => {
                if drawn_rect(score, obj, p.page).is_some_and(|r| r.contains(p)) {
                    return Some(match obj.data {
                        ObjData::Tuplet(_) => Thing::Tuplet(obj.index),
                        _ => Thing::Ottava(obj.index),
                    });
                }
            }
            ObjData::BeamSet(_)
                if beam_ends(score, obj.index).is_some_and(|ends| on_line(p, ends, SLOP + 1.0)) =>
            {
                return Some(Thing::Beam(obj.index));
            }
            _ => {}
        }
    }
    slur.map(Thing::Item)
}

/// Around a tuplet, an octave sign or a beam, to show it as selected
pub fn span_rect(score: &InterpretedScore, link: Link) -> Option<PageRect> {
    let page = super::place::page_of(score, link);
    let obj = score.get(link)?;
    if !matches!(obj.data, ObjData::BeamSet(_)) {
        return drawn_rect(score, obj, page);
    }
    let [a, b] = beam_ends(score, link)?;
    Some(PageRect {
        page,
        left: a.0.min(b.0),
        top: a.1.min(b.1) - SLOP,
        right: a.0.max(b.0),
        bottom: a.1.max(b.1) + SLOP,
    })
}

/// `CheckTUPLET`, `CheckOTTAVA` and `CheckBEAMSET`
pub fn span_at(score: &InterpretedScore, items: &[select::Item], p: PagePoint) -> Option<Selected> {
    match thing_at(score, items, p)? {
        Thing::Tuplet(l) | Thing::Ottava(l) | Thing::Beam(l) => {
            Some(Selected::Mark(MarkRef::Span(l)))
        }
        _ => None,
    }
}

/// Something selected, as something to drag
pub fn thing_of(score: &InterpretedScore, what: Selected) -> Thing {
    let Selected::Mark(MarkRef::Span(link)) = what else {
        return Thing::Item(what);
    };
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::Tuplet(_)) => Thing::Tuplet(link),
        Some(ObjData::Ottava(_)) => Thing::Ottava(link),
        _ => Thing::Beam(link),
    }
}

/// The handles of something that is being shaped, and where they are.
pub fn handles(score: &InterpretedScore, thing: Thing) -> Vec<(Grip, PagePoint)> {
    let link = thing.link();
    let page = super::place::page_of(score, link);
    let at = |x: f32, y: f32| PagePoint { page, x, y };
    match thing {
        Thing::Item(Selected::Mark(MarkRef::Slur(_, index))) => {
            let Some(obj) = score.get(link) else {
                return Vec::new();
            };
            let context = ContextState::at(score, link);
            let curves = crate::draw::draw_object::slur_curves(score, obj, &context);
            let Some((_, points, _)) = curves.into_iter().find(|c| c.0 == index) else {
                return Vec::new();
            };
            let grips = [Grip::First, Grip::C0, Grip::C1, Grip::Last];
            let points = points.iter().map(|p| at(p.x, p.y));
            grips.into_iter().zip(points).collect()
        }
        Thing::Beam(_) => {
            let Some([a, b]) = beam_ends(score, link) else {
                return Vec::new();
            };
            vec![(Grip::First, at(a.0, a.1)), (Grip::Last, at(b.0, b.1))]
        }
        Thing::Item(Selected::Mark(MarkRef::Dynamic(_))) if is_hairpin(score, link) => {
            let ends = || {
                let obj = score.get(link)?;
                let ObjData::Dynamic(d) = &obj.data else {
                    return None;
                };
                let s = score.dynamics.get(&obj.header.first_sub_obj)?.first()?;
                let ctx = get_context_at(score, link, s.header.staffn);
                let place = |sync: Link, xd: i32, yd: Ddist| {
                    let x = ctx.staff_left as i32 + score.sys_rel_xd(sync) + xd;
                    at(x as f32 / 16.0, (ctx.measure_top + yd) as f32 / 16.0)
                };
                let first = place(d.first_sync_l, (obj.header.xd + s.xd) as i32, s.yd);
                let last = place(d.last_sync_l, s.endxd as i32, s.endyd);
                Some(vec![(Grip::First, first), (Grip::Last, last)])
            };
            ends().unwrap_or_default()
        }
        Thing::Item(Selected::Mark(MarkRef::Text(_))) if is_line(score, link) => {
            // Where it is drawn
            let Some(obj) = score.get(link) else {
                return Vec::new();
            };
            // One that goes on in the next system follows its notes only.
            if matches!(&obj.data, ObjData::Graphic(g)
                if crosses_system(score, g.first_obj, g.last_obj))
            {
                return Vec::new();
            }
            let context = ContextState::at(score, link);
            let mut drawing = CommandRenderer::new();
            crate::draw::draw_object::draw_graphic(score, obj, &context, &mut drawing);
            // It can be drawn in parts: dashes, or a wave.
            let parts = drawing.commands().iter().filter_map(|c| match c {
                RenderCommand::Line { x0, y0, x1, y1, .. } => Some([(*x0, *y0), (*x1, *y1)]),
                _ => None,
            });
            let parts: Vec<_> = parts.collect();
            let ends = parts.first().zip(parts.last());
            ends.map_or(Vec::new(), |([a, _], [_, b])| {
                vec![(Grip::First, at(a.0, a.1)), (Grip::Last, at(b.0, b.1))]
            })
        }
        _ => Vec::new(),
    }
}

/// Which part of something being shaped is at a point, if any
pub fn grip_at(
    score: &InterpretedScore,
    items: &[select::Item],
    thing: Thing,
    p: PagePoint,
) -> Option<Grip> {
    let near = |at: &PagePoint| {
        at.page == p.page && (at.x - p.x).abs() <= HANDLE_SLOP && (at.y - p.y).abs() <= HANDLE_SLOP
    };
    let handle = handles(score, thing).into_iter().find(|h| near(&h.1));
    if let Some((grip, _)) = handle {
        return Some(grip);
    }
    let whole = match thing {
        Thing::Item(what) => {
            let own = items.iter().filter(|i| i.what == what);
            own.map(|i| i.rect).any(|r| r.contains(p))
        }
        Thing::Beam(l) => beam_ends(score, l).is_some_and(|e| on_line(p, e, HANDLE_SLOP)),
        _ => false,
    };
    whole.then_some(Grip::Whole)
}

/// Which way something goes, once the mouse has moved this far. `None` for a note that goes up
/// or down: that is a change of pitch.
pub fn axis(
    score: &InterpretedScore,
    thing: Thing,
    grip: Grip,
    (dx, dy): (f32, f32),
    shift: bool,
) -> Option<Axis> {
    // 45 degrees is up or down.
    let main = match dx.abs() > dy.abs() {
        true => Axis::Across,
        false => Axis::Down,
    };
    Some(match thing {
        Thing::Item(Selected::Note(at)) => {
            let note = notes_of(score, at.sync).get(at.index)?;
            if main == Axis::Down && !note.rest {
                return None;
            }
            main
        }
        Thing::Item(Selected::Sign(s)) => match c_clef(score, s) {
            Some(_) => main,
            None => Axis::Across,
        },
        Thing::Accidental(_) => Axis::Across,
        Thing::Beam(_) => Axis::Down,
        // The end of a hairpin, with the Shift key, only goes sideways.
        Thing::Item(Selected::Mark(MarkRef::Dynamic(_))) if grip != Grip::Whole && shift => {
            Axis::Across
        }
        _ if shift => main,
        _ => Axis::Both,
    })
}

/// The kind of a clef that can be dragged to another line, if it is one
fn c_clef(score: &InterpretedScore, sign: SignRef) -> Option<i8> {
    let obj = score.get(sign.link)?;
    if !matches!(obj.data, ObjData::Clef(_)) {
        return None;
    }
    let subs = score.clefs.get(&obj.header.first_sub_obj)?;
    let sub = subs.iter().find(|c| c.header.staffn == sign.staves.0)?;
    let kind = sub.header.sub_type;
    let c = [
        ClefType::SopranoClef,
        ClefType::MzSopranoClef,
        ClefType::AltoClef,
        ClefType::TenorClef,
        ClefType::BaritoneClef,
    ];
    c.iter().any(|c| *c as i8 == kind).then_some(kind)
}

/// `GetHDragLims`: how far an object can go to the left and right, in DDISTs, before it is at
/// the one next to it. Those attached to others don't count.
fn limits(score: &InterpretedScore, link: Link, sub_xd: Ddist) -> (i32, i32) {
    const POINT: i32 = 16;
    let is_placed = |l: Link| {
        matches!(
            score.get(l).map(|o| &o.data),
            Some(
                ObjData::Sync(_)
                    | ObjData::GrSync(_)
                    | ObjData::Clef(_)
                    | ObjData::KeySig(_)
                    | ObjData::TimeSig(_)
                    | ObjData::Measure(_)
                    | ObjData::PsMeas(_)
                    | ObjData::RptEnd(_)
                    | ObjData::Spacer(_)
            )
        )
    };
    let is_measure = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Measure(_)));
    let here = score.sys_rel_xd(link) + sub_xd as i32;
    let mut left = signs::left_of(score, link);
    let system = |l: Link| {
        score.get(l).is_none_or(|o| {
            super::place::is_system_end(&o.data) || matches!(o.data, ObjData::System(_))
        })
    };
    while !system(left) && !is_placed(left) {
        left = signs::left_of(score, left);
    }
    let mut right = signs::right_of(score, link);
    while !system(right) && !is_placed(right) {
        right = signs::right_of(score, right);
    }
    let start = match system(left) {
        true => 0,
        false => score.sys_rel_xd(left),
    };
    let to_left = here - start - if is_measure(left) { 0 } else { POINT };
    let to_right = match system(right) {
        true => i16::MAX as i32,
        false => score.sys_rel_xd(right) - here - POINT,
    };
    (to_left.max(0), to_right.max(0))
}

/// Keep a drag inside what holds the thing: its system, or its page.
fn pinned(score: &InterpretedScore, thing: Thing, from: PagePoint, to: PagePoint) -> (f32, f32) {
    let on_page = match score.get(thing.link()).map(|o| &o.data) {
        Some(ObjData::Graphic(g)) => {
            matches!(
                score.get(g.first_obj).map(|o| &o.data),
                Some(ObjData::Page(_))
            )
        }
        _ => false,
    };
    let (left, top, right, bottom) =
        match score.get(system_of(score, thing.link())).map(|o| &o.data) {
            Some(ObjData::System(s)) if !on_page => {
                let r = &s.system_rect;
                let pt = |d: Ddist| d as f32 / 16.0;
                (
                    pt(r.left),
                    pt(r.top) - OUTSIDE,
                    pt(r.right),
                    pt(r.bottom) + OUTSIDE,
                )
            }
            _ => (0.0, 0.0, score.page_width_pt, score.page_height_pt),
        };
    // It may have been outside before.
    let x = to.x.clamp(left.min(from.x), right.max(from.x));
    let y = to.y.clamp(top.min(from.y), bottom.max(from.y));
    (x - from.x, y - from.y)
}

fn system_of(score: &InterpretedScore, link: Link) -> Link {
    let mut cur = link;
    while let Some(obj) = score.get(cur) {
        if matches!(obj.data, ObjData::System(_)) {
            return cur;
        }
        cur = obj.header.left;
    }
    NILINK
}

/// Move something, or a part of it, from one place to another. `symmetric`, with the Option
/// key, does the same to the other end of a slur.
pub fn drag(
    score: &mut InterpretedScore,
    thing: Thing,
    grip: Grip,
    axis: Axis,
    (from, to): (PagePoint, PagePoint),
    symmetric: bool,
) -> Result<(), EditError> {
    let (mut x, mut y) = pinned(score, thing, from, to);
    match axis {
        Axis::Across => y = 0.0,
        Axis::Down => x = 0.0,
        Axis::Both => {}
    }
    let ddist = |d: f32| (d * 16.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as Ddist;
    let (dx, dy) = (ddist(x), ddist(y));
    let link = thing.link();
    match thing {
        Thing::Item(Selected::Note(at)) if axis == Axis::Down => move_rest(score, at, dy),
        Thing::Item(Selected::Note(at)) => move_note(score, at, dx),
        Thing::Item(Selected::Sign(s)) if axis == Axis::Down => move_clef(score, s, dy)?,
        Thing::Item(Selected::Sign(s)) => move_sign(score, s, dx),
        Thing::Item(Selected::Mark(MarkRef::Modifier(at, which))) => {
            move_modifier(score, at, which, (dx, dy))
        }
        Thing::Item(Selected::Mark(MarkRef::Slur(_, index))) => {
            move_slur(score, link, index, grip, (dx, dy), symmetric)
        }
        Thing::Item(Selected::Mark(MarkRef::Dynamic(_))) => {
            move_dynamic(score, link, grip, (dx, dy))
        }
        Thing::Item(Selected::Mark(MarkRef::Text(_))) => move_text(score, link, grip, (dx, dy)),
        // They can't be dragged.
        Thing::Item(Selected::Mark(MarkRef::Space(_) | MarkRef::Span(_))) => {}
        Thing::Accidental(at) => move_accidental(score, at, dx),
        Thing::Tuplet(_) | Thing::Ottava(_) => move_span(score, link, (dx, dy)),
        Thing::Beam(_) => move_beam(score, link, grip, dy),
    }
    if let Some(o) = score.get_mut(link) {
        o.header.tweaked = true;
    }
    Ok(())
}

/// `Nudge`: move something a little. Notes and rests go only sideways, and only those of a
/// chord that are selected. Returns whether it is something that can be.
pub fn nudge(
    score: &mut InterpretedScore,
    things: &[Thing],
    (dx, dy): (Ddist, Ddist),
) -> Result<bool, EditError> {
    let Some(&first) = things.first() else {
        return Ok(false);
    };
    for &thing in things {
        match thing {
            Thing::Item(Selected::Note(at)) if dy == 0 => {
                let note = notes_mut(score, at.sync).and_then(|v| v.get_mut(at.index));
                if let Some(n) = note {
                    add(&mut n.xd, dx);
                }
            }
            Thing::Item(Selected::Mark(MarkRef::Slur(link, index))) => {
                move_slur(score, link, index, Grip::Whole, (dx, dy), false)
            }
            Thing::Item(Selected::Mark(MarkRef::Dynamic(link))) => {
                move_dynamic(score, link, Grip::Whole, (dx, dy))
            }
            Thing::Item(Selected::Mark(MarkRef::Text(link))) => {
                let kind = score.get(link).map(|o| &o.data);
                if !matches!(kind, Some(ObjData::Graphic(_) | ObjData::Tempo(_))) {
                    return Ok(false);
                }
                // The other end of a line is from this one.
                move_text(score, link, Grip::First, (dx, dy));
            }
            Thing::Tuplet(_) | Thing::Ottava(_) => move_span(score, thing.link(), (dx, dy)),
            _ => return Ok(false),
        }
    }
    if let Some(o) = score.get_mut(first.link()) {
        o.header.tweaked = true;
    }
    Ok(true)
}

/// A tuplet's bracket and numbers, or an octave sign
fn move_span(score: &mut InterpretedScore, link: Link, (dx, dy): (Ddist, Ddist)) {
    let ends = match score.get_mut(link).map(|o| &mut o.data) {
        Some(ObjData::Tuplet(t)) => [
            &mut t.xd_first,
            &mut t.xd_last,
            &mut t.yd_first,
            &mut t.yd_last,
        ],
        Some(ObjData::Ottava(o)) => [
            &mut o.xd_first,
            &mut o.xd_last,
            &mut o.yd_first,
            &mut o.yd_last,
        ],
        _ => return,
    };
    let by = [dx, dx, dy, dy];
    ends.into_iter().zip(by).for_each(|(d, by)| add(d, by));
}

fn add(to: &mut Ddist, by: Ddist) {
    *to = to.saturating_add(by);
}

/// `MoveNoteHoriz`: a note or rest, with its chord. The sync goes along with whichever of its
/// notes is closest to where it was.
fn move_note(score: &mut InterpretedScore, at: NoteRef, dx: Ddist) {
    let Some(n) = notes_of(score, at.sync).get(at.index) else {
        return;
    };
    let (voice, in_chord, beamed) = (n.voice, n.in_chord, n.beamed);
    let (left, right) = limits(score, at.sync, n.xd);
    let dx = (dx as i32).clamp(-left, right) as Ddist;
    let Some(notes) = notes_mut(score, at.sync) else {
        return;
    };
    for (i, n) in notes.iter_mut().enumerate() {
        if i == at.index || in_chord && n.in_chord && n.voice == voice {
            add(&mut n.xd, dx);
        }
    }
    let nearest = notes.iter().map(|n| n.xd).min_by_key(|xd| xd.abs());
    let nearest = nearest.unwrap_or(0);
    notes.iter_mut().for_each(|n| n.xd -= nearest);
    if let Some(o) = score.get_mut(at.sync) {
        add(&mut o.header.xd, nearest);
    }
    if !beamed {
        return;
    }
    // Notes of a slanted beam: their stems have to reach it. `SDFixStemLengths`
    let beam = score.walk().find(|o| match &o.data {
        ObjData::BeamSet(b) => b.voice == voice && beamed_at(score, o, at.sync),
        _ => false,
    });
    if let Some(beam) = beam.map(|o| o.index) {
        move_beam(score, beam, Grip::Whole, 0);
    }
}

fn beamed_at(score: &InterpretedScore, beam: &InterpretedObject, sync: Link) -> bool {
    let subs = score.notebeams.get(&beam.header.first_sub_obj);
    subs.is_some_and(|b| b.iter().any(|b| b.bp_sync == sync))
}

/// `FixStemLengths`: move one end of a beam up or down, or all of it, and its stems with it.
pub(super) fn move_beam(score: &mut InterpretedScore, beam: Link, grip: Grip, dy: Ddist) {
    let voice = match score.get(beam).map(|o| &o.data) {
        Some(ObjData::BeamSet(b)) if b.grace != 0 => b.voice,
        _ => {
            if let Some((first, last)) = spans::beam_line(score, beam) {
                let first = first + if grip == Grip::Last { 0 } else { dy };
                let last = last + if grip == Grip::First { 0 } else { dy };
                spans::lay_stems(score, beam, first, last, false);
            }
            return;
        }
    };
    // Those of grace notes
    let syncs = beamed(score, beam);
    let main = |score: &InterpretedScore, sync: Link| {
        let notes = notes_of(score, sync).iter().enumerate();
        let mut own = notes.filter(|(_, n)| n.voice == voice);
        let first = own.clone().next().map(|(i, _)| i);
        own.find(|(_, n)| n.ystem != n.yd).map(|(i, _)| i).or(first)
    };
    let place = |score: &InterpretedScore, sync: Link| {
        let n = notes_of(score, sync).get(main(score, sync)?)?;
        Some((score.sys_rel_xd(sync) + n.xd as i32, n.ystem as i32))
    };
    let ends = syncs.first().zip(syncs.last());
    let Some((a, b)) = ends.and_then(|(&a, &b)| Some((place(score, a)?, place(score, b)?))) else {
        return;
    };
    let dy = dy as i32;
    let first = a.1 + if grip == Grip::Last { 0 } else { dy };
    let last = b.1 + if grip == Grip::First { 0 } else { dy };
    let length = (b.0 - a.0).max(1) as f64;
    for sync in syncs {
        let (Some(index), Some((x, _))) = (main(score, sync), place(score, sync)) else {
            continue;
        };
        let along = (x - a.0) as f64 / length;
        let y = first as f64 + (last - first) as f64 * along;
        if let Some(n) = notes_mut(score, sync).and_then(|v| v.get_mut(index)) {
            n.ystem = y.round() as Ddist;
        }
    }
}

/// `QuantizeBeamEndYStems`: put the ends of a beam on, below, above or between staff lines, in
/// quarters of a space, once it has been let go.
pub fn settle_beam(score: &mut InterpretedScore, beam: Link) {
    let Some(ObjData::BeamSet(b)) = score.get(beam).map(|o| &o.data) else {
        return;
    };
    let (voice, staffn, grace) = (b.voice, b.ext_header.staffn, b.grace != 0);
    let syncs = beamed(score, beam);
    let (Some(&first), Some(&last)) = (syncs.first(), syncs.last()) else {
        return;
    };
    let ctx = get_context_at(score, first, staffn);
    let quarter = (space_of(&ctx) * 4.0).max(1.0);
    let line = match grace {
        true => {
            let stem = |sync: Link| {
                let mut own = notes_of(score, sync).iter().filter(|n| n.voice == voice);
                own.find(|n| n.ystem != n.yd).map(|n| n.ystem)
            };
            stem(first).zip(stem(last))
        }
        false => spans::beam_line(score, beam),
    };
    let Some((first, last)) = line else { return };
    let to_quarter = |y: Ddist| ((y as f32 / quarter).round() * quarter).round() as Ddist - y;
    let (up, down) = (to_quarter(first), to_quarter(last));
    move_beam(score, beam, Grip::First, up);
    move_beam(score, beam, Grip::Last, down);
}

/// The part of `SetNoteFields` for rests: by whole lines
fn move_rest(score: &mut InterpretedScore, at: NoteRef, dy: Ddist) {
    let Some(n) = notes_of(score, at.sync).get(at.index) else {
        return;
    };
    let ctx = get_context_at(score, at.sync, n.header.staffn);
    let lines = (dy as f32 / 16.0 / space_of(&ctx)).round() as i16;
    let by = (lines as f32 * space_of(&ctx) * 16.0).round() as Ddist;
    if let Some(n) = notes_mut(score, at.sync).and_then(|v| v.get_mut(at.index)) {
        add(&mut n.yd, by);
        add(&mut n.ystem, by);
    }
}

/// `SetClefFields` for a C clef that goes up or down: `SDGetClosestClef`
fn move_clef(score: &mut InterpretedScore, sign: SignRef, dy: Ddist) -> Result<(), EditError> {
    let staffn = sign.staves.0;
    let Some(old) = c_clef(score, sign) else {
        return Ok(());
    };
    let ctx = get_context_at(score, sign.link, staffn);
    let down = (dy as f32 / 16.0 / space_of(&ctx) * 2.0).round() as i16;
    let new = match clef_middle_c_half_ln(old as u8) + down {
        7.. => ClefType::SopranoClef,
        5.. => ClefType::MzSopranoClef,
        3.. => ClefType::AltoClef,
        1.. => ClefType::TenorClef,
        _ => ClefType::BaritoneClef,
    };
    signs::change_clef(score, sign.link, staffn, new as i8)
}

/// A clef or signature on one staff, a barline with all that follows it, or another bar
fn move_sign(score: &mut InterpretedScore, sign: SignRef, dx: Ddist) {
    let link = sign.link;
    let Some(obj) = score.get(link) else { return };
    let key = obj.header.first_sub_obj;
    let staffn = sign.staves.0;
    // `MoveClefHoriz` and the like: the object goes along with whichever is closest to where
    // it was.
    macro_rules! shift {
        ($map:ident) => {{
            let subs = score.$map.get(&key).into_iter().flatten();
            let own = subs.clone().find(|s| s.header.staffn == staffn);
            let (left, right) = limits(score, link, own.map_or(0, |s| s.xd));
            let dx = (dx as i32).clamp(-left, right) as Ddist;
            let mut nearest = 0;
            if let Some(subs) = score.$map.get_mut(&key) {
                let own = subs.iter_mut().filter(|s| s.header.staffn == staffn);
                own.for_each(|s| add(&mut s.xd, dx));
                let all = subs.iter().map(|s| s.xd).min_by_key(|xd| xd.abs());
                nearest = all.unwrap_or(0);
                subs.iter_mut().for_each(|s| s.xd -= nearest);
            }
            if let Some(o) = score.get_mut(link) {
                add(&mut o.header.xd, nearest);
            }
        }};
    }
    match obj.data {
        ObjData::Clef(_) => shift!(clefs),
        ObjData::KeySig(_) => shift!(keysigs),
        ObjData::TimeSig(_) => shift!(timesigs),
        ObjData::Measure(_) => move_barline(score, link, dx),
        _ => {
            if let Some(o) = score.get_mut(link) {
                add(&mut o.header.xd, dx);
            }
        }
    }
}

/// `SetMeasureFields`: a barline. The measure before it is spaced wider or tighter, and those
/// after it in the system move along.
fn move_barline(score: &mut InterpretedScore, link: Link, dx: Ddist) {
    let Some(before) = measure_of(score, signs::left_of(score, link)) else {
        return;
    };
    let old = score.sys_rel_xd(link) - score.sys_rel_xd(before);
    let new = old + dx as i32;
    if old <= 0 || new <= 0 {
        return;
    }
    let Some(ObjData::Measure(m)) = score.get_mut(before).map(|o| &mut o.data) else {
        return;
    };
    let percent = if m.space_percent > 0 {
        m.space_percent
    } else {
        100
    };
    // `MINSPACE` and `MAXSPACE`
    m.space_percent = (percent as i32 * new / old).clamp(10, 500) as i16;
    respace_measures(score, before, before);
}

/// `DragModNR`
fn move_modifier(
    score: &mut InterpretedScore,
    at: NoteRef,
    which: usize,
    (dx, dy): (Ddist, Ddist),
) {
    let Some(n) = notes_of(score, at.sync).get(at.index) else {
        return;
    };
    let ctx = get_context_at(score, at.sync, n.header.staffn);
    // STDIST: eighths of a space
    // On tablature they are as large as on other staves, though its lines are farther apart.
    let on_tab = crate::tablature::is_tab(score, n.header.staffn);
    let state = on_tab.then(|| crate::context::ContextState::at(score, at.sync));
    let space = state.map_or(space_of(&ctx), |s| {
        crate::draw::draw_tab::music_size(&s) / 4.0
    });
    let eighths = |d: Ddist| (d as f32 / 16.0 / space.max(1.0) * 8.0).round() as i32;
    let (x, y) = (eighths(dx), eighths(dy));
    let key = n.first_mod;
    let mods = score.modnrs.get_mut(&key);
    if let Some(m) = mods.and_then(|m| m.get_mut(which)) {
        m.xstd = (m.xstd as i32 + x).clamp(0, 31) as u8;
        // Those beside notes are always as high as the note.
        if !crate::ornaments::is_beside_note(m.mod_code) {
            m.ystdpit = (m.ystdpit as i32 + y).clamp(-128, 127) as _;
        }
    }
}

/// `DragAccidental`: it has 32 places.
fn move_accidental(score: &mut InterpretedScore, at: NoteRef, dx: Ddist) {
    let Some(n) = notes_of(score, at.sync).get(at.index) else {
        return;
    };
    let ctx = get_context_at(score, at.sync, n.header.staffn);
    let width = 9.0 / 8.0 * space_of(&ctx) * 16.0;
    let by = (-dx as f32 / (width / 4.0)).round() as i32;
    if let Some(n) = notes_mut(score, at.sync).and_then(|v| v.get_mut(at.index)) {
        n.xmove_acc = (n.xmove_acc as i32 + by).clamp(0, 31) as u8;
    }
}

/// `Slursor` and `SetSlurFields`
fn move_slur(
    score: &mut InterpretedScore,
    link: Link,
    index: usize,
    grip: Grip,
    (dx, dy): (Ddist, Ddist),
    symmetric: bool,
) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    let Some(s) = score.slurs.get_mut(&key).and_then(|v| v.get_mut(index)) else {
        return;
    };
    let by = |p: &mut DPoint, dx: Ddist, dy: Ddist| {
        add(&mut p.h, dx);
        add(&mut p.v, dy);
    };
    // The control points are from the ends, so they go along with them.
    match grip {
        Grip::Whole => {
            by(&mut s.seg.knot, dx, dy);
            by(&mut s.end_knot, dx, dy);
        }
        Grip::First | Grip::Last => {
            let (this, other) = match grip {
                Grip::First => (&mut s.seg.knot, &mut s.end_knot),
                _ => (&mut s.end_knot, &mut s.seg.knot),
            };
            by(this, dx, dy);
            if symmetric {
                by(other, -dx, dy);
            }
        }
        Grip::C0 | Grip::C1 => {
            let (this, other) = match grip {
                Grip::C0 => (&mut s.seg.c0, &mut s.seg.c1),
                _ => (&mut s.seg.c1, &mut s.seg.c0),
            };
            by(this, dx, dy);
            if symmetric {
                *other = DPoint {
                    h: -this.h,
                    v: this.v,
                };
            }
        }
    }
}

/// `DragDynamic`, `DragHairpin` and `EditHairpin`
fn move_dynamic(score: &mut InterpretedScore, link: Link, grip: Grip, (dx, dy): (Ddist, Ddist)) {
    let hairpin = is_hairpin(score, link);
    let Some(obj) = score.get_mut(link) else {
        return;
    };
    if grip != Grip::Last {
        add(&mut obj.header.xd, dx);
    }
    let key = obj.header.first_sub_obj;
    for s in score.dynamics.get_mut(&key).into_iter().flatten() {
        if grip != Grip::Last {
            add(&mut s.yd, dy);
        }
        if hairpin && grip != Grip::First {
            add(&mut s.endxd, dx);
            add(&mut s.endyd, dy);
        }
    }
}

/// `SetGraphicFields`, `SetTempoFields`, `SetEndingFields` and `EditDrawObj`
fn move_text(score: &mut InterpretedScore, link: Link, grip: Grip, (dx, dy): (Ddist, Ddist)) {
    let Some(obj) = score.get_mut(link) else {
        return;
    };
    if grip != Grip::Last {
        add(&mut obj.header.xd, dx);
        add(&mut obj.header.yd, dy);
    }
    match &mut obj.data {
        ObjData::Ending(e) => add(&mut e.endxd, dx),
        ObjData::Graphic(g)
            if g.graphic_type == GraphicType::GrDraw as i8 && grip != Grip::First =>
        {
            add(&mut g.info, dx);
            add(&mut g.info2, dy);
        }
        _ => {}
    }
}
