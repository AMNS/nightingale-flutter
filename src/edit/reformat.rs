//! Moving measures from system to system, and systems from page to page.
//!
//! Port of OG CFilesEditor/Reformat.cp, with `CreateSystem` and `CreatePage` from
//! CFilesBoth/Score.cp. As in OG, measures go into new systems, made before the old ones,
//! which are then taken away. What crosses from one system to another is in
//! `cross_system.rs`.

use super::barlines::{kind_of, set_kind};
use super::cross_system::{self, Truncated};
use super::{insert_object, unlink};
use crate::basic_types::{DRect, Ddist, Link, Rect, NILINK};
use crate::context::ContextState;
use crate::defs::{
    CLEF_TYPE, CONNECT_TYPE, KEYSIG_TYPE, MEASURE_TYPE, PAGE_TYPE, STAFF_TYPE, SYSTEM_TYPE,
    TIMESIG_TYPE,
};
use crate::doc_types::DocumentHeader;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{
    AClef, AKeySig, AMeasure, ATimeSig, Clef, Connect, Context, KeySig, Measure, Page, Staff,
    SubObjHeader, System, TimeSig,
};
use crate::respace::{meas_just_width, set_width};
use crate::space_time::{keysig_width_right, stdist_to_ddist, SpacingConfig};
use crate::time_stamps::{end_meas_search, measure_of};
use std::collections::HashSet;

/// `RIGHTEND_SLOP`: a measure may be this much too wide for its system.
const RIGHT_END_SLOP: i32 = 16;
/// `pdrSize`: heights of staves by rastral number, in points.
const STAFF_HEIGHTS: [i16; 9] = [28, 24, 20, 19, 18, 16, 14, 12, 10];

/// Offsets in the N103/N105 score header.
const N_SYSTEMS: usize = 10;
const SPACE_PERCENT: usize = 270;
const RASTRAL: usize = 272;
const INDENT_FIRST: usize = 1632;
const Y_BETWEEN_SYS: usize = 1634;
/// Offset of `numSheets` in the document header.
const N_SHEETS: usize = 38;

/// What the Reformat dialog asks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reformat {
    /// Change system breaks, not only page breaks.
    pub systems: bool,
    /// Most measures for a system, or `None` for as many as fit.
    pub measures: Option<i16>,
    /// Put just that many measures in a system, even if they are too wide for it.
    pub exactly: bool,
    /// Make the systems anew even if they have the same measures as before.
    pub anew: bool,
    pub justify: bool,
    /// Most systems for a page, or `None` for as many as fit.
    pub systems_per_page: Option<i16>,
    /// Extra room at the top of the first page, in points.
    pub title_margin: i16,
}

impl Reformat {
    /// As many measures and systems as fit, and the extra margin there is now. OG starts from
    /// the usual margin instead, for which the first system of a big score can be too tall.
    pub fn usual(score: &InterpretedScore) -> Self {
        Self {
            systems: true,
            measures: None,
            exactly: false,
            anew: false,
            justify: false,
            systems_per_page: None,
            title_margin: title_margin(score).unwrap_or(0).clamp(0, 127),
        }
    }
}

/// Why a score can't be reformatted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CantReformat {
    /// The exact number of measures would be too long even for that.
    MeasuresTooWide,
    /// A system is taller than a page, or would fit but for the first page's extra margin.
    SystemTooTall,
    FirstSystemTooTall,
    /// A system would be left without measures.
    AllMeasures,
    /// A page would be left without a system.
    OnlySystem,
    /// The score has no systems, or isn't laid out as Nightingale does.
    NoLayout,
}

/// What came of it.
#[derive(Debug, Default, PartialEq)]
pub struct Reformatted {
    pub changed: bool,
    /// What could not go across a system break and was cut short.
    pub truncated: Truncated,
}

/// `pt2d`.
pub(super) fn pt2d(pt: i16) -> i32 {
    pt as i32 * 16
}

/// What is the same on all of the score's pages, in DDIST.
pub(super) struct Layout {
    pub(super) left: i32,
    pub(super) width: i32,
    pub(super) top: i32,
    pub(super) bottom: i32,
    pub(super) indent_first: i32,
    pub(super) indent_other: i32,
    between_systems: i32,
    /// The usual staff height, `STHEIGHT`.
    staff_height: i32,
}

fn header_i16(raw: Option<&Vec<u8>>, at: usize) -> i16 {
    raw.and_then(|h| h.get(at..at + 2))
        .map_or(0, |b| i16::from_be_bytes([b[0], b[1]]))
}

fn put_i16(raw: Option<&mut Vec<u8>>, at: usize, value: i16) {
    if let Some(bytes) = raw.and_then(|h| h.get_mut(at..at + 2)) {
        bytes.copy_from_slice(&value.to_be_bytes());
    }
}

impl Layout {
    pub(super) fn of(score: &InterpretedScore) -> Option<Self> {
        let raw = score.doc_header_raw.as_deref()?;
        let margin = DocumentHeader::from_n105_bytes(raw).ok()?.margin_rect;
        let header = score.score_header_raw.as_ref();
        let rastral = header_i16(header, RASTRAL) as usize;
        let first_staff = score.walk().find_map(|o| match o.data {
            ObjData::Staff(_) => score.staffs.get(&o.header.first_sub_obj)?.first(),
            _ => None,
        })?;
        let staff_height = match STAFF_HEIGHTS.get(rastral).filter(|_| rastral > 0) {
            Some(&points) => pt2d(points),
            None => first_staff.staff_height as i32,
        };
        let layout = Self {
            left: pt2d(margin.left),
            width: pt2d(margin.right - margin.left),
            top: pt2d(margin.top),
            bottom: pt2d(margin.bottom),
            indent_first: header_i16(header, INDENT_FIRST) as i32,
            indent_other: score.d_indent_other as i32,
            between_systems: header_i16(header, Y_BETWEEN_SYS) as i32,
            staff_height,
        };
        (layout.width > 0 && layout.bottom > layout.top).then_some(layout)
    }

    /// `SYS_TOP`: where the first system of a page goes.
    pub(super) fn system_top(&self) -> i32 {
        self.top.max(pt2d(1))
    }

    /// `dLineSp`: space between staff lines.
    fn line_space(&self) -> i32 {
        self.staff_height / 4
    }
}

/// `MARGWIDTH`, in points.
pub fn width_between_margins(score: &InterpretedScore) -> Option<f64> {
    Layout::of(score).map(|l| l.width as f64 / 16.0)
}

// ── The object list ─────────────────────────────────────────────

pub(super) fn is_system(data: &ObjData) -> bool {
    matches!(data, ObjData::System(_))
}

pub(super) fn is_page(data: &ObjData) -> bool {
    matches!(data, ObjData::Page(_))
}

pub(super) fn is_measure(data: &ObjData) -> bool {
    matches!(data, ObjData::Measure(_))
}

/// `SSearch` to the left: the nearest object like this at or before `from`.
pub(super) fn find_left(
    score: &InterpretedScore,
    from: Link,
    is_it: impl Fn(&ObjData) -> bool,
) -> Option<Link> {
    let mut cur = from;
    while let Some(obj) = score.get(cur) {
        if is_it(&obj.data) {
            return Some(cur);
        }
        cur = obj.header.left;
    }
    None
}

/// `SSearch` to the right: the nearest object like this at or after `from`.
pub(super) fn find_right(
    score: &InterpretedScore,
    from: Link,
    is_it: impl Fn(&ObjData) -> bool,
) -> Option<Link> {
    let mut cur = from;
    while let Some(obj) = score.get(cur) {
        if is_it(&obj.data) {
            return Some(cur);
        }
        cur = obj.header.right;
    }
    None
}

pub(super) fn left(score: &InterpretedScore, link: Link) -> Link {
    score.get(link).map_or(NILINK, |o| o.header.left)
}

