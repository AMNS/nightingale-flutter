//! Barlines, and what looks like them but does not start a measure.
//!
//! Port of `NewMeasure`, `NewPseudoMeas` and `NewRptEnd` (OG
//! CFilesEditor/InsNew.cp), `CreateMeasure` (Utilities/InsNewUtils.cp), and
//! `UpdateMeasNums` (Utilities/DSUtils.cp).

use super::signs::{insert_point, make_space};
use super::{attached, insert_object, spans, unlink, EditError};
use crate::accidentals::{keep_pitches_after_barline, keep_pitches_without_barline};
use crate::basic_types::{Link, Rect, NILINK};
use crate::context::get_context_at;
use crate::defs::{BAR_SINGLE, MEASURE_TYPE, PSMEAS_TYPE, RPTEND_TYPE};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{AMeasure, APsMeas, ARptEnd, Measure, PsMeas, RptEnd, SubObjHeader};
use crate::respace::respace_measures;
use crate::time_stamps::{end_meas_search, fix_time_stamps, measure_of, object_times};

const RPT_L: i8 = 5;
const RPT_R: i8 = 6;

/// Put a barline before the object `before`, on all staves. `kind` is from
/// `BarlineType`.
pub fn insert_barline(
    score: &mut InterpretedScore,
    before: Link,
    kind: i8,
) -> Result<(), EditError> {
    let before = insert_point(score, before)?;
    let left = score.get(before).map_or(NILINK, |o| o.header.left);
    let previous = measure_of(score, left).ok_or(EditError::NotInMeasure(before))?;
    // InsMeasTupletOK
    if let Some(staffn) = spans::tuplet_across(score, before) {
        return Err(EditError::TupletAcross(staffn));
    }
    let link = create_measure(score, before, previous, kind)?;
    let staves = score
        .get(link)
        .and_then(|o| score.measures.get(&o.header.first_sub_obj));
    let staves: Vec<i8> = staves
        .into_iter()
        .flatten()
        .map(|m| m.header.staffn)
        .collect();
    for staffn in staves {
        keep_pitches_after_barline(score, link, staffn);
    }

    let start = measure_time(score, previous);
    let (_, duration) = object_times(score, previous);
    if let Some(ObjData::Measure(m)) = score.get_mut(link).map(|o| &mut o.data) {
        m.l_time_stamp = start + duration;
    }
    fix_time_stamps(score, link);
    number_measures(score, Some(previous));
    respace_measures(score, previous, link);
    Ok(())
}

fn measure_time(score: &InterpretedScore, measure: Link) -> i32 {
    match score.get(measure).map(|o| &o.data) {
        Some(ObjData::Measure(m)) => m.l_time_stamp,
        _ => 0,
    }
}

/// `CreateMeasure`: a Measure before `before`, like `previous`, the one it is in, with
/// what is in effect there. It begins when `previous` does.
pub(super) fn create_measure(
    score: &mut InterpretedScore,
    before: Link,
    previous: Link,
    kind: i8,
) -> Result<Link, EditError> {
    let Some(ObjData::Measure(old)) = score.get(previous).map(|o| o.data.clone()) else {
        return Err(EditError::NotInMeasure(before));
    };
    let old_key = old.header.first_sub_obj;
    let mut subs = score.measures.get(&old_key).cloned().unwrap_or_default();
    let next = old.r_measure;
    let key = score.measures.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, before, MEASURE_TYPE, key, subs.len(), |header| {
        ObjData::Measure(Measure {
            header,
            filler_m: 0,
            l_measure: previous,
            r_measure: next,
            measure_b_box: Rect::default(),
            fake_meas: 0,
            ..old
        })
    });
    let xd = score.get(previous).map_or(0, |o| o.header.xd) + 1;
    if let Some(o) = score.get_mut(link) {
        o.header.xd = xd;
    }
    if let Some(ObjData::Measure(m)) = score.get_mut(previous).map(|o| &mut o.data) {
        m.r_measure = link;
    }
    if let Some(ObjData::Measure(m)) = score.get_mut(next).map(|o| &mut o.data) {
        m.l_measure = link;
    }
    for sub in &mut subs {
        let ctx = get_context_at(score, before, sub.header.staffn);
        set_kind(sub, kind);
        sub.header.visible = true;
        sub.header.selected = false;
        sub.header.soft = false;
        sub.measure_visible = true;
        sub.measure_num += 1;
        sub.clef_type = ctx.clef_type;
        sub.dynamic_type = ctx.dynamic_type;
        sub.ks_info = ctx.ks_info;
        sub.time_sig_type = ctx.time_sig_type;
        sub.numerator = ctx.numerator;
        sub.denominator = ctx.denominator;
        sub.x_mn_std_offset = 0;
        sub.y_mn_std_offset = 0;
    }
    score.measures.insert(key, subs);
    Ok(link)
}

