//! The commands of the Score menu that change settings of the whole score, Score Info and
//! Instrument MIDI Settings.

use super::systems::part_name;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::Ddist;
use crate::defs::{FONT_CS, FONT_MN, FONT_PG, FONT_PN, FONT_RM, FONT_TM};
use crate::draw::view::duration_problem;
use crate::edit::form::{Answers, Form};
use crate::edit::settings::{self, LeftEnd, MeasureNumbers, OnPages, PageNumbers};
use crate::edit::{fill, pitches, reformat, texts};
use crate::ngl::interpret::{ObjData, TextStyle};
use crate::time_stamps::object_times;

const POINTS_PER_INCH: f64 = 72.0;
/// Codes of relative text sizes, from 1
const SIZES: [&str; 8] = [
    "Tiny",
    "Very Small",
    "Small",
    "Medium",
    "Large",
    "Very Large",
    "Jumbo",
    "Staff Height",
];
const BOLD: i16 = 1;
const ITALIC: i16 = 2;

pub(super) fn alert(text: impl Into<String>) -> PasteProblem {
    PasteProblem::Alert(text.into())
}

/// The styles in the order of OG's menu, and their numbers.
pub(super) fn styles() -> Vec<(String, u8)> {
    let regular = texts::regular_styles().enumerate();
    let mut all: Vec<(String, u8)> = regular
        .map(|(i, style)| (format!("Style {}", i + 1), style))
        .collect();
    let others = [
        ("Part Name", FONT_PN),
        ("Measure Number", FONT_MN),
        ("Rehearsal Mark", FONT_RM),
        ("Tempo Mark", FONT_TM),
        ("Chord Symbol", FONT_CS),
        ("Page Number", FONT_PG),
    ];
    all.extend(others.map(|(name, style)| (name.into(), style)));
    all
}

impl Editor {
    pub(super) fn left_end_form(&self) -> Form {
        let score = self.score();
        let (first, others) = settings::left_ends(score);
        let inches = |points: f32| points as f64 / POINTS_PER_INCH;
        let names = [
            "Full instrument names",
            "Abbreviations",
            "No instrument names",
        ];
        let needs = format!(
            "Full names need {:.2} inches, and abbreviations {:.2} inches.",
            inches(settings::name_margin(score, 2)),
            inches(settings::name_margin(score, 1)),
        );
        let part = |form: Form, title: &str, end: LeftEnd| {
            let indent = (inches(end.indent as f32 / 16.0) * 100.0).round() / 100.0;
            form.radio(title, &names, 2 - end.names.clamp(0, 2) as usize)
                .decimal("Indent by", indent, f64::MIN, f64::MAX)
                .after("inches")
        };
        let form = part(
            Form::new("Left End of Systems"),
            "First system in score",
            first,
        );
        part(form, "Other systems", others).note(needs)
    }

    pub(super) fn set_left_end(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        /// The shortest systems that OG allows, in points
        const SHORTEST: f64 = 2.0 * POINTS_PER_INCH;
        let (first, others) = settings::left_ends(self.score());
        let mut end = |old: LeftEnd| {
            let names = 2 - asked.choice().min(2) as i8;
            let inches = asked.decimal();
            let before = old.indent as f64 / 16.0 / POINTS_PER_INCH;
            // Only if it was changed, since what is shown is rounded
            let points = match (inches - (before * 100.0).round() / 100.0).abs() > 0.001 {
                true => (inches * POINTS_PER_INCH + 0.5).floor(),
                false => old.indent as f64 / 16.0,
            };
            (names, points)
        };
        let new = [end(first), end(others)];
        if new.iter().any(|n| n.1 < 0.0) {
            return Err(alert("You can\u{2019}t have a negative indent."));
        }
        let width = reformat::width_between_margins(self.score()).unwrap_or(f64::MAX);
        let before = [first, others].map(|e| e.indent as f64 / 16.0);
        let names = ["First system", "Other systems"].into_iter();
        for ((name, n), old) in names.zip(new).zip(before) {
            if width - n.1 < SHORTEST && n.1 != old {
                return Err(alert(format!(
                    "That much indent would make the {name} less than 2 inches long."
                )));
            }
        }
        let [first, others] = new.map(|(names, points)| LeftEnd {
            names,
            indent: (points * 16.0) as Ddist,
        });
        self.change_selected(|score| {
            settings::set_left_ends(score, first, others)?;
            Ok(String::new())
        })
    }

