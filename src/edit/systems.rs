//! Whole systems and pages: adding, clearing, copying and pasting them.
//!
//! Port of OG CFilesEditor/SysPageEdit.cp, and of `AddSystem` and `AddPage`
//! (CFilesBoth/Score.cp).

use super::clipboard::{fix_cross_links, insert_some, Clip};
use super::cross_system::{self, Truncated};
use super::reformat::{
    attached_to, contexts_at, create_page, create_system, delete_range, find_left, find_right,
    fix_measure_widths, fix_structure, height_of, is_measure, is_page, is_system, left, page_end,
    pt2d, range, reformat, right, system_end, system_rect, title_margin, CantReformat, Layout,
    Reformat,
};
use super::{attached, barlines, grace, insert_object, signs, spans, unlink, EditError};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::defs::{CLEF_TYPE, KEYSIG_TYPE, TIMESIG_TYPE};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{
    AClef, AKeySig, ATimeSig, Clef, Context, KeySig, SubObjHeader, System, TimeSig,
};
use crate::time_stamps::measure_of;
use std::collections::{HashMap, HashSet};

/// Why something can't be done to a system or page: 'STR#' 234.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CantEditSystem {
    ClearFirstSystem,
    ClearOnlySystem,
    PasteSystem,
    ClearFirstPage,
    PastePages,
    /// The page has no room for another system.
    NoRoom,
}

impl From<CantReformat> for EditError {
    fn from(why: CantReformat) -> Self {
        EditError::CantReformat(why)
    }
}

const NO_LAYOUT: EditError = EditError::CantReformat(CantReformat::NoLayout);

fn is(score: &InterpretedScore, link: Link, kind: fn(&ObjData) -> bool) -> bool {
    score.get(link).is_some_and(|o| kind(&o.data))
}

fn tail(score: &InterpretedScore) -> Link {
    score.walk().last().map_or(NILINK, |o| o.index)
}

/// The score's first object, a Page.
fn head(score: &InterpretedScore) -> Link {
    score.walk().next().map_or(NILINK, |o| o.index)
}

fn page_of(score: &InterpretedScore, system: Link) -> Link {
    match score.get(system).map(|o| &o.data) {
        Some(ObjData::System(s)) => s.page_l,
        _ => NILINK,
    }
}

/// `FirstSysInPage`
fn is_first_on_page(score: &InterpretedScore, system: Link) -> bool {
    find_right(score, page_of(score, system), is_system) == Some(system)
}

/// `BeforeFirstMeas`: whether something is before the first barline of its system, or before
/// any system.
pub(super) fn is_before_first_bar(score: &InterpretedScore, link: Link) -> bool {
    match find_left(score, link, is_system) {
        None => true,
        Some(system) => {
            let bar = find_right(score, system, is_measure).unwrap_or(NILINK);
            range(score, system, bar).contains(&link)
        }
    }
}

fn first_bar(score: &InterpretedScore, system: Link) -> Result<Link, EditError> {
    find_right(score, system, is_measure).ok_or(NO_LAYOUT)
}

/// Move systems down, or up, from `system` to the last on its page.
fn shift_systems(score: &mut InterpretedScore, system: Option<Link>, by: i32) {
    let Some(system) = system else { return };
    for link in range(score, system, page_end(score, system)) {
        if let Some(ObjData::System(s)) = score.get_mut(link).map(|o| &mut o.data) {
            s.system_rect.top = (s.system_rect.top as i32 + by) as Ddist;
            s.system_rect.bottom = (s.system_rect.bottom as i32 + by) as Ddist;
        }
    }
}

/// The next system, if it is on the same page.
fn next_on_page(score: &InterpretedScore, system: Link) -> Option<Link> {
    let next = system_end(score, system);
    is(score, next, is_system).then_some(next)
}

