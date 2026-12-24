//! Work on Page Format (OG CFilesBoth/SFormat.cp and SFormatHighLevel.cp): the places of
//! systems and staves, one by one, and staves that are hidden where they have nothing to play.

use super::parts::staff_of;
use super::reformat::{self, find_right, is_measure, is_page, is_system, range, system_end};
use super::reformat::{find_left, page_end, right, system_rect};
use crate::basic_types::{Ddist, Link};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::AStaff;

/// The Staff object of a system
pub fn staff_object(score: &InterpretedScore, system: Link) -> Option<Link> {
    find_right(score, system, |d| matches!(d, ObjData::Staff(_)))
}

fn staves(score: &InterpretedScore, system: Link) -> Vec<AStaff> {
    let staff = staff_object(score, system).and_then(|l| score.get(l));
    let subs = staff.and_then(|o| score.staffs.get(&o.header.first_sub_obj));
    let mut all = subs.cloned().unwrap_or_default();
    all.sort_by_key(|s| s.staffn);
    all
}

fn staves_mut(score: &mut InterpretedScore, system: Link) -> &mut [AStaff] {
    let staff = staff_object(score, system).and_then(|l| score.get(l));
    let key = staff.map_or(0, |o| o.header.first_sub_obj);
    score.staffs.get_mut(&key).map_or(&mut [], |v| &mut v[..])
}

/// `NumVisStaves`
pub fn visible_staves(score: &InterpretedScore, system: Link) -> usize {
    staves(score, system).iter().filter(|s| s.visible).count()
}

fn is_first_on_page(score: &InterpretedScore, system: Link) -> bool {
    let left = reformat::left(score, system);
    score.get(left).is_some_and(|o| is_page(&o.data))
}

/// The systems after this one on its page
fn later_on_page(score: &InterpretedScore, system: Link) -> Vec<Link> {
    let mut all = range(score, right(score, system), page_end(score, system));
    all.retain(|&l| score.get(l).is_some_and(|o| is_system(&o.data)));
    all
}

fn offset(score: &mut InterpretedScore, system: Link, by: i32) {
    if let Some(ObjData::System(s)) = score.get_mut(system).map(|o| &mut o.data) {
        s.system_rect.top += by as Ddist;
        s.system_rect.bottom += by as Ddist;
    }
}

fn change_rect(score: &mut InterpretedScore, system: Link, top: i32, bottom: i32) {
    if let Some(ObjData::System(s)) = score.get_mut(system).map(|o| &mut o.data) {
        s.system_rect.top += top as Ddist;
        s.system_rect.bottom += bottom as Ddist;
    }
}

/// `UpdateSysMeasYs`: measures reach from the staff above to the staff below, and the last to
/// the end of the system.
fn fix_measures(score: &mut InterpretedScore, system: Link) {
    let staves = staves(score, system);
    let rect = system_rect(score, system);
    let height = rect.bottom as i32 - rect.top as i32;
    let visible = |s: &&AStaff| s.visible;
    let place = |staffn: i8| -> Option<(Ddist, Ddist)> {
        let me = staves.iter().find(|s| s.staffn == staffn)?;
        let above = staves.iter().filter(visible).rfind(|s| s.staffn < staffn);
        let below = staves.iter().filter(visible).find(|s| s.staffn > staffn);
        let top = match above {
            Some(s) if staffn > 1 => s.staff_top + s.staff_height,
            _ => 0,
        };
        let bottom = match below {
            _ if !me.visible => top,
            Some(s) => s.staff_top,
            None => height as Ddist,
        };
        Some((top, bottom))
    };
    for m in range(score, right(score, system), system_end(score, system)) {
        let Some(o) = score.get(m).filter(|o| is_measure(&o.data)) else {
            continue;
        };
        let key = o.header.first_sub_obj;
        for m in score.measures.get_mut(&key).into_iter().flatten() {
            if let Some((top, bottom)) = place(m.header.staffn) {
                (m.meas_size_rect.top, m.meas_size_rect.bottom) = (top, bottom);
            }
        }
    }
}

