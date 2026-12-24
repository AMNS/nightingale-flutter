//! The Master Page as the user sees it: its menu, and the mouse on it
//! (OG CFilesEditor/MasterMouse.cp).

use super::settings::alert;
use super::windows::Window;
use super::{Done, Editor, MouseDrag, PasteProblem};
use crate::basic_types::Rect;
use crate::draw::draw_high_level::render_view;
use crate::draw::master::render_master;
use crate::draw::view::View;
use crate::edit::form::{Answers, Form};
use crate::edit::master::{self, Dangling, Master, STAFF_SIZES};
use crate::edit::place::{PagePoint, PageRect};
use crate::edit::reformat::{self, Reformat};
use crate::edit::EditError;
use crate::ngl::interpret::InterpretedScore;
use crate::obj_types::PartInfo;
use crate::render::MusicRenderer;

pub mod code {
    pub const MASTER_PAGE: i32 = 501;
    pub const ADD_PART: i32 = 901;
    pub const DELETE_PART: i32 = 902;
    pub const GROUP: i32 = 904;
    pub const UNGROUP: i32 = 905;
    pub const SPLIT: i32 = 906;
    pub const DISTRIBUTE: i32 = 907;
    pub const STAFF_SIZE: i32 = 909;
    pub const STAFF_LINES: i32 = 910;
    pub const MARGINS: i32 = 911;
    pub const INSTRUMENT: i32 = 913;
}

/// How far the mouse can be from what it drags, and how far it has to go for that, in points
const NEAR: f32 = 4.0;
const DRAGGED: f32 = 2.0;
/// Margins can't be nearer to the edge of the paper than this: `MARGIN_GAP`
const MARGIN_GAP: i16 = 9;

/// What is shown now, to be drawn while the score may be changing
#[derive(Clone)]
pub enum Picture {
    Score(Box<InterpretedScore>, View),
    Master {
        score: Box<InterpretedScore>,
        systems: i32,
        margins: Rect,
    },
}

impl Picture {
    pub fn score(&self) -> &InterpretedScore {
        match self {
            Self::Score(score, _) | Self::Master { score, .. } => score,
        }
    }

    pub fn draw(&self, renderer: &mut dyn MusicRenderer) {
        match self {
            Self::Score(score, view) => render_view(score, view, renderer),
            Self::Master {
                score,
                systems,
                margins,
            } => render_master(score, *systems, *margins, renderer),
        }
    }
}

/// What the mouse is on, on the Master Page
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Left,
    Top,
    Right,
    Bottom,
    Staff(i8),
    System,
}

fn hit(m: &Master, p: PagePoint) -> Option<Hit> {
    let r = m.margins;
    let near = |a: f32, b: i16| (a - b as f32).abs() <= NEAR;
    let across = p.x >= r.left as f32 - NEAR && p.x <= r.right as f32 + NEAR;
    let down = p.y >= r.top as f32 - NEAR && p.y <= r.bottom as f32 + NEAR;
    let [left, top, right, bottom] = m.system().map(|d| d as f32 / 16.0);
    let on_staff = (1..=m.staves()).find(|&s| {
        m.staff(s).is_some_and(|(top, bottom)| {
            p.y >= top as f32 / 16.0 - NEAR && p.y <= bottom as f32 / 16.0 + NEAR
        })
    });
    // Margins are on the outside of everything.
    match () {
        _ if down && near(p.x, r.left) && p.x <= r.left as f32 => Some(Hit::Left),
        _ if down && near(p.x, r.right) && p.x >= r.right as f32 => Some(Hit::Right),
        _ if across && near(p.y, r.top) => Some(Hit::Top),
        _ if across && near(p.y, r.bottom) => Some(Hit::Bottom),
        _ if p.x < left || p.x > right => None,
        _ => match on_staff {
            Some(s) => Some(Hit::Staff(s)),
            None if p.y >= top && p.y <= bottom => Some(Hit::System),
            None => None,
        },
    }
}