/// `ChangeSysIndent`, for what was the score's first system, and its time signature, which
/// the new first one has.
fn demote_first(score: &mut InterpretedScore, layout: &Layout, system: Link) {
    let by = (layout.indent_other - layout.indent_first) as Ddist;
    if let Some(ObjData::System(s)) = score.get_mut(system).map(|o| &mut o.data) {
        s.system_rect.left += by;
    }
    let bar = find_right(score, system, is_measure).unwrap_or(NILINK);
    for link in range(score, system, bar) {
        let Some(obj) = score.get(link) else { continue };
        let key = obj.header.first_sub_obj;
        match obj.data {
            ObjData::Staff(_) => {
                for s in score.staffs.get_mut(&key).into_iter().flatten() {
                    s.staff_right -= by;
                }
            }
            ObjData::TimeSig(_) => {
                // What is attached to it, such as a tempo mark, goes to the barline.
                for o in score.objects.iter_mut() {
                    if let Some(to) = attached_to(&mut o.data).filter(|to| **to == link) {
                        *to = bar;
                    }
                }
                unlink(score, link);
            }
            _ => {}
        }
    }
}

/// What to do after systems were added, taken away or put in.
fn finish(score: &mut InterpretedScore, new: &[Link]) {
    fix_structure(score);
    barlines::number_measures(score, None);
    for &system in new {
        fix_measure_widths(score, system);
    }
    let first = score.walk().find(|o| is_measure(&o.data)).map(|o| o.index);
    if let Some(first) = first {
        signs::fix_times_from(score, first);
    }
}

// ── Add System and Add Page ─────────────────────────────────────

/// What to reformat if a page has no room for the system to be added: the rest of the page,
/// or of the score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    Page,
    Score,
}

/// What was added.
#[derive(Debug)]
pub struct Added {
    pub system: Link,
    /// What comes after it, for the insertion point
    pub after: Link,
    pub truncated: Truncated,
}

/// `AddSysInsertPt` and `AddSystem`: an empty system after the one that `at` is in, or before
/// it if `at` is before its first barline.
pub fn add_system(
    score: &mut InterpretedScore,
    at: Option<Link>,
    overflow: Option<Overflow>,
) -> Result<Added, EditError> {
    let layout = Layout::of(score).ok_or(NO_LAYOUT)?;
    let at = at.unwrap_or(tail(score));
    let mut first_on_page = false;
    let before = if is_before_first_bar(score, at) {
        let here = find_left(score, at, is_system);
        first_on_page = here.is_some_and(|s| is_first_on_page(score, s));
        here
    } else if is(score, at, is_page) {
        Some(at)
    } else {
        let next = find_right(score, at, is_system);
        next.map(|s| match is_first_on_page(score, s) {
            true => page_of(score, s),
            false => s,
        })
    };
    let before = before.unwrap_or(tail(score));
    let previous = find_left(score, left(score, before), is_system);

    // RoomForSystem
    let page = find_left(score, left(score, before), is_page).ok_or(NO_LAYOUT)?;
    let last = find_left(score, left(score, page_end(score, page)), is_system);
    let rect = system_rect(score, last.ok_or(NO_LAYOUT)?);
    let room = rect.bottom as i32 + height_of(&rect) < layout.bottom;
    if !room && overflow.is_none() {
        return Err(EditError::CantEditSystem(CantEditSystem::NoRoom));
    }

    let top = match previous {
        None => system_rect(score, before).top as i32,
        Some(_) if first_on_page => layout.system_top(),
        Some(p) => system_rect(score, p).bottom as i32,
    };
    let like = find_left(score, left(score, before), is_measure);
    let like = like.or_else(|| find_right(score, before, is_measure));
    let made = create_system(score, &layout, before, top, like.ok_or(NO_LAYOUT)?, None);
    let (system, _) = made.ok_or(NO_LAYOUT)?;
    if previous.is_none() {
        demote_first(score, &layout, before);
    }
    fix_structure(score);
    let next = next_on_page(score, system);
    let height = height_of(&system_rect(score, system));
    shift_systems(score, next, height);
    let mut truncated = Truncated::default();
    cross_system::fix(score, head(score), NILINK, &mut truncated);
    finish(score, &[system]);

    if let Some(overflow) = overflow.filter(|_| !room) {
        let last = match overflow {
            Overflow::Page => find_left(score, left(score, page_end(score, system)), is_system),
            Overflow::Score => find_left(score, tail(score), is_system),
        };
        let how = Reformat {
            systems: false,
            title_margin: title_margin(score).unwrap_or(0),
            ..Reformat::usual(score)
        };
        // The new system can get another object if it goes to a new page.
        let number = systems(score).iter().position(|&s| s == system);
        reformat(score, system, last.unwrap_or(system), &how)?;
        let system = number.and_then(|n| systems(score).get(n).copied());
        let system = system.ok_or(NO_LAYOUT)?;
        return Ok(Added {
            system,
            after: system_end(score, system),
            truncated,
        });
    }
    Ok(Added {
        system,
        after: system_end(score, system),
        truncated,
    })
}