/// `NewPseudoMeas`: a dotted or double bar that is not a barline. `kind` is from
/// `PsMeasType`.
pub fn insert_pseudo_barline(
    score: &mut InterpretedScore,
    before: Link,
    kind: i8,
) -> Result<(), EditError> {
    let before = insert_point(score, before)?;
    let measure = left_measure(score, before)?;
    let subs = pseudo_subs(score, measure, kind);
    let key = score.psmeas_subs.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, before, PSMEAS_TYPE, key, subs.len(), |header| {
        ObjData::PsMeas(PsMeas { header, filler: 0 })
    });
    score.psmeas_subs.insert(key, subs);
    make_space(score, link);
    Ok(())
}

/// `NewRptEnd`: a repeat bar that is not a barline. `kind` is from `RptEndType`.
pub fn insert_repeat(
    score: &mut InterpretedScore,
    before: Link,
    kind: i8,
) -> Result<(), EditError> {
    let before = insert_point(score, before)?;
    let measure = left_measure(score, before)?;
    let subs = repeat_subs(score, measure);
    let repeat =
        |o: &&crate::ngl::interpret::InterpretedObject| matches!(o.data, ObjData::RptEnd(_));
    let up_to = |o: &&crate::ngl::interpret::InterpretedObject| o.index != before;
    let earlier = score.walk().take_while(up_to).filter(repeat).last();
    let later = score.walk().skip_while(up_to).find(repeat);
    let start_rpt = earlier
        .filter(|_| kind != RPT_L)
        .map_or(NILINK, |o| o.index);
    let end_rpt = later.filter(|_| kind != RPT_R).map_or(NILINK, |o| o.index);
    let key = score.rptend_subs.keys().max().map_or(1, |k| k + 1);
    let link = insert_object(score, before, RPTEND_TYPE, key, subs.len(), |header| {
        ObjData::RptEnd(RptEnd {
            header,
            first_obj: NILINK,
            start_rpt,
            end_rpt,
            sub_type: kind,
            count: 2,
        })
    });
    score.rptend_subs.insert(key, subs);
    make_space(score, link);
    Ok(())
}

/// Kinds of barline that OG hasn't got, after its own. In files they are single ones, which is how OG shows them,
/// with a mark in two fields that nothing uses.
pub const BAR_DOTTED: i8 = 8;
pub const BAR_DASHED: i8 = 9;
/// What is in `filler1`. In old files there is now and then something in both, but not these.
const LOOK: u8 = 5;

/// The kind of a barline: one of OG's, or of those above
pub fn kind_of(bar: &AMeasure) -> i8 {
    let kind = bar.header.sub_type;
    let has_look = kind == BAR_SINGLE as i8 && bar.filler1 == LOOK;
    match bar.filler2 {
        look @ (BAR_DOTTED | BAR_DASHED) if has_look => look,
        _ => kind,
    }
}