/// The margins with one of them dragged
fn dragged_margins(m: &Master, what: Hit, down: PagePoint, up: PagePoint) -> Rect {
    let mut r = m.margins;
    let (dx, dy) = (
        (up.x - down.x).round() as i16,
        (up.y - down.y).round() as i16,
    );
    let gap = MARGIN_GAP;
    match what {
        Hit::Left => r.left = (r.left + dx).clamp(gap, r.right - gap),
        Hit::Right => r.right = (r.right + dx).clamp(r.left + gap, m.paper.right - gap),
        Hit::Top => r.top = (r.top + dy).clamp(gap, r.bottom - gap),
        Hit::Bottom => r.bottom = (r.bottom + dy).clamp(r.top + gap, m.paper.bottom - gap),
        _ => {}
    }
    r
}

/// A note as "C4", "Bb2" or "F#5": its MIDI number, letter and accidental
fn note_named(text: &str) -> Option<(i16, u8, u8)> {
    let mut chars = text.trim().chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let step = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (accidental, by, rest) = match rest.chars().next()? {
        '#' | '\u{266f}' => (b'#', 1, rest.trim_start_matches(['#', '\u{266f}'])),
        'b' | '\u{266d}' => (b'b', -1, rest.trim_start_matches(['b', '\u{266d}'])),
        _ => (b' ', 0, rest),
    };
    let octave: i16 = rest.trim().parse().ok()?;
    let number = (octave + 1) * 12 + step + by;
    (0..=127)
        .contains(&number)
        .then_some((number, letter as u8, accidental))
}

fn name_of(number: i16, letter: u8, accidental: u8) -> String {
    let accidental = match accidental {
        b'#' => "#",
        b'b' => "b",
        _ => "",
    };
    // The octave is that of the letter: B#4 sounds as C5.
    let by = match accidental {
        "#" => 1,
        "b" => -1,
        _ => 0,
    };
    let octave = (number - by).div_euclid(12) - 1;
    format!("{}{accidental}{octave}", letter as char)
}

impl Editor {
    /// Which of OG's ways to look at a score is on: 0 for the usual one, 1 for the Master
    /// Page and 2 for Work on Page Format. 3 is the clipboard, which can only be looked at.
    pub fn mode(&self) -> i32 {
        match &self.master {
            Some(_) => 1,
            None if self.window() == Some(Window::Clipboard) => 3,
            None => self.format.is_some() as i32 * 2,
        }
    }

    /// What there is to draw
    pub fn picture(&self) -> Picture {
        match &self.master {
            Some(m) => Picture::Master {
                score: Box::new(m.score.clone()),
                systems: m.systems_on_page(),
                margins: m.margins,
            },
            None => Picture::Score(Box::new(self.score().clone()), self.view()),
        }
    }

    /// `EnterMasterView`
    pub(super) fn open_master(&mut self) -> Result<Done, PasteProblem> {
        let master = Master::of(self.score());
        self.master = Some(master.map_err(|e| alert(self.alert(e)))?);
        self.format = None;
        self.selected.clear();
        self.caret = None;
        Ok(Done::first_page())
    }

    /// `ExitMasterView`, when there is something to ask
    pub(super) fn leave_master_form(&self) -> Option<Form> {
        let master = self.master.as_ref().filter(|m| m.is_changed())?;
        let form = Form::new("Master Page");
        const REFORMAT: [&str; 3] = [
            "Apply changes and reformat",
            "Apply changes: don\u{2019}t reformat",
            "Discard changes",
        ];
        Some(match master.dangling() {
            Dangling::Nothing => form.radio("Apply changes to score?", &["Apply", "Discard"], 0),
            Dangling::Systems => form
                .note(
                    "Applying your changes will require reformatting to avoid systems dangling \
                     off the bottoms of pages. Nightingale can reformat now, or you can handle \
                     the problem yourself.",
                )
                .radio("", &REFORMAT, 0),
            Dangling::Contents => form
                .note(
                    "Applying changes will require reformatting to avoid contents dangling off \
                     the ends of systems. Nightingale can reformat now, or you can handle the \
                     problem yourself.",
                )
                .radio("", &REFORMAT, 0),
        })
    }