fn systems(score: &InterpretedScore) -> Vec<Link> {
    let all = score.walk().filter(|o| is_system(&o.data));
    all.map(|o| o.index).collect()
}

/// `AddPageInsertPt` and `AddPage`: a page with an empty system, after the one that `at` is
/// on, or before it if `at` is before the page's first barline.
pub fn add_page(score: &mut InterpretedScore, at: Option<Link>) -> Result<Added, EditError> {
    let layout = Layout::of(score).ok_or(NO_LAYOUT)?;
    let at = at.unwrap_or(tail(score));
    let system = find_left(score, at, is_system);
    let before = match system.or_else(|| find_right(score, at, is_system)) {
        Some(s) if is_before_first_bar(score, at) && is_first_on_page(score, s) => {
            page_of(score, s)
        }
        _ => find_right(score, at, is_page).unwrap_or(tail(score)),
    };
    let old_first = systems(score).first().copied().ok_or(NO_LAYOUT)?;
    let is_first = find_left(score, left(score, before), is_page).is_none();
    let top = match is_first {
        true => layout.top + pt2d(title_margin(score).unwrap_or(0)),
        false => layout.system_top(),
    };
    let like = find_left(score, left(score, before), is_measure);
    let like = like.or_else(|| find_right(score, before, is_measure));
    let made = create_page(score, &layout, before, top, like.ok_or(NO_LAYOUT)?, None);
    let (page, _) = made.ok_or(NO_LAYOUT)?;
    if is_first {
        demote_first(score, &layout, old_first);
    }
    fix_structure(score);
    let system = find_right(score, page, is_system).ok_or(NO_LAYOUT)?;
    let mut truncated = Truncated::default();
    cross_system::fix(score, head(score), NILINK, &mut truncated);
    finish(score, &[system]);
    Ok(Added {
        system,
        after: system_end(score, system),
        truncated,
    })
}

// ── Clear and Copy ──────────────────────────────────────────────

/// `EditSysGetStartL`: the insertion point at the end of a system is before the next one, or
/// before a page.
fn start_of_edit(score: &InterpretedScore, at: Link) -> Link {
    if is(score, at, is_page) {
        left(score, at)
    } else if is(score, at, is_system) && !is_first_on_page(score, at) {
        find_left(score, left(score, at), is_system).unwrap_or(at)
    } else {
        at
    }
}

/// The system that Clear System and Copy System are for.
pub fn system_to_edit(score: &InterpretedScore, at: Link) -> Option<Link> {
    let at = start_of_edit(score, at);
    find_left(score, at, is_system).or_else(|| find_right(score, at, is_system))
}

/// The first and last page that Clear Pages and Copy Pages are for. `last` is the last object
/// selected, or before the insertion point.
pub fn pages_to_edit(score: &InterpretedScore, at: Link, last: Link) -> Option<(Link, Link)> {
    let at = if is(score, at, is_page) {
        left(score, at)
    } else {
        at
    };
    let first = find_left(score, at, is_page).or_else(|| find_right(score, at, is_page))?;
    Some((first, find_left(score, last, is_page).unwrap_or(first)))
}