    pub(super) fn measure_numbers_form(&self) -> Form {
        let now = settings::measure_numbers(self.score());
        let which = match now.every {
            0 => 0,
            1.. => 1,
            _ => 2,
        };
        Form::new("Measure Numbers")
            .radio(
                "",
                &["None", "Every so many measures", "Every system"],
                which,
            )
            .number("Every", now.every.max(1) as i32, 1, 100)
            .after("measures")
            .number("First measure number", now.first as i32, 0, 8000)
            .radio(
                "Start printing with number",
                &["1", "2"],
                !now.from_1 as usize,
            )
            .radio("", &["Above system", "Below system"], !now.above as usize)
            .number("By", now.y as i32, -127, 127)
            .after("half-spaces")
            .number("To right of barline", now.x as i32, -127, 127)
            .after("half-spaces")
            .check("If 1st measure of system, indent", now.indent_first)
            .number("By", now.x_first as i32, -127, 127)
            .after("half-spaces")
    }

    pub(super) fn set_measure_numbers(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let (which, every) = (asked.choice(), asked.number());
        if which == 1 && !(1..=100).contains(&every) {
            return Err(alert("Measure numbering interval must be from 1 to 100."));
        }
        let first = asked.number();
        if !(0..=8000).contains(&first) {
            return Err(alert("First measure number must be from 0 to 8000."));
        }
        let new = MeasureNumbers {
            every: [0, every.clamp(1, 100) as i8, -1][which.min(2)],
            first: first as i16,
            from_1: asked.choice() == 0,
            above: asked.choice() == 0,
            y: asked.number() as i8,
            x: asked.number() as i8,
            indent_first: asked.is_on(),
            x_first: asked.number() as i8,
        };
        self.change_selected(|score| {
            settings::set_measure_numbers(score, new)?;
            Ok(String::new())
        })
    }

    pub(super) fn page_numbers_form(&self) -> Form {
        let now = settings::page_numbers(self.score());
        let mut form = Form::new("Page Numbers/Headers/Footers")
            .radio(
                "Show on",
                &["No page", "Every page but the first", "Every page"],
                now.show as usize,
            )
            .number("First page number", now.first as i32, 0, 999)
            .radio(
                "Page number",
                &["At top of page", "At bottom of page"],
                !now.top as usize,
            )
            .radio(
                "",
                &["Left", "Center", "Right"],
                now.side.clamp(1, 3) as usize - 1,
            )
            .check("Alternate left/right", now.alternate)
            .note("Offsets from edges of page (in points)");
        for (label, m) in ["from top", "from left", "from bottom", "from right"]
            .iter()
            .zip(now.margins)
        {
            form = form.number(label, m as i32, 0, 1000);
        }
        form = form.check("Use the header and footer below instead", now.use_texts);
        for (what, texts) in [("Header", &now.header), ("Footer", &now.footer)] {
            for (side, text) in ["left", "center", "right"].iter().zip(texts) {
                form = form.text(&format!("{what} {side}"), text);
            }
        }
        form.note("Type \u{2018}%\u{2019} in any text box to show the current page number.")
    }

    pub(super) fn set_page_numbers(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        /// `MAX_HEADERFOOTER_STRLEN`
        const LONGEST: usize = 253;
        let show = [OnPages::None, OnPages::ButFirst, OnPages::All][asked.choice().min(2)];
        let first = asked.number().clamp(0, 999) as i16;
        let (top, mut side) = (asked.choice() == 0, asked.choice() as u8 + 1);
        let alternate = asked.is_on();
        if alternate && side == 2 {
            side = 1;
        }
        let margins = std::array::from_fn(|_| asked.number().clamp(0, 1000) as i16);
        let use_texts = asked.is_on();
        let mut three = || -> [String; 3] { std::array::from_fn(|_| asked.text().to_string()) };
        let new = PageNumbers {
            show,
            first,
            top,
            side,
            alternate,
            margins,
            use_texts,
            header: three(),
            footer: three(),
        };
        for (what, texts) in [("header", &new.header), ("footer", &new.footer)] {
            if texts.iter().map(|t| t.chars().count()).sum::<usize>() > LONGEST {
                return Err(alert(format!(
                    "The three {what} text boxes together must not contain more than {LONGEST} \
                     characters."
                )));
            }
        }
        self.change_selected(|score| {
            settings::set_page_numbers(score, &new)?;
            Ok(String::new())
        })
    }