pub(super) fn right(score: &InterpretedScore, link: Link) -> Link {
    score.get(link).map_or(NILINK, |o| o.header.right)
}

fn xd(score: &InterpretedScore, link: Link) -> i32 {
    score.get(link).map_or(0, |o| o.header.xd as i32)
}

fn set_xd(score: &mut InterpretedScore, link: Link, xd: i32) {
    if let Some(o) = score.get_mut(link) {
        o.header.xd = xd.clamp(Ddist::MIN as i32, Ddist::MAX as i32) as Ddist;
    }
}

/// `EndSystemSearch`: the System, Page or Tail after the system that holds `link`.
pub(super) fn system_end(score: &InterpretedScore, link: Link) -> Link {
    let ends = |d: &ObjData| matches!(d, ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_));
    find_right(score, right(score, link), ends).unwrap_or(NILINK)
}

pub(super) fn page_end(score: &InterpretedScore, link: Link) -> Link {
    let ends = |d: &ObjData| matches!(d, ObjData::Page(_) | ObjData::Tail(_));
    find_right(score, right(score, link), ends).unwrap_or(NILINK)
}

/// Links from `start` up to, not including, `end`.
pub(super) fn range(score: &InterpretedScore, start: Link, end: Link) -> Vec<Link> {
    let mut links = Vec::new();
    let mut cur = start;
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        links.push(cur);
        cur = obj.header.right;
    }
    links
}

/// `MoveNode`.
pub(crate) fn move_before(score: &mut InterpretedScore, link: Link, before: Link) {
    if link == before {
        return;
    }
    unlink(score, link);
    link_before(score, link, before);
}

/// Put an object that is not in the list before `before`.
pub(super) fn link_before(score: &mut InterpretedScore, link: Link, before: Link) {
    let l = left(score, before);
    if let Some(o) = score.get_mut(link) {
        (o.header.left, o.header.right) = (l, before);
    }
    if let Some(o) = score.get_mut(l) {
        o.header.right = link;
    }
    if let Some(o) = score.get_mut(before) {
        o.header.left = link;
    }
}

/// `MoveRange`.
fn move_range(score: &mut InterpretedScore, start: Link, end: Link, before: Link) {
    if end == before {
        return;
    }
    for link in range(score, start, end) {
        move_before(score, link, before);
    }
}

/// `DeleteRange`. The objects keep their slots, so what refers to them can still tell what
/// they were.
pub(super) fn delete_range(score: &mut InterpretedScore, start: Link, end: Link) {
    for link in range(score, start, end) {
        unlink(score, link);
    }
}

fn measure_mut(score: &mut InterpretedScore, link: Link) -> Option<&mut Measure> {
    match score.get_mut(link).map(|o| &mut o.data) {
        Some(ObjData::Measure(m)) => Some(m),
        _ => None,
    }
}

pub(super) fn system_rect(score: &InterpretedScore, link: Link) -> DRect {
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::System(s)) => s.system_rect,
        _ => DRect::default(),
    }
}

/// Before they are on different pages, systems can be lower than a DDIST can say.
pub(super) fn height_of(rect: &DRect) -> i32 {
    rect.bottom.wrapping_sub(rect.top) as i32
}

pub(super) fn system_number(score: &InterpretedScore, link: Link) -> i16 {
    match score.get(link).map(|o| &o.data) {
        Some(ObjData::System(s)) => s.system_num,
        _ => 0,
    }
}

/// `FixStructureLinks`, `UpdatePageNums` and `UpdateSysNums`: the links that pages, systems,
/// staves and measures have to each other, and the numbers of the first two.
pub(super) fn fix_structure(score: &mut InterpretedScore) {
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    let (mut page, mut system, mut staff, mut measure) = (NILINK, NILINK, NILINK, NILINK);
    let (mut pages, mut systems) = (0, 0);
    for link in links {
        let old = (page, system, staff, measure);
        match score.get_mut(link).map(|o| &mut o.data) {
            Some(ObjData::Page(p)) => {
                (p.l_page, p.r_page) = (page, NILINK);
                p.sheet_num = pages;
                pages += 1;
                page = link;
            }
            Some(ObjData::System(s)) => {
                (s.l_system, s.r_system, s.page_l) = (system, NILINK, page);
                systems += 1;
                s.system_num = systems;
                system = link;
            }
            Some(ObjData::Staff(s)) => {
                (s.l_staff, s.r_staff, s.system_l) = (staff, NILINK, system);
                staff = link;
            }
            Some(ObjData::Measure(m)) => {
                (m.l_measure, m.r_measure) = (measure, NILINK);
                (m.system_l, m.staff_l) = (system, staff);
                measure = link;
            }
            _ => continue,
        }
        for before in [old.0, old.1, old.2, old.3] {
            match score.get_mut(before).map(|o| &mut o.data) {
                Some(ObjData::Page(p)) if before != page => p.r_page = page,
                Some(ObjData::System(s)) if before != system => s.r_system = system,
                Some(ObjData::Staff(s)) if before != staff => s.r_staff = staff,
                Some(ObjData::Measure(m)) if before != measure => m.r_measure = measure,
                _ => {}
            }
        }
    }
    put_i16(score.score_header_raw.as_mut(), N_SYSTEMS, systems);
    put_i16(score.doc_header_raw.as_mut(), N_SHEETS, pages);
}

// ── New systems and pages ───────────────────────────────────────

/// What is in effect on each staff before an object.
pub(super) fn contexts_at(score: &InterpretedScore, at: Link) -> Vec<Context> {
    let staves = crate::draw::helpers::count_staves(score);
    let mut state = ContextState::new(staves);
    for obj in score.walk().take_while(|o| o.index != at) {
        state.update_from_object(obj, score);
    }
    let all = (1..=staves as i8).map(|s| state.get(s).cloned());
    all.map(|c| c.unwrap_or_else(ContextState::default_context))
        .collect()
}

/// What is in effect after the signs that a system starts with. Its Staff can have an old time
/// signature, and unless it has a new one nothing shows which is right: the one before is.
fn contexts_opening(score: &InterpretedScore, system: Link, measure: Link) -> Vec<Context> {
    let mut opening = contexts_at(score, measure);
    let has_meter = score
        .walk()
        .skip_while(|o| o.index != system)
        .take_while(|o| o.index != measure)
        .any(|o| matches!(o.data, ObjData::TimeSig(_)));
    if !has_meter {
        for (own, before) in opening.iter_mut().zip(contexts_at(score, system)) {
            own.time_sig_type = before.time_sig_type;
            own.numerator = before.numerator;
            own.denominator = before.denominator;
        }
    }
    opening
}

fn set_context(sub: &mut AMeasure, ctx: &Context) {
    sub.clef_type = ctx.clef_type;
    sub.dynamic_type = ctx.dynamic_type;
    sub.ks_info = ctx.ks_info;
    sub.time_sig_type = ctx.time_sig_type;
    sub.numerator = ctx.numerator;
    sub.denominator = ctx.denominator;
}

fn plain(staffn: i8, sub_type: i8, visible: bool) -> SubObjHeader {
    SubObjHeader {
        next: NILINK,
        staffn,
        sub_type,
        selected: false,
        visible,
        soft: false,
    }
}