/// Take away slurs, beams, hairpins and other things that are left with only one of their
/// ends: `FixDelCrossSysObjs`, and `PPageFixDelSlurs`.
fn drop_halves(score: &mut InterpretedScore) {
    let there: HashSet<Link> = score.walk().map(|o| o.index).collect();
    let gone = |link: Link| link != NILINK && !there.contains(&link);
    let next_system = |score: &InterpretedScore, link: Link| {
        find_right(score, system_end(score, link), is_system).unwrap_or(NILINK)
    };
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();

    let mut dangling = Vec::new();
    for &link in &links {
        match score.get(link).map(|o| &o.data) {
            Some(ObjData::Slur(s)) => {
                let on = is(score, s.last_sync_l, is_system)
                    && s.last_sync_l != next_system(score, link);
                if gone(s.first_sync_l) || gone(s.last_sync_l) || on {
                    dangling.push(link);
                }
            }
            Some(ObjData::Dynamic(d)) if gone(d.first_sync_l) || gone(d.last_sync_l) => {
                unlink(score, link)
            }
            Some(ObjData::Graphic(g)) if gone(g.first_obj) || gone(g.last_obj) => {
                unlink(score, link)
            }
            Some(ObjData::Ending(e)) if gone(e.first_obj_l) || gone(e.last_obj_l) => {
                unlink(score, link)
            }
            Some(ObjData::Tempo(t)) if gone(t.first_obj_l) => unlink(score, link),
            _ => {}
        }
    }
    for &slur in &dangling {
        attached::remove_slur(score, slur);
    }
    // The second halves of those, and of what was in the systems that are gone
    for &link in links.iter().filter(|l| !dangling.contains(l)) {
        if let Some(ObjData::Slur(s)) = score.get(link).map(|o| &o.data) {
            let halved = is(score, s.first_sync_l, is_measure);
            let system = |l: Link| find_left(score, l, is_system);
            let other = attached::other_half(score, link).and_then(system);
            let before = system(link).and_then(|s| system(left(score, s)));
            if halved && (other.is_none() || other != before) {
                attached::remove_slur(score, link);
            }
        }
    }

    // Beams of grace notes aren't made in halves, but a barline can be put in one, and a system begin there.
    for &link in &links {
        let Some(ObjData::BeamSet(b)) = score.get(link).map(|o| &o.data) else {
            continue;
        };
        let (voice, is_grace) = (b.voice, b.grace != 0);
        let mut all = grace::grace_beams(score, voice).into_iter();
        let Some((_, mut syncs)) = all.find(|found| is_grace && found.0 == link) else {
            continue;
        };
        let before = syncs.len();
        syncs.retain(|s| there.contains(s));
        if syncs.len() < before {
            grace::remove_beam(score, (link, syncs.clone()), voice);
            grace::beam(score, &syncs, voice);
        }
    }

    let beams: Vec<(Link, i8, bool)> = links
        .iter()
        .filter_map(|&l| match &score.get(l)?.data {
            ObjData::BeamSet(b) if b.cross_system != 0 => Some((l, b.voice, b.first_system != 0)),
            _ => None,
        })
        .collect();
    for (i, &(beam, voice, first)) in beams.iter().enumerate() {
        let mut others: Box<dyn Iterator<Item = &(Link, i8, bool)>> = match first {
            true => Box::new(beams[i + 1..].iter()),
            false => Box::new(beams[..i].iter().rev()),
        };
        let other = others.find(|o| o.1 == voice).filter(|o| o.2 != first);
        let system = |l: Link| find_left(score, l, is_system).unwrap_or(NILINK);
        let joined = other.is_some_and(|o| {
            let (a, b) = if first { (beam, o.0) } else { (o.0, beam) };
            next_system(score, a) == system(b)
        });
        if !joined {
            // OG leaves the beam as it is; with the rest of it gone, it can be made again.
            let syncs = spans::members(score, beam);
            spans::remove_beam(score, beam);
            let _ = spans::beam_notes(score, &syncs, voice);
        }
    }
}

