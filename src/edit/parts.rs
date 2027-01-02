//! Extract Parts (OG CFilesEditor/Extract.cp and ExtractHighLevel.cp): a score with the staves
//! of one part alone, and rests of several measures where it has nothing to play.

use super::master::Master;
use super::reformat::{
    self, delete_range, find_left, fix_structure, is_system, move_before, range, Reformat,
};
use super::settings::change_headers;
use super::{barlines, set_n_entries, unlink, EditError};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::GraphicType;
use std::collections::{BTreeMap, HashSet};

/// `WHOLEMR_L_DUR`
const WHOLE_MEASURE: i8 = -1;
const LONGEST_REST: i8 = 127;
/// `BAR_SINGLE`
const SINGLE_BAR: i8 = 1;
/// `config.titleMargin`, in points
const TITLE_MARGIN: i16 = 36;
/// Where the score header has `nstaves` and `voiceTab`, and how many voices there can be
const N_STAVES: usize = 8;
pub(super) const VOICE_TAB: usize = 1636;
pub(super) const MAX_VOICES: usize = 100;

/// How to lay out a part: spacing in percent, and the number of a staff size, if it isn't to be
/// that of the score. OG has only the first.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub percent: i16,
    pub staff_size: Option<i16>,
}

/// `CreatePartDoc`, for a part by its place in `part_infos`. With a layout, it is respaced and
/// reformatted, as `ReformatPart` does.
pub fn extract(
    score: &InterpretedScore,
    part: usize,
    layout: Option<Layout>,
) -> Result<InterpretedScore, EditError> {
    let mut new = score.clone();
    let score = &mut new;
    let Some(info) = score.part_infos.get(part).cloned() else {
        return Err(EditError::NoSuchPlace);
    };
    let (first, last) = (info.first_staff, info.last_staff);
    let staves = last - first + 1;
    score.heaps_raw = None;
    // Tablature takes the notes along that it shows of a staff in another part.
    for (from, to) in crate::follow::followers(score) {
        if (first..=last).contains(&to) && from < first {
            crate::follow::separate(score, to);
        }
    }

    let down = first - 1;
    drop_staves(score, |s| (first..=last).contains(&s), |s| s - down, true);
    let mut only = info;
    (only.first_staff, only.last_staff) = (1, staves);
    for parts in [&mut score.part_infos, &mut score.master_part_infos] {
        parts.truncate(1);
        parts.push(only.clone());
    }
    number_voices(score, part, first, staves);
    fix_structure(score);
    multibar_rests(score, staves)?;
    fix_structure(score);
    fix_connections(score, staves);
    change_headers(score, |_, h| {
        h.nstaves = staves as i16;
        h.other_names = 0;
        h.d_indent_other = 0;
    })?;
    barlines::number_measures(score, None);
    set_heights(score, staves);
    for m in all_measures(score) {
        crate::time_stamps::fix_time_stamps(score, m);
    }

    if let Some(size) = layout.and_then(|l| l.staff_size) {
        let mut master = Master::of(score)?;
        if size != master.staff_size() && master.set_staff_size(size, true) {
            *score = master.apply();
        }
    }
    if let Some(Layout { percent, .. }) = layout {
        let systems = score.walk().filter(|o| is_system(&o.data));
        let systems: Vec<Link> = systems.map(|o| o.index).collect();
        super::clipboard::keep_slurs_flat(score, |score| {
            for system in systems {
                let measures = reformat::measures_in(score, system);
                crate::respace::respace_to(score, &measures, percent);
            }
        });
        reformat::set_space_percent(score, percent);
        let links: Vec<Link> = score.walk().map(|o| o.index).collect();
        let how = Reformat {
            // OG always has its usual margin, even if the score has room for a longer title.
            title_margin: reformat::title_margin(score)
                .map_or(TITLE_MARGIN, |m| m.max(TITLE_MARGIN)),
            ..Reformat::usual(score)
        };
        if let (Some(&from), Some(&to)) = (links.first(), links.last()) {
            reformat::reformat(score, from, to, &how).map_err(EditError::CantReformat)?;
        }
    }
    Ok(new)
}

fn all_measures(score: &InterpretedScore) -> Vec<Link> {
    let all = score.walk().filter(|o| reformat::is_measure(&o.data));
    all.map(|o| o.index).collect()
}

/// Tempo marks and rehearsal marks go into every part. OG says that it tries to do that, but it
/// loses those on notes that the part doesn't have.
fn is_for_all(data: &ObjData) -> bool {
    match data {
        ObjData::Tempo(_) => true,
        ObjData::Graphic(g) => g.graphic_type == GraphicType::GrRehearsal as i8,
        _ => false,
    }
}