/// `DuplicateObject`, for what is at the start of a system: a copy before `before`.
pub(super) fn duplicate(
    score: &mut InterpretedScore,
    from: Link,
    before: Link,
    obj_type: u8,
) -> Option<Link> {
    let InterpretedObject { header, data, .. } = score.get(from)?.clone();
    macro_rules! copy_subs {
        ($map:ident) => {{
            let subs = score.$map.get(&header.first_sub_obj)?.clone();
            let key = score.$map.keys().max().map_or(1, |k| k + 1);
            let n = subs.len();
            score.$map.insert(key, subs);
            (key, n)
        }};
    }
    let (key, n) = match &data {
        ObjData::Staff(_) => copy_subs!(staffs),
        ObjData::Connect(_) => copy_subs!(connects),
        ObjData::Clef(_) => copy_subs!(clefs),
        ObjData::KeySig(_) => copy_subs!(keysigs),
        ObjData::TimeSig(_) => copy_subs!(timesigs),
        _ => return None,
    };
    let link = insert_object(score, before, obj_type, key, n, |h| match data {
        ObjData::Staff(s) => ObjData::Staff(Staff { header: h, ..s }),
        ObjData::Connect(c) => ObjData::Connect(Connect { header: h, ..c }),
        ObjData::Clef(c) => ObjData::Clef(Clef { header: h, ..c }),
        ObjData::KeySig(k) => ObjData::KeySig(KeySig { header: h, ..k }),
        ObjData::TimeSig(t) => ObjData::TimeSig(TimeSig { header: h, ..t }),
        other => other,
    });
    if let Some(o) = score.get_mut(link) {
        (o.header.xd, o.header.yd) = (header.xd, header.yd);
        (o.header.visible, o.header.soft) = (header.visible, header.soft);
    }
    Some(link)
}

/// `CreateSystem`: a System before `before`, with its staves, connects, clefs, key
/// signatures and first, invisible barline. If it is the score's first, it is a copy of the
/// one that was, with the time signature. `like` is the measure whose contents go in it.
/// Returns the System and the Measure. With `signs`, those are what is in effect in it.
pub(super) fn create_system(
    score: &mut InterpretedScore,
    layout: &Layout,
    before: Link,
    top: i32,
    like: Link,
    signs: Option<&[Context]>,
) -> Option<(Link, Link)> {
    let previous = find_left(score, left(score, before), is_system);
    let model = previous.or_else(|| find_right(score, before, is_system))?;
    let first = previous.is_none();
    let part =
        |score: &InterpretedScore, is_it: fn(&ObjData) -> bool| find_right(score, model, is_it);
    let old_staff = part(score, |d| matches!(d, ObjData::Staff(_)))?;
    let old_connect = part(score, |d| matches!(d, ObjData::Connect(_)))?;
    let old_rect = system_rect(score, model);
    let height = height_of(&old_rect);
    let indent = match first {
        true => layout.indent_first,
        false => layout.indent_other,
    };
    let staff_length = layout.width - indent;
    // For the score's first system, what its own signs say.
    let contexts = match first {
        _ if signs.is_some() => signs.unwrap_or_default().to_vec(),
        true => {
            let bar = part(score, is_measure)?;
            contexts_at(score, right(score, bar))
        }
        false => contexts_at(score, before),
    };

    let system = insert_object(score, before, SYSTEM_TYPE, NILINK, 0, |header| {
        ObjData::System(System {
            header,
            l_system: NILINK,
            r_system: NILINK,
            page_l: NILINK,
            system_num: 0,
            system_rect: DRect {
                top: top as Ddist,
                left: (layout.left + indent) as Ddist,
                bottom: (top + height) as Ddist,
                // ExtraSysWidth
                right: (layout.left + layout.width + layout.line_space()) as Ddist,
            },
            sys_desc_ptr: 0,
        })
    });
    set_xd(score, system, layout.left);
    if let Some(o) = score.get_mut(system) {
        o.header.yd = top as Ddist;
        o.header.soft = true;
    }

    let staff = duplicate(score, old_staff, before, STAFF_TYPE)?;
    let staff_key = score.get(staff)?.header.first_sub_obj;
    for (s, ctx) in score.staffs.get_mut(&staff_key)?.iter_mut().zip(&contexts) {
        s.staff_right = staff_length as Ddist;
        s.selected = false;
        s.clef_type = ctx.clef_type;
        s.dynamic_type = ctx.dynamic_type;
        s.ks_info = ctx.ks_info;
        s.time_sig_type = ctx.time_sig_type;
        s.numerator = ctx.numerator;
        s.denominator = ctx.denominator;
    }
    duplicate(score, old_connect, before, CONNECT_TYPE)?;

    let line = layout.line_space();
    let std = |std: i16| stdist_to_ddist(std as f32, layout.staff_height as Ddist) as i32;
    let bar_at = if first {
        let clef = part(score, |d| matches!(d, ObjData::Clef(_)))?;
        let key = part(score, |d| matches!(d, ObjData::KeySig(_)))?;
        // One old score has two there.
        let bar = part(score, is_measure)?;
        let time = find_left(score, bar, |d| matches!(d, ObjData::TimeSig(_)))?;
        let clef = duplicate(score, clef, before, CLEF_TYPE)?;
        let key = duplicate(score, key, before, KEYSIG_TYPE)?;
        let time = duplicate(score, time, before, TIMESIG_TYPE)?;
        if signs.is_some() {
            let keys =
                [clef, key, time].map(|l| score.get(l).map_or(0, |o| o.header.first_sub_obj));
            let ctx = |staffn: i8| contexts.get((staffn as usize).wrapping_sub(1));
            for c in score.clefs.get_mut(&keys[0]).into_iter().flatten() {
                if let Some(ctx) = ctx(c.header.staffn) {
                    c.header.sub_type = ctx.clef_type;
                }
            }
            for k in score.keysigs.get_mut(&keys[1]).into_iter().flatten() {
                if let Some(ctx) = ctx(k.header.staffn) {
                    k.ks_info = ctx.ks_info;
                    k.header.visible = ctx.ks_info.n_ks_items != 0;
                }
            }
            for t in score.timesigs.get_mut(&keys[2]).into_iter().flatten() {
                if let Some(ctx) = ctx(t.header.staffn) {
                    t.header.sub_type = ctx.time_sig_type;
                    (t.numerator, t.denominator) = (ctx.numerator, ctx.denominator);
                }
            }
        }
        xd(score, time) + 3 * line
    } else {
        let numbered = || (1i8..).zip(&contexts);
        let clefs: Vec<AClef> = numbered()
            .map(|(staffn, ctx)| AClef {
                header: plain(staffn, ctx.clef_type, true),
                filler1: 0,
                small: 0,
                filler2: 0,
                xd: 0,
                yd: 0,
            })
            .collect();
        let keys: Vec<AKeySig> = numbered()
            .map(|(staffn, ctx)| AKeySig {
                header: plain(staffn, 0, ctx.ks_info.n_ks_items != 0),
                nonstandard: 0,
                filler1: 0,
                small: 0,
                filler2: 0,
                xd: 0,
                ks_info: ctx.ks_info,
            })
            .collect();
        let most = keys.iter().map(|k| k.ks_info.n_ks_items).max().unwrap_or(0);

        let sub = score.clefs.keys().max().map_or(1, |k| k + 1);
        let clef = insert_object(score, before, CLEF_TYPE, sub, clefs.len(), |header| {
            ObjData::Clef(Clef {
                header,
                in_measure: false,
            })
        });
        score.clefs.insert(sub, clefs);
        set_xd(score, clef, line);

        let sub = score.keysigs.keys().max().map_or(1, |k| k + 1);
        let key = insert_object(score, before, KEYSIG_TYPE, sub, keys.len(), |header| {
            ObjData::KeySig(KeySig {
                header,
                in_measure: false,
            })
        });
        score.keysigs.insert(sub, keys);
        // Ross, p. 145: 3 1/2 spaces after the left edge of the clef
        set_xd(score, key, line + 7 * line / 2);
        for link in [clef, key] {
            if let Some(o) = score.get_mut(link) {
                o.header.soft = true;
            }
        }
        let after = match most {
            0 => 0,
            n => line / 2 + std(keysig_width_right(n.max(0) as u8)),
        };
        xd(score, key) + after
    };

    let bar = create_barline(score, before, like, &contexts)?;
    set_xd(score, bar, bar_at);
    let key = score.get(bar)?.header.first_sub_obj;
    let subs = score.measures.get_mut(&key).into_iter().flatten();
    for s in subs {
        s.header.visible = false;
    }
    if let Some(o) = score.get_mut(bar) {
        o.header.visible = false;
    }
    Some((system, bar))
}