/// `ClearSystem`. Returns where the insertion point goes.
pub fn clear_system(score: &mut InterpretedScore, system: Link) -> Result<Link, EditError> {
    let before = find_left(score, left(score, system), is_system);
    if before.is_none() {
        return Err(EditError::CantEditSystem(CantEditSystem::ClearFirstSystem));
    }
    let next = system_end(score, system);
    if is_first_on_page(score, system) && !is(score, next, is_system) {
        return Err(EditError::CantEditSystem(CantEditSystem::ClearOnlySystem));
    }
    let height = height_of(&system_rect(score, system));
    let following = next_on_page(score, system);
    delete_range(score, system, next);
    shift_systems(score, following, -height);
    fix_structure(score);
    drop_halves(score);
    // OG doesn't show a time signature that changed in the system.
    fix_context(score, next, true)?;
    finish(score, &[]);
    let after = find_right(score, next, is_system).and_then(|s| find_right(score, s, is_measure));
    Ok(after.map_or(tail(score), |bar| right(score, bar)))
}

/// `ClearPages`, for the pages from `first` to `last`.
pub fn clear_pages(score: &mut InterpretedScore, first: Link, last: Link) -> Result<(), EditError> {
    if find_left(score, left(score, first), is_page).is_none() {
        return Err(EditError::CantEditSystem(CantEditSystem::ClearFirstPage));
    }
    let end = page_end(score, last);
    delete_range(score, first, end);
    fix_structure(score);
    drop_halves(score);
    fix_context(score, end, true)?;
    finish(score, &[]);
    Ok(())
}

/// Systems or pages in the clipboard.
#[derive(Debug, Clone)]
pub struct Block {
    /// The score they are from, with nothing else.
    clip: Clip,
    /// Whether it is pages.
    pub pages: bool,
    pub count: usize,
}

impl Block {
    pub(super) fn score(&self) -> &InterpretedScore {
        &self.clip.score
    }

    /// One that was written as a score
    pub(super) fn again(score: InterpretedScore, pages: bool, count: usize) -> Self {
        Self {
            clip: Clip::whole(score),
            pages,
            count,
        }
    }
}

/// `CopySystem`
pub fn copy_system(score: &InterpretedScore, system: Link) -> Block {
    let mut clip = score.clone();
    clip.heaps_raw = None;
    let page = page_of(score, system);
    let end = system_end(score, system);
    // The page stays, but not what is attached to it.
    delete_range(&mut clip, right(score, page), system);
    delete_range(&mut clip, head(score), page);
    delete_range(&mut clip, end, tail(score));
    Block::of(clip, false, 1)
}

/// `CopyPages`
pub fn copy_pages(score: &InterpretedScore, first: Link, last: Link) -> Block {
    let mut clip = score.clone();
    clip.heaps_raw = None;
    let end = page_end(score, last);
    delete_range(&mut clip, head(score), first);
    delete_range(&mut clip, end, tail(score));
    let count = clip.walk().filter(|o| is_page(&o.data)).count();
    Block::of(clip, true, count)
}

impl Block {
    fn of(mut clip: InterpretedScore, pages: bool, count: usize) -> Self {
        fix_structure(&mut clip);
        drop_halves(&mut clip);
        Self {
            clip: Clip::whole(clip),
            pages,
            count,
        }
    }
}

// ── Paste ───────────────────────────────────────────────────────

