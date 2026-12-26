//! Work on Page Format as the user sees it: its menu, and dragging systems and staves.

use super::settings::alert;
use super::{Done, Editor, MouseDrag, PasteProblem};
use crate::basic_types::Link;
use crate::edit::format;
use crate::edit::place::{self, PagePoint, PageRect};
use crate::edit::reformat::{self, Reformat};
use crate::ngl::interpret::ObjData;
use std::collections::BTreeSet;

pub mod code {
    pub const PAGE_FORMAT: i32 = 502;
    pub const HIDE: i32 = 1301;
    pub const SHOW: i32 = 1302;
}

/// How far the mouse has to go to drag something, in points
const DRAGGED: f32 = 2.0;
/// How far from a staff it can be
const NEAR: f32 = 4.0;

/// What is selected: staves of one system
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Format {
    pub(super) system: Link,
    pub(super) staves: BTreeSet<i8>,
}

/// A system, and perhaps one of its staves
#[derive(Debug, Clone, Copy, PartialEq)]
struct Hit {
    pub(super) system: Link,
    staffn: Option<i8>,
}

impl Editor {
    fn format_hit(&self, p: PagePoint) -> Option<Hit> {
        let score = self.score();
        let here = place::system_at(score, p)?;
        let rects = self.staff_rects(here.link);
        let on = rects.iter().find(|(_, r)| {
            p.x >= r.left - NEAR
                && p.x <= r.right + NEAR
                && p.y >= r.top - NEAR
                && p.y <= r.bottom + NEAR
        });
        Some(Hit {
            system: here.link,
            staffn: on.map(|r| r.0),
        })
    }

    /// The staves of a system that are shown, and where
    fn staff_rects(&self, system: Link) -> Vec<(i8, PageRect)> {
        let score = self.score();
        let r = reformat::system_rect(score, system);
        let page = place::page_of(score, system);
        let staff = format::staff_object(score, system).and_then(|l| score.get(l));
        let subs = staff.and_then(|o| score.staffs.get(&o.header.first_sub_obj));
        let shown = subs.into_iter().flatten().filter(|s| s.visible);
        shown
            .map(|s| {
                let top = r.top as f32 / 16.0 + s.staff_top as f32 / 16.0;
                let rect = PageRect {
                    page,
                    left: (r.left as f32 + s.staff_left as f32) / 16.0,
                    top,
                    right: (r.left as f32 + s.staff_right as f32) / 16.0,
                    bottom: top + s.staff_height as f32 / 16.0,
                };
                (s.staffn, rect)
            })
            .collect()
    }

    pub(super) fn format_selection(&self) -> Vec<PageRect> {
        let Some(f) = &self.format else {
            return Vec::new();
        };
        let all = self.staff_rects(f.system).into_iter();
        let all = all.filter(|(s, _)| f.staves.contains(s));
        all.map(|r| r.1).collect()
    }

    /// `DoShowFormat`
    pub(super) fn toggle_format(&mut self) -> Result<Done, PasteProblem> {
        self.selected.clear();
        self.caret = None;
        self.format = match self.format {
            Some(_) => None,
            None => Some(Format::default()),
        };
        Ok(Done::first_page())
    }

    /// `DoEditFormat`: select a staff, or drag it or a system. Returns the page that changed.
    pub(super) fn format_click(&mut self, mouse: MouseDrag) -> Result<Option<usize>, String> {
        let hit = self.format_hit(mouse.down);
        let dy = mouse.up.y - mouse.down.y;
        let Some(f) = self.format.as_mut() else {
            return Ok(None);
        };
        let Some(Hit { system, staffn }) = hit else {
            *f = Format::default();
            return Ok(None);
        };
        if dy.abs() < DRAGGED {
            match staffn {
                Some(s) if (mouse.extend || mouse.add) && f.system == system => {
                    if mouse.add && f.staves.contains(&s) {
                        f.staves.remove(&s);
                    } else if mouse.extend {
                        let first = f.staves.first().map_or(s, |&a| a.min(s));
                        let last = f.staves.last().map_or(s, |&b| b.max(s));
                        f.staves = (first..=last).collect();
                    } else {
                        f.staves.insert(s);
                    }
                }
                _ => {
                    f.system = system;
                    f.staves = staffn.into_iter().collect();
                }
            }
            return Ok(None);
        }
        let by = (dy * 16.0) as i32;
        let page = mouse.down.page;
        let put = self.session.change(|score| {
            match staffn {
                Some(s) => format::drag_staff(score, system, s, by),
                None => format::drag_system(score, system, by),
            }
            Ok(())
        });
        put.map_err(|e| self.alert(e))?;
        self.changed(page);
        Ok(Some(page))
    }