/// How far a staff can be dragged: not past those above and below it
pub fn staff_drag(score: &InterpretedScore, system: Link, staffn: i8, by: i32) -> i32 {
    let staves = staves(score, system);
    let mut shown = staves.iter().filter(|s| s.visible);
    if visible_staves(score, system) == 1 {
        return system_drag(score, system, by);
    }
    let Some(i) = shown.clone().position(|s| s.staffn == staffn) else {
        return 0;
    };
    let shown: Vec<&AStaff> = shown.by_ref().collect();
    let me = shown[i];
    let top = me.staff_top as i32;
    let least = match i {
        0 => 0,
        _ => (shown[i - 1].staff_top + shown[i - 1].staff_height) as i32,
    };
    let rect = system_rect(score, system);
    let most = match shown.get(i + 1) {
        Some(next) => next.staff_top as i32,
        None => (rect.bottom - rect.top) as i32,
    } - me.staff_height as i32;
    (top + by).clamp(least, most.max(least)) - top
}

/// `UpdateFormatStaff`
pub fn drag_staff(score: &mut InterpretedScore, system: Link, staffn: i8, by: i32) {
    if visible_staves(score, system) == 1 {
        return drag_system(score, system, by);
    }
    let by = staff_drag(score, system, staffn, by);
    for s in staves_mut(score, system) {
        if s.staffn == staffn {
            s.staff_top += by as Ddist;
        }
    }
    fix_measures(score, system);
}

/// Not into the system above it, nor off the page
pub fn system_drag(score: &InterpretedScore, system: Link, by: i32) -> i32 {
    let rect = system_rect(score, system);
    let staves_here = staves(score, system);
    let first = staves_here.iter().find(|s| s.visible);
    let top = rect.top as i32 + first.map_or(0, |s| s.staff_top as i32);
    let above = match is_first_on_page(score, system) {
        true => 0,
        false => {
            let before = find_left(score, reformat::left(score, system), is_system);
            before.map_or(0, |b| {
                let staves = staves(score, b);
                let last = staves.iter().rev().find(|s| s.visible);
                let end = last.map_or(0, |s| (s.staff_top + s.staff_height) as i32);
                system_rect(score, b).top as i32 + end
            })
        }
    };
    let page = (score.page_height_pt * 16.0) as i32;
    let most = (page - rect.bottom as i32).max(0);
    by.clamp((above - top).min(0), most)
}

/// `UpdateFormatSystem`: move a system, and those below it on the page.
pub fn drag_system(score: &mut InterpretedScore, system: Link, by: i32) {
    let by = system_drag(score, system, by);
    offset(score, system, by);
    let later = later_on_page(score, system);
    for &s in &later {
        offset(score, s, by);
    }
    // SFUpdateStfPos: the system above it gets half of the room there is between them now.
    if !is_first_on_page(score, system) {
        let half = by / 2;
        for s in staves_mut(score, system) {
            s.staff_top += half as Ddist;
        }
        change_rect(score, system, -half, 0);
        if let Some(before) = find_left(score, reformat::left(score, system), is_system) {
            change_rect(score, before, 0, half);
            fix_measures(score, before);
        }
    }
    fix_measures(score, system);
}

/// `XStfObjOnStaff`
pub fn has_cross_staff(score: &InterpretedScore, system: Link, staffn: i8) -> bool {
    let here = |s: i8| s == staffn || s == staffn - 1;
    let inside = range(score, right(score, system), system_end(score, system));
    inside.iter().any(|&l| match score.get(l).map(|o| &o.data) {
        Some(ObjData::Slur(s)) => s.cross_staff != 0 && here(s.ext_header.staffn),
        Some(ObjData::BeamSet(b)) => b.cross_staff != 0 && here(b.ext_header.staffn),
        _ => false,
    })
}

/// `SFStaffNonempty`: whether there are more than rests, clefs and signatures.
pub fn has_content(score: &InterpretedScore, system: Link, staffn: i8) -> bool {
    let inside = range(score, right(score, system), system_end(score, system));
    inside.iter().any(|&l| {
        let Some(o) = score.get(l) else { return false };
        let key = &o.header.first_sub_obj;
        match &o.data {
            ObjData::Sync(_) => {
                let notes = score.get_notes(*key);
                notes.iter().any(|n| n.header.staffn == staffn && !n.rest)
            }
            ObjData::GrSync(_) => (score.grnotes.get(key))
                .is_some_and(|v| v.iter().any(|n| n.header.staffn == staffn)),
            ObjData::Dynamic(_) => (score.dynamics.get(key))
                .is_some_and(|v| v.iter().any(|n| n.header.staffn == staffn)),
            data => staff_of(&mut data.clone()).is_some_and(|s| *s == staffn),
        }
    })
}

