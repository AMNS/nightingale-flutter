//! Respace a measure after an edit, inside its existing system.
//!
//! Port of `RespaceBars` and its helpers (OG `CFilesBoth/SpaceHighLevel.cp`) for
//! one measure.
//!
//! OG asks whether to reformat when a system overflows; here the system is always
//! squeezed, which is what OG does if the user declines.

use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::{get_context_at, main_staff};
use crate::defs::WHOLEMR_L_DUR;
use crate::draw::draw_object::resolve_graphic_font;
use crate::draw::view::GraphMode;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, ATimeSig, GraphicType, PsMeasType};
use crate::render::text_width::text_width;
use crate::space_time::{
    clef_width_right, f_ideal_space_by_map, grsync_width_left, grsync_width_right,
    keysig_width_right, measure_width_left, measure_width_right, stdist_to_ddist, sync_width_left,
    sync_width_right, NoteWidthInfo, SpacingConfig, EMPTY_MEAS_WIDTH, IDEAL_SPACE_MAP,
    STD_LINEHT_F,
};
use crate::time_stamps::{calc_note_l_dur, end_meas_search, measure_spine};
use std::collections::{BTreeMap, BTreeSet};

/// Offset of `spaceMap` in the N103/N105 score header: nine longs, in STDIST.
const SPACE_MAP_OFFSET: usize = 1596;

/// The document's spacing table, or the default one if it has none.
fn space_map(score: &InterpretedScore) -> [f32; 9] {
    let mut map = IDEAL_SPACE_MAP.map(|s| s * STD_LINEHT_F);
    if let Some(bytes) = score
        .score_header_raw
        .as_ref()
        .and_then(|h| h.get(SPACE_MAP_OFFSET..SPACE_MAP_OFFSET + 36))
    {
        let stored: Vec<i32> = bytes
            .chunks(4)
            .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        if stored.iter().all(|&s| s > 0 && s < 10_000) {
            for (slot, s) in map.iter_mut().zip(stored) {
                *slot = s as f32;
            }
        }
    }
    map
}

/// The spacing tables that come with Nightingale (its 'SPTB' resources) after its own: their
/// numbers, names and the space for each duration from a 128th to a breve, in hundredths of a
/// space
pub(crate) const SPACE_TABLES: [(i16, &str, [i32; 9]); 7] = [
    (
        0,
        "(Nightingale's own)",
        [62, 100, 162, 250, 375, 550, 800, 1150, 1625],
    ),
    (
        131,
        "Ross & Gomberg",
        [62, 100, 162, 225, 300, 400, 525, 775, 1150],
    ),
    (
        132,
        "Fibonacci",
        [62, 100, 162, 262, 425, 687, 1112, 1800, 2912],
    ),
    (
        134,
        "Proportional",
        [40, 80, 160, 320, 640, 1280, 2560, 5120, 10240],
    ),
    (
        135,
        "Renaissance",
        [40, 40, 62, 100, 162, 240, 350, 500, 700],
    ),
    (
        136,
        "Pop/size 5",
        [20, 40, 80, 160, 320, 640, 1280, 2560, 5120],
    ),
    (
        137,
        "Pop/size 1",
        [13, 26, 52, 104, 208, 416, 832, 1664, 3328],
    ),
];

/// `FillSpaceMap`: what a score with one of these tables has as its `spaceMap`
pub(crate) fn space_table(number: i16) -> [i32; 9] {
    let table = SPACE_TABLES.iter().skip(1).find(|t| t.0 == number);
    match table {
        Some((_, _, map)) => map.map(|s| (8.0 * s as f64 / 100.0) as i32),
        None => IDEAL_SPACE_MAP.map(|s| (s * STD_LINEHT_F) as i32),
    }
}

/// Whether noteheads are graphs, which are of other widths.
pub(crate) fn has_graphs(score: &InterpretedScore) -> bool {
    GraphMode::of(score) == GraphMode::NoteheadGraphs
}

pub(crate) fn width_info(n: &ANote, graph: bool) -> NoteWidthInfo {
    NoteWidthInfo {
        l_dur: n.header.sub_type,
        ndots: n.ndots,
        rest: n.rest,
        beamed: n.beamed,
        stem_up: n.ystem < n.yd,
        x_move_dots: n.x_move_dots,
        acc: n.accident,
        xmove_acc: n.xmove_acc,
        courtesy_acc: n.courtesy_acc != 0,
        note_to_left: n.other_stem_side && n.ystem > n.yd,
        note_to_right: n.other_stem_side && n.ystem <= n.yd,
        graph,
    }
}

fn xd_of(score: &InterpretedScore, link: Link) -> i32 {
    score.get(link).map_or(0, |o| o.header.xd as i32)
}

fn set_xd(score: &mut InterpretedScore, link: Link, xd: i32) {
    if let Some(o) = score.get_mut(link) {
        o.header.xd = xd.clamp(Ddist::MIN as i32, Ddist::MAX as i32) as Ddist;
    }
}

/// Links of the objects from `start` up to, not including, `end`.
fn range(score: &InterpretedScore, start: Link, end: Link) -> Vec<Link> {
    let mut links = Vec::new();
    let mut cur = start;
    while let Some(obj) = score.get(cur).filter(|_| cur != end) {
        links.push(cur);
        cur = obj.header.right;
    }
    links
}

/// `FIDEAL_RESOLVE`: spacing is worked out in tenths of an STDIST.
const FINE: i32 = 10;
/// `STD_LINEHT`.
const LINE: i16 = 8;
/// `config.minRSpace_KSTS_N` in the 5.6 application's CNFG resource, in STDIST.
const MIN_SPACE_AFTER_SIGNATURE: i16 = 10;

/// How an object takes part in spacing (`justType` in OG's `objTable`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Just {
    /// `J_IT`: in time order across all staves.
    Ordered,
    /// `J_IP`: goes just before what follows it on its staves.
    Before,
}

