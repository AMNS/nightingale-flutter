//! What the window says about the score: the message box (`DrawMessageBox`, OG
//! CFilesBoth/Windows.cp), the name of what can be undone (`GetUndoString`, Menu.cp), and Go To
//! (`GoTo`, Score.cp).

use super::commands::code;
use super::systems::part_name;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::{Link, NILINK};
use crate::edit::form::{Answers, Form};
use crate::edit::master::measure_number;
use crate::edit::place::{self, PageRect};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::GraphicType;
use crate::ui::menu_bar;
use std::sync::atomic::{AtomicUsize, Ordering};

const UNDO: i32 = 301;
/// OG has none: its Undo undoes itself. This is the place of a separator there.
const REDO: i32 = 302;
/// Longer names of parts are abbreviated in the message box.
const LONG_NAME: usize = 6;

/// What was gone to last: 0 for a page, 1 for a measure, 2 for a rehearsal mark
static GONE_TO: AtomicUsize = AtomicUsize::new(0);

/// The first and last page numbers, and those of measures
struct Range {
    pages: (i32, i32),
    measures: (i32, i32),
}

/// What a menu command is called in "Undo ...": OG's 'STR#' 160, or else its text in the menu.
fn command_name(command: i32) -> Option<String> {
    let own = match command {
        code::CLEAR_PAGES => "Clear Pages",
        code::REMOVE_GAPS => "Remove Gaps",
        code::PASTE_MERGE => "Merge",
        code::SET_DURATION => "Set Duration",
        code::MULTIBAR_RESTS => "Set Multibar Rest",
        code::QUICK_CHANGE | code::QUICK_VALUE => "QuickChange",
        code::OCTAVE_SIGN => "Remove Octave Sign",
        code::ADD_SYSTEM => "Add System",
        code::ADD_PAGE => "Add Page",
        code::TEXT_STYLE => "Define Text Styles",
        code::PATCH | code::CARRY_TIE => "Insert",
        809 | 10810 => "Record",
        811 => "Record Merge",
        super::drag::code::OPEN_SYMBOL => "Edit",
        _ => {
            let menus = menu_bar::bar().into_iter().chain(menu_bar::other_menus());
            let mut items = menus.flat_map(|m| m.items);
            let item = items.find(|i| i.code == command)?;
            return Some(
                item.text
                    .trim_end_matches(['.', '\u{2026}', ' '])
                    .to_string(),
            );
        }
    };
    Some(own.into())
}

impl Editor {
    /// Say what is about to be done, for the Undo command.
    pub(super) fn doing(&mut self, what: &str) {
        self.doing = what.into();
    }

    pub(super) fn doing_command(&mut self, command: i32) {
        self.doing = command_name(command).unwrap_or_default();
    }

    /// What Undo and Redo are called now
    pub(super) fn undo_names(&self) -> Vec<(i32, String)> {
        let name = |word: &str, can: bool, last: Option<&String>| match last {
            Some(what) if can && !what.is_empty() => format!("{word} {what}"),
            _ => word.to_string(),
        };
        vec![
            (UNDO, name("Undo", self.can_undo(), self.undo_names.last())),
            (REDO, name("Redo", self.can_redo(), self.redo_names.last())),
        ]
    }

    /// `Sel2MeasPage`: the numbers of the page and measure where the selection starts.
    fn page_and_measure(&self) -> Option<(i32, i32)> {
        let score = self.score();
        let at = match self.selected.is_empty() {
            false => self.start()?,
            true => score.get(self.caret?.before)?.header.left,
        };
        let page = place::page_of(score, at) as i32 + score.first_page_number as i32;
        Some((page, measure_number(score, at)))
    }