    pub(super) fn leave_master(&mut self, asked: Option<Answers>) -> Result<Done, PasteProblem> {
        let Some(master) = self.master.clone() else {
            return Ok(Done::default());
        };
        let dangling = match master.is_changed() {
            true => master.dangling(),
            false => Dangling::Nothing,
        };
        let choice = asked.map(|mut a| a.choice());
        let (apply, reformat) = match (dangling, choice) {
            (_, None) => (false, false),
            (Dangling::Nothing, Some(n)) => (n == 0, false),
            (_, Some(n)) => (n < 2, n == 0),
        };
        if apply {
            let mut score = master.apply();
            if reformat {
                let how = Reformat {
                    systems: dangling == Dangling::Contents,
                    ..Reformat::usual(&score)
                };
                let links: Vec<_> = score.walk().map(|o| o.index).collect();
                if let (Some(&first), Some(&last)) = (links.first(), links.last()) {
                    let done = reformat::reformat(&mut score, first, last, &how);
                    done.map_err(|e| alert(self.alert(EditError::CantReformat(e))))?;
                }
            }
            // Voices have other numbers now.
            self.look = None;
            self.muted = None;
            self.replace(score, 0)?;
        }
        self.master = None;
        Ok(Done::first_page())
    }

    /// `FixMasterPgMenu`
    pub(super) fn master_commands(&self) -> Vec<i32> {
        let Some(m) = &self.master else {
            return Vec::new();
        };
        let any = m.selection().is_some();
        let range = m.selected_parts().is_some_and(|(a, b)| a != b);
        let group = m.has_group();
        let all = [
            (code::MASTER_PAGE, true),
            (code::ADD_PART, true),
            (code::DELETE_PART, any),
            (code::GROUP, !group && range),
            (code::UNGROUP, group),
            (code::SPLIT, any),
            (code::DISTRIBUTE, any),
            (code::STAFF_SIZE, true),
            (code::STAFF_LINES, true),
            (code::MARGINS, true),
            (code::INSTRUMENT, any),
        ];
        all.into_iter().filter(|c| c.1).map(|c| c.0).collect()
    }

    pub(super) fn master_names(&self) -> Vec<(i32, String)> {
        let any = self
            .master
            .as_ref()
            .is_some_and(|m| m.selection().is_some());
        let add = if any {
            "Add Parts Above\u{2026}"
        } else {
            "Add Parts at Bottom\u{2026}"
        };
        vec![(code::ADD_PART, add.into())]
    }

    pub(super) fn master_form(&self, code: i32) -> Option<Form> {
        let m = self.master.as_ref()?;
        const WHICH: [&str; 2] = ["Selected parts only", "All parts"];
        Some(match code {
            code::MASTER_PAGE => return self.leave_master_form(),
            code::ADD_PART => Form::new("Add Part/Staff")
                .number("Add", 1, 1, 64)
                .after("parts")
                .number("of", 1, 1, 16)
                .after("staves each"),
            code::GROUP => Form::new("Group Parts")
                .radio("Show grouping with:", &["Square bracket", "Curly brace"], 0)
                .check("Extend barlines across staves in the group", true),
            code::STAFF_SIZE => {
                let sizes = STAFF_SIZES.iter().enumerate();
                let sizes = sizes.map(|(i, pts)| format!("{i} ({pts} points)"));
                Form::new("Set staff size")
                    .menu(
                        "Staff size number",
                        sizes.collect(),
                        m.staff_size().clamp(0, 8) as usize,
                    )
                    .check("Respace staves proportionally", true)
            }
            code::STAFF_LINES => {
                let (lines, ledgers) = m.staff_lines();
                let form = Form::new("Staff and Ledger Lines")
                    .number("How many staff lines?", lines, 0, 6)
                    .check("Show ledger lines", ledgers);
                match m.selection() {
                    Some(_) => form.radio("", &WHICH, 0),
                    None => form,
                }
            }
            code::MARGINS => {
                let inches = |points: i16| (points as f64 / 72.0 * 100.0).round() / 100.0;
                let (r, paper) = (m.margins, m.paper);
                let (w, h) = (inches(paper.right), inches(paper.bottom));
                Form::new("Set Margins in Inches")
                    .decimal("Left", inches(r.left), 0.1, w)
                    .decimal("Top", inches(r.top), 0.1, h)
                    .decimal("Right", inches(paper.right - r.right), 0.1, w)
                    .decimal("Bottom", inches(paper.bottom - r.bottom), 0.1, h)
                    .note(format!("Paper is {w} in. wide, {h} in. high."))
            }
            code::INSTRUMENT => {
                let (part, _) = m.selected_parts()?;
                let p = m.score.part_infos.get(part)?;
                Form::new("Instrument")
                    .text("Part name", &PartInfo::name_str(p))
                    .text("Abbreviation", &PartInfo::short_name_str(p))
                    .number("Channel", p.channel as i32, 1, 16)
                    .number("Patch", p.patch_num as i32, 1, 128)
                    .number("Balance Velocity", p.part_velocity as i32, -127, 127)
                    .note("Transposition and Written Range")
                    .text("Top", &name_of(p.hi_key_num, p.hi_key_name, p.hi_key_acc))
                    .text(
                        "Written C4 sounds as",
                        &name_of(60 + p.transpose as i16, p.tran_name, p.tran_acc),
                    )
                    .text(
                        "Bottom",
                        &name_of(p.lo_key_num, p.lo_key_name, p.lo_key_acc),
                    )
            }
            _ => return None,
        })
    }