pub fn set_kind(bar: &mut AMeasure, kind: i8) {
    let has_look = matches!(kind, BAR_DOTTED | BAR_DASHED);
    if has_look {
        (bar.filler1, bar.filler2) = (LOOK, kind);
    } else if bar.filler1 == LOOK {
        (bar.filler1, bar.filler2) = (0, 0);
    }
    bar.header.sub_type = if has_look { BAR_SINGLE as i8 } else { kind };
}

/// The parts of a pseudo-measure on each staff, joined as the barline with the subobject
/// key `measure` is.
pub(super) fn pseudo_subs(score: &InterpretedScore, measure: Link, kind: i8) -> Vec<APsMeas> {
    let subs = score.measures.get(&measure).into_iter().flatten();
    subs.map(|m| APsMeas {
        header: plain_header(m.header.staffn, kind),
        conn_above: m.conn_above,
        filler1: 0,
        conn_staff: m.conn_staff,
    })
    .collect()
}

/// The same for a repeat bar.
pub(super) fn repeat_subs(score: &InterpretedScore, measure: Link) -> Vec<ARptEnd> {
    let subs = score.measures.get(&measure).into_iter().flatten();
    subs.map(|m| ARptEnd {
        header: plain_header(m.header.staffn, 0),
        conn_above: m.conn_above as u8,
        filler: 0,
        conn_staff: m.conn_staff,
    })
    .collect()
}

fn plain_header(staffn: i8, sub_type: i8) -> SubObjHeader {
    SubObjHeader {
        next: NILINK,
        staffn,
        sub_type,
        selected: false,
        visible: true,
        soft: false,
    }
}

/// Key of the subobjects of the Measure before `link`.
pub(super) fn left_measure(score: &InterpretedScore, link: Link) -> Result<Link, EditError> {
    let left = score.get(link).map_or(NILINK, |o| o.header.left);
    let measure = measure_of(score, left).and_then(|m| score.get(m));
    measure
        .map(|o| o.header.first_sub_obj)
        .ok_or(EditError::NotInMeasure(link))
}

/// `IsFakeMeasure`: whether a Measure only ends the one before, or goes on from the
/// last one of the system before.
pub(crate) fn is_fake(score: &InterpretedScore, measure: Link) -> bool {
    let first_in_system = |m: Link| starts_system(score, m);
    let is_empty = |m: Link| {
        let end = end_meas_search(score, m);
        let mut cur = score.get(m).map_or(NILINK, |o| o.header.right);
        while let Some(obj) = score.get(cur).filter(|_| cur != end) {
            if matches!(obj.data, ObjData::Sync(_) | ObjData::GrSync(_)) {
                return false;
            }
            cur = obj.header.right;
        }
        true
    };
    if first_in_system(measure) {
        let left = score.get(measure).map_or(NILINK, |o| o.header.left);
        if let Some(previous) = measure_of(score, left) {
            return !first_in_system(previous) && !is_empty(previous);
        }
    }
    let end = end_meas_search(score, measure);
    let last_in_system = !matches!(score.get(end).map(|o| &o.data), Some(ObjData::Measure(_)));
    last_in_system && is_empty(measure)
}

/// `UpdateMeasNums`: number the measures from `from`, or all of them.
pub fn number_measures(score: &mut InterpretedScore, from: Option<Link>) {
    let number_of = |score: &InterpretedScore, m: Link| {
        let key = score.get(m)?.header.first_sub_obj;
        Some(score.measures.get(&key)?.first()?.measure_num)
    };
    let mut number = from.and_then(|m| number_of(score, m)).unwrap_or(0);
    let links: Vec<Link> = score
        .walk()
        .skip_while(|o| from.is_some_and(|m| o.index != m))
        .filter(|o| matches!(o.data, ObjData::Measure(_) | ObjData::Sync(_)))
        .map(|o| o.index)
        .collect();
    for link in links {
        let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
        if matches!(score.get(link).map(|o| &o.data), Some(ObjData::Sync(_))) {
            // A rest of several measures
            let first = score.notes.get(&key).and_then(|v| v.first());
            if let Some(n) = first.filter(|n| n.rest && n.header.sub_type < -1) {
                number += n.header.sub_type.unsigned_abs() as i16 - 1;
            }
            continue;
        }
        let fake = is_fake(score, link);
        if let Some(ObjData::Measure(m)) = score.get_mut(link).map(|o| &mut o.data) {
            m.fake_meas = fake as i16;
        }
        for sub in score.measures.get_mut(&key).into_iter().flatten() {
            sub.measure_num = number;
        }
        number += !fake as i16;
    }
}

