//! Selecting things: one at a point, or many by wiping over them.
//!
//! Port of `DoSelect` and `DoExtendSelect` (OG CFilesBoth/Select.cp), and of
//! `TrackStaffRect` and `SelectStaffRect` (Utilities/SelUtils.cp).

use super::place::{
    click_rect, is_bar, is_system_end, mark_rects, notes_of, sign_rects, staff_at, system_at,
    MarkRef, PagePoint, PageRect, SignRef,
};
use super::NoteRef;
use crate::basic_types::Link;
use crate::context::ContextState;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::HashSet;

/// How far sideways the mouse must move to wipe (`TrackStaffRect`).
pub const WIPE_SLOP: f32 = 2.0;

/// Something that can be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Selected {
    Note(NoteRef),
    /// A clef or signature on one staff, or a bar on all.
    Sign(SignRef),
    Mark(MarkRef),
}

impl Selected {
    /// The object it is, or is part of or attached to.
    pub fn link(&self) -> Link {
        match *self {
            Selected::Note(n) => n.sync,
            Selected::Sign(s) => s.link,
            Selected::Mark(MarkRef::Dynamic(l) | MarkRef::Text(l) | MarkRef::Slur(l, _)) => l,
            Selected::Mark(MarkRef::Space(l) | MarkRef::Span(l)) => l,
            Selected::Mark(MarkRef::Modifier(n, _)) => n.sync,
        }
    }
}

/// Something that can be selected, and where it is.
#[derive(Debug, Clone, Copy)]
pub struct Item {
    pub what: Selected,
    /// 0 for text on a page.
    pub staffn: i8,
    pub rect: PageRect,
    /// The object it is, or is part of or attached to in the list.
    pub link: Link,
    pub(super) system: Link,
}

/// Everything that can be selected, in the order of the score, on one page or all.
/// Signs that only show what is in effect at the start of a system are left out, as is
/// each system's first, invisible barline.
pub fn items(score: &InterpretedScore, only_page: Option<usize>) -> Vec<Item> {
    let shown = crate::follow::shown(score);
    let mut found = items_of(&shown, only_page);
    if matches!(shown, std::borrow::Cow::Owned(_)) {
        // On tablature that shows the notes of another staff, only those are there to select.
        let is_copy = |at: NoteRef| crate::follow::real(score, at) != at;
        found.retain_mut(|i| match &mut i.what {
            Selected::Note(at) => {
                *at = crate::follow::real(score, *at);
                true
            }
            Selected::Mark(MarkRef::Modifier(at, _)) => !is_copy(*at),
            _ => score.get(i.link).is_some(),
        });
    }
    found
}

fn items_of(score: &InterpretedScore, only_page: Option<usize>) -> Vec<Item> {
    let mut found = Vec::new();
    let mut context = ContextState::new(crate::draw::helpers::count_staves(score));
    let mut page = None;
    let mut system = 0;
    let (mut first_system, mut started) = (false, false);
    for obj in score.walk() {
        context.update_from_object(obj, score);
        match &obj.data {
            ObjData::Page(_) => page = Some(page.map_or(0, |n: usize| n + 1)),
            ObjData::System(s) => {
                system = obj.index;
                (first_system, started) = (s.system_num == 1, false);
            }
            _ => {}
        }
        let page = page.unwrap_or(0);
        if only_page.is_some_and(|p| p != page) {
            continue;
        }
        let mut add = |what, staffn, rect| {
            let link = obj.index;
            found.push(Item {
                what,
                staffn,
                rect,
                link,
                system,
            })
        };
        if matches!(obj.data, ObjData::Sync(_) | ObjData::GrSync(_)) {
            let notes = notes_of(score, obj.index);
            for (index, n) in notes.iter().enumerate().filter(|(_, n)| n.header.visible) {
                if let Some(ctx) = context.get(n.header.staffn) {
                    let sync = obj.index;
                    let rect = click_rect(score, (obj, n, notes), ctx, page);
                    add(
                        Selected::Note(NoteRef { sync, index }),
                        n.header.staffn,
                        rect,
                    );
                }
            }
        }
        let first_bar = !started && matches!(obj.data, ObjData::Measure(_));
        started |= first_bar;
        if !first_bar && (started || first_system) {
            let all = (1, context.num_staves() as i8);
            for (staffn, rect) in sign_rects(score, obj, &context, page) {
                let staves = if is_bar(&obj.data) {
                    all
                } else {
                    (staffn, staffn)
                };
                let link = obj.index;
                add(Selected::Sign(SignRef { link, staves }), staffn, rect);
            }
        }
        for (mark, staffn, rect) in mark_rects(score, obj, &context, page) {
            add(Selected::Mark(mark), staffn, rect);
        }
    }
    found
}