/// What an object takes up on one staff, in STDIST: `SymWidthLeft`, `SymWidthRight`.
#[derive(Debug, Clone, Copy, Default)]
struct Extent {
    left: i16,
    right: i16,
}

/// `SPACETIMEINFO`, and the object's widths.
struct Item {
    just: Just,
    /// Has notes, normal or grace.
    has_notes: bool,
    is_sync: bool,
    is_signature: bool,
    dur: i32,
    frac: f32,
    staves: BTreeMap<i8, Extent>,
    /// What its lyrics and arpeggio signs need
    graphics: BTreeMap<i8, Extent>,
}

impl Item {
    /// The widths for `ANYONE`.
    fn widest(&self) -> Extent {
        self.staves.values().fold(Extent::default(), |a, b| Extent {
            left: a.left.max(b.left),
            right: a.right.max(b.right),
        })
    }
}

/// Widths of the notes of a sync, by staff.
fn sync_extents(score: &InterpretedScore, notes: &[ANote]) -> BTreeMap<i8, Extent> {
    let graphs = has_graphs(score);
    let mut staves: BTreeMap<i8, Vec<&ANote>> = BTreeMap::new();
    for n in notes {
        staves.entry(n.header.staffn).or_default().push(n);
    }
    let extents = staves.into_iter().map(|(staffn, on_staff)| {
        let widths: Vec<_> = on_staff
            .iter()
            .map(|n| {
                // A chord's stem belongs to one of its notes.
                let mut chord = on_staff.iter().filter(|m| m.voice == n.voice);
                let stem_down = chord.any(|m| m.ystem > m.yd);
                NoteWidthInfo {
                    note_to_left: n.other_stem_side && stem_down,
                    note_to_right: n.other_stem_side && !stem_down,
                    ..width_info(n, graphs)
                }
            })
            .collect();
        let extent = Extent {
            left: sync_width_left(&widths),
            right: sync_width_right(&widths, false),
        };
        let signs = on_staff.iter().filter_map(|n| beside(score, n));
        let extent = signs.fold(extent, |all, (left, right)| Extent {
            // Beyond the accidentals
            left: all.left.max(left + if left > 0 { extent.left } else { 0 }),
            right: all.right.max(right),
        });
        (staffn, extent)
    });
    extents.collect()
}

/// How far to the left of a note, and to the right of its left edge, there are signs that OG doesn't have,
/// such as a scoop or a fall
fn beside(score: &InterpretedScore, note: &ANote) -> Option<(i16, i16)> {
    /// A notehead, as `sync_width_right` has it
    const HEAD: f32 = 4.0 / 3.0;
    let mods = score.modnrs.get(&note.first_mod);
    let mods = mods.filter(|_| note.first_mod != 0).into_iter().flatten();
    let std = |spaces: f32| (spaces * crate::space_time::STD_LINEHT as f32).ceil() as i16;
    let all = mods.filter(|m| m.visible).filter_map(|m| {
        let (left, right) = crate::draw::draw_ornament::beside(m)?;
        let moved = m.xstd as i16 - crate::obj_types::XSTD_OFFSET as i16;
        let right = if right > 0.0 {
            std(HEAD + right) + moved
        } else {
            0
        };
        let left = if left > 0.0 { std(left) - moved } else { 0 };
        Some((left, right))
    });
    all.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
}

/// Widths of any object that is not attached to another, by staff.
fn extents(score: &InterpretedScore, link: Link) -> BTreeMap<i8, Extent> {
    let Some(obj) = score.get(link) else {
        return BTreeMap::new();
    };
    let key = &obj.header.first_sub_obj;
    let on = |staffn: i8, left: i16, right: i16| (staffn, Extent { left, right });
    match &obj.data {
        ObjData::Sync(_) => {
            let notes = score.notes.get(key).map_or(&[][..], |v| v);
            sync_extents(score, notes)
        }
        ObjData::GrSync(_) => {
            let notes = score.grnotes.get(key).map_or(&[][..], |v| v);
            let mut staves: BTreeMap<i8, Vec<NoteWidthInfo>> = BTreeMap::new();
            for n in notes {
                let on_staff = staves.entry(n.header.staffn).or_default();
                on_staff.push(width_info(n, false));
            }
            let widths = staves.into_iter();
            widths
                .map(|(s, w)| on(s, grsync_width_left(&w), grsync_width_right(&w, false)))
                .collect()
        }
        ObjData::Clef(_) => {
            let subs = score.clefs.get(key).into_iter().flatten();
            subs.map(|c| on(c.header.staffn, 0, clef_width_right(c.small != 0)))
                .collect()
        }
        ObjData::KeySig(_) => {
            let subs = score.keysigs.get(key).into_iter().flatten();
            subs.map(|k| {
                // A signature that cancels another shows that many naturals.
                let n = match k.ks_info.n_ks_items {
                    n if n > 0 => n,
                    _ => k.header.sub_type.max(0),
                };
                // OG gives one of no accidentals the width of one.
                on(k.header.staffn, 0, keysig_width_right(n.max(1) as u8))
            })
            .collect()
        }
        ObjData::TimeSig(_) => {
            let subs = score.timesigs.get(key).into_iter().flatten();
            subs.map(|t| on(t.header.staffn, 0, timesig_width(t)))
                .collect()
        }
        ObjData::Measure(_) => {
            let subs = score.measures.get(key).map_or(&[][..], |v| v);
            let kind = subs.first().map_or(0, |m| m.header.sub_type as u8);
            let (left, right) = (measure_width_left(kind), measure_width_right(kind));
            subs.iter()
                .map(|m| on(m.header.staffn, left, right))
                .collect()
        }
        ObjData::PsMeas(_) => {
            let subs = score.psmeas_subs.get(key).map_or(&[][..], |v| v);
            const FINAL_DOUBLE: i8 = PsMeasType::PsmFinalDbl as i8;
            let right = match subs.first().map(|m| m.header.sub_type) {
                Some(FINAL_DOUBLE) => LINE,
                _ => LINE / 2,
            };
            subs.iter()
                .map(|m| on(m.header.staffn, LINE / 8, right))
                .collect()
        }
        ObjData::RptEnd(_) => {
            let subs = score.rptend_subs.get(key).into_iter().flatten();
            subs.map(|r| on(r.header.staffn, LINE / 2, 5 * LINE / 2))
                .collect()
        }
        ObjData::Spacer(s) => {
            let staves = crate::draw::helpers::count_staves(score) as i8;
            (1..=staves).map(|n| on(n, 0, s.sp_width)).collect()
        }
        _ => BTreeMap::new(),
    }
}