    pub(super) fn text_styles_form(&self) -> Form {
        let names = styles().into_iter().map(|s| s.0).collect();
        Form::new("Define Text Styles")
            .menu("Style", names, self.style)
            .ok("Define\u{2026}")
    }

    /// The fonts to choose from: those in the score, and some that every score can have.
    fn fonts(&self) -> Vec<String> {
        let is_name = |n: &&String| !n.is_empty() && !n.contains(|c: char| c.is_control());
        let score = self.score();
        let mut all: Vec<String> = score.font_names.iter().filter(is_name).cloned().collect();
        all.extend(score.text_styles.iter().map(|s| s.font_name.clone()));
        all.extend(["Times", "Helvetica", "Courier"].map(String::from));
        all.retain(|n| is_name(&n));
        all.sort();
        all.dedup();
        all
    }

    pub(super) fn text_style_form(&self) -> Option<Form> {
        let (name, number) = styles().into_iter().nth(self.style)?;
        let now = self.score().text_styles.get(number as usize - 1)?;
        let fonts = self.fonts();
        let font = fonts.iter().position(|f| *f == now.font_name).unwrap_or(0);
        let (points, relative) = match now.rel_f_size {
            true => (12, now.font_size.max(1) as usize - 1),
            false => (now.font_size as i32, 3),
        };
        let sizes = SIZES.map(String::from).to_vec();
        Some(
            Form::new(format!("Define Text Style: {name}"))
                .menu("Font", fonts, font)
                .radio(
                    "Size",
                    &["Absolute", "Staff Relative"],
                    now.rel_f_size as usize,
                )
                .number("Absolute", points, 4, 127)
                .after("pts")
                .menu("Staff Relative", sizes, relative.min(SIZES.len() - 1))
                .check("Bold", now.font_style & BOLD != 0)
                .check("Italic", now.font_style & ITALIC != 0)
                .check("Treat Style as Lyric", now.lyric)
                .radio("Enclosure", &["None", "Box"], (now.enclosure == 1) as usize),
        )
    }

    pub(super) fn set_text_style(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some((_, number)) = styles().into_iter().nth(self.style) else {
            return Ok(Done::default());
        };
        let Some(old) = self.score().text_styles.get(number as usize - 1).cloned() else {
            return Ok(Done::default());
        };
        let font_name = self.fonts().get(asked.choice()).cloned();
        let relative = asked.choice() == 1;
        let (points, size) = (asked.number(), asked.choice() + 1);
        if !relative && !(4..=127).contains(&points) {
            return Err(alert("Text size must be between 4 and 127 points."));
        }
        let mut font_style = old.font_style & !(BOLD | ITALIC);
        font_style |= if asked.is_on() { BOLD } else { 0 };
        font_style |= if asked.is_on() { ITALIC } else { 0 };
        let new = TextStyle {
            font_name: font_name.unwrap_or(old.font_name),
            rel_f_size: relative,
            font_size: if relative { size as u8 } else { points as u8 },
            font_style,
            lyric: asked.is_on(),
            enclosure: asked.choice() as u8,
        };
        self.change_selected(|score| {
            settings::set_text_style(score, number, &new)?;
            Ok(String::new())
        })
    }

    /// The part of the staff with the first thing selected or the insertion point.
    pub(super) fn chosen_part(&self) -> usize {
        crate::edit::clipboard::part_of(self.score(), self.first_staff())
    }

    /// `PartMIDIDialog`
    pub(super) fn part_midi_form(&self) -> Option<Form> {
        let part = self.score().part_infos.get(self.chosen_part())?;
        Some(
            Form::new("Instrument MIDI Settings")
                .note(format!("Part name: {}", part_name(&part.name)))
                .note(format!("Abbreviation: {}", part_name(&part.short_name)))
                .number("Channel", part.channel as i32, 1, 16)
                .number("Patch", part.patch_num as i32, 1, 128)
                .number("Balance Velocity", part.part_velocity as i32, -127, 127)
                .check("Set for all parts", false),
        )
    }