/// `CompareScoreFormat`: whether two scores have the same staves in the same parts.
fn same_format(a: &InterpretedScore, b: &InterpretedScore) -> bool {
    let staves = |score: &InterpretedScore| {
        let real = score.part_infos.iter().filter(|p| p.first_staff > 0);
        real.map(|p| (p.first_staff, p.last_staff))
            .collect::<Vec<_>>()
    };
    let count = crate::draw::helpers::count_staves;
    staves(a) == staves(b) && count(a) == count(b)
}

/// `PasteSystem`, `Paste1stSysInPage` and `PastePages`. Systems go after the one that `at` is
/// in, or at the top of the page if `at` is before the page's first barline; likewise pages.
/// Returns what comes after them.
pub fn paste(score: &mut InterpretedScore, block: &Block, at: Link) -> Result<Link, EditError> {
    let from = &block.clip.score;
    let layout = Layout::of(score).ok_or(NO_LAYOUT)?;
    if !same_format(from, score) {
        return Err(EditError::CantEditSystem(match block.pages {
            true => CantEditSystem::PastePages,
            false => CantEditSystem::PasteSystem,
        }));
    }
    let old_first = systems(score).first().copied().ok_or(NO_LAYOUT)?;
    let old_title = title_margin(score).unwrap_or(0);
    let (before, top) = if block.pages {
        let page = if is(score, at, is_page) {
            Some(at)
        } else {
            let system = find_left(score, at, is_system).unwrap_or(old_first);
            let page = page_of(score, system);
            match is_before_first_bar(score, at) && is_first_on_page(score, system) {
                true => Some(page),
                false => find_right(score, right(score, page), is_page),
            }
        };
        (page.unwrap_or(tail(score)), 0)
    } else {
        let mut here = system_to_edit(score, at).ok_or(NO_LAYOUT)?;
        let opening = is_before_first_bar(score, at) && !is(score, at, is_page);
        if opening && is_first_on_page(score, here) {
            (here, system_rect(score, here).top as i32)
        } else {
            if opening && !is(score, at, is_system) {
                here = find_left(score, left(score, here), is_system).unwrap_or(here);
            }
            let bottom = system_rect(score, here).bottom as i32;
            (system_end(score, here), bottom)
        }
    };
    let new_first = find_left(score, left(score, before), is_system).is_none();
    let previous = left(score, before);

    let mut map: HashMap<Link, Link> = HashMap::new();
    let mut made = Vec::new();
    let mut new_page = None;
    let mut loose: Vec<Link> = Vec::new();
    for old in systems_and_pages(from) {
        if is(from, old, is_page) {
            new_page = Some(old);
            // What is attached to the page itself comes before its first system.
            let first = find_right(from, old, is_system).unwrap_or(NILINK);
            loose = range(from, right(from, old), first);
            continue;
        }
        let old_bar = first_bar(from, old)?;
        let signs = contexts_at(from, right(from, old_bar));
        let like = find_left(score, left(score, before), is_measure);
        let like = like.or_else(|| find_right(score, before, is_measure));
        let like = like.ok_or(NO_LAYOUT)?;
        let rect = system_rect(from, old);
        let page = new_page.take().filter(|_| block.pages);
        let y = match block.pages {
            false => top,
            true if new_first && made.is_empty() => layout.top + pt2d(old_title),
            true => rect.top as i32,
        };
        let (system, bar) = match page {
            Some(old_page) => {
                let made = create_page(score, &layout, before, y, like, Some(&signs));
                let (page, bar) = made.ok_or(NO_LAYOUT)?;
                map.insert(old_page, page);
                (find_left(score, bar, is_system).ok_or(NO_LAYOUT)?, bar)
            }
            None => {
                create_system(score, &layout, before, y, like, Some(&signs)).ok_or(NO_LAYOUT)?
            }
        };
        if let Some(ObjData::System(System { system_rect, .. })) =
            score.get_mut(system).map(|o| &mut o.data)
        {
            system_rect.bottom = (y + height_of(&rect)) as Ddist;
        }
        let voices = HashMap::new();
        if page.is_some() {
            insert_some(score, &block.clip, &loose, system, 0, &voices, &mut map)?;
        }
        frame_links(from, score, (old, old_bar), (system, bar), &mut map);
        // What is attached to the clefs and so on
        let extra: Vec<Link> = range(from, old, old_bar)
            .into_iter()
            .filter(|l| !is_frame(from, *l))
            .collect();
        insert_some(score, &block.clip, &extra, bar, 0, &voices, &mut map)?;
        let contents = range(from, right(from, old_bar), system_end(from, old));
        insert_some(score, &block.clip, &contents, before, 0, &voices, &mut map)?;
        for link in contents {
            place_measure(from, score, link, &map);
        }
        made.push(system);
    }
    fix_cross_links(score, &map);

    fix_structure(score);
    if new_first {
        demote_first(score, &layout, old_first);
    }
    let last = *made.last().ok_or(NO_LAYOUT)?;
    if !block.pages {
        let height = height_of(&system_rect(score, last));
        let next = next_on_page(score, last);
        shift_systems(score, next, height);
    }
    // Before the context is repaired, so that new signs don't count
    drop_halves(score);
    if !new_first {
        let first = right(score, previous);
        fix_context(score, first, false)?;
    }
    fix_context(score, before, false)?;
    finish(score, &made);
    Ok(before)
}