fn timesig_width(t: &ATimeSig) -> i16 {
    const C_TIME: i8 = 2;
    const CUT_TIME: i8 = 3;
    match t.header.sub_type {
        C_TIME | CUT_TIME => 2 * LINE,
        _ => crate::meter::width(t),
    }
}

/// Ideal positions of the objects in a measure, and its width, in STDIST. Those
/// attached to others are left out.
///
/// `Respace1Bar`. The object that ends the measure is the last item, so the last
/// note gets the space its duration calls for.
pub fn measure_positions(score: &InterpretedScore, measure: Link) -> (Vec<(Link, i16)>, i16) {
    let percent = match score.get(measure).map(|o| &o.data) {
        Some(ObjData::Measure(m)) if m.space_percent > 0 => m.space_percent as i32,
        _ => 100,
    };
    positions_at(score, measure, percent)
}

/// `measure_positions`, with `percent` of the normal space for durations.
fn positions_at(score: &InterpretedScore, measure: Link, percent: i32) -> (Vec<(Link, i16)>, i16) {
    let config = SpacingConfig {
        sp_after_bar: crate::prefs::with(|p| p.engraving.space_after_bar) as i16,
        ..SpacingConfig::SHIPPED
    };
    let bar_right = extents(score, measure)
        .values()
        .next()
        .map_or(0, |e| e.right);
    let min_width = bar_right + config.sp_after_bar + EMPTY_MEAS_WIDTH;
    let spine = measure_spine(score, measure);
    if spine.is_empty() {
        return (Vec::new(), min_width);
    }

    let mut items: Vec<Item> = Vec::new();
    for item in &spine {
        let data = score.get(item.link).map(|o| &o.data);
        let is_signature = matches!(data, Some(ObjData::KeySig(_) | ObjData::TimeSig(_)));
        let goes_before =
            is_signature || matches!(data, Some(ObjData::Clef(_) | ObjData::GrSync(_)));
        items.push(Item {
            just: if goes_before {
                Just::Before
            } else {
                Just::Ordered
            },
            has_notes: item.is_sync || matches!(data, Some(ObjData::GrSync(_))),
            is_sync: item.is_sync,
            is_signature,
            dur: item.dur,
            frac: item.frac,
            staves: extents(score, item.link),
            graphics: BTreeMap::new(),
        });
    }
    let end = end_meas_search(score, measure);
    let graphics = graphic_extents(score, measure, end);
    for ((sync, staffn), extent) in graphics {
        let at = spine.iter().position(|s| s.link == sync);
        let own = at.and_then(|i| items[i].graphics.get_mut(&staffn));
        match (own, at) {
            (Some(own), _) => {
                own.left = own.left.max(extent.left);
                own.right = own.right.max(extent.right);
            }
            (None, Some(i)) => drop(items[i].graphics.insert(staffn, extent)),
            _ => {}
        }
    }
    items.push(Item {
        just: Just::Ordered,
        has_notes: false,
        is_sync: false,
        is_signature: false,
        dur: 0,
        frac: 1.0,
        staves: extents(score, end),
        graphics: BTreeMap::new(),
    });

    let map = space_map(score);
    let scale = percent as f32 / 100.0;
    let mut before = vec![0; items.len()];
    let after_bar = if items[0].is_sync {
        config.sp_after_bar
    } else {
        config.min_sp_after_bar
    };
    before[0] = fine(bar_right + after_bar);
    let mut previous: Option<&Item> = None;
    for (i, item) in items.iter().enumerate() {
        if item.just == Just::Ordered {
            if let Some(p) = previous.filter(|_| i > 0) {
                let ideal = (scale * f_ideal_space_by_map(p.dur, &map)) as i32;
                before[i] = (p.frac * ideal as f32) as i32;
            }
            previous = Some(item);
        }
    }
    widen_for_ordered(&items, &mut before, &config);
    let links: Vec<Link> = spine.iter().map(|s| s.link).collect();
    widen_for_ledgers(score, &links, &mut before);
    let mut at = Vec::new();
    let mut x = 0;
    for b in &before {
        x += b;
        at.push(x);
    }
    make_room_before(&items, &mut before, &mut at, &config);

    let mut positions = at.iter().map(|p| (p / FINE) as i16);
    let objects = spine.iter().map(|s| s.link).zip(positions.by_ref());
    let objects = objects.collect();
    let width = (at[at.len() - 1] / FINE) as i16;
    (objects, width.max(min_width))
}

/// `STD2F`.
fn fine(std: i16) -> i32 {
    std as i32 * FINE
}

