//! What a symbol is attached to, shown by a dotted line through the system there while the
//! mouse button is down: `InvertSymbolHilite` (OG Utilities/UIFUtils.cp).

use super::Editor;
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::FIRSTHAIRPIN_DYNAM;
use crate::edit::drag::{self, Thing};
use crate::edit::place::{self, NoteClick, PagePoint};
use crate::edit::select::{self, Selected};
use crate::edit::texts::TextPlace;
use crate::edit::{spans, EditOp};
use crate::ngl::interpret::ObjData;
use crate::obj_types::GraphicType;
use crate::ui::tools::ToolKind;

/// A dotted line, in points on the page
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttachLine {
    pub page: usize,
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    /// Where it is thicker, for the staff that the symbol belongs to
    pub staff: Option<(f32, f32)>,
}

impl Editor {
    fn attach_line(&self, link: Link, staffn: i8) -> Option<AttachLine> {
        let score = self.score();
        let obj = score.get(link)?;
        // `J_STRUC`
        if matches!(
            obj.data,
            ObjData::Page(_) | ObjData::System(_) | ObjData::Staff(_) | ObjData::Connect(_)
        ) {
            return None;
        }
        let ctx = get_context_at(score, link, staffn.max(1));
        let pt = |d: i32| d as f32 / 16.0;
        // `GetStaffLim`: three spaces above and below
        let beyond = 6 * (ctx.staff_height / (2 * (ctx.staff_lines as Ddist - 1)).max(1)) as i32;
        let staff = (
            pt(ctx.staff_top as i32 - beyond),
            pt(ctx.staff_top as i32 + ctx.staff_height as i32 + beyond),
        );
        Some(AttachLine {
            page: place::page_of(score, link),
            x: pt(score.sys_rel_xd(link) + ctx.system_left as i32),
            top: pt(ctx.system_top as i32),
            bottom: pt(ctx.system_bottom as i32),
            staff: (staffn > 0).then_some(staff),
        })
    }

    /// What a symbol would be attached to if it were entered with the mouse drawn from `down`
    /// to `up`
    pub fn attached_with(&self, tool: ToolKind, down: PagePoint, up: PagePoint) -> Vec<AttachLine> {
        let score = self.score();
        // Flow In Text only takes notes and rests.
        let tool = match self.is_flowing() {
            true => ToolKind::Tremolo,
            false => tool,
        };
        let mut found: Vec<(Link, i8)> = Vec::new();
        match tool {
            ToolKind::Note(l_dur) | ToolKind::Rest(l_dur) | ToolKind::Grace(l_dur) => {
                let click = NoteClick {
                    down,
                    pitch_y: down.y,
                    accident: 0,
                    l_dur,
                    rest: matches!(tool, ToolKind::Rest(_)),
                    grace: matches!(tool, ToolKind::Grace(_)),
                    by_position: self.by_position,
                    voice: self.look.map(|l| l.voice),
                };
                // Only when it goes with others
                if let Some(
                    EditOp::AddNoteToSync { sync, note } | EditOp::AddToGrace { sync, note },
                ) = place::note_entry(score, &click)
                {
                    found.push((sync, note.staffn));
                }
            }
            ToolKind::Dynamic(kind) if kind >= FIRSTHAIRPIN_DYNAM as i8 => {
                if let Some(p) = place::hairpin_place(score, down, up) {
                    found.push((p.sync, p.staffn));
                }
            }
            ToolKind::Dynamic(_) => {
                if let Some(p) = place::dynamic_place(score, down, down.y) {
                    found.push((p.sync, p.staffn));
                }
            }
            ToolKind::Modifier(_) | ToolKind::Muted | ToolKind::Tremolo | ToolKind::Arpeggio(_) => {
                if let Some((note, staffn)) = place::modifiable(score, down) {
                    found.push((note.sync, staffn));
                }
            }
            ToolKind::Text
            | ToolKind::Rehearsal
            | ToolKind::ChordSymbol
            | ToolKind::ChordFrame
            | ToolKind::Tempo
            | ToolKind::Pedal(_)
            | ToolKind::Patch
            | ToolKind::Pan => {
                let place = place::text_place(score, down, down.y);
                if let TextPlace::Object { link, staffn, .. } = place {
                    found.push((link, staffn));
                }
            }
            ToolKind::Line => {
                for at in [down, up] {
                    let note = place::note_at_point(score, at);
                    found.extend(note.and_then(|n| self.of_note(n)));
                }
            }
            ToolKind::Slur(_) => {
                let from = place::slur_start(score, down).and_then(|n| self.of_note(n));
                found.extend(from);
                let to = from.and_then(|_| place::slur_end(score, up));
                found.extend(to.zip(from).map(|(to, (_, staffn))| (to, staffn)));
            }
            _ => {}
        }
        self.lines(found)
    }

    fn of_note(&self, note: crate::edit::NoteRef) -> Option<(Link, i8)> {
        let n = place::notes_of(self.score(), note.sync).get(note.index)?;
        Some((note.sync, n.header.staffn))
    }

    fn lines(&self, mut found: Vec<(Link, i8)>) -> Vec<AttachLine> {
        found.dedup_by_key(|f| f.0);
        let all = found.into_iter().filter(|f| f.0 != NILINK);
        all.filter_map(|(l, s)| self.attach_line(l, s)).collect()
    }

    /// What the symbol at a point is attached to, for double-clicking it: `SMDblClick` in
    /// Check.cp
    pub fn attachments_at(&self, at: PagePoint) -> Vec<AttachLine> {
        let score = self.score();
        if self.mode() != 0 {
            return Vec::new();
        }
        let items = select::items(score, Some(at.page));
        let Some(thing) = drag::thing_at(score, &items, at) else {
            return Vec::new();
        };
        if let Thing::Item(Selected::Note(note)) | Thing::Accidental(note) = thing {
            return self.lines(self.of_note(note).into_iter().collect());
        }
        let link = thing.link();
        let found = match score.get(link).map(|o| &o.data) {
            Some(ObjData::Graphic(g)) => {
                let last = match g.graphic_type == GraphicType::GrDraw as i8 {
                    true => g.last_obj,
                    false => NILINK,
                };
                vec![
                    (g.first_obj, g.ext_header.staffn),
                    (last, g.ext_header.staffn),
                ]
            }
            Some(ObjData::Tempo(t)) => vec![(t.first_obj_l, t.ext_header.staffn)],
            Some(ObjData::Ending(e)) => vec![
                (e.first_obj_l, e.ext_header.staffn),
                (e.last_obj_l, e.ext_header.staffn),
            ],
            Some(ObjData::Dynamic(d)) => {
                let subs = score.dynamics.get(&d.header.first_sub_obj);
                let staffn = subs.and_then(|s| s.first()).map_or(0, |s| s.header.staffn);
                let last = match d.dynamic_type >= FIRSTHAIRPIN_DYNAM as i8 {
                    true => d.last_sync_l,
                    false => NILINK,
                };
                vec![(d.first_sync_l, staffn), (last, staffn)]
            }
            Some(ObjData::Tuplet(t)) => {
                let syncs = spans::members(score, link);
                let ends = [syncs.first(), syncs.last()].into_iter().flatten();
                ends.map(|l| (*l, t.ext_header.staffn)).collect()
            }
            Some(ObjData::Ottava(o)) => {
                let syncs = spans::members(score, link);
                let first = syncs.first();
                first
                    .map(|l| (*l, o.ext_header.staffn))
                    .into_iter()
                    .collect()
            }
            _ => Vec::new(),
        };
        self.lines(found)
    }
}