    /// What the message box says. The size at which the score is shown goes between the two.
    pub fn message(&self) -> [String; 2] {
        let score = self.score();
        let short = |part: usize| {
            let info = score.part_infos.get(part);
            info.map_or_else(String::new, |p| match part_name(&p.name) {
                name if name.chars().count() > LONG_NAME => part_name(&p.short_name),
                name => name,
            })
        };
        if let Some(flow) = self.flow_message() {
            return flow;
        }
        match self.mode() {
            1 => return ["Master Page".into(), "CMD-; TO EXIT".into()],
            2 => {
                let page = self.selection().first().map_or(0, |r| r.page) as i32;
                let page = page + score.first_page_number as i32;
                return [format!("Work on Format  page {page}"), String::new()];
            }
            3 => return ["Clipboard".into(), String::new()],
            _ => {}
        }
        let (page, measure) = self.page_and_measure().unwrap_or((0, 0));
        let (part, _) = self.part_to_mute();
        let voice = self.look.map_or(String::new(), |l| {
            format!("VOICE {} OF {}", l.number, short(l.part))
        });
        let here = format!("page {page} m.{measure} {}", short(part));
        [here.trim_end().to_string(), voice]
    }

    /// What is to be brought into view, once.
    pub fn take_shown(&mut self) -> Option<PageRect> {
        self.bring.take()
    }

    fn range(&self) -> Range {
        let score = self.score();
        let first = score.first_page_number as i32;
        let numbers = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)));
        let numbers: Vec<i32> = numbers.map(|o| measure_number(score, o.index)).collect();
        Range {
            pages: (first, first + self.page_count() as i32 - 1),
            measures: (
                numbers.iter().copied().min().unwrap_or(0),
                numbers.iter().copied().max().unwrap_or(0),
            ),
        }
    }

    /// `GoToDialog`
    pub(super) fn go_to_form(&self) -> Form {
        let range = self.range();
        let what = GONE_TO.load(Ordering::Relaxed);
        let (page, measure) = self.page_and_measure().unwrap_or((range.pages.0, 1));
        let now = match what {
            0 => page.to_string(),
            1 => measure.to_string(),
            _ => {
                let marks = marks(self.score());
                marks.into_iter().next().map_or(String::new(), |m| m.1)
            }
        };
        Form::new("Go To")
            .menu(
                "Go to",
                ["page", "measure", "rehearsal mark"]
                    .map(String::from)
                    .to_vec(),
                what,
            )
            .text("", &now)
            .note(format!(
                "Pages {} to {}, measures {} to {}",
                range.pages.0, range.pages.1, range.measures.0, range.measures.1
            ))
            .ok("Go To")
    }

    /// `GoTo`
    pub(super) fn go_to(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let what = asked.choice();
        let where_to = asked.text().trim().to_string();
        let number = where_to.parse::<i32>().ok();
        let range = self.range();
        let score = self.score();
        let alert = |text: String| Err(PasteProblem::Alert(text));
        let object = |link: Link| place::caret_rect(score, link, 1);
        let found = match what {
            0 => {
                let (first, last) = range.pages;
                let Some(page) = number.filter(|n| (first..=last).contains(n)) else {
                    return alert(format!(
                        "There's no such page. The score extends from page {first} to page {last}."
                    ));
                };
                // Its top
                Some(PageRect {
                    page: (page - first) as usize,
                    left: 0.0,
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                })
            }
            1 => {
                let is_it = |link: Link| Some(measure_number(score, link)) == number;
                let mut bars = score
                    .walk()
                    .filter(|o| matches!(o.data, ObjData::Measure(_)));
                let Some(bar) = bars.find(|o| is_it(o.index)) else {
                    let (first, last) = range.measures;
                    return alert(format!(
                        "There's no such measure. The score extends from measure {first} to \
                         measure {last}."
                    ));
                };
                object(bar.index)
            }
            _ => {
                let mark = marks(score).into_iter().find(|m| m.1 == where_to);
                let Some((at, _)) = mark else {
                    return alert("There's no such rehearsal mark in the score.".into());
                };
                object(at)
            }
        };
        GONE_TO.store(what, Ordering::Relaxed);
        self.bring = found;
        Ok(Done::default())
    }
}

/// The rehearsal marks: what each is attached to, and its text
fn marks(score: &InterpretedScore) -> Vec<(Link, String)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::Graphic(g)
            if g.graphic_type == GraphicType::GrRehearsal as i8 && g.first_obj != NILINK =>
        {
            let text = score.graphic_strings.get(&o.header.first_sub_obj)?;
            Some((g.first_obj, text.clone()))
        }
        _ => None,
    });
    all.collect()
}