/// The part of `MakeMeasure` for the Measure object itself: a plain barline on all staves,
/// connected as the measure `like` is and starting when it does.
fn create_barline(
    score: &mut InterpretedScore,
    before: Link,
    like: Link,
    contexts: &[Context],
) -> Option<Link> {
    let ObjData::Measure(old) = score.get(like)?.data.clone() else {
        return None;
    };
    let mut subs = score.measures.get(&old.header.first_sub_obj)?.clone();
    for s in &mut subs {
        s.header = plain(s.header.staffn, 1, true);
        s.measure_visible = true;
        s.x_mn_std_offset = 0;
        s.y_mn_std_offset = 0;
        let ctx = contexts.get((s.header.staffn as usize).checked_sub(1)?)?;
        set_context(s, ctx);
    }
    let key = score.measures.keys().max().map_or(1, |k| k + 1);
    let bar = insert_object(score, before, MEASURE_TYPE, key, subs.len(), |header| {
        // OG gives it the score's usual spacing, and forgets that of its contents.
        ObjData::Measure(Measure {
            header,
            measure_b_box: Rect::default(),
            fake_meas: 0,
            ..old
        })
    });
    score.measures.insert(key, subs);
    if let Some(o) = score.get_mut(bar) {
        o.header.soft = true;
    }
    Some(bar)
}

/// `CreatePage`: a Page before `before`, with a system. Returns the Page and the system's
/// Measure.
pub(super) fn create_page(
    score: &mut InterpretedScore,
    layout: &Layout,
    before: Link,
    top: i32,
    like: Link,
    signs: Option<&[Context]>,
) -> Option<(Link, Link)> {
    let model = find_left(score, left(score, before), is_page);
    let model = model.or_else(|| find_right(score, before, is_page))?;
    let ObjData::Page(old) = score.get(model)?.data.clone() else {
        return None;
    };
    let page = insert_object(score, before, PAGE_TYPE, NILINK, 0, |header| {
        ObjData::Page(Page { header, ..old })
    });
    let (_, bar) = create_system(score, layout, before, top, like, signs)?;
    Some((page, bar))
}

// ── Systems ─────────────────────────────────────────────────────

/// `MEASDATA`: a measure to be moved.
struct Moving {
    measure: Link,
    system: Link,
    starts_system: bool,
    ends_system: bool,
    /// It goes on from the measure before, which was the last of a system: put them
    /// together if they are in one system now.
    second_piece: bool,
    new_system: i16,
    width: i32,
    /// How far what goes on after it is from its barline
    content_width: i32,
    /// If it is the last in its system
    last_width: i32,
    time: i32,
    bar_type: i8,
}

fn measures_to_move(score: &InterpretedScore, start: Link, end: Link) -> Vec<Moving> {
    let mut found: Vec<Moving> = Vec::new();
    let mut system = start;
    for link in range(score, start, end) {
        let Some(obj) = score.get(link) else { continue };
        let measure = match &obj.data {
            ObjData::System(_) => {
                system = link;
                continue;
            }
            ObjData::Measure(m) => m,
            _ => continue,
        };
        let next = end_meas_search(score, link);
        let ends_system = !score.get(next).is_some_and(|o| is_measure(&o.data));
        let starts_system = found.last().is_none_or(|m| m.system != system);
        let subs = score.measures.get(&obj.header.first_sub_obj);
        let staff_height = contexts_height(score, system);
        let last_width = meas_just_width(score, link, staff_height);
        let width = if !ends_system {
            xd(score, next) - xd(score, link)
        } else if next == obj.header.right {
            // MeasOccupiedWidth of nothing but a barline
            let after_bar = SpacingConfig::SHIPPED.sp_after_bar as f32;
            last_width.max(stdist_to_ddist(after_bar, staff_height) as i32)
        } else {
            last_width
        };
        found.push(Moving {
            measure: link,
            system,
            starts_system,
            ends_system,
            second_piece: starts_system && !found.is_empty(),
            new_system: 0,
            width,
            content_width: width,
            last_width,
            time: measure.l_time_stamp,
            bar_type: subs.and_then(|v| v.first()).map_or(1, kind_of),
        });
    }
    found
}

/// Height of a system's top staff.
fn contexts_height(score: &InterpretedScore, system: Link) -> Ddist {
    let staff = find_right(score, system, |d| matches!(d, ObjData::Staff(_)));
    let subs = staff
        .and_then(|l| score.get(l))
        .and_then(|o| score.staffs.get(&o.header.first_sub_obj));
    subs.and_then(|v| v.first()).map_or(0, |s| s.staff_height)
}

/// `NewSysNums`: the number of the system each measure goes to. Returns whether any goes to
/// another.
fn number_systems(
    score: &InterpretedScore,
    layout: &Layout,
    how: &Reformat,
    moving: &mut [Moving],
    start_system: Link,
) -> Result<bool, CantReformat> {
    let start_number = system_number(score, start_system);
    let most = how.measures.unwrap_or(i16::MAX);
    let ignore_width = how.exactly && how.measures.is_some();
    let room = |indent: i32| match ignore_width {
        true => Ddist::MAX as i32,
        false => layout.width - indent + RIGHT_END_SLOP,
    };
    let mut length = match start_number {
        1 => room(layout.indent_first),
        _ => room(layout.indent_other),
    };
    // Where the first barline is: in the first new system as it is now, and in others as in
    // the one after that.
    let first_gutter = moving.first().map_or(0, |m| xd(score, m.measure));
    let next = find_right(score, system_end(score, start_system), is_system);
    let next_bar = next.and_then(|s| find_right(score, s, is_measure));
    let gutter = next_bar.map_or(first_gutter, |m| xd(score, m));

    let (mut number, mut in_system) = (start_number, 0);
    let mut used = first_gutter;
    let count = moving.len();
    for (i, m) in moving.iter_mut().enumerate() {
        if !super::barlines::is_fake(score, m.measure) {
            in_system += 1;
        }
        let too_many = in_system > most;
        // No new system for just a final barline
        let last_and_empty =
            i == count - 1 && end_meas_search(score, m.measure) == right(score, m.measure);
        if !last_and_empty && (used + m.last_width > length || too_many) && i > 0 {
            if ignore_width && !too_many {
                return Err(CantReformat::MeasuresTooWide);
            }
            number += 1;
            in_system = 1;
            used = gutter;
            length = room(layout.indent_other);
        }
        used += m.width;
        m.new_system = number;
        if in_system == 1 {
            m.second_piece = false;
        }
    }
    let mut old = start_number;
    let mut system = start_system;
    let mut any = false;
    for m in moving.iter() {
        if m.system != system {
            old += 1;
            system = m.system;
        }
        any |= m.new_system != old;
    }
    Ok(any)
}

/// What a Graphic, Tempo or Ending is attached to.
pub(super) fn attached_to(data: &mut ObjData) -> Option<&mut Link> {
    match data {
        ObjData::Graphic(g) => Some(&mut g.first_obj),
        ObjData::Tempo(t) => Some(&mut t.first_obj_l),
        ObjData::Ending(e) => Some(&mut e.first_obj_l),
        _ => None,
    }
}