/// Links of the pages and systems, in order.
fn systems_and_pages(score: &InterpretedScore) -> Vec<Link> {
    let all = score.walk();
    all.filter(|o| is_system(&o.data) || is_page(&o.data))
        .map(|o| o.index)
        .collect()
}

/// Whether something at the start of a system belongs to every system, or, for the time
/// signature, to the first.
fn is_frame(score: &InterpretedScore, link: Link) -> bool {
    is(score, link, |d| {
        matches!(
            d,
            ObjData::System(_)
                | ObjData::Staff(_)
                | ObjData::Connect(_)
                | ObjData::Clef(_)
                | ObjData::KeySig(_)
                | ObjData::TimeSig(_)
        )
    })
}

/// Note what at the start of a new system corresponds to what at the start of the old one.
fn frame_links(
    from: &InterpretedScore,
    score: &InterpretedScore,
    old: (Link, Link),
    new: (Link, Link),
    map: &mut HashMap<Link, Link>,
) {
    let kind = |score: &InterpretedScore, l: Link| score.get(l).map(|o| o.header.obj_type);
    let there = range(score, new.0, new.1);
    for link in range(from, old.0, old.1) {
        let same = there.iter().find(|&&l| kind(score, l) == kind(from, link));
        if let Some(&same) = same.filter(|_| is_frame(from, link)) {
            map.insert(link, same);
        }
    }
    map.insert(old.1, new.1);
}

/// A pasted barline is where it was, and as wide.
fn place_measure(
    from: &InterpretedScore,
    score: &mut InterpretedScore,
    old: Link,
    map: &HashMap<Link, Link>,
) {
    let Some(obj) = from.get(old).filter(|o| is_measure(&o.data)) else {
        return;
    };
    let Some(new) = map.get(&old).and_then(|&l| score.get_mut(l)) else {
        return;
    };
    (new.header.xd, new.header.visible) = (obj.header.xd, obj.header.visible);
    if let (ObjData::Measure(new), ObjData::Measure(old)) = (&mut new.data, &obj.data) {
        new.space_percent = old.space_percent;
    }
    let key = new.header.first_sub_obj;
    let olds = from.measures.get(&obj.header.first_sub_obj);
    let olds: HashMap<i8, _> = olds
        .into_iter()
        .flatten()
        .map(|m| (m.header.staffn, m.header.visible))
        .collect();
    for m in score.measures.get_mut(&key).into_iter().flatten() {
        m.header.visible = olds.get(&m.header.staffn).copied().unwrap_or(true);
    }
}

fn plain(staffn: i8, sub_type: i8) -> SubObjHeader {
    SubObjHeader {
        next: NILINK,
        staffn,
        sub_type,
        selected: false,
        visible: true,
        soft: false,
    }
}

