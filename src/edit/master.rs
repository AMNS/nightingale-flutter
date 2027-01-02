//! The Master Page (OG CFilesBoth/MasterPage.cp, CFilesEditor/MPCommands.cp and
//! MPImportExport.cp): the parts of a score, and where the staves of a system go.
//!
//! OG changes its Master Page at once, keeps a list of what was done, and does the same to the
//! score when the user leaves. Here both are changed at once, in a copy of the score, which
//! takes the score's place then.

use super::parts::{drop_staves, staff_of, MAX_VOICES, VOICE_TAB};
use super::reformat::{self, fix_measure_widths, is_measure, is_page, is_system, Layout};
use super::settings::change_headers;
use super::{set_n_entries, EditError};
use crate::basic_types::{Ddist, KsInfo, Link, Rect, NILINK};
use crate::defs::{HEADER_TYPE, WHOLEMR_L_DUR};
use crate::doc_types::{DocumentHeader, ScoreHeader};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{AConnect, ANote, ConnLevel, ConnectType, PartInfo};
use crate::utility::staff_to_font_size;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// `MAXSTAVES` and `MAXSTPART`
const MAX_STAVES: i32 = 64;
const MAX_STAVES_IN_PART: i32 = 16;
/// `drSize`: heights of staves by their size number, in points
pub const STAFF_SIZES: [i16; 9] = [28, 24, 20, 19, 18, 16, 14, 12, 10];
/// `SHOW_ALL_LINES`
const ALL_LINES: u8 = 15;
const TREBLE_CLEF: i8 = 3;
const BASS_CLEF: i8 = 10;
/// `VCROLE_SINGLE`
const SINGLE: u8 = 6;
const GROUP: u8 = ConnLevel::GroupLevel as u8;
pub(super) const PART: u8 = ConnLevel::PartLevel as u8;
pub(super) const BRACKET: u8 = ConnectType::ConnectBracket as u8;
pub(super) const CURLY: u8 = ConnectType::ConnectCurly as u8;

fn d2pt(d: i32) -> i32 {
    d / 16
}

/// What leaving the Master Page would do to the score's layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dangling {
    Nothing,
    /// Systems would go beyond the bottoms of pages.
    Systems,
    /// Music would go beyond the ends of systems.
    Contents,
}

/// The Master Page, while it is open.
#[derive(Clone)]
pub struct Master {
    /// The score, with all that was done to its parts
    pub score: InterpretedScore,
    /// Top of each staff in a system, and the system's height, in DDIST
    tops: Vec<i32>,
    height: i32,
    /// In points
    pub margins: Rect,
    pub paper: Rect,
    /// The top margin when this was opened
    old_top: i16,
    /// How far the score's first system is below the top margin, in points, if that is new
    first_margin: Option<i32>,
    /// Staves that are selected: always all of a part
    pub selected: BTreeSet<i8>,
    changed: bool,
    vertical: bool,
    horizontal: bool,
}

impl Master {
    /// `ImportMasterPage`
    pub fn of(score: &InterpretedScore) -> Result<Self, EditError> {
        let doc = score.doc_header_raw.as_deref();
        let doc = doc.and_then(|raw| DocumentHeader::from_n105_bytes(raw).ok());
        let header = score.score_header_raw.as_deref();
        let header = header.and_then(|raw| ScoreHeader::from_n105_bytes(raw).ok());
        let (Some(doc), Some(_)) = (doc, header) else {
            return Err(EditError::OldHeader);
        };
        let mut new = Self {
            score: score.clone(),
            tops: Vec::new(),
            height: 0,
            margins: doc.margin_rect,
            paper: doc.orig_paper_rect,
            old_top: doc.margin_rect.top,
            first_margin: None,
            selected: BTreeSet::new(),
            changed: false,
            vertical: false,
            horizontal: false,
        };
        if new.score.master_page_list().is_empty() {
            add_master_page(&mut new.score);
        }
        know_voices(&mut new.score);
        let list = new.score.master_page_list();
        let system = list.iter().find_map(|o| match &o.data {
            ObjData::System(s) => Some(s.system_rect),
            _ => None,
        });
        let staves = list.iter().find_map(|o| match &o.data {
            ObjData::Staff(_) => new.score.staffs.get(&o.header.first_sub_obj),
            _ => None,
        });
        let (Some(system), Some(staves)) = (system, staves) else {
            return Err(EditError::OldHeader);
        };
        let mut tops: Vec<_> = staves.iter().map(|s| (s.staffn, s.staff_top)).collect();
        tops.sort_unstable();
        new.tops = tops.iter().map(|t| t.1 as i32).collect();
        new.height = reformat::height_of(&system);
        new.score.heaps_raw = None;
        if new.tops.is_empty() || new.tops.len() != new.last_staff() as usize {
            return Err(EditError::OldHeader);
        }
        // Editing the ends of systems doesn't change it.
        new.write();
        Ok(new)
    }

    pub fn is_changed(&self) -> bool {
        self.changed
    }

    fn last_staff(&self) -> i8 {
        let parts = self.score.part_infos.iter().skip(1);
        parts.map(|p| p.last_staff).max().unwrap_or(0)
    }

    fn header(&self) -> Option<ScoreHeader> {
        let raw = self.score.score_header_raw.as_deref()?;
        ScoreHeader::from_n105_bytes(raw).ok()
    }

    /// `doc->srastralMP`
    pub fn staff_size(&self) -> i16 {
        self.header().map_or(0, |h| h.srastral)
    }

    /// Height of a staff of the usual five lines
    fn staff_height(&self) -> i32 {
        STAFF_SIZES[self.staff_size().clamp(0, 8) as usize] as i32 * 16
    }

    /// `ConnectDWidth`
    pub(super) fn width(&self, connect: u8) -> Ddist {
        let space = self.staff_height() / 4;
        let width = match connect {
            CURLY => 7 * space / 4,
            BRACKET => space,
            _ => 0,
        };
        width as Ddist
    }

    /// Height of a staff as it is
    fn height_of(&self, staffn: i8) -> i32 {
        let all = self.score.staffs.values().flatten();
        let mut all = all.filter(|s| s.staffn == staffn);
        all.next().map_or(0, |s| s.staff_height as i32)
    }

    /// The system's rectangle, in DDIST
    pub fn system(&self) -> [i32; 4] {
        let left = self.margins.left as i32 * 16 + self.score.d_indent_other as i32;
        let top = (self.margins.top as i32 * 16).max(16);
        [left, top, self.margins.right as i32 * 16, top + self.height]
    }

    /// `NSysOnMasterPage`: how many systems fit on a page
    pub fn systems_on_page(&self) -> i32 {
        let between = self.header().map_or(0, |h| h.y_between_sys as i32);
        let [_, top, _, _] = self.system();
        let room = self.margins.bottom as i32 * 16 - top + between;
        (room / (self.height + between).max(1)).max(1)
    }

    /// The top and bottom of a staff on the page, in DDIST
    pub fn staff(&self, staffn: i8) -> Option<(i32, i32)> {
        let top = self.system()[1] + self.tops.get(staffn as usize - 1)?;
        Some((top, top + self.height_of(staffn)))
    }

    pub fn staves(&self) -> i8 {
        self.tops.len() as i8
    }

    /// The part that has a staff, by its place in `part_infos`
    pub fn part_of(&self, staffn: i8) -> Option<usize> {
        let parts = &self.score.part_infos;
        (1..parts.len()).find(|&i| (parts[i].first_staff..=parts[i].last_staff).contains(&staffn))
    }

    fn staves_of(&self, part: usize) -> (i8, i8) {
        let p = &self.score.part_infos[part];
        (p.first_staff, p.last_staff)
    }

    /// `GetSelStaves`
    pub fn selection(&self) -> Option<(i8, i8)> {
        Some((*self.selected.first()?, *self.selected.last()?))
    }