    pub(super) fn set_part_midi(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let (channel, patch, velocity) = (asked.number(), asked.number(), asked.number());
        let all = asked.is_on();
        for (what, n, from, to) in [
            ("Channel number", channel, 1, 16),
            ("Patch number", patch, 1, 128),
            ("Velocity balance", velocity, -127, 127),
        ] {
            if !(from..=to).contains(&n) {
                return Err(alert(format!("{what} must be between {from} and {to}.")));
            }
        }
        let chosen = self.chosen_part();
        self.change_selected(|score| {
            let parts = [&mut score.part_infos, &mut score.master_part_infos];
            for part in parts.into_iter().flat_map(|p| {
                let parts = p.iter_mut().enumerate().skip(1);
                parts.filter(move |(i, _)| all || *i == chosen)
            }) {
                part.1.channel = channel as u8;
                part.1.patch_num = patch as u8;
                part.1.part_velocity = velocity as i8;
            }
            Ok(String::new())
        })
    }

    /// `ScoreInfo`
    pub(super) fn score_info(&self) -> Form {
        let score = self.score();
        let count = |n: usize, what: &str| match n {
            1 => format!("1 {what}"),
            _ => format!("{n} {what}s"),
        };
        let (mut systems, mut objects, mut symbols) = (0, 0, 0);
        for o in score.walk() {
            objects += 1;
            let key = &o.header.first_sub_obj;
            symbols += match &o.data {
                ObjData::System(_) => {
                    systems += 1;
                    0
                }
                ObjData::Page(_) | ObjData::Staff(_) | ObjData::Connect(_) | ObjData::Tail(_) => 0,
                ObjData::Sync(_) => score.notes.get(key).map_or(0, Vec::len),
                ObjData::GrSync(_) => score.grnotes.get(key).map_or(0, Vec::len),
                ObjData::Clef(_) => score.clefs.get(key).map_or(0, Vec::len),
                ObjData::TimeSig(_) => score.timesigs.get(key).map_or(0, Vec::len),
                ObjData::Dynamic(_) => score.dynamics.get(key).map_or(0, Vec::len),
                ObjData::Slur(_) => score.slurs.get(key).map_or(0, Vec::len),
                ObjData::KeySig(_) => {
                    let all = score.keysigs.get(key).into_iter().flatten();
                    all.filter(|k| k.ks_info.n_ks_items != 0).count()
                }
                _ => 1,
            };
        }
        let staves = crate::draw::helpers::count_staves(score);
        let measures = fill::measures(score);
        let ticks: i64 = measures
            .iter()
            .map(|m| object_times(score, m.0).1 as i64)
            .sum();
        let quarters = (ticks / 480) as usize;
        let bad: Vec<i16> = measures
            .iter()
            .filter(|m| duration_problem(score, m.0).is_some())
            .map(|m| m.1)
            .collect();
        let empty = fill::empty_places(score);
        let outside = pitches::out_of_range(score);
        let measure_of = |n: &crate::edit::NoteRef| {
            let m = crate::time_stamps::measure_of(score, n.sync)?;
            measures.iter().find(|x| x.0 == m).map(|x| x.1)
        };
        let lines = [
            format!(
                "{}, {}, {}.",
                count(self.page_count(), "page"),
                count(systems, "system"),
                count(measures.len(), "measure")
            ),
            format!(
                "A system contains {}.",
                count(staves, "staff").replace("staffs", "staves")
            ),
            format!("{symbols} total symbols ({}).", count(objects, "object")),
            format!("Duration: approx. {}.", count(quarters, "quarter")),
            match bad.first() {
                Some(first) => format!(
                    "Duration problems in {} (first={first}).",
                    count(bad.len(), "measure")
                ),
                None => "No measures have duration problems.".into(),
            },
            match empty.first() {
                Some((_, number)) => format!(
                    "{} (first in measure {number}).",
                    count(empty.len(), "empty staff-measure")
                ),
                None => "No empty staff-measures found.".into(),
            },
            match outside.first() {
                Some(n) => format!(
                    "{} (first in measure {}).",
                    count(outside.len(), "out-of-range note"),
                    measure_of(n).unwrap_or(0)
                ),
                None => "No out-of-range notes found.".into(),
            },
        ];
        let form = Form::new("Score Information");
        let form = lines.into_iter().fold(form, |form, line| form.note(line));
        form.text("Comment", &settings::comment(score))
    }

    pub(super) fn set_comment(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let new = asked.text().to_string();
        if new == settings::comment(self.score()) {
            return Ok(Done::default());
        }
        self.change_selected(|score| {
            settings::set_comment(score, &new)?;
            Ok(String::new())
        })
    }
}