/// `MoveSysJDObjs`: attach what is attached to the clefs, signatures or first barline of an
/// old system, from `system` to `end`, to the new `measure`, or with none, to the same
/// thing in the system before `anchor`.
fn move_opening_marks(
    score: &mut InterpretedScore,
    system: Link,
    end: Link,
    anchor: Link,
    measure: Option<Link>,
) {
    let Some(new_system) = find_left(score, left(score, anchor), is_system) else {
        return;
    };
    for link in range(score, system, end) {
        let Some(old) = score
            .get_mut(link)
            .and_then(|o| attached_to(&mut o.data))
            .map(|l| *l)
        else {
            continue;
        };
        let new = match score.get(old).map(|o| &o.data) {
            Some(ObjData::Clef(c)) if !c.in_measure => {
                find_right(score, new_system, |d| matches!(d, ObjData::Clef(_)))
            }
            Some(ObjData::KeySig(k)) if !k.in_measure => {
                find_right(score, new_system, |d| matches!(d, ObjData::KeySig(_)))
            }
            Some(ObjData::TimeSig(t)) if !t.in_measure => {
                find_right(score, new_system, |d| matches!(d, ObjData::TimeSig(_)))
            }
            Some(ObjData::Measure(_)) => find_right(score, new_system, is_measure),
            _ => continue,
        };
        if let Some(new) = measure.or(new).filter(|&n| n != old) {
            move_before(score, link, new);
            if let Some(to) = score.get_mut(link).and_then(|o| attached_to(&mut o.data)) {
                *to = new;
            }
        }
    }
}

/// `MoveMeasJDObjs`: attach what is attached to the barline or time signature `old`, which is
/// going away, to `new`. It comes before that in the list.
fn move_barline_marks(score: &mut InterpretedScore, old: Link, new: Link) {
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    for link in links {
        if score
            .get_mut(link)
            .and_then(|o| attached_to(&mut o.data))
            .is_some_and(|l| *l == old)
        {
            move_before(score, link, new);
            if let Some(to) = score.get_mut(link).and_then(|o| attached_to(&mut o.data)) {
                *to = new;
            }
        }
    }
}

/// `DelRedTimeSigs`: of two time signatures in a row that are the same, delete the first. One is
/// a cautionary one whose system went on, for which OG does this only in extracted parts; its
/// issue #91 asks for it here. Like OG, stop where staves have different ones.
fn delete_redundant_meters(score: &mut InterpretedScore) -> bool {
    let staves = crate::draw::helpers::count_staves(score) as i8;
    let mut twice = Vec::new();
    let mut previous = None;
    for o in score.walk().skip_while(|o| !is_measure(&o.data)) {
        match &o.data {
            ObjData::TimeSig(_) => {
                let subs = score.timesigs.get(&o.header.first_sub_obj);
                let subs = subs.map_or(&[][..], |s| s);
                let time = |t: &ATimeSig| (t.header.sub_type, t.numerator, t.denominator);
                let first = subs.first().map(time);
                let same = subs.iter().all(|t| Some(time(t)) == first);
                if !same || subs.len() != staves as usize {
                    break;
                }
                if let Some((link, _)) = previous.filter(|(_, time)| *time == first) {
                    twice.push((link, o.index));
                }
                previous = Some((o.index, first));
            }
            ObjData::Sync(_) | ObjData::Measure(_) => previous = None,
            _ => {}
        }
    }
    let on: Vec<i8> = (1..=staves).collect();
    let mut any = false;
    for (old, new) in twice {
        move_barline_marks(score, old, new);
        any |= super::signs::remove(score, old, &on).is_ok();
    }
    any
}

/// `RfmtSystems`: move the measures of the systems from `start` to the object `end` to new
/// ones, as many as go in each. Returns the first new System, or `None` if nothing has to
/// change.
fn reformat_systems(
    score: &mut InterpretedScore,
    layout: &Layout,
    how: &Reformat,
    start: Link,
    end: Link,
    truncated: &mut Truncated,
) -> Result<Option<Link>, CantReformat> {
    let mut moving = measures_to_move(score, start, end);
    if !number_systems(score, layout, how, &mut moving, start)? && !how.anew {
        return Ok(None);
    }
    let made = rebuild_systems(score, layout, &moving, start, end, truncated)?;
    Ok(made.first().copied())
}

/// Put measures in the systems they are numbered for, in place of those from `start` to the
/// object `end`. Returns the new Systems.
fn rebuild_systems(
    score: &mut InterpretedScore,
    layout: &Layout,
    moving: &[Moving],
    start: Link,
    end: Link,
    truncated: &mut Truncated,
) -> Result<Vec<Link>, CantReformat> {
    let config = SpacingConfig::SHIPPED;
    let staff_height = contexts_height(score, start);
    let after_bar = stdist_to_ddist(config.sp_after_bar as f32, staff_height) as i32;

    // What was in effect before the system that a measure starts, and after its own signs.
    // They differ if what is between has been cleared.
    let signs: Vec<Option<[Vec<Context>; 2]>> = moving
        .iter()
        .map(|m| {
            m.starts_system.then(|| {
                let own = contexts_opening(score, m.system, m.measure);
                [contexts_at(score, m.system), own]
            })
        })
        .collect();
    let mut added = Vec::new();

    let mut systems = Vec::new();
    let mut number = None;
    let mut end_at = 0;
    // The Measure each one's contents are in now
    let mut now_in: Vec<Link> = Vec::new();
    for i in 0..moving.len() {
        let m = &moving[i];
        let measure = m.measure;
        let mut from = measure;
        let to = end_meas_search(score, measure);
        let before = now_in.last().copied();
        let old_system = m.system;

        let starts_new = number != Some(m.new_system);
        let mut own = measure;
        if starts_new {
            number = Some(m.new_system);
            let opening = signs[i].as_ref().map(|[_, own]| &own[..]);
            let made = create_system(score, layout, start, layout.top, measure, opening);
            let (system, bar) = made.ok_or(CantReformat::NoLayout)?;
            systems.push(system);
            // The new system has a Measure already.
            from = right(score, measure);
            own = bar;
        }
        if m.starts_system {
            // OG attaches them to the measure before even if that is in another system.
            let to = before.filter(|_| !starts_new);
            move_opening_marks(score, old_system, measure, start, to);
        }
        if starts_new {
            move_barline_marks(score, measure, own);
            unlink(score, measure);
            end_at = xd(score, own);
        }

        if let Some([before, own]) = signs[i].as_ref().filter(|_| !starts_new) {
            added.extend(add_changes(score, start, before, own));
        }

        let second = moving[i].second_piece;
        if second {
            // Its barline only goes on from the measure before.
            own = before.unwrap_or(measure);
            move_barline_marks(score, measure, own);
            from = right(score, measure);
        }
        if from != to {
            let inside = range(score, from, to);
            move_range(score, from, to, start);
            if second {
                // Its contents are the usual distance from the barline there was.
                let shift = moving[i - 1].content_width - after_bar;
                let later = moving[i].time - moving[i - 1].time;
                for link in inside {
                    move_in_measure(score, link, shift, later);
                }
            } else if !starts_new {
                set_xd(score, measure, end_at);
            }
        }
        end_at += moving[i].width;
        now_in.push(own);

        // AddFinalMeasure: a barline at the end of the new system
        let next = moving.get(i + 1);
        if let Some(next) = next.filter(|n| Some(n.new_system) != number) {
            if !moving[i].ends_system {
                let bar_type = next.bar_type;
                let (time, like) = (next.time, next.measure);
                let contexts = contexts_at(score, start);
                let bar = create_barline(score, start, like, &contexts);
                let bar = bar.ok_or(CantReformat::NoLayout)?;
                set_xd(score, bar, end_at);
                let key = score.get(bar).map_or(NILINK, |o| o.header.first_sub_obj);
                for s in score.measures.get_mut(&key).into_iter().flatten() {
                    set_kind(s, bar_type);
                }
                if let Some(m) = measure_mut(score, bar) {
                    m.l_time_stamp = time;
                }
            }
        }
    }

    delete_range(score, start, end);
    fix_structure(score);
    let first_new = *systems.first().ok_or(CantReformat::NoLayout)?;
    cross_system::fix(score, first_new, end, truncated);
    for sign in added {
        super::signs::make_space(score, sign);
    }

    // FixMeasVis: show barlines that used to be the first in their systems.
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    for m in moving.iter().skip(1).filter(|m| m.starts_system) {
        if there.contains(&m.measure) && !super::barlines::starts_system(score, m.measure) {
            show_barline(score, m.measure);
        }
    }
    Ok(systems)
}