/// The same mark can be over several staves: which to leave out so that a part gets one, its own
/// if there are any. They are attached to the same thing, or one after the other in the list.
fn repeated_marks(score: &InterpretedScore, on: impl Fn(i8) -> bool) -> HashSet<Link> {
    struct Series {
        tempo: bool,
        attached_to: Vec<Link>,
        /// And whether they are ours
        marks: Vec<(Link, bool)>,
    }
    let mut series: Vec<Series> = Vec::new();
    let mut is_after_one = false;
    for o in score.walk() {
        if !is_for_all(&o.data) {
            is_after_one = false;
            continue;
        }
        let mut data = o.data.clone();
        let to = reformat::attached_to(&mut data).map_or(NILINK, |l| *l);
        let is_ours = staff_of(&mut data).is_some_and(|s| on(*s));
        let is_tempo = matches!(data, ObjData::Tempo(_));
        let last = is_after_one && series.last().is_some_and(|s| s.tempo == is_tempo);
        let same = |s: &Series| s.tempo == is_tempo && s.attached_to.contains(&to);
        let same = series.iter().rposition(same);
        match same.or(last.then(|| series.len() - 1)) {
            Some(i) => {
                series[i].attached_to.push(to);
                series[i].marks.push((o.index, is_ours));
            }
            None => series.push(Series {
                tempo: is_tempo,
                attached_to: vec![to],
                marks: vec![(o.index, is_ours)],
            }),
        }
        is_after_one = true;
    }
    let mut repeated = HashSet::new();
    for Series { marks, .. } in series {
        let any_ours = marks.iter().any(|m| m.1);
        let others = marks.iter().enumerate().filter(|(i, m)| match any_ours {
            true => !m.1,
            false => *i > 0,
        });
        repeated.extend(others.map(|(_, m)| m.0));
    }
    repeated
}

/// Attach marks that are for all parts to something else if what they are attached to is
/// `gone`: the next notes or rests in the measure, or else those before, or else its barline.
fn keep_marks(score: &mut InterpretedScore, gone: &HashSet<Link>) {
    let mut moves = Vec::new();
    for o in score.walk().filter(|o| is_for_all(&o.data)) {
        let mut data = o.data.clone();
        let Some(to) = reformat::attached_to(&mut data).copied() else {
            continue;
        };
        if gone.contains(&o.index) || !gone.contains(&to) {
            continue;
        }
        let find = |next: fn(&InterpretedScore, Link) -> Link| {
            let mut link = next(score, to);
            while let Some(o) = score.get(link) {
                match &o.data {
                    ObjData::Sync(_) if !gone.contains(&link) => return Some(link),
                    ObjData::Measure(_) | ObjData::System(_) => return None,
                    _ => link = next(score, link),
                }
            }
            None
        };
        let bar = || find_left(score, to, reformat::is_measure);
        let new = find(reformat::right)
            .or_else(|| find(reformat::left))
            .or_else(bar);
        moves.extend(new.map(|new| (o.index, new)));
    }
    for (mark, new) in moves {
        if let Some(to) = score
            .get_mut(mark)
            .and_then(|o| reformat::attached_to(&mut o.data))
        {
            *to = new;
        }
        move_before(score, mark, new);
    }
}