/// `ConsiderITWidths`: keep the ordered objects of each staff from overlapping.
fn widen_for_ordered(items: &[Item], before: &mut [i32], config: &SpacingConfig) {
    // Space since the last object on each staff, and what that object takes up.
    // A staff not in the map has had none.
    let mut on_staff: BTreeMap<i8, (i32, i16)> = BTreeMap::new();
    let mut x = 0;
    let last = items.len() - 1;
    for (i, item) in items.iter().enumerate() {
        if item.just != Just::Ordered {
            continue;
        }
        x += before[i];
        let extent = |staffn: &i8, own: &Extent| {
            let more = item.graphics.get(staffn).copied().unwrap_or_default();
            (own.left.max(more.left), own.right.max(more.right))
        };
        for (staffn, own) in &item.staves {
            let (since, right) = on_staff.get(staffn).copied().unwrap_or((0, 0));
            let gap = match i {
                0 => config.min_sp_after_bar,
                i if i == last => config.min_sp_before_bar,
                _ => config.min_r_space,
            };
            let needed = fine(right + extent(staffn, own).0 + gap) - (x - since);
            if needed > 0 {
                before[i] += needed;
                x += needed;
            }
        }
        for (staffn, own) in &item.staves {
            on_staff.insert(*staffn, (x, extent(staffn, own).1));
        }
    }
}

/// `SyncGraphicWidthLR`: the room that lyrics and arpeggio signs need on both sides of where
/// their syncs are, by sync and staff
fn graphic_extents(
    score: &InterpretedScore,
    measure: Link,
    end: Link,
) -> BTreeMap<(Link, i8), Extent> {
    /// Half of `config.minLyricRSpace`: what is next to it has the other half.
    const APART: i16 = 2;
    let mut all: BTreeMap<(Link, i8), Extent> = BTreeMap::new();
    for link in range(score, measure, end) {
        let Some(obj) = score.get(link) else { continue };
        let ObjData::Graphic(g) = &obj.data else {
            continue;
        };
        let is = |kind: GraphicType| g.graphic_type == kind as i8;
        if !is(GraphicType::GrLyric) && !is(GraphicType::GrArpeggio) {
            continue;
        }
        let Some(ObjData::Sync(_)) = score.get(g.first_obj).map(|o| &o.data) else {
            continue;
        };
        let key = score
            .get(g.first_obj)
            .map_or(NILINK, |o| o.header.first_sub_obj);
        let staffn = g.ext_header.staffn;
        // `SyncVoiceOnStaff`: only those of the first voice there
        let notes = score.notes.get(&key).into_iter().flatten();
        let first = { notes }.find(|n| n.header.staffn == staffn);
        if first.is_none_or(|n| n.voice != g.voice) {
            continue;
        }
        let ctx = get_context_at(score, g.first_obj, staffn);
        let space = (ctx.staff_height / (ctx.staff_lines as Ddist - 1).max(1)).max(1);
        let std = |d: i32| (d * LINE as i32 / space as i32) as i16;
        let xd = obj.header.xd as i32;
        let (left, right) = if is(GraphicType::GrLyric) {
            let string = score.graphic_strings.get(&obj.header.first_sub_obj);
            let text = string.map_or("", |s| s).trim_matches('\0');
            let font = resolve_graphic_font(g, score, &GraphicType::GrLyric, space);
            let width = (text_width(text, &font).round() * 16.0) as i32;
            // `AllowOverlap`: hyphens and extenders can go below what follows.
            let ends = |c: char| c.is_whitespace() || ":;.,?".contains(c) && c != '\u{A0}';
            let last = text.trim_end_matches(ends).chars().next_back();
            let is_open = matches!(last, Some('-' | '_' | '\u{A0}'));
            (-xd, if is_open { 0 } else { width + xd })
        } else {
            ((-xd).max(0), xd.max(0))
        };
        let extent = all.entry((g.first_obj, staffn)).or_default();
        extent.left = extent.left.max(std(left));
        extent.right = extent.right.max(std(right));
    }
    for e in all.values_mut() {
        e.left += if e.left > 0 { APART } else { 0 };
        e.right += if e.right > 0 { APART } else { 0 };
    }
    all
}

/// `ConsiderLedgerLines`, new in 6.0: a bit more space where ledger lines would touch those of
/// what is before.
fn widen_for_ledgers(score: &InterpretedScore, links: &[Link], before: &mut [i32]) {
    /// `CONSEC_LEDGER_SPACE`
    const MORE: i32 = FINE * (2 * LINE as i32 / 3);
    // The staves that have some above, and below
    let ledgers = |link: Link| -> [BTreeSet<i8>; 2] {
        let mut on = [BTreeSet::new(), BTreeSet::new()];
        let Some(ObjData::Sync(_)) = score.get(link).map(|o| &o.data) else {
            return on;
        };
        let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
        let notes = score.notes.get(&key).map_or(&[][..], |v| v);
        // Accidentals make room enough.
        if notes.iter().any(|n| n.accident != 0) {
            return on;
        }
        for n in notes.iter().filter(|n| !n.rest) {
            let ctx = get_context_at(score, link, n.header.staffn);
            let height = ctx.staff_height as i32;
            let space = (height / (ctx.staff_lines as i32 - 1).max(1)).max(1);
            // The first ledger line is a space away from the staff.
            if n.yd as i32 <= -space {
                on[0].insert(n.header.staffn);
            }
            if n.yd as i32 >= height + space {
                on[1].insert(n.header.staffn);
            }
        }
        on
    };
    let all: Vec<_> = links.iter().map(|&l| ledgers(l)).collect();
    for (i, pair) in all.windows(2).enumerate() {
        if (0..2).any(|side| !pair[0][side].is_disjoint(&pair[1][side])) {
            before[i + 1] += MORE;
        }
    }
}