    pub(super) fn master_submit(
        &mut self,
        code: i32,
        mut asked: Answers,
    ) -> Result<Done, PasteProblem> {
        if code == code::MASTER_PAGE {
            return self.leave_master(Some(asked));
        }
        let Some(m) = &mut self.master else {
            return Ok(Done::default());
        };
        match code {
            code::ADD_PART => {
                let (parts, staves) = (asked.number(), asked.number());
                m.add_parts(parts, staves).map_err(alert)?;
            }
            code::GROUP => {
                let kind = asked.choice() as u8 + 2;
                m.group(kind, asked.is_on());
            }
            code::STAFF_SIZE => {
                let size = asked.choice() as i16;
                if size != m.staff_size() && !m.set_staff_size(size, asked.is_on()) {
                    return Err(alert(format!(
                        "Can't change to staff size {size} because a single system won't fit on \
                         a page."
                    )));
                }
            }
            code::STAFF_LINES => {
                let lines = asked.number();
                let ledgers = asked.is_on();
                let only = m.selection().is_some() && asked.choice() == 0;
                if !(0..=6).contains(&lines) {
                    return Err(alert("A staff can have from 0 to 6 lines."));
                }
                m.set_staff_lines(lines, ledgers, only);
            }
            code::MARGINS => {
                let mut points = || (asked.decimal() * 72.0).round() as i16;
                let (left, top, right, bottom) = (points(), points(), points(), points());
                let new = Rect {
                    left,
                    top,
                    right: m.paper.right - right,
                    bottom: m.paper.bottom - bottom,
                };
                if new.right - new.left < 72 || new.bottom - new.top < 72 {
                    return Err(alert("Those margins leave no room for music."));
                }
                m.set_margins(new);
            }
            code::INSTRUMENT => {
                let (name, short) = (asked.text().to_string(), asked.text().to_string());
                let (channel, patch) = (asked.number(), asked.number());
                let velocity = asked.number();
                let mut note = |what: &str| {
                    let text = asked.text().to_string();
                    note_named(&text).ok_or_else(|| {
                        alert(format!(
                            "{what}: \u{201c}{text}\u{201d} isn't a note like C4, F#5 or Bb2."
                        ))
                    })
                };
                let (top, sounds, bottom) = (note("Top")?, note("Written C4")?, note("Bottom")?);
                if top.0 < bottom.0 {
                    return Err(alert("The top note is below the bottom note."));
                }
                m.set_part(|p| {
                    master::set_name(&mut p.name, &name);
                    master::set_name(&mut p.short_name, &short);
                    p.channel = channel.clamp(1, 16) as u8;
                    p.patch_num = patch.clamp(1, 128) as u8;
                    p.part_velocity = velocity.clamp(-127, 127) as i8;
                    (p.hi_key_num, p.hi_key_name, p.hi_key_acc) = top;
                    (p.lo_key_num, p.lo_key_name, p.lo_key_acc) = bottom;
                    p.transpose = (sounds.0 - 60).clamp(-60, 60) as i8;
                    (p.tran_name, p.tran_acc) = (sounds.1, sounds.2);
                });
            }
            _ => return Ok(Done::default()),
        }
        Ok(Done::first_page())
    }