/// Signs for what is different after `before`, where a system that began with it goes on from
/// another one now. OG loses such changes.
fn add_changes(
    score: &mut InterpretedScore,
    place: Link,
    before: &[Context],
    after: &[Context],
) -> Vec<Link> {
    let staves = || (1i8..).zip(before.iter().zip(after));
    let mut added = Vec::new();
    let clefs: Vec<AClef> = staves()
        .filter(|(_, (a, b))| a.clef_type != b.clef_type)
        .map(|(s, (_, b))| AClef {
            header: plain(s, b.clef_type, true),
            filler1: 0,
            small: 1,
            filler2: 0,
            xd: 0,
            yd: 0,
        })
        .collect();
    if !clefs.is_empty() {
        let key = score.clefs.keys().max().map_or(1, |k| k + 1);
        added.push(insert_object(
            score,
            place,
            CLEF_TYPE,
            key,
            clefs.len(),
            |header| {
                ObjData::Clef(Clef {
                    header,
                    in_measure: true,
                })
            },
        ));
        score.clefs.insert(key, clefs);
    }
    let keys: Vec<AKeySig> = staves()
        .filter(|(_, (a, b))| !super::signs::same_key(&a.ks_info, &b.ks_info))
        .map(|(s, (a, b))| {
            let naturals = match b.ks_info.n_ks_items {
                0 => a.ks_info.n_ks_items,
                _ => 0,
            };
            AKeySig {
                header: plain(s, naturals, true),
                nonstandard: 0,
                filler1: 0,
                small: 0,
                filler2: 0,
                xd: 0,
                ks_info: b.ks_info,
            }
        })
        .collect();
    if !keys.is_empty() {
        let key = score.keysigs.keys().max().map_or(1, |k| k + 1);
        added.push(insert_object(
            score,
            place,
            KEYSIG_TYPE,
            key,
            keys.len(),
            |header| {
                ObjData::KeySig(KeySig {
                    header,
                    in_measure: true,
                })
            },
        ));
        score.keysigs.insert(key, keys);
    }
    let meter = |c: &Context| (c.time_sig_type, c.numerator, c.denominator);
    let times: Vec<ATimeSig> = staves()
        .filter(|(_, (a, b))| meter(a) != meter(b))
        .map(|(s, (_, b))| ATimeSig {
            header: plain(s, b.time_sig_type, true),
            filler: 0,
            small: 0,
            conn_staff: 0,
            xd: 0,
            yd: 0,
            numerator: b.numerator,
            denominator: b.denominator,
        })
        .collect();
    if !times.is_empty() {
        let key = score.timesigs.keys().max().map_or(1, |k| k + 1);
        added.push(insert_object(
            score,
            place,
            TIMESIG_TYPE,
            key,
            times.len(),
            |header| {
                ObjData::TimeSig(TimeSig {
                    header,
                    in_measure: true,
                })
            },
        ));
        score.timesigs.insert(key, times);
    }
    added
}

/// `MoveInMeasure` and `MoveTimeInMeasure`, for one object.
fn move_in_measure(score: &mut InterpretedScore, link: Link, shift: i32, later: i32) {
    let Some(obj) = score.get_mut(link) else {
        return;
    };
    // HasValidxd: others are placed relative to what they are attached to.
    let placed = matches!(
        obj.data,
        ObjData::Sync(_)
            | ObjData::GrSync(_)
            | ObjData::Clef(_)
            | ObjData::KeySig(_)
            | ObjData::TimeSig(_)
            | ObjData::PsMeas(_)
            | ObjData::RptEnd(_)
            | ObjData::Spacer(_)
    );
    if placed {
        obj.header.xd = (obj.header.xd as i32 + shift) as Ddist;
    }
    if let ObjData::Sync(s) = &mut obj.data {
        s.time_stamp = (s.time_stamp as i32 + later).clamp(0, u16::MAX as i32) as u16;
    }
}

fn show_barline(score: &mut InterpretedScore, measure: Link) {
    let Some(obj) = score.get_mut(measure) else {
        return;
    };
    obj.header.visible = true;
    let key = obj.header.first_sub_obj;
    for s in score.measures.get_mut(&key).into_iter().flatten() {
        s.header.visible = true;
    }
}

// ── Pages ───────────────────────────────────────────────────────

/// `GetTitleMargin`: the extra room there is at the top of the first page, in points.
pub fn title_margin(score: &InterpretedScore) -> Option<i16> {
    let layout = Layout::of(score)?;
    let first = score.walk().find(|o| is_system(&o.data))?.index;
    Some(((system_rect(score, first).top as i32 - layout.top) / 16) as i16)
}

/// `PageFixSysRects`: put a page's systems one below the other. With `reset_heights`, all
/// are as high as the first one's measures are.
pub(super) fn stack_systems(
    score: &mut InterpretedScore,
    layout: &Layout,
    page: Link,
    reset_heights: bool,
) {
    let links = range(score, right(score, page), page_end(score, page));
    let mut height = 0;
    let mut bottom = None;
    for link in links {
        if !score.get(link).is_some_and(|o| is_system(&o.data)) {
            continue;
        }
        let rect = system_rect(score, link);
        if !reset_heights {
            height = height_of(&rect);
        } else if bottom.is_none() {
            let bar = find_right(score, link, is_measure).and_then(|l| score.get(l));
            let subs = bar.and_then(|o| score.measures.get(&o.header.first_sub_obj));
            let lowest = subs.and_then(|v| v.iter().map(|m| m.meas_size_rect.bottom).max());
            height = lowest.map_or(0, |b| b as i32);
        }
        let top = bottom.map_or(rect.top as i32, |b: i32| b + layout.between_systems);
        if let Some(ObjData::System(s)) = score.get_mut(link).map(|o| &mut o.data) {
            s.system_rect.top = top as Ddist;
            s.system_rect.bottom = (top + height) as Ddist;
        }
        bottom = Some(top + height);
    }
}