/// `ConsiderIPWidths`: clefs, signatures and grace notes go as close as they can to
/// what follows them. Make more room if they need it on some staff.
fn make_room_before(items: &[Item], before: &mut [i32], at: &mut [i32], config: &SpacingConfig) {
    let goes_before = |i: usize| items[i].just == Just::Before;
    if !(0..items.len()).any(goes_before) {
        return;
    }
    let mut after = vec![0; items.len()];
    for i in (0..items.len()).filter(|&i| goes_before(i)) {
        let widest = items[i].widest();
        if i == 0 {
            before[0] = before[0].max(fine(widest.left + config.min_sp_after_bar));
        } else {
            before[i] = fine(widest.left + config.min_r_space);
        }
        // Signatures need extra space before notes.
        let extra = if items[i].is_signature && items[i + 1].has_notes {
            MIN_SPACE_AFTER_SIGNATURE
        } else {
            0
        };
        after[i] = fine(widest.right + extra);
    }

    // IPMarginWidth: what the second takes up to its left, on the first's staves.
    let margin = |first: usize, second: usize| {
        let staves = items[first].staves.keys();
        let lefts = staves.filter_map(|s| items[second].staves.get(s).map(|e| e.left));
        fine(lefts.max().unwrap_or(0))
    };

    let staves: BTreeSet<i8> = items
        .iter()
        .flat_map(|i| i.staves.keys())
        .copied()
        .collect();
    for s in staves {
        for i in 1..items.len() {
            if goes_before(i) || !goes_before(i - 1) {
                continue;
            }
            // IPGroupWidth. OG stops at the first that isn't on this staff, and so has no room for
            // a meter before grace notes on two staves.
            let group = (0..i).rev().take_while(|&j| goes_before(j));
            let group: Vec<usize> = group
                .filter(|&j| items[j].staves.contains_key(&s))
                .collect();
            if group.is_empty() {
                continue;
            }
            let width: i32 = group.iter().map(|&j| before[j] + after[j]).sum();
            let previous = (0..i).rev().find_map(|j| {
                let extent = items[j].staves.get(&s).filter(|_| !goes_before(j))?;
                Some(at[j] + fine(extent.right))
            });
            let room = at[i] - previous.unwrap_or(0) - margin(i - 1, i);
            if width > room {
                at[i..].iter_mut().for_each(|x| *x += width - room);
            }
        }
    }

    // Each goes as far right as what comes after it on its staves lets it. Those that share no
    // staff can be at the same place. OG looks only at the one after it for that, and puts grace
    // notes of another staff to the left of those.
    let mut run = items.len() - 1;
    for i in (0..items.len() - 1).rev() {
        if !goes_before(i) {
            run = i;
            continue;
        }
        let shares = |j: usize| {
            let mut own = items[i].staves.keys();
            own.any(|s| items[j].staves.contains_key(s))
        };
        let limits = (i + 1..run).filter(|&j| shares(j)).chain([run]);
        let limits = limits.map(|j| at[j] - margin(i, j));
        at[i] = limits.min().unwrap_or(0) - after[i];
    }
}

/// The room a system's last measure needs, in DDIST: that of its contents or, if it
/// has none, of its barline. `MeasJustWidth` and `MeasOccupiedWidth` (OG DSUtils.cp).
pub(crate) fn meas_just_width(score: &InterpretedScore, measure: Link, staff_height: Ddist) -> i32 {
    let to_ddist = |std: i16| stdist_to_ddist(std as f32, staff_height) as i32;
    if let Some(last) = measure_spine(score, measure).last() {
        // SymLikelyWidthRight: as much as its duration calls for, or it needs itself
        let own = extents(score, last.link).values().map(|e| e.right).max();
        let width = match last.is_sync {
            true => ideal_space_after(score, measure, last.link).max(heads_width(score, last.link)),
            false => own.unwrap_or(0),
        };
        return xd_of(score, last.link) + to_ddist(width);
    }
    let subs = score
        .get(measure)
        .and_then(|o| score.measures.get(&o.header.first_sub_obj));
    let bar_type = subs.and_then(|v| v.first()).map(|m| m.header.sub_type);
    bar_type
        .map_or(0, |t| to_ddist(measure_width_right(t as u8)))
        .max(1)
}

/// `IdealSpace` for the longest note or rest of a sync, with its measure's spacing.
fn ideal_space_after(score: &InterpretedScore, measure: Link, sync: Link) -> i16 {
    let percent = match score.get(measure).map(|o| &o.data) {
        Some(ObjData::Measure(m)) if m.space_percent > 0 => m.space_percent as f32,
        _ => 100.0,
    };
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get(&key).into_iter().flatten();
    let durations = notes.map(|n| calc_note_l_dur(score, n, sync));
    let space = f_ideal_space_by_map(durations.max().unwrap_or(0), &space_map(score));
    ((percent / 100.0 * space) as i32 / FINE) as i16
}

/// `SymWidthRight` of a sync without what is to the right of its noteheads.
fn heads_width(score: &InterpretedScore, sync: Link) -> i16 {
    let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
    let notes = score.notes.get(&key).map_or(&[][..], |v| v);
    let mut staves: BTreeMap<i8, Vec<NoteWidthInfo>> = BTreeMap::new();
    for n in notes {
        let stem_down = notes.iter().any(|m| m.voice == n.voice && m.ystem > m.yd);
        staves
            .entry(n.header.staffn)
            .or_default()
            .push(NoteWidthInfo {
                note_to_right: n.other_stem_side && !stem_down,
                ..width_info(n, has_graphs(score))
            });
    }
    let widths = staves.values().map(|w| sync_width_right(w, true));
    widths.max().unwrap_or(0)
}

/// Respace the measure that starts at `measure`, and fit its system around it.
pub fn respace_measure(score: &mut InterpretedScore, measure: Link) {
    respace_measures(score, measure, measure);
}