/// `InsFixMeasNums`: a note has been entered in the measure that holds `link`. If
/// that was empty and at the end of a system, it now counts as a measure.
pub fn note_entered(score: &mut InterpretedScore, link: Link) {
    let measure = measure_of(score, link).and_then(|m| score.get(m));
    if matches!(measure.map(|o| &o.data), Some(ObjData::Measure(m)) if m.fake_meas != 0) {
        number_measures(score, None);
    }
}

/// Whether a Measure is the first in its system. Its barline is invisible, and can't
/// be deleted.
pub fn starts_system(score: &InterpretedScore, measure: Link) -> bool {
    let mut cur = score.get(measure).map_or(NILINK, |o| o.header.left);
    while let Some(obj) = score.get(cur) {
        match obj.data {
            ObjData::Measure(_) => return false,
            ObjData::System(_) => return true,
            _ => cur = obj.header.left,
        }
    }
    true
}

/// `DeleteMeasure`, and what `DeleteSelection` does around it: join a measure to the
/// one before.
pub fn remove_barline(score: &mut InterpretedScore, link: Link) -> Result<(), EditError> {
    let Some(ObjData::Measure(old)) = score.get(link).map(|o| o.data.clone()) else {
        return Err(EditError::NotInMeasure(link));
    };
    if starts_system(score, link) {
        return Err(EditError::NotInMeasure(link));
    }
    let left = score.get(link).map_or(NILINK, |o| o.header.left);
    let previous = measure_of(score, left).ok_or(EditError::NotInMeasure(link))?;
    let key = old.header.first_sub_obj;
    let subs = score.measures.get(&key).into_iter().flatten();
    let staves: Vec<i8> = subs.map(|m| m.header.staffn).collect();
    for staffn in staves {
        keep_pitches_without_barline(score, link, staffn);
    }
    attached::remove_from_sign(score, link, &[], true);
    if let Some(ObjData::Measure(m)) = score.get_mut(old.l_measure).map(|o| &mut o.data) {
        m.r_measure = old.r_measure;
    }
    if let Some(ObjData::Measure(m)) = score.get_mut(old.r_measure).map(|o| &mut o.data) {
        m.l_measure = old.l_measure;
    }
    unlink(score, link);
    score.measures.remove(&key);
    super::notes::fix_whole_rests(score, previous);
    fix_time_stamps(score, previous);
    number_measures(score, Some(previous));
    respace_measures(score, previous, previous);
    Ok(())
}

/// Take away a bar that is not a barline.
pub fn remove_bar(score: &mut InterpretedScore, link: Link) -> Result<(), EditError> {
    let Some(obj) = score.get(link) else {
        return Err(EditError::NotInMeasure(link));
    };
    let (key, left) = (obj.header.first_sub_obj, obj.header.left);
    match obj.data {
        ObjData::PsMeas(_) => drop(score.psmeas_subs.remove(&key)),
        ObjData::RptEnd(_) => drop(score.rptend_subs.remove(&key)),
        _ => return Err(EditError::NotInMeasure(link)),
    }
    attached::remove_from_sign(score, link, &[], true);
    unlink(score, link);
    for obj in &mut score.objects {
        if let ObjData::RptEnd(r) = &mut obj.data {
            for l in [&mut r.first_obj, &mut r.start_rpt, &mut r.end_rpt] {
                if *l == link {
                    *l = NILINK;
                }
            }
        }
    }
    if let Some(measure) = measure_of(score, left) {
        respace_measures(score, measure, measure);
    }
    Ok(())
}