/// Where something is on its page: on each staff, if it is a sign.
pub fn rects_of(score: &InterpretedScore, what: Selected) -> Vec<PageRect> {
    let is_it = |i: &Item| match (what, i.what) {
        (Selected::Sign(a), Selected::Sign(b)) => {
            a.link == b.link && (a.staves.0..=a.staves.1).contains(&i.staffn)
        }
        (a, b) => a == b,
    };
    let all = items(score, None).into_iter();
    all.filter(is_it).map(|i| i.rect).collect()
}

/// What is right at a point: a note if there is one, else something attached to notes,
/// else a sign.
pub fn at_point(items: &[Item], p: PagePoint) -> Option<Selected> {
    let hit = |item: &&Item| {
        let mut r = item.rect;
        if matches!(item.what, Selected::Note(_)) {
            // OG makes noteheads a pixel wider on each side, to be easier to hit.
            r.left -= 1.0;
            r.right += 1.0;
        }
        r.contains(p)
    };
    let rank = |item: &&Item| match item.what {
        Selected::Note(_) => 0,
        // There can be anything under a slur.
        Selected::Mark(MarkRef::Slur(..)) => 3,
        // There is always something at the end of a space.
        Selected::Mark(MarkRef::Space(_)) => 4,
        Selected::Mark(_) => 1,
        Selected::Sign(_) => 2,
    };
    let found = items.iter().filter(hit).min_by_key(rank);
    found.map(|i| i.what)
}

/// The staves and the part of the system that a wipe from `down` to `up` covers. `None`
/// if it does not start in a system.
fn wiped(score: &InterpretedScore, down: PagePoint, up: PagePoint) -> Option<Wipe> {
    let system = system_at(score, down)?;
    let ObjData::System(s) = &score.get(system.link)?.data else {
        return None;
    };
    let from = staff_at(&system, score, down.y)?;
    // The mouse can leave the system.
    let (top, bottom) = (s.system_rect.top, s.system_rect.bottom);
    let y =
        up.y.clamp(top as f32 / 16.0 + 0.1, bottom as f32 / 16.0 - 0.1);
    let to = staff_at(&system, score, y)?;
    let staves = (from.min(to), from.max(to));
    let ctx = |staffn| system.context.get(staffn);
    let below = ctx(staves.1)?;
    let half = 8.0;
    Some(Wipe {
        system: system.link,
        staves,
        all_staves: system.context.num_staves() as i8 == staves.1 - staves.0 + 1,
        rect: PageRect {
            page: down.page,
            left: down.x.min(up.x),
            top: ctx(staves.0)?.staff_top as f32 / 16.0 - half,
            right: down.x.max(up.x),
            bottom: (below.staff_top + below.staff_height) as f32 / 16.0 + half,
        },
    })
}

struct Wipe {
    pub(super) system: Link,
    staves: (i8, i8),
    all_staves: bool,
    rect: PageRect,
}

/// The first and last staff of a wipe
pub(super) fn wiped_staves(
    score: &InterpretedScore,
    down: PagePoint,
    up: PagePoint,
) -> Option<(i8, i8)> {
    wiped(score, down, up).map(|w| w.staves)
}

/// What to show inverted while wiping.
pub fn wipe_rect(score: &InterpretedScore, down: PagePoint, up: PagePoint) -> Option<PageRect> {
    wiped(score, down, up).map(|w| w.rect)
}

/// `SelectStaffRect`: everything on the staves from `down` to `up` that is between them
/// sideways, at any height. Bars, which can only go from all staves, are left out
/// unless all are included.
pub fn wipe(
    score: &InterpretedScore,
    items: &[Item],
    down: PagePoint,
    up: PagePoint,
) -> Vec<Selected> {
    let Some(w) = wiped(score, down, up) else {
        return Vec::new();
    };
    let within = |i: &&Item| {
        let (left, right) = (i.rect.left, i.rect.right);
        // A slur has to be inside with both ends.
        let covered = match i.what {
            Selected::Mark(MarkRef::Slur(..)) => left >= w.rect.left && right <= w.rect.right,
            _ => left <= w.rect.right && right >= w.rect.left,
        };
        i.system == w.system
            && (w.staves.0..=w.staves.1).contains(&i.staffn)
            && covered
            && (w.all_staves || !is_bar_item(score, i.what))
    };
    without_repeats(items.iter().filter(within).map(|i| i.what))
}