/// Respace the measure of a note that got or lost a modifier, if it is one that is beside the note
pub(crate) fn make_room_beside(score: &mut InterpretedScore, sync: Link, code: u8) {
    use crate::ornaments::{is_bend, MOD_FALL, MOD_PLOP};
    let is_beside = (MOD_FALL..=MOD_PLOP).contains(&code) || is_bend(code);
    let measure = crate::time_stamps::measure_of(score, sync).filter(|_| is_beside);
    if let Some(measure) = measure {
        respace_measure(score, measure);
    }
}

/// `doc->autoRespace`, in the score header: whether to respace whatever changes.
const AUTO_RESPACE: usize = 1588;

pub fn is_automatic(score: &InterpretedScore) -> bool {
    let raw = score.score_header_raw.as_ref();
    let raw = raw.filter(|h| h.len() == crate::doc_types::SCORE_HDR_SIZE_N105);
    raw.is_none_or(|h| h[AUTO_RESPACE] != 0)
}

pub fn set_automatic(score: &mut InterpretedScore, on: bool) {
    let raw = score.score_header_raw.as_mut();
    let flag = raw.and_then(|h| h.get_mut(AUTO_RESPACE));
    if let Some(flag) = flag.filter(|f| (**f != 0) != on) {
        *flag = on as u8;
    }
}

/// `RespaceBars`: respace the measures of one system from `first` to `last`, and fit
/// the system around them. Each keeps its own `space_percent`, and a new one gets the first's. In OG
/// all get that, so that others suddenly are wider or narrower (its issue 164).
pub fn respace_measures(score: &mut InterpretedScore, first: Link, last: Link) {
    if !is_automatic(score) {
        return;
    }
    let Some(ObjData::Measure(m)) = score.get(first).map(|o| &o.data) else {
        return;
    };
    let usual = match m.space_percent {
        p if p > 0 => p,
        _ => 100,
    };
    let staff_height = get_context_at(score, first, main_staff(score)).staff_height;
    let mut widths = Vec::new();
    let mut measure = first;
    loop {
        let percent = match score.get(measure).map(|o| &o.data) {
            Some(ObjData::Measure(m)) if m.space_percent > 0 => m.space_percent,
            _ => usual,
        };
        let (positions, width) = positions_at(score, measure, percent as i32);
        let width = stdist_to_ddist(width as f32, staff_height) as i32;
        for (link, at) in positions {
            set_xd(score, link, stdist_to_ddist(at as f32, staff_height) as i32);
        }
        if let Some(ObjData::Measure(m)) = score.get_mut(measure).map(|o| &mut o.data) {
            m.space_percent = percent;
        }
        // As in OG (which has a FIXME for it), squeezing the system afterwards can
        // leave these rests off center.
        center_whole_meas_rests(score, measure, width, staff_height);
        widths.push((measure, width));
        let next = end_meas_search(score, measure);
        let is_measure = matches!(score.get(next).map(|o| &o.data), Some(ObjData::Measure(_)));
        if measure == last || !is_measure {
            break;
        }
        measure = next;
    }
    fit_system(score, &widths, staff_height, true);
}

/// `RespaceBars` for the Respace command: give the measures of one system from `first` to
/// `last` `percent` of normal spacing. Returns whether the system is now too long; it is
/// left so.
pub fn respace_to(score: &mut InterpretedScore, measures: &[Link], percent: i16) -> bool {
    let Some(&first) = measures.first() else {
        return false;
    };
    let staff_height = get_context_at(score, first, main_staff(score)).staff_height;
    let mut widths = Vec::new();
    for &measure in measures {
        let (positions, width) = positions_at(score, measure, percent as i32);
        let width = stdist_to_ddist(width as f32, staff_height) as i32;
        for (link, at) in positions {
            set_xd(score, link, stdist_to_ddist(at as f32, staff_height) as i32);
        }
        if let Some(ObjData::Measure(m)) = score.get_mut(measure).map(|o| &mut o.data) {
            m.space_percent = percent;
        }
        center_whole_meas_rests(score, measure, width, staff_height);
        widths.push((measure, width));
    }
    fit_system(score, &widths, staff_height, false)
}

/// The width that a system has for its staves: it is wider than them by a line space, OG's
/// `ExtraSysWidth`.
fn whole_width(score: &InterpretedScore, system: Link) -> Option<i32> {
    let ObjData::System(s) = &score.get(system)?.data else {
        return None;
    };
    let first = *crate::edit::reformat::measures_in(score, system).first()?;
    let line_space = get_context_at(score, first, main_staff(score)).staff_height as i32 / 4;
    Some(s.system_rect.right as i32 - s.system_rect.left as i32 - line_space)
}

/// The Staff object of a system
fn staff_of(score: &InterpretedScore, system: Link) -> Option<Link> {
    let all = range(score, score.get(system)?.header.right, NILINK);
    let is_it = |l: &Link| matches!(score.get(*l).map(|o| &o.data), Some(ObjData::Staff(_)));
    all.into_iter().find(is_it)
}

/// Whether a system's staves end before the margin, with the music
/// (<https://github.com/AMNS/Nightingale/issues/127>). Ones that are an interline space or two
/// too short are in some old files.
pub fn is_short(score: &InterpretedScore, system: Link) -> bool {
    let staff = staff_of(score, system).and_then(|l| score.get(l));
    let staff = staff.and_then(|o| score.staffs.get(&o.header.first_sub_obj)?.first());
    let whole = whole_width(score, system);
    staff.zip(whole).is_some_and(|(s, whole)| {
        (s.staff_right - s.staff_left) as i32 + s.staff_height as i32 / 2 < whole
    })
}