    pub(super) fn master_command(&mut self, code: i32, anyway: bool) -> Result<Done, PasteProblem> {
        let Some(m) = &mut self.master else {
            return match code {
                code::MASTER_PAGE => self.open_master(),
                _ => Ok(Done::default()),
            };
        };
        match code {
            code::MASTER_PAGE => return self.leave_master(None),
            code::DELETE_PART => {
                let question = m.delete_question().map_err(alert)?;
                if let Some(text) = question.filter(|_| !anyway) {
                    return Err(PasteProblem::Ask(text));
                }
                m.delete_part();
            }
            code::UNGROUP => m.ungroup(),
            code::SPLIT => m.split_part().map_err(alert)?,
            code::DISTRIBUTE => m.distribute(),
            _ => {}
        }
        Ok(Done::first_page())
    }

    /// `DoEditMaster`: select parts, or move what is dragged. Returns whether anything moved.
    pub(super) fn master_click(&mut self, mouse: MouseDrag) -> bool {
        let Some(m) = &mut self.master else {
            return false;
        };
        let (dx, dy) = (mouse.up.x - mouse.down.x, mouse.up.y - mouse.down.y);
        let what = hit(m, mouse.down);
        let by = (dy * 16.0) as i32;
        match what {
            Some(Hit::Left | Hit::Right) if dx.abs() >= DRAGGED => {}
            Some(Hit::Top | Hit::Bottom) if dy.abs() >= DRAGGED => {}
            Some(Hit::Staff(s)) if dy.abs() >= DRAGGED => {
                m.drag_staff(s, by);
                return true;
            }
            Some(Hit::System) if dy.abs() >= DRAGGED => {
                m.drag_system(by);
                return true;
            }
            Some(Hit::Staff(s)) => {
                let Some(part) = m.part_of(s) else {
                    return false;
                };
                let p = &m.score.part_infos[part];
                let (mut first, mut last) = (p.first_staff, p.last_staff);
                match m.selection() {
                    // Whole parts between that and what was selected
                    Some((a, b)) if mouse.extend => {
                        (first, last) = (first.min(a), last.max(b));
                    }
                    _ => {}
                }
                m.selected = (first..=last).collect();
                return false;
            }
            _ => {
                m.selected.clear();
                return false;
            }
        }
        if let Some(what) = what {
            let new = dragged_margins(m, what, mouse.down, mouse.up);
            m.set_margins(new);
        }
        true
    }

    /// Where what is dragged on the Master Page would go
    pub(super) fn master_drag(&self, down: PagePoint, up: PagePoint) -> Option<PageRect> {
        let m = self.master.as_ref()?;
        let what = hit(m, down)?;
        let [left, _, right, bottom] = m.system().map(|d| d as f32 / 16.0);
        let by = ((up.y - down.y) * 16.0) as i32;
        let rect = |left, top, right, bottom| {
            Some(PageRect {
                page: 0,
                left,
                top,
                right,
                bottom,
            })
        };
        let line = 0.75;
        let r = dragged_margins(m, what, down, up);
        let [l, t, rt, b] = [r.left, r.top, r.right, r.bottom].map(|n| n as f32);
        match what {
            Hit::Staff(s) => {
                let (top, bottom) = m.staff(s)?;
                let by = m.staff_drag(s, by);
                rect(
                    left,
                    (top + by) as f32 / 16.0,
                    right,
                    (bottom + by) as f32 / 16.0,
                )
            }
            Hit::System => {
                let y = bottom + m.system_drag(by) as f32 / 16.0;
                rect(left, y - line, right, y + line)
            }
            Hit::Left => rect(l - line, t, l + line, b),
            Hit::Right => rect(rt - line, t, rt + line, b),
            Hit::Top => rect(l, t - line, rt, t + line),
            Hit::Bottom => rect(l, b - line, rt, b + line),
        }
    }

    pub(super) fn master_selection(&self) -> Vec<PageRect> {
        let Some(m) = &self.master else {
            return Vec::new();
        };
        let [left, _, right, _] = m.system().map(|d| d as f32 / 16.0);
        let staves = m.selected.iter().filter_map(|&s| m.staff(s));
        staves
            .map(|(top, bottom)| PageRect {
                page: 0,
                left,
                top: top as f32 / 16.0,
                right,
                bottom: bottom as f32 / 16.0,
            })
            .collect()
    }
}