    /// The first and last part with anything selected
    pub fn selected_parts(&self) -> Option<(usize, usize)> {
        let (first, last) = self.selection()?;
        Some((self.part_of(first)?, self.part_of(last)?))
    }

    /// Put the places of staves into the Master Page's own objects.
    fn write(&mut self) {
        let [left, top, right, bottom] = self.system();
        let links: Vec<Link> = self
            .score
            .master_page_list()
            .iter()
            .map(|o| o.index)
            .collect();
        for link in links {
            let Some(o) = self.score.get_mut(link) else {
                continue;
            };
            let key = o.header.first_sub_obj;
            match &mut o.data {
                ObjData::System(s) => {
                    s.system_rect.left = left as Ddist;
                    s.system_rect.top = top as Ddist;
                    s.system_rect.right = right as Ddist;
                    s.system_rect.bottom = bottom as Ddist;
                }
                ObjData::Staff(_) => {
                    for s in self.score.staffs.get_mut(&key).into_iter().flatten() {
                        s.staff_right = (right - left) as Ddist;
                        if let Some(&top) = self.tops.get(s.staffn as usize - 1) {
                            s.staff_top = top as Ddist;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn moved(&mut self) {
        self.changed = true;
        self.vertical = true;
        self.write();
    }

    // ── Parts ───────────────────────────────────────────────────

    /// Whether a system with more staves would fit on a page: `MPAddPart` has it so.
    fn has_room(&self, staves: i32) -> bool {
        let each = 5 * self.staff_height() / 2;
        let page = (self.margins.bottom - self.margins.top) as i32;
        let last = self.tops.last().copied().unwrap_or(0) + each;
        d2pt(last + staves * each) < page
    }

    /// The largest staff size below that of now with which there is room for more staves, if
    /// their distances shrink with them
    pub fn size_with_room(&self, staves: i32) -> Option<i16> {
        let sizes = self.staff_size() + 1..STAFF_SIZES.len() as i16;
        { sizes }.find(|&size| {
            let mut smaller = self.clone();
            smaller.set_staff_size(size, true) && smaller.has_room(staves)
        })
    }

    /// `MPAddPart`: before the selected part, or after all. Returns why not.
    pub fn add_parts(&mut self, parts: i32, staves: i32) -> Result<(), String> {
        if !(1..=MAX_STAVES_IN_PART).contains(&staves) {
            return Err(format!(
                "A part must have from 1 to {MAX_STAVES_IN_PART} staves."
            ));
        }
        let total = parts * staves;
        if parts < 1 || total + self.staves() as i32 > MAX_STAVES {
            return Err(format!("A score can't have more than {MAX_STAVES} staves."));
        }
        let each = 5 * self.staff_height() / 2;
        if !self.has_room(total) {
            let staves = match total {
                1 => "a staff".into(),
                _ => format!("{total} staves"),
            };
            let size = match self.size_with_room(total) {
                Some(size) => format!(" There is room with staff size {size}."),
                None => String::new(),
            };
            return Err(format!(
                "There isn't enough space on the page to add {staves}. Make the staves smaller \
                 or move them closer together.{size}"
            ));
        }

        let before = self.selected_parts().map(|p| self.staves_of(p.0).0);
        let after = before.map_or(self.staves(), |b| b - 1);
        for i in 0..parts {
            let after = after + (i * staves) as i8;
            let height = self.staff_height();
            insert_part(&mut self.score, after, staves as i8, height);
            if staves > 1 {
                let (above, below) = (after + 1, after + staves as i8);
                self.connect_part(above, below);
            }
        }
        let at = after as usize;
        let more = total * each;
        let first = match before {
            Some(_) => self.tops[at],
            None => self.tops[at - 1] + each,
        };
        for top in &mut self.tops[at..] {
            *top += more;
        }
        self.tops
            .splice(at..at, (0..total).map(|i| first + i * each));
        self.height += more;
        if !self.selected.is_empty() {
            let moved = self.selected.iter().map(|s| s + total as i8);
            self.selected = moved.collect();
        }
        self.finish_parts();
        Ok(())
    }

    /// A curly brace for a new part, outside of which are those of groups it is in
    fn connect_part(&mut self, above: i8, below: i8) {
        let widths = [1, 2, 3].map(|t| self.width(t));
        for connects in self.score.connects.values_mut() {
            let around = |c: &&AConnect| {
                c.conn_level == GROUP && c.staff_above <= above && c.staff_below >= below
            };
            let groups = connects.iter().filter(around);
            let outside: Ddist = groups
                .map(|c| widths[(c.connect_type as usize).clamp(1, 3) - 1])
                .sum();
            let after = |c: &AConnect| c.conn_level != 0 && c.staff_above > below;
            let at = connects.iter().position(after).unwrap_or(connects.len());
            let xd = -widths[2] - outside;
            connects.insert(at, connect(PART, CURLY, above, below, xd));
        }
        self.count_connects();
    }

    fn count_connects(&mut self) {
        let objects = self.score.objects.iter();
        let connects = objects.filter(|o| matches!(o.data, ObjData::Connect(_)));
        let links: Vec<(Link, Link)> = connects
            .map(|o| (o.index, o.header.first_sub_obj))
            .collect();
        for (link, key) in links {
            let n = self.score.connects.get(&key).map_or(0, Vec::len);
            set_n_entries(&mut self.score, link, n);
        }
    }

    fn finish_parts(&mut self) {
        let staves = self.last_staff() as i16;
        // It could be read before.
        let _ = change_headers(&mut self.score, |_, h| h.nstaves = staves);
        self.moved();
    }

    /// `CanDeletePart`: what to ask before the selected part is deleted, if it isn't empty.
    pub fn delete_question(&self) -> Result<Option<String>, String> {
        if self.score.part_infos.len() <= 2 {
            return Err(
                "You can't delete the only part. Add another part before trying to delete this \
                 one."
                    .into(),
            );
        }
        let (first, last) = self.selected_parts().unwrap_or((0, 0));
        if first != last {
            return Err("You can\u{2019}t delete more than 1 part at a time.".into());
        }
        let Some((top, bottom)) = self.selection() else {
            return Ok(None);
        };
        for staffn in top..=bottom {
            let mut signs = None;
            for o in self.score.walk() {
                let (on, sign) = is_on(&self.score, o, staffn);
                if !on {
                    continue;
                }
                let why = match sign {
                    true if signs.is_some() => continue,
                    true => " (though it contains only key signatures and/or time signatures).",
                    false => ".",
                };
                let measure = measure_number(&self.score, o.index);
                let text = format!(
                    "Staff {staffn} is not empty starting at measure {measure}{why} Delete part \
                     anyway?"
                );
                if !sign {
                    return Ok(Some(text));
                }
                signs = Some(text);
            }
            if signs.is_some() {
                return Ok(signs);
            }
        }
        Ok(None)
    }

    /// `MPDeletePart` and `DeletePart`, for the selected part
    pub fn delete_part(&mut self) {
        let Some((part, _)) = self.selected_parts() else {
            return;
        };
        let (first, last) = self.staves_of(part);
        let n = last - first + 1;
        let (top, end) = (first as usize - 1, last as usize);
        let up = match self.tops.get(end) {
            Some(next) => next - self.tops[top],
            None => self.tops[end - 1] + 5 * self.height_of(last) / 2 - self.tops[top],
        };
        self.tops.drain(top..end);
        for t in &mut self.tops[top..] {
            *t -= up;
        }
        self.height -= up;

        let score = &mut self.score;
        let on = |s: i8| !(first..=last).contains(&s);
        let new = |s: i8| if s > last { s - n } else { s };
        let bars = Bars::of(score).change(|bars| {
            *bars = bars
                .iter()
                .filter_map(|&(a, b)| {
                    let mut left = (a..=b).filter(|&s| on(s)).map(new);
                    let a = left.next()?;
                    Some((a, left.next_back().unwrap_or(a)))
                })
                .collect();
        });
        drop_staves(score, on, new, false);
        bars.put(score);
        for parts in [&mut score.part_infos, &mut score.master_part_infos] {
            if part < parts.len() {
                parts.remove(part);
            }
            for p in parts.iter_mut().skip(part) {
                p.first_staff -= n;
                p.last_staff -= n;
            }
        }
        renumber_voices(score, |table| {
            let mut new: Vec<(usize, [u8; 2])> = Vec::new();
            for (v, entry) in table {
                let p = entry[0] as usize;
                if p != part {
                    let p = if p > part { p - 1 } else { p };
                    new.push((v, [p as u8, entry[1]]));
                }
            }
            new
        });
        // DelBadGroupConnects
        let alone = |parts: &[PartInfo], c: &AConnect| {
            let part = |s| parts.iter().skip(1).position(|p| p.last_staff >= s);
            c.conn_level == GROUP && part(c.staff_above) == part(c.staff_below)
        };
        let gone: Vec<(i8, i8)> = {
            let all = self.score.connects.values().flatten();
            let all = all.filter(|c| alone(&self.score.part_infos, c));
            all.map(|c| (c.staff_above, c.staff_below)).collect()
        };
        for (above, below) in gone {
            self.drop_groups(|c| (c.staff_above, c.staff_below) == (above, below));
        }
        self.count_connects();
        self.selected.clear();
        self.finish_parts();
    }

    /// Take away groups, and move what was inside them to the right.
    fn drop_groups(&mut self, is_it: impl Fn(&AConnect) -> bool) {
        let widths = [1, 2, 3].map(|t| self.width(t));
        for connects in self.score.connects.values_mut() {
            while let Some(i) = connects
                .iter()
                .position(|c| c.conn_level == GROUP && is_it(c))
            {
                let gone = connects.remove(i);
                let width = widths[(gone.connect_type as usize).clamp(1, 3) - 1];
                for c in connects.iter_mut().filter(|c| c.conn_level != 0) {
                    if c.staff_above >= gone.staff_above && c.staff_below <= gone.staff_below {
                        c.xd += width;
                    }
                }
            }
        }
        self.count_connects();
    }

    /// `GroupIsSel`
    pub fn has_group(&self) -> bool {
        !self.groups().is_empty()
    }

    /// The first and last staves of the groups that have anything selected
    pub(super) fn groups(&self) -> Vec<(i8, i8)> {
        let Some((first, last)) = self.selection() else {
            return Vec::new();
        };
        // All systems have the same.
        let all = self.score.connects.values().next().into_iter().flatten();
        all.filter(|c| c.conn_level == GROUP && c.staff_above <= last && c.staff_below >= first)
            .map(|c| (c.staff_above, c.staff_below))
            .collect()
    }

    /// `DoGroupParts`
    pub fn group(&mut self, connect_type: u8, bars: bool) {
        let Some((first, last)) = self.selection() else {
            return;
        };
        let width = self.width(connect_type);
        for connects in self.score.connects.values_mut() {
            for c in connects.iter_mut().filter(|c| c.conn_level != 0) {
                if c.staff_above >= first && c.staff_below <= last {
                    c.xd -= width;
                }
            }
            let after = |c: &AConnect| c.conn_level != 0 && c.staff_above >= last;
            let at = connects.iter().position(after).unwrap_or(connects.len());
            connects.insert(at, connect(GROUP, connect_type, first, last, -width));
        }
        self.count_connects();
        if bars {
            let bars = Bars::of(&self.score).change(|all| {
                all.retain(|&(a, b)| b < first || a > last);
                all.push((first, last));
            });
            bars.put(&mut self.score);
        }
        self.changed = true;
    }

    /// `DoUngroupParts`
    pub fn ungroup(&mut self) {
        let Some((first, last)) = self.selection() else {
            return;
        };
        self.drop_groups(|c| c.staff_above <= last && c.staff_below >= first);
        let parts: Vec<(i8, i8)> = self
            .score
            .part_infos
            .iter()
            .skip(1)
            .filter(|p| p.last_staff > p.first_staff)
            .map(|p| (p.first_staff, p.last_staff))
            .collect();
        let bars = Bars::of(&self.score).change(|all| {
            // UngroupMeas
            let mut left = Vec::new();
            for &(a, b) in all.iter() {
                left.extend((a < first).then_some((a, b.min(first - 1))));
                left.extend((b > last).then_some((a.max(last + 1), b)));
            }
            left.retain(|&(a, b)| b > a && !parts.iter().any(|&(x, y)| a >= x && b <= y));
            left.extend(parts.iter().filter(|&&(x, y)| x >= first && y <= last));
            let outside = parts.iter().filter(|&&(x, y)| y < first || x > last);
            for &(x, y) in outside {
                if all.iter().any(|&(a, b)| a <= x && b >= y)
                    && !left.iter().any(|&(a, b)| a <= x && b >= y)
                {
                    left.push((x, y));
                }
            }
            *all = left;
        });
        bars.put(&mut self.score);
        self.changed = true;
    }

    /// `DoMake1StaffParts`: a part of one staff for each staff of the selected part. Returns
    /// why not.
    pub fn split_part(&mut self) -> Result<(), String> {
        let Some((part, other)) = self.selected_parts() else {
            return Ok(());
        };
        let (first, last) = self.staves_of(part);
        let cant = |why: String| Err(format!("You can't Split this Part: {why}"));
        if part != other {
            return Err(
                "More than one part is selected, but Nightingale can Split only one Part at a \
                 time."
                    .into(),
            );
        }
        if first == last {
            return cant("it has only one staff.".into());
        }
        if self.has_group() {
            return cant("it's within a group. Ungroup Parts first.".into());
        }
        // OKMake1StaffParts
        let mut staff_of_voice: BTreeMap<i8, i8> = BTreeMap::new();
        for o in self.score.walk() {
            let crosses = match &o.data {
                ObjData::BeamSet(b) => {
                    b.cross_staff != 0 && inside(b.ext_header.staffn, first, last)
                }
                ObjData::Slur(s) => s.cross_staff != 0 && inside(s.ext_header.staffn, first, last),
                _ => false,
            };
            if crosses {
                let m = measure_number(&self.score, o.index);
                return cant(format!(
                    "it contains cross-staff slurs, beams, or tuplets (first in measure {m})."
                ));
            }
            if !matches!(o.data, ObjData::Sync(_)) {
                continue;
            }
            for n in self.score.get_notes(o.header.first_sub_obj) {
                let staffn = n.header.staffn;
                if !inside(staffn, first, last) {
                    continue;
                }
                let own = inside(n.voice, first, last) && n.voice != staffn;
                let known = *staff_of_voice.entry(n.voice).or_insert(staffn);
                if own || known != staffn {
                    let m = measure_number(&self.score, o.index);
                    return cant(format!(
                        "it has a voice in use on two or more staves, or in another staff's \
                         place (first in measure {m})."
                    ));
                }
            }
        }

        let more = (last - first) as usize;
        for parts in [
            &mut self.score.part_infos,
            &mut self.score.master_part_infos,
        ] {
            let Some(p) = parts.get_mut(part) else {
                continue;
            };
            p.last_staff = first;
            let like = p.clone();
            let new = (first + 1..=last).map(|s| new_part(&like, s, s));
            let new: Vec<PartInfo> = new.collect();
            parts.splice(part + 1..part + 1, new);
        }
        let mut voices_in = vec![1u8; more + 1];
        renumber_voices(&mut self.score, |table| {
            let mut new = Vec::new();
            for (v, mut entry) in table {
                let p = entry[0] as usize;
                if p > part {
                    entry[0] += more as u8;
                } else if p == part {
                    let staffn = match v as i8 {
                        v if inside(v, first, last) => v,
                        v => staff_of_voice.get(&v).copied().unwrap_or(first),
                    };
                    let i = (staffn - first) as usize;
                    entry[0] = (part + i) as u8;
                    let number = if v as i8 == staffn {
                        1
                    } else {
                        voices_in[i] += 1;
                        voices_in[i]
                    };
                    entry[1] = entry[1] & 0xE0 | number & 0x1F;
                }
                new.push((v, entry));
            }
            new
        });
        // MPFinish1StaffParts
        let wider = self.width(BRACKET) - self.width(CURLY);
        for c in self.score.connects.values_mut().flatten() {
            if c.conn_level == PART && c.staff_above == first {
                (c.conn_level, c.connect_type) = (GROUP, BRACKET);
                c.xd -= wider;
            }
        }
        self.finish_parts();
        Ok(())
    }

    /// `CombineInPlace` (CombineParts.cp): the selected parts become one, with all their staves.
    /// It has the name, the instrument and the transposition of the first. Returns why not.
    ///
    /// OG also refuses upper or lower voices in more than one of the parts, though every voice
    /// stays on its own staff; and it leaves voices that aren't their staff's own in the old parts.
    pub fn combine_parts(&mut self) -> Result<(), String> {
        let Some((part, other)) = self.selected_parts() else {
            return Ok(());
        };
        if part == other {
            return Err("Combine Parts: the selection is already a single part.".into());
        }
        if self.has_group() {
            return Err(
                "Combine Parts: please remove all groups containing parts to be combined and then \
                 retry the operation."
                    .into(),
            );
        }
        let (first, last) = (self.staves_of(part).0, self.staves_of(other).1);
        for parts in [
            &mut self.score.part_infos,
            &mut self.score.master_part_infos,
        ] {
            if other < parts.len() {
                parts.drain(part + 1..=other);
                parts[part].last_staff = last;
            }
        }
        // UpdatePartNums and RenumberRelVoices
        let gone = other - part;
        renumber_voices(&mut self.score, |mut table| {
            let mut number = 0;
            for (_, entry) in &mut table {
                match entry[0] as usize {
                    p if (part..=other).contains(&p) => {
                        number += 1;
                        *entry = [part as u8, entry[1] & 0xE0 | number & 0x1F];
                    }
                    p if p > other => entry[0] -= gone as u8,
                    _ => {}
                }
            }
            table
        });
        for connects in self.score.connects.values_mut() {
            connects.retain(|c| {
                let ours = inside(c.staff_above, first, last) && inside(c.staff_below, first, last);
                c.conn_level != PART || !ours
            });
        }
        self.connect_part(first, last);
        let bars = Bars::of(&self.score).change(|all| {
            let mut whole = (first, last);
            all.retain(|&(a, b)| {
                let apart = b < first || a > last;
                if !apart {
                    whole = (whole.0.min(a), whole.1.max(b));
                }
                apart
            });
            all.push(whole);
        });
        bars.put(&mut self.score);
        self.changed = true;
        Ok(())
    }

    // ── Staves ──────────────────────────────────────────────────

    /// `MPDistributeStaves`: the same distance between all that are selected
    pub fn distribute(&mut self) {
        let Some((first, last)) = self.selection() else {
            return;
        };
        let (a, b) = (first as usize - 1, last as usize - 1);
        if b - a < 2 {
            return;
        }
        let (top, bottom) = (self.tops[a], self.tops[b]);
        for (i, t) in (0..).zip(&mut self.tops[a..=b]) {
            *t = top + (bottom - top) * i / (b - a) as i32;
        }
        self.moved();
    }

    /// `DoMasterStfSize`. Returns whether a system of that size fits on a page.
    pub fn set_staff_size(&mut self, size: i16, respace: bool) -> bool {
        let old = self.staff_height();
        let new = STAFF_SIZES[size.clamp(0, 8) as usize] as i32 * 16;
        let scale = |n: i32| (n as i64 * new as i64 / old as i64) as i32;
        // MPChkSysHt
        let page = (self.margins.bottom - self.margins.top) as i32 * 16;
        if respace && scale(self.height) >= page {
            return false;
        }
        let ledgers = scale(self.tops[0]) - self.tops[0];
        for t in &mut self.tops {
            *t += ledgers;
        }
        if respace {
            let first = self.tops[0];
            for t in &mut self.tops[1..] {
                *t = first + scale(*t - first);
            }
            self.height = scale(self.height);
        }
        scale_staves(&mut self.score, new as f64 / old as f64);
        let _ = change_headers(&mut self.score, |_, h| h.srastral = size);
        self.moved();
        true
    }

    /// Give only the selected staves another size (<https://github.com/AMNS/Nightingale/issues/52>).
    /// Those below them move as much as they grow or shrink. Tablature stays as large as it is.
    pub fn set_selected_size(&mut self, size: i16) {
        let size = STAFF_SIZES[size.clamp(0, 8) as usize] as i32 * 16;
        let tabs = crate::tablature::tab_staves(&self.score);
        for staffn in self.selected.clone() {
            let all = self.score.staffs.values().flatten();
            let staff = { all }.find(|s| s.staffn == staffn);
            let Some(staff) = staff.filter(|_| !tabs.iter().any(|t| t.0 == staffn)) else {
                continue;
            };
            let old = staff.staff_height as i32;
            let new = size * (staff.staff_lines as i32 - 1).max(1) / 4;
            let ratio = new as f64 / old as f64;
            scale_notation(&mut self.score, ratio, |s| s == staffn);
            // Rests in the middle of a measure stay there.
            let rest_width = old as f64 / 4.0;
            let notes = self.score.notes.values_mut().flatten();
            for n in notes.filter(|n| n.header.staffn == staffn && n.rest) {
                if n.header.sub_type <= WHOLEMR_L_DUR {
                    let middle = n.xd as f64 / ratio + rest_width / 2.0;
                    n.xd = (middle - ratio * rest_width / 2.0).round() as Ddist;
                }
            }
            for top in self.tops.iter_mut().skip(staffn as usize) {
                *top += new - old;
            }
            self.height += new - old;
        }
        self.changed = true;
        self.moved();
    }

    /// Tops of the staves in a system, from its top, and the system's height, in DDIST
    pub(crate) fn places(&self) -> (&[i32], i32) {
        (&self.tops, self.height)
    }

    /// Put all staves elsewhere at once.
    pub(crate) fn set_places(&mut self, tops: Vec<i32>, height: i32) {
        debug_assert_eq!(tops.len(), self.tops.len());
        (self.tops, self.height) = (tops, height);
        self.moved();
    }

    /// How many lines the first selected staff shows, and whether it shows ledger lines
    pub fn staff_lines(&self) -> (i32, bool) {
        let first = self.selection().map(|s| s.0);
        let mut all = self.score.staffs.values().flatten();
        let staff = first.and_then(|f| all.find(|s| s.staffn == f));
        staff.map_or((5, true), |s| {
            let lines = match s.show_lines {
                n @ (0 | 1) => n as i32,
                _ => s.staff_lines as i32,
            };
            (lines, s.show_ledgers != 0)
        })
    }

    /// `DoMasterStfLines`
    pub fn set_staff_lines(&mut self, lines: i32, ledgers: bool, only_selected: bool) {
        // Staves of no line, or just the middle one, count as having five.
        let (lines, shown) = match lines {
            n @ (0 | 1) => (5, n as u8),
            n => (n as i8, ALL_LINES),
        };
        for s in self.score.staffs.values_mut().flatten() {
            if only_selected && !self.selected.contains(&s.staffn) {
                continue;
            }
            let space = s.staff_height / (s.staff_lines as Ddist - 1).max(1);
            s.staff_lines = lines;
            s.staff_height = space * (lines as Ddist - 1);
            s.show_lines = shown;
            s.show_ledgers = ledgers as u8;
        }
        self.changed = true;
        self.vertical = true;
    }

    /// Move a staff and those below it down by the height of one, or let the system be that much
    /// higher if there is no such staff.
    pub(super) fn make_room(&mut self, staffn: i8) {
        let more = self.staff_height();
        for top in self.tops.iter_mut().skip(staffn as usize - 1) {
            *top += more;
        }
        self.height += more;
        self.moved();
    }

    /// Give a staff the lines of tablature, which are further apart than others to have room for
    /// numerals. What is below it moves out of the way.
    pub(super) fn set_tab_lines(&mut self, staffn: i8, lines: i8) {
        let height = self.staff_height() * 3 / 8 * (lines as i32 - 1);
        let grows = height - self.height_of(staffn);
        for s in self.score.staffs.values_mut().flatten() {
            if s.staffn == staffn {
                (s.staff_lines, s.show_lines, s.show_ledgers) = (lines, ALL_LINES, 0);
                s.staff_height = height as Ddist;
            }
        }
        for top in self.tops.iter_mut().skip(staffn as usize) {
            *top += grows;
        }
        self.height += grows;
        self.moved();
    }

    /// Undo `set_tab_lines`.
    pub(super) fn set_notation_lines(&mut self, staffn: i8) {
        let height = self.staff_height();
        let grows = height - self.height_of(staffn);
        for s in self.score.staffs.values_mut().flatten() {
            if s.staffn == staffn {
                (s.staff_lines, s.show_lines, s.show_ledgers) = (5, ALL_LINES, 1);
                s.staff_height = height as Ddist;
            }
        }
        for top in self.tops.iter_mut().skip(staffn as usize) {
            *top += grows;
        }
        self.height += grows;
        self.moved();
    }

    /// `config.titleMargin`
    pub fn set_first_margin(&mut self, points: i32) {
        self.first_margin = Some(points);
        self.changed = true;
        self.vertical = true;
    }

    /// `MPEditMargins`
    pub fn set_margins(&mut self, new: Rect) {
        let old = self.margins;
        self.margins = new;
        self.changed |= old != new;
        self.vertical |= (old.top, old.bottom) != (new.top, new.bottom);
        self.horizontal |= (old.left, old.right) != (new.left, new.right);
        let _ = change_headers(&mut self.score, |doc, _| doc.margin_rect = new);
        self.write();
    }

    /// Page Setup: other paper. The margins stay as wide as they are.
    pub fn set_paper(&mut self, width: i16, height: i16) {
        let old = self.paper;
        let new = Rect {
            top: 0,
            left: 0,
            bottom: height,
            right: width,
        };
        self.paper = new;
        let _ = change_headers(&mut self.score, |doc, _| {
            (doc.orig_paper_rect, doc.paper_rect) = (new, new);
            doc.landscape = (width > height) as _;
        });
        let m = self.margins;
        self.set_margins(Rect {
            right: m.right + new.right - old.right,
            bottom: m.bottom + new.bottom - old.bottom,
            ..m
        });
    }

    /// `UpdateDraggedStaff`: how far a staff can go, and what that does
    pub fn drag_staff(&mut self, staffn: i8, by: i32) {
        let by = self.staff_drag(staffn, by);
        if by == 0 {
            return;
        }
        self.tops[staffn as usize - 1] += by;
        if staffn == self.staves() {
            self.height += by;
        }
        self.moved();
    }

    /// Not past the staves above and below
    pub fn staff_drag(&self, staffn: i8, by: i32) -> i32 {
        let i = staffn as usize - 1;
        let least = match i {
            0 => 0,
            _ => self.tops[i - 1] + self.height_of(staffn - 1),
        };
        let page = (self.margins.bottom - self.margins.top) as i32 * 16;
        let most = match self.tops.get(i + 1) {
            Some(next) => next - self.height_of(staffn),
            None => page - (self.height - self.tops[i]),
        };
        (self.tops[i] + by).clamp(least, most.max(least)) - self.tops[i]
    }

    /// `UpdateDraggedSystem`: make it taller or less tall
    pub fn drag_system(&mut self, by: i32) {
        let by = self.system_drag(by);
        if by == 0 {
            return;
        }
        self.height += by;
        for t in &mut self.tops {
            *t += by / 2;
        }
        self.moved();
    }

    pub fn system_drag(&self, by: i32) -> i32 {
        let page = (self.margins.bottom - self.margins.top) as i32 * 16;
        by.clamp(-2 * self.tops[0], (page - self.height).max(0))
    }

    /// `MPSetInstr`: change the description of the selected part.
    pub fn set_part(&mut self, change: impl Fn(&mut PartInfo)) {
        let Some((part, _)) = self.selected_parts() else {
            return;
        };
        for parts in [
            &mut self.score.part_infos,
            &mut self.score.master_part_infos,
        ] {
            if let Some(p) = parts.get_mut(part) {
                change(p);
            }
        }
        self.changed = true;
    }

    // ── Leaving ─────────────────────────────────────────────────

    /// `ExportMasterPage`: the score with all that was changed
    pub fn apply(&self) -> InterpretedScore {
        let mut score = self.score.clone();
        let Some(layout) = Layout::of(&score) else {
            return score;
        };
        let links: Vec<Link> = score.walk().map(|o| o.index).collect();
        let [_, _, right, _] = self.system();
        // The first system has more room above it.
        let first = links.iter().find(|&&l| is(&score, l, is_system));
        let title = first.map_or(0, |&l| {
            reformat::system_rect(&score, l).top as i32 - self.old_top as i32 * 16
        });
        let title = self.first_margin.map_or(title, |m| m * 16);
        let mut first_system = true;
        let mut first_on_page = true;
        for &link in &links {
            if is(&score, link, is_page) {
                first_on_page = true;
            }
            let Some(o) = score.get_mut(link) else {
                continue;
            };
            let key = o.header.first_sub_obj;
            match &mut o.data {
                ObjData::System(s) => {
                    let r = &mut s.system_rect;
                    if self.horizontal {
                        let indent = match first_system {
                            true => layout.indent_first,
                            false => layout.indent_other,
                        };
                        r.left = (layout.left + indent) as Ddist;
                        r.right = right as Ddist;
                    }
                    if self.vertical {
                        if first_on_page {
                            let extra = if first_system { title.max(0) } else { 0 };
                            r.top = (layout.top + extra) as Ddist;
                        }
                        r.bottom = r.top + self.height as Ddist;
                    }
                    (first_system, first_on_page) = (false, false);
                }
                ObjData::Staff(_) if self.horizontal || self.vertical => {
                    let system = reformat::find_left(&score, link, is_system);
                    let rect = system.map(|l| reformat::system_rect(&score, l));
                    let width = rect.map(|r| r.right - r.left);
                    for s in score.staffs.get_mut(&key).into_iter().flatten() {
                        if let Some(width) = width.filter(|_| self.horizontal) {
                            s.staff_right = width;
                        }
                        let i = s.staffn as usize - 1;
                        if self.vertical && i < self.tops.len() {
                            s.staff_top = self.tops[i] as Ddist;
                            let next = self.tops.get(i + 1).copied().unwrap_or(self.height);
                            s.space_below = (next - self.tops[i]) as Ddist - s.staff_height;
                        }
                    }
                }
                ObjData::Measure(_) if self.vertical => {
                    let heights: Vec<i32> =
                        (1..=self.staves()).map(|s| self.height_of(s)).collect();
                    for m in score.measures.get_mut(&key).into_iter().flatten() {
                        let i = m.header.staffn as usize - 1;
                        // PageFixMeasRects
                        m.meas_size_rect.top = match i {
                            0 => 0,
                            _ => (self.tops[i - 1] + heights[i - 1]) as Ddist,
                        };
                        let next = self.tops.get(i + 1).copied().unwrap_or(self.height);
                        m.meas_size_rect.bottom = next as Ddist;
                    }
                }
                _ => {}
            }
        }
        for &link in &links {
            if self.vertical && is(&score, link, is_page) {
                reformat::stack_systems(&mut score, &layout, link, false);
            }
            if self.horizontal && is(&score, link, is_system) {
                fix_measure_widths(&mut score, link);
            }
        }
        score
    }

    /// `DanglingSystems` and `DanglingContents`
    pub fn dangling(&self) -> Dangling {
        let score = self.apply();
        let bottom = self.margins.bottom as i32 * 16 + 16;
        let systems = score.walk().filter(|o| is_system(&o.data));
        let systems: Vec<Link> = systems.map(|o| o.index).collect();
        if systems.iter().any(|&l| reformat::dangles(&score, l)) {
            Dangling::Contents
        } else if (systems.iter()).any(|&l| reformat::system_rect(&score, l).bottom as i32 > bottom)
        {
            Dangling::Systems
        } else {
            Dangling::Nothing
        }
    }
}

/// Let systems that don't fit on their pages go on to others. If they can't, they stay there.
pub(crate) fn fit_pages(score: &mut InterpretedScore) {
    if Master::of(score).map(|m| m.dangling()) != Ok(Dangling::Systems) {
        return;
    }
    let how = reformat::Reformat {
        systems: false,
        ..reformat::Reformat::usual(score)
    };
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    let mut new = score.clone();
    if let (Some(&first), Some(&last)) = (links.first(), links.last()) {
        if reformat::reformat(&mut new, first, last, &how).is_ok() {
            *score = new;
        }
    }
}

/// `NewMasterPage`, like the score's first system
pub fn add_master_page(score: &mut InterpretedScore) {
    let head = score
        .objects
        .iter()
        .find(|o| o.header.obj_type == HEADER_TYPE as i8);
    let mut list: Vec<InterpretedObject> = head.cloned().into_iter().collect();
    for kind in [is_page, is_system, is_staff, is_connect, is_tail] {
        list.extend(score.walk().find(|o| kind(&o.data)).cloned());
    }
    let next = score.objects.iter().map(|o| o.index).max().unwrap_or(0) + 1;
    let n = list.len() as Link;
    if n != 6 {
        return;
    }
    let left = score.d_indent_other - score.d_indent_first;
    for (i, mut o) in (0..n).zip(list) {
        o.index = next + i;
        o.header.left = if i == 0 { NILINK } else { next + i - 1 };
        o.header.right = if i == n - 1 { NILINK } else { next + i + 1 };
        let key = o.header.first_sub_obj;
        match &mut o.data {
            ObjData::Page(p) => (p.l_page, p.r_page) = (NILINK, NILINK),
            ObjData::System(s) => {
                (s.l_system, s.r_system, s.page_l) = (NILINK, NILINK, next + 1);
                s.system_rect.left += left;
            }
            ObjData::Staff(s) => {
                (s.l_staff, s.r_staff, s.system_l) = (NILINK, NILINK, next + 2);
                let new = score.staffs.keys().max().map_or(1, |k| k + 1);
                let mut subs = score.staffs.get(&key).cloned().unwrap_or_default();
                subs.iter_mut().for_each(|s| s.staff_right -= left);
                score.staffs.insert(new, subs);
                o.header.first_sub_obj = new;
            }
            ObjData::Connect(_) => {
                let new = score.connects.keys().max().map_or(1, |k| k + 1);
                let subs = score.connects.get(&key).cloned().unwrap_or_default();
                score.connects.insert(new, subs);
                o.header.first_sub_obj = new;
            }
            _ => {}
        }
        score.objects.push(o);
    }
    if score.master_part_infos.is_empty() {
        score.master_part_infos = score.part_infos.clone();
    }
}

fn is_staff(data: &ObjData) -> bool {
    matches!(data, ObjData::Staff(_))
}

fn is_connect(data: &ObjData) -> bool {
    matches!(data, ObjData::Connect(_))
}

fn is_tail(data: &ObjData) -> bool {
    matches!(data, ObjData::Tail(_))
}

fn inside(n: i8, first: i8, last: i8) -> bool {
    (first..=last).contains(&n)
}

fn is(score: &InterpretedScore, link: Link, kind: fn(&ObjData) -> bool) -> bool {
    score.get(link).is_some_and(|o| kind(&o.data))
}

fn connect(conn_level: u8, connect_type: u8, above: i8, below: i8, xd: Ddist) -> AConnect {
    AConnect {
        next: 0,
        selected: false,
        filler: 0,
        conn_level,
        connect_type,
        staff_above: above,
        staff_below: below,
        xd,
        first_part: 0,
        last_part: 0,
    }
}

/// Whether an object has anything on a staff that would be missed: `LSSearch`, for
/// `CanDeletePart`. The second is for a key or time signature.
fn is_on(
    score: &InterpretedScore,
    o: &crate::ngl::interpret::InterpretedObject,
    staffn: i8,
) -> (bool, bool) {
    let key = &o.header.first_sub_obj;
    macro_rules! any {
        ($map:ident) => {
            (score.$map.get(key)).is_some_and(|v| v.iter().any(|s| s.header.staffn == staffn))
        };
    }
    match &o.data {
        ObjData::KeySig(k) => (k.in_measure && any!(keysigs), true),
        // One that all staves have is no loss.
        ObjData::TimeSig(t) => {
            let count = score.timesigs.get(key).map_or(0, Vec::len);
            let all = score.part_infos.iter().map(|p| p.last_staff).max();
            let shared = all == Some(count as i8);
            (t.in_measure && !shared && any!(timesigs), true)
        }
        ObjData::Clef(c) => (c.in_measure && any!(clefs), false),
        ObjData::Sync(_) => (any!(notes), false),
        ObjData::GrSync(_) => (any!(grnotes), false),
        ObjData::Dynamic(_) => (any!(dynamics), false),
        ObjData::RptEnd(_) => (any!(rptend_subs), false),
        data => {
            let on = staff_of(&mut data.clone()).is_some_and(|s| *s == staffn);
            (on, false)
        }
    }
}

/// `GetMeasNum`
pub(super) fn measure_number(score: &InterpretedScore, at: Link) -> i32 {
    let bar = reformat::find_left(score, at, is_measure)
        .or_else(|| reformat::find_right(score, at, is_measure));
    let bar = bar.and_then(|l| score.get(l));
    let subs = bar.and_then(|o| score.measures.get(&o.header.first_sub_obj));
    let first = subs.and_then(|v| v.first());
    first.map_or(0, |m| m.measure_num as i32) + score.first_mn_number as i32
}

/// The first and last staff of each barline that goes through several staves, in every
/// measure and so on
struct Bars {
    measures: HashMap<Link, Vec<(i8, i8)>>,
    psmeas_subs: HashMap<Link, Vec<(i8, i8)>>,
    rptend_subs: HashMap<Link, Vec<(i8, i8)>>,
}

impl Bars {
    fn of(score: &InterpretedScore) -> Self {
        macro_rules! bars {
            ($map:ident) => {
                (score.$map.iter())
                    .map(|(&key, subs)| {
                        let joined = subs.iter().filter(|s| s.conn_staff > s.header.staffn);
                        let bars = joined.map(|s| (s.header.staffn, s.conn_staff));
                        (key, bars.collect())
                    })
                    .collect()
            };
        }
        Self {
            measures: bars!(measures),
            psmeas_subs: bars!(psmeas_subs),
            rptend_subs: bars!(rptend_subs),
        }
    }

    fn change(mut self, change: impl Fn(&mut Vec<(i8, i8)>)) -> Self {
        let all = self.measures.values_mut();
        let all = all.chain(self.psmeas_subs.values_mut());
        all.chain(self.rptend_subs.values_mut()).for_each(change);
        self
    }

    fn put(&self, score: &mut InterpretedScore) {
        macro_rules! put {
            ($map:ident, $flag:ty) => {
                for (key, subs) in &mut score.$map {
                    let Some(bars) = self.$map.get(key) else {
                        continue;
                    };
                    for s in subs {
                        let n = s.header.staffn;
                        s.conn_above = <$flag>::from(bars.iter().any(|b| b.0 < n && n <= b.1));
                        let first = bars.iter().find(|b| b.0 == n && b.1 > n);
                        s.conn_staff = first.map_or(0, |b| b.1);
                    }
                }
            };
        }
        put!(measures, bool);
        put!(psmeas_subs, bool);
        put!(rptend_subs, u8);
    }
}

fn no_key() -> KsInfo {
    KsInfo {
        ks_item: Default::default(),
        n_ks_items: 0,
    }
}

/// `InitPart`
fn new_part(like: &PartInfo, first: i8, last: i8) -> PartInfo {
    let mut new = like.clone();
    (new.first_staff, new.last_staff) = (first, last);
    (new.part_velocity, new.patch_num, new.channel, new.transpose) = (0, 1, 1, 0);
    (new.lo_key_num, new.hi_key_num) = (0, 127);
    (new.hi_key_name, new.tran_name, new.lo_key_name) = (b'G', b'C', b'C');
    (new.hi_key_acc, new.tran_acc, new.lo_key_acc) = (b' ', b' ', b' ');
    (new.bank_number0, new.bank_number32) = (0, 0);
    set_name(&mut new.name, "Unnamed");
    set_name(&mut new.short_name, "Unnam.");
    new
}

/// Put a name into a part, which ends with a zero.
pub fn set_name(to: &mut [u8], name: &str) {
    to.fill(0);
    let mac = crate::draw::draw_utils::utf8_char_to_mac_roman;
    let bytes = name.chars().map(|c| mac(c).unwrap_or(b'?'));
    let room = to.len() - 1;
    for (to, from) in to[..room].iter_mut().zip(bytes) {
        *to = from;
    }
}

/// Put voices that notes have in `voiceTab`, if they aren't there: undoing what came before the first note of a
/// voice can take them out. `renumber_voices` would leave them as they are, and another voice could get that number.
fn know_voices(score: &mut InterpretedScore) {
    let notes = score.notes.values().chain(score.grnotes.values()).flatten();
    let staff_of: BTreeMap<i8, i8> = notes.map(|n| (n.voice, n.header.staffn)).collect();
    let part_of = |staffn: i8| {
        let mut parts = score.part_infos.iter().enumerate().skip(1);
        parts.find(|(_, p)| inside(staffn, p.first_staff, p.last_staff))
    };
    let parts: Vec<(usize, u8)> = staff_of
        .iter()
        .filter_map(|(&v, &staffn)| Some((usize::try_from(v).ok()?, part_of(staffn)?.0 as u8)))
        .collect();
    let raw = score.score_header_raw.as_mut();
    let Some(table) = raw.and_then(|h| h.get_mut(VOICE_TAB..VOICE_TAB + 2 * (MAX_VOICES + 1)))
    else {
        return;
    };
    for (v, part) in parts {
        if !(1..=MAX_VOICES).contains(&v) || table[2 * v] > 0 {
            continue;
        }
        let in_part = (1..=MAX_VOICES).filter(|u| table[2 * u] == part);
        let last = in_part.map(|u| table[2 * u + 1] & 0x1F).max();
        let number = last.unwrap_or(0) + 1;
        table[2 * v] = part;
        table[2 * v + 1] = SINGLE << 5 | number & 0x1F;
    }
}

/// The voices that are used, by `voiceTab`, given new numbers in the order that `change`
/// returns them in.
fn renumber_voices(
    score: &mut InterpretedScore,
    change: impl FnOnce(Vec<(usize, [u8; 2])>) -> Vec<(usize, [u8; 2])>,
) {
    let raw = score.score_header_raw.as_mut();
    let table = raw.and_then(|h| h.get_mut(VOICE_TAB..VOICE_TAB + 2 * (MAX_VOICES + 1)));
    let Some(table) = table else { return };
    let used = (1..=MAX_VOICES)
        .map(|v| (v, [table[2 * v], table[2 * v + 1]]))
        .filter(|(_, e)| e[0] > 0);
    let new = change(used.collect());
    table[2..].fill(0);
    let mut map = [0i8; 128];
    for (to, (from, entry)) in (1..=MAX_VOICES).zip(new) {
        table[2 * to..2 * to + 2].copy_from_slice(&entry);
        // New ones have no number yet.
        if from > 0 {
            map[from] = to as i8;
        }
    }
    let number = |v: &mut i8| {
        if *v > 0 && map[*v as usize] > 0 {
            *v = map[*v as usize];
        }
    };
    let notes = score.notes.values_mut().chain(score.grnotes.values_mut());
    notes.flatten().for_each(|n| number(&mut n.voice));
    for o in &mut score.objects {
        match &mut o.data {
            ObjData::BeamSet(x) => number(&mut x.voice),
            ObjData::Tuplet(x) => number(&mut x.voice),
            ObjData::Slur(x) => number(&mut x.voice),
            ObjData::Graphic(x) => number(&mut x.voice),
            _ => {}
        }
    }
}

/// `AddPart`: a part of `n` staves below the staff `after`, or at the top if that is 0
fn insert_part(score: &mut InterpretedScore, after: i8, n: i8, staff_height: i32) {
    let old_staves = score.part_infos.iter().skip(1).map(|p| p.last_staff).max();
    let old_staves = old_staves.unwrap_or(0) as usize;
    let part = score
        .part_infos
        .iter()
        .skip(1)
        .take_while(|p| p.last_staff <= after)
        .count()
        + 1;
    let is_new = |s: i8| s > after && s <= after + n;
    let shift = |s: &mut i8| {
        if *s > after {
            *s += n;
        }
    };

    // FixStaffNums
    let bars = Bars::of(score);
    macro_rules! shift_all {
        ($($map:ident),*) => {
            $(for s in score.$map.values_mut().flatten() {
                shift(&mut s.header.staffn);
            })*
        };
    }
    shift_all!(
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
    for s in score.staffs.values_mut().flatten() {
        shift(&mut s.staffn);
    }
    for c in score.connects.values_mut().flatten() {
        if c.conn_level != 0 {
            shift(&mut c.staff_above);
            shift(&mut c.staff_below);
        }
    }
    for o in &mut score.objects {
        if let Some(staffn) = staff_of(&mut o.data) {
            shift(staffn);
        }
    }

    // GrowAllObjects and InitSysPart
    let new_staves = after + 1..=after + n;
    let clef_of = |s: i8| match n > 1 && s == after + n {
        true => BASS_CLEF,
        false => TREBLE_CLEF,
    };
    let links: Vec<Link> = score.objects.iter().map(|o| o.index).collect();
    for link in links {
        let Some(o) = score.get(link) else { continue };
        let key = o.header.first_sub_obj;
        macro_rules! grow {
            ($map:ident, |$s:ident, $staffn:ident| $init:block) => {{
                let Some(subs) = score.$map.get_mut(&key) else {
                    continue;
                };
                let Some(like) = subs.first().cloned() else {
                    continue;
                };
                for $staffn in new_staves.clone() {
                    let mut $s = like.clone();
                    $init
                    subs.push($s);
                }
                subs.len()
            }};
        }
        let count = match &o.data {
            ObjData::Staff(_) => grow!(staffs, |s, staffn| {
                s.staffn = staffn;
                s.visible = true;
                s.selected = false;
                (s.staff_lines, s.show_lines, s.show_ledgers) = (5, ALL_LINES, 1);
                s.staff_height = staff_height as Ddist;
                s.clef_type = clef_of(staffn);
                s.ks_info = no_key();
            }),
            ObjData::Measure(_) => grow!(measures, |s, staffn| {
                s.header.staffn = staffn;
                s.header.selected = false;
                s.measure_visible = true;
                s.clef_type = clef_of(staffn);
                s.ks_info = no_key();
                (s.conn_above, s.conn_staff) = (false, 0);
            }),
            ObjData::PsMeas(_) => grow!(psmeas_subs, |s, staffn| {
                s.header.staffn = staffn;
                (s.conn_above, s.conn_staff) = (false, 0);
            }),
            ObjData::Clef(c) if !c.in_measure => grow!(clefs, |s, staffn| {
                s.header.staffn = staffn;
                s.header.sub_type = clef_of(staffn);
                (s.xd, s.yd) = (0, 0);
            }),
            ObjData::KeySig(k) if !k.in_measure => grow!(keysigs, |s, staffn| {
                s.header.staffn = staffn;
                s.header.sub_type = 0;
                s.ks_info = no_key();
                s.xd = 0;
            }),
            // Those that are on all staves
            ObjData::TimeSig(_) if score.timesigs.get(&key).map_or(0, Vec::len) == old_staves => {
                grow!(timesigs, |s, staffn| {
                    s.header.staffn = staffn;
                    (s.xd, s.yd) = (0, 0);
                })
            }
            _ => continue,
        };
        set_n_entries(score, link, count);
    }
    // Time signatures that weren't on all staves aren't on the new ones.
    let mut time = None;
    let places: Vec<(Link, Link)> = score
        .walk()
        .map(|o| (o.index, o.header.first_sub_obj))
        .collect();
    for (link, key) in places {
        match score.get(link).map(|o| &o.data) {
            Some(ObjData::TimeSig(_)) => {
                let all = score.timesigs.get(&key).into_iter().flatten();
                let mut ours = all.filter(|t| is_new(t.header.staffn));
                if let Some(t) = ours.next() {
                    time = Some((t.header.sub_type, t.numerator, t.denominator));
                }
            }
            Some(ObjData::Staff(_)) => {
                let all = score.staffs.get_mut(&key).into_iter().flatten();
                for (s, t) in all
                    .filter(|s| is_new(s.staffn))
                    .zip(time.into_iter().cycle())
                {
                    (s.time_sig_type, s.numerator, s.denominator) = t;
                }
            }
            Some(ObjData::Measure(_)) => {
                let all = score.measures.get_mut(&key).into_iter().flatten();
                let new = all.filter(|m| is_new(m.header.staffn));
                for (m, t) in new.zip(time.into_iter().cycle()) {
                    (m.time_sig_type, m.numerator, m.denominator) = t;
                }
            }
            _ => {}
        }
    }

    // Barlines go through the new staves if they went past them before.
    let bars = bars.change(|bars| {
        for (first, last) in bars.iter_mut() {
            shift(first);
            shift(last);
        }
        let (first, last) = (after + 1, after + n);
        if n > 1 && !bars.iter().any(|b| b.0 <= first && b.1 >= last) {
            bars.push((first, last));
        }
    });
    bars.put(score);

    for parts in [&mut score.part_infos, &mut score.master_part_infos] {
        for p in parts.iter_mut().skip(1) {
            shift(&mut p.first_staff);
            shift(&mut p.last_staff);
        }
        let like = parts.last().cloned();
        if let Some(like) = like.filter(|_| part <= parts.len()) {
            parts.insert(part, new_part(&like, after + 1, after + n));
        }
    }
    // APFixVoiceNums
    renumber_voices(score, |table| {
        let mut new: Vec<(usize, [u8; 2])> = table;
        for (_, entry) in &mut new {
            if entry[0] as usize >= part {
                entry[0] += 1;
            }
        }
        let own = (1..=n as u8).map(|i| (0, [part as u8, SINGLE << 5 | i]));
        let at = (after as usize).min(new.len());
        new.splice(at..at, own);
        new
    });
}

/// `SetStaffSize`: make all that depends on the size of staves larger or smaller. OG leaves
/// fractions out, so that notes move up a little with every change.
fn scale_staves(score: &mut InterpretedScore, ratio: f64) {
    scale_notation(score, ratio, |_| true);
    let scale = |d: &mut Ddist| *d = scaled(*d, ratio);
    macro_rules! scale_all {
        ($map:ident: $($field:ident),*) => {
            for s in score.$map.values_mut().flatten() {
                $(scale(&mut s.$field);)*
            }
        };
    }
    scale_all!(connects: xd);
    for m in score.measures.values_mut().flatten() {
        scale(&mut m.meas_size_rect.right);
    }
    // What is placed on a page isn't affected.
    for o in &mut score.objects {
        if !matches!(o.data, ObjData::Graphic(_) | ObjData::Tempo(_)) {
            scale(&mut o.header.xd);
        }
    }
}

fn scaled(d: Ddist, ratio: f64) -> Ddist {
    (d as f64 * ratio).round() as Ddist
}

/// Scale what is on some staves, but not how far apart things are along them.
fn scale_notation(score: &mut InterpretedScore, ratio: f64, on: impl Fn(i8) -> bool) {
    let scale = |d: &mut Ddist| *d = scaled(*d, ratio);
    macro_rules! scale_all {
        ($map:ident: $($field:ident),*) => {
            for s in score.$map.values_mut().flatten().filter(|s| on(s.header.staffn)) {
                $(scale(&mut s.$field);)*
            }
        };
    }
    // Notes stay right on their lines and spaces, also if the new height can't be divided by them.
    let height = score.staffs.values().next().into_iter().flatten();
    let height = height.map(|s| (s.staffn, (s.staff_height as i32, s.staff_lines as i32)));
    let height: HashMap<i8, (i32, i32)> = height.collect();
    let place = |n: &mut ANote| match height.get(&n.header.staffn) {
        Some(&(old, lines)) if old > 0 && lines > 1 => {
            let halves = 2 * (lines - 1);
            let half_ln = (n.yd as f64 * halves as f64 / old as f64).round() as i32;
            let exactly = |height: i32| half_ln * height / halves;
            n.yd = match (exactly(old) - n.yd as i32).abs() <= 1 {
                true => exactly(scaled(old as Ddist, ratio) as i32) as Ddist,
                // A rest that was dragged
                false => scaled(n.yd, ratio),
            };
        }
        _ => n.yd = scaled(n.yd, ratio),
    };
    let notes = score.notes.values_mut().chain(score.grnotes.values_mut());
    for n in notes.flatten().filter(|n| on(n.header.staffn)) {
        // Without a stem it ends where the note is.
        let stem = n.ystem != n.yd;
        scale(&mut n.xd);
        place(n);
        n.ystem = if stem { scaled(n.ystem, ratio) } else { n.yd };
    }
    scale_all!(clefs: xd, yd);
    scale_all!(keysigs: xd);
    scale_all!(timesigs: xd);
    scale_all!(dynamics: xd, yd, endxd, endyd);
    for s in score.staffs.values_mut().flatten().filter(|s| on(s.staffn)) {
        scale(&mut s.staff_height);
        scale(&mut s.note_head_width);
        scale(&mut s.frac_beam_width);
        s.font_size = staff_to_font_size(s.staff_height);
    }
    let pages: Vec<Link> = score
        .objects
        .iter()
        .filter(|o| is_page(&o.data))
        .map(|o| o.index)
        .collect();
    for o in &mut score.objects {
        match &mut o.data {
            ObjData::Graphic(g) if on(g.ext_header.staffn) && !pages.contains(&g.first_obj) => {
                scale(&mut o.header.xd);
                scale(&mut o.header.yd);
                if g.graphic_type == crate::obj_types::GraphicType::GrDraw as i8 {
                    scale(&mut g.info);
                    scale(&mut g.info2);
                }
            }
            ObjData::Tempo(t) if on(t.ext_header.staffn) => {
                scale(&mut o.header.xd);
                scale(&mut o.header.yd);
            }
            ObjData::Tuplet(t) if on(t.ext_header.staffn) => {
                for d in [
                    &mut t.xd_first,
                    &mut t.yd_first,
                    &mut t.xd_last,
                    &mut t.yd_last,
                ] {
                    scale(d);
                }
            }
            ObjData::Slur(s) if on(s.ext_header.staffn) => {
                let key = o.header.first_sub_obj;
                for s in score.slurs.get_mut(&key).into_iter().flatten() {
                    for p in [
                        &mut s.seg.knot,
                        &mut s.seg.c0,
                        &mut s.seg.c1,
                        &mut s.end_knot,
                    ] {
                        scale(&mut p.h);
                        scale(&mut p.v);
                    }
                }
            }
            _ => {}
        }
    }
}