/// `DoThreadSelect`: what the threader does to `selected`. Each note or rest it comes to is
/// selected, or no longer if it was; or, for `texts`, each piece of text.
pub fn thread(items: &[Item], path: &[PagePoint], texts: bool, selected: &mut Vec<Selected>) {
    /// So that nothing between two points is missed
    const STEP: f32 = 1.0;
    let mut last = None;
    for (i, to) in path.iter().enumerate() {
        let from = path[i.saturating_sub(1)];
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let steps = (dx.hypot(dy) / STEP).ceil().max(1.0);
        for n in 1..=steps as usize {
            let along = n as f32 / steps;
            let (x, y) = (from.x + dx * along, from.y + dy * along);
            let threads = |i: &&Item| match i.what {
                Selected::Note(_) => !texts,
                Selected::Mark(MarkRef::Text(_)) => texts,
                _ => false,
            };
            let under = items.iter().filter(threads);
            let under = under.filter(|i| i.rect.contains(PagePoint { x, y, ..*to }));
            let under = under.map(|i| i.what).next();
            // Not again until it has left it
            if let Some(what) = under.filter(|_| under != last) {
                match selected.iter().position(|s| *s == what) {
                    Some(there) => drop(selected.remove(there)),
                    None => selected.push(what),
                }
            }
            last = under;
        }
    }
}

fn is_bar_item(score: &InterpretedScore, what: Selected) -> bool {
    match what {
        Selected::Sign(s) => score.get(s.link).is_some_and(|o| is_bar(&o.data)),
        _ => false,
    }
}

/// `DoExtendSelect`: everything from the first to the last of what is selected, on the
/// staves in between.
pub fn extend(score: &InterpretedScore, items: &[Item], both: &[Selected]) -> Vec<Selected> {
    let both: HashSet<Selected> = both.iter().copied().collect();
    let ends = |i: &&Item| both.contains(&i.what);
    let first = items.iter().position(|i| ends(&i));
    let last = items.iter().rposition(|i| ends(&i));
    let (Some(first), Some(last)) = (first, last) else {
        return Vec::new();
    };
    // All of the objects at the ends, whatever the order of what is in them
    let of = |link: Link| move |i: &Item| i.link == link;
    let first = items
        .iter()
        .position(of(items[first].link))
        .unwrap_or(first);
    let last = items.iter().rposition(of(items[last].link)).unwrap_or(last);
    let staves = items.iter().filter(ends);
    let (top, bottom) = staves.fold((i8::MAX, i8::MIN), |(top, bottom), i| {
        let (a, b) = match i.what {
            Selected::Sign(s) => s.staves,
            _ => (i.staffn, i.staffn),
        };
        (top.min(a), bottom.max(b))
    });
    let n_staves = crate::draw::helpers::count_staves(score) as i8;
    let all_staves = top <= 1 && bottom >= n_staves;
    let between = items[first..=last].iter().filter(|i| {
        (top..=bottom).contains(&i.staffn) && (all_staves || !is_bar_item(score, i.what))
    });
    without_repeats(between.map(|i| i.what))
}

/// `DoAccumSelect`: add things to the selection, and take away those already in it.
pub fn toggle(selected: &mut Vec<Selected>, new: &[Selected]) {
    for what in new {
        match selected.iter().position(|s| s == what) {
            Some(i) => drop(selected.remove(i)),
            None => selected.push(*what),
        }
    }
}

/// A bar has a rectangle for each group of staves, but is one thing.
fn without_repeats(all: impl Iterator<Item = Selected>) -> Vec<Selected> {
    let mut seen = HashSet::new();
    all.filter(|s| seen.insert(*s)).collect()
}

/// Whether an object is the last of its system, so things after it are in another.
pub fn ends_system(score: &InterpretedScore, link: Link) -> bool {
    let next = score.get(link).and_then(|o| score.get(o.header.right));
    next.is_none_or(|o| is_system_end(&o.data))
}
