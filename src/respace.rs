//! Respace a measure after an edit, inside its existing system.
//!
//! Port of `RespaceBars` and its helpers (OG `CFilesBoth/SpaceHighLevel.cp`) for
//! one measure. `layout::layout_score` is for scores with no layout: it builds
//! systems and pages, so it must not run on a score that has them.
//!
//! OG asks whether to reformat when a system overflows; here the system is always
//! squeezed, which is what OG does if the user declines.

use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{RESFACTOR, WHOLEMR_L_DUR};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::ANote;
use crate::space_time::{
    keysig_width_right, measure_width_left, measure_width_right, respace_1bar_by_map,
    stdist_to_ddist, sync_width_left, sync_width_right, timesig_width_right, NoteWidthInfo,
    SpaceTimeInfo, SpacingConfig, EMPTY_MEAS_WIDTH, IDEAL_SPACE_MAP, J_IT, STD_LINEHT_F,
};
use crate::time_stamps::{end_meas_search, measure_spine};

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

pub(crate) fn width_info(n: &ANote) -> NoteWidthInfo {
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

fn empty_measure_width(prev_bar_width: i16) -> i16 {
    prev_bar_width + SpacingConfig::SHIPPED.sp_after_bar + EMPTY_MEAS_WIDTH
}

/// Ideal positions of a measure's syncs, and its width, in STDIST.
///
/// `Respace1Bar`. The object that ends the measure is the last item, so the last
/// note gets the space its duration calls for.
pub fn measure_positions(score: &InterpretedScore, measure: Link) -> (Vec<(Link, i16)>, i16) {
    let spine = measure_spine(score, measure);
    let bar_type = |link: Link| {
        let obj = score.get(link)?;
        let subs = score.measures.get(&obj.header.first_sub_obj)?;
        Some(subs.first()?.header.sub_type as u8)
    };
    let prev_bar_width = bar_type(measure).map_or(0, measure_width_right);
    if spine.is_empty() {
        return (Vec::new(), empty_measure_width(prev_bar_width));
    }

    let mut info: Vec<SpaceTimeInfo> = Vec::new();
    for (index, item) in spine.iter().enumerate() {
        let notes = score
            .get(item.sync)
            .and_then(|o| score.notes.get(&o.header.first_sub_obj));
        let widths: Vec<_> = notes.into_iter().flatten().map(width_info).collect();
        info.push(SpaceTimeInfo {
            index,
            start_time: item.start,
            dur: item.dur,
            frac: item.frac,
            is_sync: true,
            just_type: J_IT,
            width_left: sync_width_left(&widths),
            width_right: sync_width_right(&widths, false),
        });
    }
    let end = end_meas_search(score, measure);
    info.push(SpaceTimeInfo {
        index: spine.len(),
        start_time: 0,
        dur: 0,
        frac: 1.0,
        is_sync: false,
        just_type: J_IT,
        width_left: bar_type(end).map_or(0, measure_width_left),
        width_right: 0,
    });

    let percent = match score.get(measure).map(|o| &o.data) {
        Some(ObjData::Measure(m)) if m.space_percent > 0 => m.space_percent as i32,
        _ => 100,
    };
    let positions = respace_1bar_by_map(
        &info,
        RESFACTOR * percent,
        prev_bar_width,
        &space_map(score),
        &SpacingConfig::SHIPPED,
    );
    let width = positions[spine.len()].max(empty_measure_width(prev_bar_width));
    let syncs = spine.iter().map(|s| s.sync).zip(positions).collect();
    (syncs, width)
}

/// The room a system's last measure needs, in DDIST: that of its contents or, if it
/// has none, of its barline. `MeasJustWidth` (OG DSUtils.cp:984).
fn meas_just_width(score: &InterpretedScore, measure: Link, staff_height: Ddist) -> i32 {
    let to_ddist = |std: i16| stdist_to_ddist(std as f32, staff_height) as i32;
    let (syncs, width) = measure_positions(score, measure);
    if let Some(&(sync, at)) = syncs.last() {
        return xd_of(score, sync) + to_ddist(width - at);
    }
    let subs = score
        .get(measure)
        .and_then(|o| score.measures.get(&o.header.first_sub_obj));
    let bar_type = subs.and_then(|v| v.first()).map(|m| m.header.sub_type);
    bar_type
        .map_or(0, |t| to_ddist(measure_width_right(t as u8)))
        .max(1)
}

/// Respace the measure that starts at `measure`, and fit its system around it.
pub fn respace_measure(score: &mut InterpretedScore, measure: Link) {
    if !matches!(
        score.get(measure).map(|o| &o.data),
        Some(ObjData::Measure(_))
    ) {
        return;
    }
    let staff_height = get_context_at(score, measure, 1).staff_height;
    let (positions, width) = measure_positions(score, measure);
    let width = stdist_to_ddist(width as f32, staff_height) as i32;
    let end = end_meas_search(score, measure);
    let first = score.get(measure).map_or(NILINK, |o| o.header.right);

    // Symbols between syncs that take up space, such as grace notes and clefs, keep
    // their distance from the next sync or the barline.
    let old_end = xd_of(score, end) - xd_of(score, measure);
    let mut moves = Vec::new();
    let mut waiting = Vec::new();
    for link in range(score, first, end) {
        match score.get(link).map(|o| &o.data) {
            Some(ObjData::Sync(_)) => {
                let new = positions.iter().find(|(l, _)| *l == link);
                let new = new.map_or(0, |(_, p)| stdist_to_ddist(*p as f32, staff_height)) as i32;
                let shift = new - xd_of(score, link);
                moves.extend(waiting.drain(..).map(|l| (l, xd_of(score, l) + shift)));
                moves.push((link, new));
            }
            Some(
                ObjData::GrSync(_)
                | ObjData::Clef(_)
                | ObjData::KeySig(_)
                | ObjData::TimeSig(_)
                | ObjData::PsMeas(_)
                | ObjData::Spacer(_),
            ) => waiting.push(link),
            _ => {}
        }
    }
    let ends_at_barline = matches!(score.get(end).map(|o| &o.data), Some(ObjData::Measure(_)));
    if ends_at_barline {
        let shift = width - old_end;
        moves.extend(waiting.drain(..).map(|l| (l, xd_of(score, l) + shift)));
    }
    for (link, xd) in moves {
        set_xd(score, link, xd);
    }

    // As in OG (which has a FIXME for it), squeezing the system afterwards can leave
    // these rests off center.
    center_whole_meas_rests(score, measure, width, staff_height);
    fit_system(score, measure, width, staff_height);
}

/// `PositionWholeMeasures` and `PositionSysByTable`: give `measure` its new width,
/// move the measures after it, and squeeze the system if it is now too long.
fn fit_system(score: &mut InterpretedScore, measure: Link, width: i32, staff_height: Ddist) {
    // The System to the left, and the measures it holds.
    let mut system = measure;
    while !matches!(
        score.get(system).map(|o| &o.data),
        Some(ObjData::System(_)) | None
    ) {
        system = score.get(system).map_or(NILINK, |o| o.header.left);
    }
    let Some(sys_width) = score.get(system).and_then(|o| match &o.data {
        ObjData::System(s) => Some((s.system_rect.right - s.system_rect.left) as i32),
        _ => None,
    }) else {
        return;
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

    let Some(at) = measures.iter().position(|&m| m == measure) else {
        return;
    };
    if let Some(&next) = measures.get(at + 1) {
        let shift = xd_of(score, measure) + width - xd_of(score, next);
        for &m in &measures[at + 1..] {
            set_xd(score, m, xd_of(score, m) + shift);
        }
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
    if needed >= room && needed > 0 && room > 0 {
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
            let context = get_context_at(score, first, 1);
            let staff_width = (context.staff_right - context.staff_left) as i32;
            set_xd(score, last, staff_width - last_width);
        }
    }

    // SetMeasWidth, and SetMeasFillSystem for the last one.
    for (i, &m) in measures.iter().enumerate() {
        let right = measures.get(i + 1).map_or(sys_width, |&n| xd_of(score, n));
        let width = right - xd_of(score, m);
        let key = score.get(m).map_or(NILINK, |o| o.header.first_sub_obj);
        for sub in score.measures.get_mut(&key).into_iter().flatten() {
            sub.meas_size_rect.right = sub.meas_size_rect.left + width as Ddist;
        }
    }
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
                sig_width += sub.map_or(0, |t| {
                    to_ddist(timesig_width_right(t.numerator as u8, t.denominator as u8))
                });
            }
            ObjData::Sync(_) => {
                let center = if sig_width > 0 {
                    (to_ddist(SpacingConfig::SHIPPED.sp_after_bar) + sig_width + width) / 2
                } else {
                    width / 2
                };
                for n in score.notes.get_mut(&key).into_iter().flatten() {
                    if n.rest && n.header.sub_type <= WHOLEMR_L_DUR {
                        let rest_width = to_ddist(sync_width_right(&[width_info(n)], false));
                        n.xd = (center - rest_width / 2 - xd) as Ddist;
                    }
                }
            }
            _ => {}
        }
    }
}