/// `SelectPart` and `ExtMapStaves`, or `DeletePart`: leave out what is on staves that `on`
/// doesn't want, and give the others their new numbers. This is also for the Master Page.
pub(super) fn drop_staves(
    score: &mut InterpretedScore,
    on: impl Fn(i8) -> bool,
    new: impl Fn(i8) -> i8,
    extracting: bool,
) {
    let is_page = |link: Link| score.get(link).is_some_and(|o| reformat::is_page(&o.data));
    let repeated = match extracting {
        true => repeated_marks(score, &on),
        false => HashSet::new(),
    };
    let mut gone = HashSet::new();
    for o in score.walk() {
        let keep = match &o.data {
            ObjData::BeamSet(x) => on(x.ext_header.staffn),
            ObjData::Tuplet(x) => on(x.ext_header.staffn),
            ObjData::Ottava(x) => on(x.ext_header.staffn),
            ObjData::Ending(x) => on(x.ext_header.staffn),
            ObjData::Spacer(x) => on(x.ext_header.staffn),
            ObjData::Slur(x) => on(x.ext_header.staffn),
            ObjData::Graphic(x) => {
                let everywhere = extracting && x.graphic_type == GraphicType::GrRehearsal as i8;
                on(x.ext_header.staffn) || is_page(x.first_obj) || everywhere
            }
            ObjData::Tempo(x) => extracting || on(x.ext_header.staffn),
            _ => true,
        } && !repeated.contains(&o.index);
        if !keep {
            gone.insert(o.index);
        }
    }

    macro_rules! only_ours {
        ($($map:ident),*) => {
            $(for subs in score.$map.values_mut() {
                subs.retain(|s| on(s.header.staffn));
                subs.iter_mut().for_each(|s| s.header.staffn = new(s.header.staffn));
            })*
        };
    }
    only_ours!(
        notes,
        grnotes,
        measures,
        psmeas_subs,
        clefs,
        keysigs,
        timesigs,
        dynamics,
        rptend_subs
    );
    for subs in score.staffs.values_mut() {
        subs.retain(|s| on(s.staffn));
        subs.iter_mut().for_each(|s| s.staffn = new(s.staffn));
    }
    for subs in score.connects.values_mut() {
        // The connections of a part, not of groups it is in
        let whole = |c: &crate::obj_types::AConnect| (c.staff_above..=c.staff_below).all(&on);
        subs.retain(|c| c.conn_level == 0 || !extracting || whole(c));
        subs.retain_mut(|c| {
            let mut left = (c.staff_above..=c.staff_below).filter(|&s| on(s)).map(&new);
            if c.conn_level == 0 {
                return true;
            }
            let Some(top) = left.next() else { return false };
            let bottom = left.last().unwrap_or(top);
            (c.staff_above, c.staff_below) = (top, bottom);
            true
        });
    }

    let links: Vec<Link> = score.objects.iter().map(|o| o.index).collect();
    for link in links {
        let Some(obj) = score.get(link) else { continue };
        let key = &obj.header.first_sub_obj;
        macro_rules! count {
            ($map:ident) => {
                score.$map.get(key).map(Vec::len)
            };
        }
        let left = match &obj.data {
            ObjData::Sync(_) => count!(notes),
            ObjData::GrSync(_) => count!(grnotes),
            ObjData::Measure(_) => count!(measures),
            ObjData::PsMeas(_) => count!(psmeas_subs),
            ObjData::Clef(_) => count!(clefs),
            ObjData::KeySig(_) => count!(keysigs),
            ObjData::TimeSig(_) => count!(timesigs),
            ObjData::Dynamic(_) => count!(dynamics),
            ObjData::RptEnd(_) => count!(rptend_subs),
            ObjData::Staff(_) => count!(staffs),
            ObjData::Connect(_) => count!(connects),
            _ => None,
        };
        match left {
            Some(0) => {
                gone.insert(link);
            }
            Some(n) => set_n_entries(score, link, n),
            None => {}
        }
        if let Some(staffn) = score.get_mut(link).and_then(|o| staff_of(&mut o.data)) {
            if *staffn >= 1 {
                *staffn = if on(*staffn) { new(*staffn) } else { 1 };
            }
        }
    }
    if extracting {
        keep_marks(score, &gone);
    }
    // What is attached to something that isn't there goes too.
    for o in score.walk() {
        let to = reformat::attached_to(&mut o.data.clone()).copied();
        // Old files can have slurs that end where their voice has nothing.
        let ends = match &o.data {
            ObjData::Slur(s) => [s.first_sync_l, s.last_sync_l],
            _ => [NILINK; 2],
        };
        if to.iter().chain(&ends).any(|to| gone.contains(to)) {
            gone.insert(o.index);
        }
    }
    let there: Vec<Link> = score.walk().map(|o| o.index).collect();
    for link in there.into_iter().filter(|l| gone.contains(l)) {
        unlink(score, link);
    }
}

pub(super) fn staff_of(data: &mut ObjData) -> Option<&mut i8> {
    match data {
        ObjData::BeamSet(x) => Some(&mut x.ext_header.staffn),
        ObjData::Tuplet(x) => Some(&mut x.ext_header.staffn),
        ObjData::Ottava(x) => Some(&mut x.ext_header.staffn),
        ObjData::Ending(x) => Some(&mut x.ext_header.staffn),
        ObjData::Spacer(x) => Some(&mut x.ext_header.staffn),
        ObjData::Slur(x) => Some(&mut x.ext_header.staffn),
        ObjData::Graphic(x) => Some(&mut x.ext_header.staffn),
        ObjData::Tempo(x) => Some(&mut x.ext_header.staffn),
        _ => None,
    }
}