/// `PSysFixInitContext`: if the system after `before`, a System or Page, has other clefs or
/// signatures than what comes before it, show those at the end of the system before. With
/// `only_time`, just time signatures, which it doesn't show at its own start.
fn fix_context(
    score: &mut InterpretedScore,
    before: Link,
    only_time: bool,
) -> Result<(), EditError> {
    let Some(next) = find_right(score, before, is_system) else {
        return Ok(());
    };
    let bar = first_bar(score, next)?;
    // The end of the system before is before a new page, too.
    let page = left(score, before);
    let before = if is(score, page, is_page) {
        page
    } else {
        before
    };
    let was = contexts_at(score, before);
    let new = contexts_at(score, right(score, bar));
    let both = || (1i8..).zip(was.iter().zip(&new));
    let changed = |differs: fn(&Context, &Context) -> bool| {
        let some = both().filter(move |(_, (a, b))| differs(a, b));
        some.collect::<Vec<_>>()
    };
    let measure = measure_of(score, left(score, before)).ok_or(NO_LAYOUT)?;

    let mut clefs = changed(|a, b| a.clef_type != b.clef_type);
    let mut keys = changed(|a, b| !signs::same_key(&a.ks_info, &b.ks_info));
    if only_time {
        clefs.clear();
        keys.clear();
    }
    let clefs: Vec<AClef> = clefs
        .into_iter()
        .map(|(staffn, (_, ctx))| AClef {
            header: plain(staffn, ctx.clef_type),
            filler1: 0,
            small: 1,
            filler2: 0,
            xd: 0,
            yd: 0,
        })
        .collect();
    let keys: Vec<AKeySig> = keys
        .into_iter()
        .map(|(staffn, (old, ctx))| AKeySig {
            // How many naturals to show
            header: plain(
                staffn,
                match ctx.ks_info.n_ks_items {
                    0 => old.ks_info.n_ks_items,
                    _ => 0,
                },
            ),
            nonstandard: 0,
            filler1: 0,
            small: 0,
            filler2: 0,
            xd: 0,
            ks_info: ctx.ks_info,
        })
        .collect();
    let time = |c: &Context| (c.time_sig_type, c.numerator, c.denominator);
    let times = both().filter(|(_, (a, b))| time(a) != time(b));
    let times: Vec<ATimeSig> = times
        .map(|(staffn, (_, ctx))| ATimeSig {
            header: plain(staffn, ctx.time_sig_type),
            filler: 0,
            small: 0,
            conn_staff: 0,
            xd: 0,
            yd: 0,
            numerator: ctx.numerator,
            denominator: ctx.denominator,
        })
        .collect();
    if clefs.is_empty() && keys.is_empty() && times.is_empty() {
        return Ok(());
    }
    let next_key = |last: Option<&Link>| last.map_or(1, |k| k + 1);
    if !clefs.is_empty() {
        let key = next_key(score.clefs.keys().max());
        insert_object(score, before, CLEF_TYPE, key, clefs.len(), |header| {
            ObjData::Clef(Clef {
                header,
                in_measure: true,
            })
        });
        score.clefs.insert(key, clefs);
    }
    if !keys.is_empty() {
        let key = next_key(score.keysigs.keys().max());
        insert_object(score, before, KEYSIG_TYPE, key, keys.len(), |header| {
            ObjData::KeySig(KeySig {
                header,
                in_measure: true,
            })
        });
        score.keysigs.insert(key, keys);
    }
    if !times.is_empty() {
        let key = next_key(score.timesigs.keys().max());
        insert_object(score, before, TIMESIG_TYPE, key, times.len(), |header| {
            ObjData::TimeSig(TimeSig {
                header,
                in_measure: true,
            })
        });
        score.timesigs.insert(key, times);
    }
    crate::respace::respace_measure(score, measure);
    Ok(())
}
