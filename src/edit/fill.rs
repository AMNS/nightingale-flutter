//! Fill Empty Measures: OG CFilesEditor/MeasFill.cp.

use super::{add_note_to_sync, barlines, insert_sync, reformat, EditError, NewNote};
use crate::basic_types::{Link, NILINK};
use crate::defs::WHOLE_L_DUR;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::time_stamps::end_meas_search;

/// What `fill_empty` did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Filled {
    pub count: usize,
    /// Some were left empty, because the staff's voice is on another staff there.
    pub other_staff: bool,
}

/// The score's measures and their numbers, without those that only end another.
pub fn measures(score: &InterpretedScore) -> Vec<(Link, i16)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::Measure(m) if m.fake_meas == 0 => {
            let subs = score.measures.get(&o.header.first_sub_obj)?;
            Some((o.index, subs.first()?.measure_num + score.first_mn_number))
        }
        _ => None,
    });
    all.collect()
}

/// `SICheckEmptyMeas`: the staves with nothing on them, and the numbers of the measures.
pub fn empty_places(score: &InterpretedScore) -> Vec<(i8, i16)> {
    let staves = crate::draw::helpers::count_staves(score) as i8;
    let mut found = Vec::new();
    for (measure, number) in measures(score) {
        let end = end_meas_search(score, measure);
        let inside = reformat::range(score, measure, end);
        let mut used = std::collections::HashSet::new();
        for o in inside.into_iter().filter_map(|l| score.get(l)) {
            if matches!(o.data, ObjData::Sync(_)) {
                let notes = score.get_notes(o.header.first_sub_obj);
                used.extend(notes.iter().map(|n| n.header.staffn));
            }
        }
        let empty = (1..=staves).filter(|s| !used.contains(s));
        found.extend(empty.map(|s| (s, number)));
    }
    found
}

/// `FillEmptyMeas`: put whole-measure rests in the staves with nothing on them, in the
/// measures from `first` to `last`.
pub fn fill_empty(
    score: &mut InterpretedScore,
    first: Link,
    last: Link,
) -> Result<Filled, EditError> {
    let mut filled = Filled::default();
    let all: Vec<Link> = measures(score).into_iter().map(|m| m.0).collect();
    let from = all.iter().position(|&m| m == first).unwrap_or(0);
    let to = all.iter().position(|&m| m == last).unwrap_or(0);
    let staves = crate::draw::helpers::count_staves(score) as i8;
    for &measure in all.get(from..=to).unwrap_or_default() {
        let end = end_meas_search(score, measure);
        let inside = reformat::range(score, measure, end);
        let is_sync = |l: &Link| matches!(score.get(*l).map(|o| &o.data), Some(ObjData::Sync(_)));
        let syncs: Vec<Link> = inside.into_iter().filter(is_sync).collect();
        let mut sync = syncs.first().copied();
        for staffn in 1..=staves {
            // IsRangeEmpty. The staff's own voice has its number.
            let key = |l: &Link| score.get(*l).map_or(NILINK, |o| o.header.first_sub_obj);
            let notes = || syncs.iter().flat_map(|l| score.get_notes(key(l)));
            if notes().any(|n| n.header.staffn == staffn) {
                continue;
            }
            if notes().any(|n| n.voice == staffn) {
                filled.other_staff = true;
                continue;
            }
            let rest = NewNote {
                staffn,
                voice: staffn,
                half_ln: 0,
                accident: 0,
                l_dur: WHOLE_L_DUR,
                ndots: 0,
                rest: true,
            };
            let new = match sync {
                Some(sync) => add_note_to_sync(score, sync, rest)?,
                None => insert_sync(score, end, &rest)?,
            };
            sync = Some(new.sync);
            filled.count += 1;
        }
    }
    if filled.count > 0 {
        barlines::number_measures(score, None);
    }
    Ok(filled)
}