/// `RfmtPages`: move the systems from `start` to the object `end`, which ends a page, to
/// new pages where needed. Returns whether any has moved.
fn reformat_pages(
    score: &mut InterpretedScore,
    layout: &Layout,
    how: &Reformat,
    start: Link,
    end: Link,
    truncated: &mut Truncated,
) -> Result<bool, CantReformat> {
    struct Sys {
        link: Link,
        page: Link,
        height: i32,
        new_page: i32,
    }
    let page_of = |score: &InterpretedScore, l: Link| find_left(score, l, is_page);
    let mut systems = Vec::new();
    for link in range(score, start, end) {
        if score.get(link).is_some_and(|o| is_system(&o.data)) {
            let rect = system_rect(score, link);
            systems.push(Sys {
                link,
                page: page_of(score, link).ok_or(CantReformat::NoLayout)?,
                height: height_of(&rect),
                new_page: 0,
            });
        }
    }
    let first_in_score = system_number(score, start) == 1;
    let title = match first_in_score {
        true => pt2d(how.title_margin),
        false => 0,
    };
    // CheckSysHeight
    for (i, s) in systems.iter().enumerate() {
        if layout.top + s.height > layout.bottom {
            return Err(CantReformat::SystemTooTall);
        }
        if i == 0 && layout.top + title + s.height > layout.bottom {
            return Err(CantReformat::FirstSystemTooTall);
        }
    }

    // NewSheetNums. The page numbers here are from that of `start`.
    let page = page_of(score, start).ok_or(CantReformat::NoLayout)?;
    let before = range(score, page, start).into_iter();
    let before = before.filter(|&l| score.get(l).is_some_and(|o| is_system(&o.data)));
    let mut on_page = before.count() as i16;
    let mut used = match first_in_score {
        true => layout.top + title,
        false => system_rect(score, start).top as i32,
    };
    let most = how.systems_per_page.unwrap_or(i16::MAX);
    let mut number = 0;
    for s in &mut systems {
        used += s.height;
        on_page += 1;
        // The first one stays, or its page could be left empty.
        if (used > layout.bottom || on_page > most) && on_page > 1 {
            number += 1;
            used = layout.top + s.height;
            on_page = 1;
        }
        s.new_page = number;
    }
    let (mut old, mut old_page) = (0, page);
    let mut any = false;
    for s in &systems {
        if s.page != old_page {
            old += 1;
            old_page = s.page;
        }
        any |= s.new_page != old;
    }
    if !any {
        return Ok(false);
    }

    // What is in effect at each system, while they are still in order: new pages are made after
    // all that hasn't been moved yet.
    let opened = |s: &Sys| {
        let bar = find_right(score, s.link, is_measure);
        contexts_opening(score, s.link, bar.unwrap_or(s.link))
    };
    let signs: Vec<Vec<Context>> = systems.iter().map(opened).collect();
    let mut number = 0;
    for i in 0..systems.len() {
        let system = systems[i].link;
        let mut from = system;
        let old_end = system_end(score, system);
        let mut to = old_end;
        if systems[i].new_page != number {
            number = systems[i].new_page;
            let old_bar = find_right(score, system, is_measure).ok_or(CantReformat::NoLayout)?;
            let made = create_page(
                score,
                layout,
                end,
                layout.system_top(),
                old_bar,
                Some(&signs[i]),
            );
            let (page, bar) = made.ok_or(CantReformat::NoLayout)?;
            if to == end {
                to = page;
            }
            // It has a system, with all that comes before the first notes.
            move_opening_marks(score, system, old_bar, end, Some(bar));
            move_barline_marks(score, old_bar, bar);
            from = right(score, old_bar);
            for link in range(score, system, from) {
                // What was attached there has been moved already.
                unlink(score, link);
            }
        }
        move_range(score, from, to, end);
        // The old page, and what is on it but in no system
        let is_old_page = score.get(old_end).is_some_and(|o| is_page(&o.data));
        if is_old_page && old_end != end && i + 1 < systems.len() {
            delete_range(score, old_end, systems[i + 1].link);
        }
    }
    fix_structure(score);
    cross_system::fix(score, page, end, truncated);
    Ok(true)
}

// ── Moving measures and systems up and down ─────────────────────

/// Whether there is nothing between a measure's barline and what ends it.
pub(super) fn is_empty(score: &InterpretedScore, measure: Link) -> bool {
    end_meas_search(score, measure) == right(score, measure)
}

/// The system an object is in, or for a System, itself.
pub(super) fn system_of(score: &InterpretedScore, link: Link) -> Option<Link> {
    find_left(score, link, is_system)
}

/// Which way to move measures or a system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
}

/// `MoveBarsUp` and `MoveBarsDown`: move measures of a system, from its first one on, to the
/// end of the system before, or from one of them to its last, to the start of the next. With
/// no next system, that is a new one.
///
/// OG moves the measures themselves. Here both systems are made again, as for Reformat, which
/// comes to the same, but always gives them the usual distance before the first barline.
pub fn move_measures(
    score: &mut InterpretedScore,
    first: Link,
    last: Link,
    way: Way,
) -> Result<Truncated, CantReformat> {
    let layout = Layout::of(score).ok_or(CantReformat::NoLayout)?;
    let no = CantReformat::NoLayout;
    let here = find_left(score, first, is_system).ok_or(no)?;
    let (a, b) = match way {
        Way::Up => {
            let before = find_left(score, left(score, here), is_system);
            (before.ok_or(no)?, Some(here))
        }
        Way::Down => (here, find_right(score, system_end(score, here), is_system)),
    };
    let end = system_end(score, b.unwrap_or(a));
    let mut moving = measures_to_move(score, a, end);
    let mut selected = false;
    for (i, m) in moving.iter_mut().enumerate() {
        selected |= m.measure == first;
        m.new_system = match way {
            Way::Up => 1 + (m.system == here && !selected) as i16,
            Way::Down => 1 + (m.system != here || selected) as i16,
        };
        if way == Way::Up && m.measure == last {
            selected = false;
        }
        m.second_piece = i > 0 && m.second_piece;
    }
    // The barline that ends a system and the first of the next are one now. Reformat makes
    // the measure wider then, but this doesn't.
    for i in 1..moving.len() {
        moving[i].second_piece &= moving[i].new_system == moving[i - 1].new_system;
        let before = moving[i - 1].measure;
        if moving[i].second_piece && is_empty(score, before) {
            moving[i - 1].width = 0;
        }
    }

    // What there is between the systems, if they are on different pages
    let rects = [
        Some(system_rect(score, a)),
        b.map(|b| system_rect(score, b)),
    ];
    let page = b.map_or(Vec::new(), |b| range(score, system_end(score, a), b));
    let room = rects[0].is_some_and(|r| {
        // RoomForSystem
        r.bottom as i32 + height_of(&r) < layout.bottom
    });

    let mut truncated = Truncated::default();
    if moving.iter().all(|m| m.new_system == moving[0].new_system) {
        return Err(CantReformat::AllMeasures);
    }
    let made = rebuild_systems(score, &layout, &moving, a, end, &mut truncated)?;
    let [new_a, new_b] = made[..] else {
        return Err(no);
    };
    for link in page {
        link_before(score, link, new_b);
    }
    if b.is_none() && !room {
        let model = find_left(score, new_a, is_page).ok_or(no)?;
        let Some(ObjData::Page(old)) = score.get(model).map(|o| o.data.clone()) else {
            return Err(no);
        };
        insert_object(score, new_b, PAGE_TYPE, NILINK, 0, |header| {
            ObjData::Page(Page { header, ..old })
        });
    }
    fix_structure(score);
    for (system, old) in [(new_a, rects[0]), (new_b, rects[1])] {
        let Some(ObjData::System(s)) = score.get_mut(system).map(|o| &mut o.data) else {
            continue;
        };
        if let Some(old) = old {
            (s.system_rect.top, s.system_rect.bottom) = (old.top, old.bottom);
        }
    }
    finish_moving(score, &layout, &mut truncated, &made);
    Ok(truncated)
}

/// What is left to do when systems are in their places.
fn finish_moving(
    score: &mut InterpretedScore,
    layout: &Layout,
    truncated: &mut Truncated,
    systems: &[Link],
) {
    let pages = score.walk().filter(|o| is_page(&o.data));
    for page in pages.map(|o| o.index).collect::<Vec<_>>() {
        stack_systems(score, layout, page, false);
    }
    super::barlines::number_measures(score, None);
    for &system in systems {
        fix_measure_widths(score, system);
    }
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    for slur in std::mem::take(&mut truncated.shaped) {
        if there.contains(&slur) {
            super::slurs::reshape_slur(score, slur);
        }
    }
}

/// `MoveSystemUp` and `MoveSystemDown`: move the first system of a page to the end of the
/// page before, or the last to the start of the next. The error is that a page would be left
/// empty.
pub fn move_system(
    score: &mut InterpretedScore,
    system: Link,
    way: Way,
) -> Result<(), CantReformat> {
    let layout = Layout::of(score).ok_or(CantReformat::NoLayout)?;
    let end = system_end(score, system);
    let page = find_left(score, system, is_page).ok_or(CantReformat::NoLayout)?;
    let is_next_to = |link: Link| score.get(link).is_some_and(|o| is_system(&o.data));
    let alone = match way {
        Way::Up => !is_next_to(end),
        Way::Down => find_right(score, page, is_system) == Some(system),
    };
    if alone {
        return Err(CantReformat::OnlySystem);
    }
    // The system that is first on its page until now, or was next to it
    let (to, top_of, new_top) = match way {
        Way::Up => (page, end, system),
        Way::Down => {
            let next = find_right(score, end, is_system).ok_or(CantReformat::NoLayout)?;
            (next, system, next)
        }
    };
    let top = system_rect(score, new_top).top;
    let old = system_rect(score, top_of);
    move_range(score, system, end, to);
    if let Some(ObjData::System(s)) = score.get_mut(top_of).map(|o| &mut o.data) {
        s.system_rect.top = top;
        s.system_rect.bottom = (top as i32 + height_of(&old)) as Ddist;
    }
    fix_structure(score);
    finish_moving(score, &layout, &mut Truncated::default(), &[]);
    Ok(())
}