/// `ExtCompactVoiceNums`: the staves' own voices first, and then the others, without gaps.
fn number_voices(score: &mut InterpretedScore, part: usize, first: i8, staves: i8) {
    let own = first..first + staves;
    let notes = score.notes.values().chain(score.grnotes.values()).flatten();
    let others: std::collections::BTreeSet<i8> = notes
        .map(|n| n.voice)
        .filter(|v| !own.contains(v))
        .collect();
    let map: BTreeMap<i8, i8> = own.chain(others).zip(1..).collect();

    let raw = score.score_header_raw.as_mut();
    let table = raw.and_then(|h| h.get_mut(VOICE_TAB..VOICE_TAB + 2 * (MAX_VOICES + 1)));
    if let Some(table) = table {
        let old = table.to_vec();
        table[2..].fill(0);
        for (&from, &to) in &map {
            let (from, to) = (2 * from as usize, 2 * to as usize);
            let entry = old[from..from + 2].to_vec();
            // One in another part's place, if that can be
            let known = entry[0] as usize == part;
            table[to] = 1;
            table[to + 1] = if known {
                entry[1]
            } else {
                6 << 5 | (to / 2) as u8
            };
        }
    }
    let new = |v: i8| map.get(&v).copied().unwrap_or(1);
    let notes = score.notes.values_mut().chain(score.grnotes.values_mut());
    notes.flatten().for_each(|n| n.voice = new(n.voice));
    for o in &mut score.objects {
        let voice = match &mut o.data {
            ObjData::BeamSet(x) => &mut x.voice,
            ObjData::Tuplet(x) => &mut x.voice,
            ObjData::Slur(x) => &mut x.voice,
            ObjData::Graphic(x) if x.voice > 0 => &mut x.voice,
            _ => continue,
        };
        *voice = new(*voice);
    }
}

/// `MultibarRests`: one rest instead of each series of whole measures of rest, with nothing
/// but plain barlines between them.
fn multibar_rests(score: &mut InterpretedScore, staves: i8) -> Result<(), EditError> {
    struct Series {
        first: Link,
        last: Link,
        measures: i8,
    }
    let mut found: Vec<Series> = Vec::new();
    let mut now: Option<Series> = None;
    let mut possible = true;
    let mut at_start = false;
    let mut previous_is_bar = false;
    for o in score.walk() {
        let key = &o.header.first_sub_obj;
        let is_bar = reformat::is_measure(&o.data);
        let mut interrupted = false;
        match &o.data {
            ObjData::Measure(_) => {
                let kind = score.measures.get(key).and_then(|m| m.first());
                let plain = kind.is_some_and(|m| super::barlines::kind_of(m) == SINGLE_BAR);
                interrupted = !plain || previous_is_bar;
                possible = true;
                at_start = true;
            }
            ObjData::Sync(_) => {
                let notes = score.get_notes(*key);
                // One with a fermata stays on its own. OG makes it a part of the long one.
                let mut notes = notes.iter();
                let rest =
                    notes.all(|n| n.header.sub_type == WHOLE_MEASURE && n.first_mod == NILINK);
                interrupted = !rest;
                if rest && possible {
                    match &mut now {
                        Some(s) if s.measures < LONGEST_REST => {
                            s.last = o.index;
                            s.measures += 1;
                        }
                        _ => {
                            found.extend(now.take());
                            now = Some(Series {
                                first: o.index,
                                last: o.index,
                                measures: 1,
                            });
                        }
                    }
                }
                at_start = false;
            }
            ObjData::Page(_) | ObjData::System(_) | ObjData::Staff(_) | ObjData::Connect(_) => {}
            ObjData::Clef(_) | ObjData::KeySig(_) | ObjData::TimeSig(_) => {
                let in_measure = match &o.data {
                    ObjData::Clef(c) => c.in_measure,
                    ObjData::KeySig(k) => k.in_measure,
                    ObjData::TimeSig(t) => t.in_measure,
                    _ => false,
                };
                interrupted = in_measure;
                possible &= !in_measure || at_start;
            }
            _ => {
                interrupted = true;
                possible = false;
                at_start = false;
            }
        }
        if interrupted {
            found.extend(now.take());
        }
        previous_is_bar = is_bar;
    }
    found.extend(now);

    for s in found.into_iter().filter(|s| s.measures > 1) {
        // MakeMultibarRest
        let key = score
            .get(s.first)
            .map_or(NILINK, |o| o.header.first_sub_obj);
        let Some(model) = score.get_notes(key).first().cloned() else {
            continue;
        };
        let rests = (1..=staves).map(|staffn| {
            let mut rest = model.clone();
            rest.header.staffn = staffn;
            rest.header.sub_type = -s.measures;
            rest.voice = staffn;
            rest
        });
        score.notes.insert(key, rests.collect());
        set_n_entries(score, s.first, staves as usize);
        let start = reformat::right(score, s.first);
        let end = reformat::right(score, s.last);
        let systems: HashSet<Link> = range(score, start, end)
            .into_iter()
            .filter(|&l| score.get(l).is_some_and(|o| is_system(&o.data)))
            .collect();
        delete_range(score, start, end);
        // ExtFixCrossSysSlurs
        if let Some(system) = find_left(score, s.first, is_system) {
            for o in &mut score.objects {
                if let ObjData::Slur(slur) = &mut o.data {
                    if systems.contains(&slur.last_sync_l) {
                        slur.last_sync_l = system;
                    }
                }
            }
        }
    }
    Ok(())
}