/// `VisifyAllObjs`
fn show_all(score: &mut InterpretedScore, system: Link, staffn: i8, visible: bool) {
    for l in range(score, right(score, system), system_end(score, system)) {
        let Some(o) = score.get(l) else { continue };
        let key = o.header.first_sub_obj;
        macro_rules! show {
            ($map:ident) => {
                for s in score.$map.get_mut(&key).into_iter().flatten() {
                    if s.header.staffn == staffn {
                        s.header.visible = visible;
                    }
                }
            };
        }
        match &o.data {
            ObjData::Sync(_) => show!(notes),
            ObjData::GrSync(_) => show!(grnotes),
            ObjData::Clef(_) => show!(clefs),
            ObjData::KeySig(_) => show!(keysigs),
            ObjData::TimeSig(_) => show!(timesigs),
            ObjData::Measure(_) => show!(measures),
            ObjData::PsMeas(_) => show!(psmeas_subs),
            ObjData::Dynamic(_) => show!(dynamics),
            ObjData::RptEnd(_) => show!(rptend_subs),
            _ => {
                if let Some(o) = score.get_mut(l) {
                    if staff_of(&mut o.data).is_some_and(|s| *s == staffn) {
                        o.header.visible = visible;
                    }
                }
            }
        }
    }
}

/// `InvisifySelStaves`: hide staves of a system, and close the gaps.
pub fn hide(score: &mut InterpretedScore, system: Link, which: &[i8]) {
    let mut gone = 0;
    for &staffn in which {
        if visible_staves(score, system) <= 1 {
            break;
        }
        // SetStfInvis
        let all = staves(score, system);
        let Some(me) = all.iter().find(|s| s.staffn == staffn && s.visible) else {
            continue;
        };
        let rect = system_rect(score, system);
        let height = (rect.bottom - rect.top) as i32;
        let next = all.iter().find(|s| s.staffn > staffn && s.visible);
        let up = match next {
            Some(next) => next.staff_top as i32 - me.staff_top as i32,
            // The last staff: the system ends where it began.
            None => height - me.staff_top as i32,
        };
        for s in staves_mut(score, system) {
            if s.staffn == staffn {
                s.visible = false;
                s.space_below = up as Ddist;
            } else if s.staffn > staffn {
                s.staff_top -= up as Ddist;
            }
        }
        show_all(score, system, staffn, false);
        change_rect(score, system, 0, -up);
        gone += up;
    }
    fix_measures(score, system);
    for s in later_on_page(score, system) {
        offset(score, s, -gone);
    }
}

/// The room that the hidden staves of a system take when they are shown, in DDIST
pub fn hidden_height(score: &InterpretedScore, system: Link) -> i32 {
    let hidden = staves(score, system).into_iter().filter(|s| !s.visible);
    hidden.map(|s| s.space_below as i32).sum()
}

/// `VisifyAllStaves`
pub fn show_staves(score: &mut InterpretedScore, system: Link) {
    let more = hidden_height(score, system);
    for me in staves(score, system).iter().filter(|s| !s.visible) {
        for s in staves_mut(score, system) {
            if s.staffn == me.staffn {
                s.visible = true;
            } else if s.staffn > me.staffn {
                s.staff_top += me.space_below;
            }
        }
        show_all(score, system, me.staffn, true);
    }
    // InvisFirstMeas
    if let Some(first) = find_right(score, system, is_measure) {
        let key = score.get(first).map_or(0, |o| o.header.first_sub_obj);
        for m in score.measures.get_mut(&key).into_iter().flatten() {
            m.header.visible = false;
        }
        if let Some(o) = score.get_mut(first) {
            o.header.visible = false;
        }
    }
    change_rect(score, system, 0, more);
    fix_measures(score, system);
    for s in later_on_page(score, system) {
        offset(score, s, more);
    }
}

/// The bottom of the last system on this one's page, in DDIST
pub fn page_bottom(score: &InterpretedScore, system: Link) -> i32 {
    let last = later_on_page(score, system).last().copied();
    system_rect(score, last.unwrap_or(system)).bottom as i32
}