    /// Where what is dragged would go
    pub(super) fn format_drag(&self, down: PagePoint, up: PagePoint) -> Option<PageRect> {
        let Hit { system, staffn } = self.format_hit(down)?;
        let by = ((up.y - down.y) * 16.0) as i32;
        let score = self.score();
        let mut rects = self.staff_rects(system);
        let by = match staffn {
            Some(s) => {
                rects.retain(|r| r.0 == s);
                format::staff_drag(score, system, s, by)
            }
            None => format::system_drag(score, system, by),
        };
        let (first, last) = (rects.first()?.1, rects.last()?.1);
        Some(PageRect {
            top: first.top + by as f32 / 16.0,
            bottom: last.bottom + by as f32 / 16.0,
            ..first
        })
    }

    /// `FixFormatMenu`
    pub(super) fn format_commands(&self) -> Vec<i32> {
        let Some(f) = &self.format else {
            return Vec::new();
        };
        let score = self.score();
        let selected = !f.staves.is_empty();
        let shown = format::visible_staves(score, f.system);
        let hidden = format::hidden_height(score, f.system) != 0;
        let all = [
            (code::PAGE_FORMAT, true),
            (code::HIDE, selected && shown > f.staves.len()),
            (code::SHOW, selected && hidden),
        ];
        all.into_iter().filter(|c| c.1).map(|c| c.0).collect()
    }

    /// `SFInvisify`
    pub(super) fn hide_staves(&mut self, anyway: bool) -> Result<Done, PasteProblem> {
        let Some(f) = self.format.clone() else {
            return Ok(Done::default());
        };
        let score = self.score();
        for &s in &f.staves {
            if format::has_cross_staff(score, f.system, s) {
                return Err(alert(
                    "Can't hide this staff: it contains cross-staff beams or slurs.",
                ));
            }
        }
        let used = |s: &i8| format::has_content(score, f.system, *s);
        if !anyway && f.staves.iter().any(used) {
            return Err(PasteProblem::Ask(
                "The staff isn't empty. Hide it anyway?".into(),
            ));
        }
        let which: Vec<i8> = f.staves.iter().copied().collect();
        self.change_format(f.system, |score| {
            format::hide(score, f.system, &which);
            Ok(())
        })
    }

    /// `SFVisify`
    pub(super) fn show_staves(&mut self, anyway: bool) -> Result<Done, PasteProblem> {
        let Some(system) = self.format.as_ref().map(|f| f.system) else {
            return Ok(Done::default());
        };
        let score = self.score();
        let Some(margins) = reformat::Layout::of(score) else {
            return Ok(Done::default());
        };
        let more = format::hidden_height(score, system);
        let height = reformat::height_of(&reformat::system_rect(score, system));
        if height + more >= margins.bottom - margins.top {
            return Err(alert(
                "You can\u{2019}t Show All Staves because the system would be too tall for the \
                 height of the page. Drag the bottom system margin up to reduce the height of the \
                 system, or choose a taller paper size.",
            ));
        }
        let fits = format::page_bottom(score, system) + more < margins.bottom;
        if !fits && !anyway {
            return Err(PasteProblem::Ask(
                "The page doesn\u{2019}t have room to show all staves of this system. Is it OK to \
                 reformat the score?"
                    .into(),
            ));
        }
        self.change_format(system, |score| {
            format::show_staves(score, system);
            if !fits {
                let how = Reformat {
                    systems: false,
                    ..Reformat::usual(score)
                };
                let last = score.walk().last().map_or(system, |o| o.index);
                let number = reformat::system_number(score, system);
                reformat::reformat(score, system, last, &how)
                    .map_err(crate::edit::EditError::CantReformat)?;
                // At the top of a page it is made anew, like the one before, whose staves may be
                // hidden. OG leaves it so.
                let same = score.walk().map(|o| o.index).find(|&l| {
                    let is_it = matches!(score.get(l).map(|o| &o.data), Some(ObjData::System(_)));
                    is_it && reformat::system_number(score, l) == number
                });
                if let Some(same) = same.filter(|&s| reformat::has_hidden_staves(score, s)) {
                    format::show_staves(score, same);
                }
            }
            Ok(())
        })
    }

    fn change_format(
        &mut self,
        system: Link,
        change: impl FnOnce(
            &mut crate::ngl::interpret::InterpretedScore,
        ) -> Result<(), crate::edit::EditError>,
    ) -> Result<Done, PasteProblem> {
        let page = place::page_of(self.score(), system);
        let put = self.session.change(change);
        put.map_err(|e| alert(self.alert(e)))?;
        self.changed(page);
        // What was selected may be hidden or elsewhere now.
        if let Some(f) = &mut self.format {
            f.staves.clear();
            let there = self.session.score().get(system);
            if !there.is_some_and(|o| matches!(o.data, ObjData::System(_))) {
                f.system = 0;
            }
        }
        Ok(Done {
            page: Some(page),
            note: String::new(),
        })
    }
}