/// Undo `justify_system` for one that was stretched: give it the spacing of the system before
/// it, or the normal one.
pub fn relax(score: &mut InterpretedScore, system: Link) {
    let percent_of = |m: Option<&Link>| match score.get(*m?).map(|o| &o.data) {
        Some(ObjData::Measure(m)) if m.space_percent > 0 => Some(m.space_percent),
        _ => None,
    };
    let measures = crate::edit::reformat::measures_in(score, system);
    let all = score.walk().take_while(|o| o.index != system);
    let before = all.filter(|o| matches!(o.data, ObjData::Measure(_))).last();
    let percent = percent_of(before.map(|o| o.index).as_ref()).unwrap_or(100);
    if percent_of(measures.first()).is_some_and(|now| now > percent) {
        crate::edit::clipboard::keep_slurs_flat(score, |score| {
            respace_to(score, &measures, percent);
        });
    }
}

/// Let a system's staves end with its music, or at the margin.
pub fn set_short(score: &mut InterpretedScore, system: Link, short: bool) {
    let measures = crate::edit::reformat::measures_in(score, system);
    let (Some(whole), Some(&last)) = (whole_width(score, system), measures.last()) else {
        return;
    };
    let staff_height = get_context_at(score, last, main_staff(score)).staff_height;
    let music = xd_of(score, last) + meas_just_width(score, last, staff_height);
    let width = if short { music.min(whole) } else { whole };
    let staff = staff_of(score, system).and_then(|l| score.get(l));
    let Some(key) = staff.map(|o| o.header.first_sub_obj) else {
        return;
    };
    for s in score.staffs.get_mut(&key).into_iter().flatten() {
        s.staff_right = s.staff_left + width as Ddist;
    }
}

/// `SysJustFact`: how much a system's measures have to be stretched to fill it, and the
/// width of its staves and of its last measure. `None` if it has no barline but the first.
pub fn just_factor(score: &InterpretedScore, system: Link) -> Option<(f64, i32, i32)> {
    let measures = crate::edit::reformat::measures_in(score, system);
    let (&first, &last) = (measures.first()?, measures.last()?);
    if first == last {
        return None;
    }
    let context = get_context_at(score, first, main_staff(score));
    let staff_width = (context.staff_right - context.staff_left) as i32;
    let last_width = meas_just_width(score, last, context.staff_height);
    let start = xd_of(score, first);
    let now = xd_of(score, last) + last_width - start;
    let factor = (staff_width - start) as f64 / now.max(1) as f64;
    Some((factor, staff_width, last_width))
}

/// `MAXSPACE`: the widest spacing there can be, in percent of normal.
pub const MAX_SPACE: i32 = 500;

/// `JustifySystem` and `StretchToSysEnd`: stretch or squeeze a system's measures to fill it.
/// Returns whether it has any. The error is how many percent of normal would be needed, if
/// that is too much.
pub fn justify_system(score: &mut InterpretedScore, system: Link) -> Result<bool, i32> {
    if is_short(score, system) {
        set_short(score, system, false);
    }
    let Some((factor, staff_width, last_width)) = just_factor(score, system) else {
        return Ok(false);
    };
    if factor * 100.0 > MAX_SPACE as f64 {
        return Err((factor * 100.0) as i32);
    }
    // In tenths of a percent, as in OG
    let factor = (factor * 1000.0) as i64;
    let stretch = |x: i32| (x as i64 * factor / 1000) as i32;
    let measures = crate::edit::reformat::measures_in(score, system);
    let (last, others) = measures.split_last().expect("there are two");
    let start = xd_of(score, measures[0]);
    for &m in others {
        set_xd(score, m, stretch(xd_of(score, m) - start) + start);
        let inside = score.get(m).map_or(NILINK, |o| o.header.right);
        for link in range(score, inside, end_meas_search(score, m)) {
            set_xd(score, link, stretch(xd_of(score, link)));
        }
        if let Some(ObjData::Measure(d)) = score.get_mut(m).map(|o| &mut o.data) {
            d.space_percent = stretch(d.space_percent as i32) as i16;
        }
    }
    set_xd(score, *last, staff_width - last_width);
    for w in measures.windows(2) {
        let width = xd_of(score, w[1]) - xd_of(score, w[0]);
        set_width(score, w[0], width);
    }
    set_width(score, *last, last_width);
    Ok(true)
}

/// `PositionWholeMeasures` and `PositionSysByTable`: give measures their new widths,
/// move the measures after it, and if the system is now too long, squeeze it if `squeeze`.
/// Returns whether it was too long.
fn fit_system(
    score: &mut InterpretedScore,
    widths: &[(Link, i32)],
    staff_height: Ddist,
    squeeze: bool,
) -> bool {
    let Some(&(first_changed, _)) = widths.first() else {
        return false;
    };
    // The System to the left, and the measures it holds.
    let mut system = first_changed;
    while !matches!(
        score.get(system).map(|o| &o.data),
        Some(ObjData::System(_)) | None
    ) {
        system = score.get(system).map_or(NILINK, |o| o.header.left);
    }
    let Some(sys_width) = score.get(system).and_then(|o| match &o.data {
        ObjData::System(s) => Some(s.system_rect.right as i32 - s.system_rect.left as i32),
        _ => None,
    }) else {
        return false;
    };
    let mut measures = Vec::new();
    let mut cur = score.get(system).map_or(NILINK, |o| o.header.right);
    while let Some(obj) = score.get(cur) {
        match obj.data {
            ObjData::Measure(_) => measures.push(cur),
            ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_) => break,
            _ => {}
        }
        cur = obj.header.right;
    }

    for &(measure, width) in widths {
        let Some(at) = measures.iter().position(|&m| m == measure) else {
            continue;
        };
        if let Some(&next) = measures.get(at + 1) {
            let shift = xd_of(score, measure) + width - xd_of(score, next);
            for &m in &measures[at + 1..] {
                set_xd(score, m, xd_of(score, m) + shift);
            }
        }
    }

    let short = is_short(score, system);
    if short {
        set_short(score, system, false);
    }

    // GetJustProp
    let (first, last) = (measures[0], measures[measures.len() - 1]);
    let last_width = meas_just_width(score, last, staff_height);
    let start = xd_of(score, first);
    let needed = xd_of(score, last) + last_width - start;
    // As in OG, a system is wider than its staves by ExtraSysWidth. The squeeze goes
    // by the system and the last barline by the staff, so each squeeze brings the
    // last notes that much closer to the barline.
    let room = sys_width - start;
    // PositionSysByTable
    let too_long = needed >= room && needed > 0 && room > 0;
    if too_long && squeeze {
        let squeeze = |x: i32| (x as i64 * room as i64 / needed as i64) as i32;
        for &m in &measures {
            set_xd(score, m, squeeze(xd_of(score, m) - start) + start);
            let inside = score.get(m).map_or(NILINK, |o| o.header.right);
            for link in range(score, inside, end_meas_search(score, m)) {
                set_xd(score, link, squeeze(xd_of(score, link)));
            }
            if let Some(ObjData::Measure(d)) = score.get_mut(m).map(|o| &mut o.data) {
                d.space_percent = squeeze(d.space_percent as i32) as i16;
            }
        }
        // The system's last barline, or its last few notes, go to the right edge.
        if last != first {
            let last_width = meas_just_width(score, last, staff_height);
            let context = get_context_at(score, first, main_staff(score));
            let staff_width = (context.staff_right - context.staff_left) as i32;
            set_xd(score, last, staff_width - last_width);
        }
    }

    // SetMeasWidth, and SetMeasFillSystem for the last one.
    for (i, &m) in measures.iter().enumerate() {
        let right = measures.get(i + 1).map_or(sys_width, |&n| xd_of(score, n));
        let width = right - xd_of(score, m);
        set_width(score, m, width);
    }
    if short {
        set_short(score, system, true);
    }
    too_long
}