/// `FixMeasures` and `FixConnects`: barlines go through all staves of the part, and its brace
/// is next to them.
fn fix_connections(score: &mut InterpretedScore, staves: i8) {
    let below = if staves > 1 { staves } else { 0 };
    macro_rules! join {
        ($($map:ident),*) => {
            $(for s in score.$map.values_mut().flatten() {
                s.conn_above = (s.header.staffn > 1) as u8 != 0;
                s.conn_staff = if s.header.staffn > 1 { 0 } else { below };
            })*
        };
    }
    join!(measures, psmeas_subs);
    for s in score.rptend_subs.values_mut().flatten() {
        s.conn_above = (s.header.staffn > 1) as u8;
        s.conn_staff = if s.header.staffn > 1 { 0 } else { below };
    }
    let space = score.staffs.values().flatten().next();
    let space = space.map_or(96, |s| s.staff_height / (s.staff_lines as Ddist - 1).max(1));
    for c in score.connects.values_mut().flatten() {
        // PartLevel
        if c.conn_level == 7 {
            c.xd = -(7 * space / 4);
        }
    }
}

/// `NormalizePartFormat`: show all staves, with the same distances in all systems, those of the
/// score's Master Page.
fn set_heights(score: &mut InterpretedScore, staves: i8) {
    let header = score.score_header_raw.as_deref();
    let header = header.and_then(|h| crate::doc_types::ScoreHeader::from_n105_bytes(h).ok());
    let ledgers = header.map_or(12, |h| h.ledger_y_sp) as i32;
    let staff_of = |obj: &crate::ngl::interpret::InterpretedObject| match obj.data {
        ObjData::Staff(_) => score.staffs.get(&obj.header.first_sub_obj).cloned(),
        _ => None,
    };
    let master = score.master_page_list().into_iter().find_map(staff_of);
    let Some(master) = master.or_else(|| score.walk().find_map(staff_of)) else {
        return;
    };
    let mut master = master;
    master.sort_by_key(|s| s.staffn);
    let Some(height) = master.first().map(|s| s.staff_height as i32) else {
        return;
    };
    let room = ledgers * height / 8;
    let up = master[0].staff_top as i32 - room - height / 8;
    let tops: Vec<i32> = master.iter().map(|s| s.staff_top as i32 - up).collect();
    let heights: Vec<i32> = master.iter().map(|s| s.staff_height as i32).collect();
    let n = staves as usize;
    if tops.len() < n {
        return;
    }
    // MEAS_BOTTOM
    let bottom = tops[n - 1] + heights[n - 1] + ledgers * heights[n - 1] / 8;

    for s in score.staffs.values_mut().flatten() {
        let i = s.staffn as usize - 1;
        s.staff_top = tops[i] as Ddist;
        s.visible = true;
        s.space_below = match tops.get(i + 1).filter(|_| i + 1 < n) {
            Some(next) => (next - tops[i] - heights[i]) as Ddist,
            None => (bottom - tops[i] - heights[i]) as Ddist,
        };
    }
    for m in score.measures.values_mut().flatten() {
        let i = m.header.staffn as usize - 1;
        m.measure_visible = true;
        m.meas_size_rect.top = match i {
            0 => 0,
            _ => (tops[i - 1] + heights[i - 1]) as Ddist,
        };
        m.meas_size_rect.bottom = match i + 1 {
            next if next < n => tops[next] as Ddist,
            _ => bottom as Ddist,
        };
    }
    for o in &mut score.objects {
        if let ObjData::System(s) = &mut o.data {
            // Too high for a page, but no reason to stop
            s.system_rect.bottom = s.system_rect.top.saturating_add(bottom as Ddist);
        }
    }
    let raw = score.score_header_raw.as_mut();
    if let Some(at) = raw.and_then(|h| h.get_mut(N_STAVES..N_STAVES + 2)) {
        at.copy_from_slice(&(staves as i16).to_be_bytes());
    }
}