// ── Reformat ────────────────────────────────────────────────────

/// `Reformat`: rearrange the systems from the one that holds the object `first` to the one
/// that holds `last`.
pub fn reformat(
    score: &mut InterpretedScore,
    first: Link,
    last: Link,
    how: &Reformat,
) -> Result<Reformatted, CantReformat> {
    let layout = Layout::of(score).ok_or(CantReformat::NoLayout)?;
    let mut result = Reformatted::default();
    let system_at = |link: Link| {
        find_left(score, link, is_system).or_else(|| find_right(score, link, is_system))
    };
    let start = system_at(first).ok_or(CantReformat::NoLayout)?;
    let end = system_at(last).ok_or(CantReformat::NoLayout)?;
    let end = system_end(score, end);
    let first_in_score = system_number(score, start) == 1;

    let last_system = |score: &InterpretedScore| {
        let systems = score.walk().filter(|o| is_system(&o.data));
        systems.last().map(|o| o.index)
    };
    let was_short = last_system(score).is_some_and(|s| crate::respace::is_short(score, s));

    let mut start = start;
    if how.systems {
        let truncated = &mut result.truncated;
        if let Some(new) = reformat_systems(score, &layout, how, start, end, truncated)? {
            result.changed = true;
            start = new;
            if first_in_score {
                fix_first_top(score, &layout, how.title_margin);
            }
            let first_page = find_left(score, start, is_page).unwrap_or(NILINK);
            let page_after = page_end(score, left(score, end));
            for link in range(score, first_page, page_after) {
                if score.get(link).is_some_and(|o| is_page(&o.data)) {
                    stack_systems(score, &layout, link, true);
                }
            }
        }
    }
    let anchor = left(score, start);
    let is_there =
        |score: &InterpretedScore, l: &Link| score.get(*l).is_some_and(|o| is_system(&o.data));
    let count = range(score, start, end)
        .iter()
        .filter(|l| is_there(score, l))
        .count();
    let page_after = page_end(score, left(score, end));
    let new_title = first_in_score && title_margin(score) != Some(how.title_margin);
    let truncated = &mut result.truncated;
    result.changed |= reformat_pages(score, &layout, how, start, page_after, truncated)?;
    result.changed |= new_title;
    result.changed |= delete_redundant_meters(score);
    if !result.changed {
        return Ok(result);
    }

    if first_in_score {
        fix_first_top(score, &layout, how.title_margin);
    }
    let pages: Vec<Link> = score
        .walk()
        .filter(|o| is_page(&o.data))
        .map(|o| o.index)
        .collect();
    for page in pages {
        stack_systems(score, &layout, page, false);
    }
    super::barlines::number_measures(score, None);

    let from = right(score, anchor);
    let mut systems = range(score, from, NILINK);
    systems.retain(|l| is_there(score, l));
    for &system in &systems {
        fix_measure_widths(score, system);
    }
    systems.truncate(count);
    let exactly = how.exactly && how.measures.is_some();
    super::clipboard::keep_slurs_flat(score, |score| {
        for system in systems {
            let too_long = exactly && dangles(score, system);
            if how.systems && (how.justify || too_long) {
                // It stays as it is if that is too much.
                let _ = crate::respace::justify_system(score, system);
            }
        }
    });
    if let Some(system) = last_system(score).filter(|_| was_short) {
        crate::respace::set_short(score, system, true);
    }
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    for slur in std::mem::take(&mut result.truncated.shaped) {
        if there.contains(&slur) {
            super::slurs::reshape_slur(score, slur);
        }
    }
    Ok(result)
}

/// `FixFirstSysRectY`.
fn fix_first_top(score: &mut InterpretedScore, layout: &Layout, title_margin: i16) {
    let first = score.walk().find(|o| is_system(&o.data)).map(|o| o.index);
    let Some(ObjData::System(s)) = first.and_then(|l| score.get_mut(l)).map(|o| &mut o.data) else {
        return;
    };
    let height = height_of(&s.system_rect);
    s.system_rect.top = (layout.top + pt2d(title_margin)) as Ddist;
    s.system_rect.bottom = (s.system_rect.top as i32 + height) as Ddist;
}

/// The measures of a system.
pub(crate) fn measures_in(score: &InterpretedScore, system: Link) -> Vec<Link> {
    let all = range(score, right(score, system), system_end(score, system));
    let is_it = |l: &Link| score.get(*l).is_some_and(|o| is_measure(&o.data));
    all.into_iter().filter(is_it).collect()
}

/// `FixMeasRectXs`, for one system.
pub(super) fn fix_measure_widths(score: &mut InterpretedScore, system: Link) {
    let measures = measures_in(score, system);
    let staff_length = staff_length(score, system);
    for (i, &m) in measures.iter().enumerate() {
        let end = measures.get(i + 1).map_or(staff_length, |&n| xd(score, n));
        let width = end - xd(score, m);
        if width > 0 || i + 1 < measures.len() {
            set_width(score, m, width.max(0));
        }
    }
}

/// Whether a system has staves that are not shown.
pub(super) fn has_hidden_staves(score: &InterpretedScore, system: Link) -> bool {
    let staff = find_right(score, system, |d| matches!(d, ObjData::Staff(_)));
    let subs = staff
        .and_then(|l| score.get(l))
        .and_then(|o| score.staffs.get(&o.header.first_sub_obj));
    subs.is_some_and(|v| v.iter().any(|s| !s.visible))
}

/// Set `doc->spacePercent`.
/// `doc->spacePercent`
pub(super) fn space_percent(score: &InterpretedScore) -> i16 {
    match header_i16(score.score_header_raw.as_ref(), SPACE_PERCENT) {
        n if n > 0 => n,
        _ => 100,
    }
}

pub(super) fn set_space_percent(score: &mut InterpretedScore, percent: i16) {
    put_i16(score.score_header_raw.as_mut(), SPACE_PERCENT, percent);
}

/// `StaffLength`.
pub(super) fn staff_length(score: &InterpretedScore, system: Link) -> i32 {
    let staff = find_right(score, system, |d| matches!(d, ObjData::Staff(_)));
    let subs = staff
        .and_then(|l| score.get(l))
        .and_then(|o| score.staffs.get(&o.header.first_sub_obj));
    let first = subs.and_then(|v| v.first());
    first.map_or(0, |s| s.staff_right as i32 - s.staff_left as i32)
}

/// `DanglingContent`: whether a system's last object is beyond its right end.
pub(super) fn dangles(score: &InterpretedScore, system: Link) -> bool {
    let inside = range(score, right(score, system), system_end(score, system));
    let placed = inside.into_iter().rev().find(|&l| {
        matches!(
            score.get(l).map(|o| &o.data),
            Some(ObjData::Sync(_) | ObjData::Measure(_) | ObjData::GrSync(_) | ObjData::Clef(_))
        )
    });
    let Some(last) = placed else { return false };
    let bar = measure_of(score, last).filter(|&m| m != last);
    let at = xd(score, last) + bar.map_or(0, |m| xd(score, m));
    let rect = system_rect(score, system);
    at > rect.right as i32 - rect.left as i32 + RIGHT_END_SLOP
}