/// `CenterWholeMeasRests`: center whole-measure rests in the space after any key
/// and time signature.
fn center_whole_meas_rests(
    score: &mut InterpretedScore,
    measure: Link,
    width: i32,
    staff_height: Ddist,
) {
    let to_ddist = |std: i16| stdist_to_ddist(std as f32, staff_height) as i32;
    let mut sig_width = 0;
    let first = score.get(measure).map_or(NILINK, |o| o.header.right);
    for link in range(score, first, end_meas_search(score, measure)) {
        let Some(obj) = score.get(link) else { continue };
        let (key, xd) = (obj.header.first_sub_obj, obj.header.xd as i32);
        match obj.data {
            ObjData::KeySig(_) => {
                let sub = score.keysigs.get(&key).and_then(|v| v.first());
                let n = sub.map_or(0, |k| k.ks_info.n_ks_items.max(0) as u8);
                sig_width += to_ddist(keysig_width_right(n));
            }
            ObjData::TimeSig(_) => {
                let sub = score.timesigs.get(&key).and_then(|v| v.first());
                sig_width += sub.map_or(0, |t| to_ddist(crate::meter::width(t)));
            }
            ObjData::Sync(_) => {
                let center = if sig_width > 0 {
                    (to_ddist(SpacingConfig::SHIPPED.sp_after_bar) + sig_width + width) / 2
                } else {
                    width / 2
                };
                for n in score.notes.get_mut(&key).into_iter().flatten() {
                    if n.rest && n.header.sub_type <= WHOLEMR_L_DUR {
                        let rest_width = to_ddist(sync_width_right(&[width_info(n, false)], false));
                        n.xd = (center - rest_width / 2 - xd) as Ddist;
                    }
                }
            }
            _ => {}
        }
    }
}

/// Move the first barline of a system by `shift`, and fit the measures between there
/// and the right edge.
///
/// OG moves all the system's measures instead (`MoveAllMeasures`), so that they stick
/// out at the right until something in the system is respaced.
pub fn move_system_start(score: &mut InterpretedScore, first: Link, shift: Ddist) {
    let mut measures = vec![first];
    let end = loop {
        let last = measures[measures.len() - 1];
        let next = end_meas_search(score, last);
        if !matches!(score.get(next).map(|o| &o.data), Some(ObjData::Measure(_))) {
            break next;
        }
        measures.push(next);
    };
    let last = measures[measures.len() - 1];
    let context = get_context_at(score, end, main_staff(score));
    let is_empty = end_meas_search(score, last) == score.get(last).map_or(end, |o| o.header.right);
    let edge = if is_empty && last != first {
        // The last barline ends the system. The only one of a new score doesn't.
        xd_of(score, last)
    } else {
        (context.staff_right - context.staff_left) as i32
    };
    let old = xd_of(score, first);
    let new = old + shift as i32;
    if edge <= old || edge <= new {
        return;
    }
    let fit = |x: i32| (x as i64 * (edge - new) as i64 / (edge - old) as i64) as i32;
    for (i, &m) in measures.iter().enumerate() {
        set_xd(score, m, new + fit(xd_of(score, m) - old));
        let inside = score.get(m).map_or(NILINK, |o| o.header.right);
        for link in range(score, inside, end_meas_search(score, m)) {
            set_xd(score, link, fit(xd_of(score, link)));
        }
        if let Some(ObjData::Measure(d)) = score.get_mut(m).map(|o| &mut o.data) {
            d.space_percent = fit(d.space_percent as i32) as i16;
        }
        if i > 0 {
            set_width(
                score,
                measures[i - 1],
                xd_of(score, m) - xd_of(score, measures[i - 1]),
            );
        }
    }
}

/// `SetMeasWidth`.
pub(crate) fn set_width(score: &mut InterpretedScore, measure: Link, width: i32) {
    let key = score
        .get(measure)
        .map_or(NILINK, |o| o.header.first_sub_obj);
    for sub in score.measures.get_mut(&key).into_iter().flatten() {
        sub.meas_size_rect.right = sub.meas_size_rect.left + width as Ddist;
    }
}
