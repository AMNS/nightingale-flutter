//! Every command and every tool, in every state that a score can be in, with all sorts of answers.
//! This says little about what each should do, which other tests do, but nothing may crash, what
//! can be undone must be as it was, and a file must have what was drawn.
//!
//! It is a program of its own, since some of the commands change the preferences.

use nightingale_core::draw::score_renderer::render_score;
use nightingale_core::edit::editor::{Editor, MouseDrag, PasteProblem, PlayWhat};
use nightingale_core::edit::form::{Form, Kind};
use nightingale_core::edit::place::PagePoint;
use nightingale_core::edit::select::{self, Selected};
use nightingale_core::prefs::{self, Preferences};
use nightingale_core::render::CommandRenderer;
use nightingale_core::ui::menus::load_menus;
use nightingale_core::ui::tools::{Tool, TOOLS};

/// Searches a folder.
const SEARCH_FILES: i32 = 226;
/// Graph mode
const NOT_UNDONE: [i32; 1] = [715];
/// Those of `SCORES` that get all answers
const THOROUGH: [&str; 2] = ["all_kinds", "wedding_04_short_cue"];
const MODES: [i32; 3] = [0, 501, 502];
/// Few pages each, and between them most of what a score can have
const SCORES: [&str; 6] = [
    "all_kinds",
    "og_05_tuplets",
    "og_10_dynamics",
    "beamed_grace_notes",
    "tc_schildt",
    "wedding_04_short_cue",
];

fn read(name: &str) -> Vec<u8> {
    if name == "all_kinds" {
        let xml = include_bytes!("musicxml_examples/all_kinds.musicxml");
        return Editor::open_musicxml(xml).unwrap().0.to_bytes().unwrap();
    }
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    std::fs::read(format!("{dir}{name}.ngl")).unwrap()
}

/// All the menus' commands, and those that follow others
fn codes() -> Vec<i32> {
    let mut found = vec![10001, 10002, 10003, 10319, 10323, 10506, 10810];
    for menu in load_menus().unwrap() {
        for (i, item) in menu.items.iter().enumerate() {
            if (2..=13).contains(&menu.id) && !item.is_separator() {
                found.push(menu.id as i32 * 100 + i as i32 + 1);
            }
        }
    }
    found.retain(|c| ![SEARCH_FILES, MODES[1], MODES[2]].contains(c));
    found
}

fn drawing(e: &Editor) -> String {
    let mut all = CommandRenderer::new();
    render_score(e.score(), &mut all);
    format!("{:?}", all.commands())
}

/// What to answer: as it is, then with each field one way and the other
fn answers(form: &Form, thorough: bool) -> Vec<Vec<String>> {
    let asked = form.fields.iter().filter(|f| f.kind != Kind::Note);
    let asked: Vec<_> = asked.collect();
    let usual: Vec<String> = asked.iter().map(|f| f.value.clone()).collect();
    let mut all = vec![usual.clone()];
    if !thorough {
        return all;
    }
    for (i, field) in asked.iter().enumerate() {
        let others: Vec<String> = match &field.kind {
            Kind::Number { min, max } => {
                let now: i32 = field.value.parse().unwrap_or(0);
                [*min, *max, (now + 1).min(*max), (now - 1).max(*min)]
                    .map(|n| n.to_string())
                    .into()
            }
            Kind::Decimal { min, max } => [*min, *max].map(|n| n.to_string()).into(),
            Kind::Check => vec![if field.value == "1" { "0" } else { "1" }.into()],
            Kind::Radio(all) | Kind::Menu(all) => {
                (0..all.len().min(12)).map(|n| n.to_string()).collect()
            }
            Kind::Text | Kind::Lines => ["", "7", "C#m", "one two- three\nfour", "Ж", "x32010"]
                .map(String::from)
                .into(),
            Kind::Grid => ["", "\tA\n1\t++", "\tA\tA\n1\t+\t-", "\t\n\n\tЖ"]
                .map(String::from)
                .into(),
            Kind::Note => Vec::new(),
        };
        for other in others.into_iter().filter(|o| *o != field.value) {
            let mut new = usual.clone();
            new[i] = other;
            all.push(new);
        }
    }
    // And all of them the other way
    let flipped = asked.iter().map(|f| match f.kind {
        Kind::Check => if f.value == "1" { "0" } else { "1" }.to_string(),
        _ => f.value.clone(),
    });
    all.push(flipped.collect());
    all
}

/// What the app asks after each thing that is done
fn look(e: &Editor) {
    e.commands();
    e.checked();
    e.names();
    e.message();
    e.selection();
    e.caret();
    e.handles();
    e.picture().draw(&mut CommandRenderer::new());
    let _ = (e.can_beam(), e.would_unbeam(), e.can_paste(), e.can_move());
    let _ = (e.octave_sign_above(), e.reformat_range(), e.spacing());
    let _ = (e.step_message(), e.take_limit(), e.page_columns());
}

struct Sweep {
    problems: Vec<String>,
    e: Editor,
    name: String,
    before: String,
}

impl Sweep {
    fn new(name: &str) -> Self {
        let e = Editor::open(&read(name)).unwrap();
        let before = drawing(&e);
        Self {
            problems: Vec::new(),
            e,
            name: name.into(),
            before,
        }
    }

    /// Take back what was done. The state stays as it is.
    fn restore(&mut self, what: &str) {
        prefs::set(Preferences::default()).unwrap();
        while self.e.undo().is_some() {}
        if self.e.mode() == 0 && drawing(&self.e) != self.before {
            self.problem(format!("{what} isn't undone"));
        }
    }

    /// Start again after what can't be undone, since it only says how to show the score.
    fn forget(&mut self, code: i32, mode: i32) {
        if NOT_UNDONE.contains(&code) {
            let problems = std::mem::take(&mut self.problems);
            *self = Self::new(&self.name);
            self.problems = problems;
            self.mode(MODES[mode as usize]);
        }
    }

    fn check_file(&mut self, what: &str) {
        let bytes = self.e.to_bytes().unwrap();
        let again = Editor::open(&bytes).unwrap();
        if drawing(&again) != drawing(&self.e) {
            self.problem(format!("{what} isn't in the file"));
        }
    }

    /// Note it, and start again.
    fn problem(&mut self, what: String) {
        let mut problems = std::mem::take(&mut self.problems);
        problems.push(format!("{}: {what}", self.name));
        *self = Self::new(&self.name);
        self.problems = problems;
    }

    fn mode(&mut self, mode: i32) {
        if mode != 0 {
            self.e.command(mode, false).unwrap();
        }
    }

    /// Do it, and what it asks for next.
    fn run(&mut self, code: i32, answers: Option<&[String]>) {
        let mut result = match answers {
            Some(answers) => self.e.submit(code, answers),
            None => self.e.command(code, false),
        };
        if let Err(PasteProblem::Ask(question)) = &result {
            assert!(!question.is_empty(), "{code}");
            result = self.e.command(code, true);
        }
        if let Err(PasteProblem::Alert(why)) = result {
            assert!(!why.is_empty(), "{code}");
        }
        let mut next = self.e.take_next();
        for _ in 0..3 {
            let Some(code) = next else { break };
            let form = self.e.form(code);
            let _ = match form {
                Some(form) => {
                    let answers = form.fields.iter().filter(|f| f.kind != Kind::Note);
                    let answers: Vec<_> = answers.map(|f| f.value.clone()).collect();
                    self.e.submit(code, &answers)
                }
                None => self.e.command(code, false),
            };
            next = self.e.take_next();
        }
        if self.e.is_flowing() {
            self.e.stop_flow().unwrap();
        }
        self.e.cancel_take();
        // The clipboard or the search pattern
        self.e.show_score();
    }

    /// Back to the mode, if a command left it
    fn stay(&mut self, mode: i32) {
        let now = self.e.mode();
        if now != 0 && now != mode {
            self.e.command(MODES[now as usize], true).unwrap();
        }
        if mode != 0 && self.e.mode() == 0 {
            self.e.command(MODES[mode as usize], false).unwrap();
        }
    }
}

/// Things to select, from nothing to everything
fn selections(e: &Editor) -> Vec<Vec<Selected>> {
    let all = select::items(e.score(), None);
    let mut found = vec![Vec::new(), all.iter().map(|i| i.what).collect()];
    let is_note = |i: &&select::Item| matches!(i.what, Selected::Note(_));
    let notes: Vec<_> = all.iter().filter(is_note).map(|i| i.what).collect();
    found.push(notes.iter().take(1).copied().collect());
    found.push(notes.iter().take(4).copied().collect());
    // One of each kind of thing
    let mut kinds = std::collections::HashSet::new();
    for i in &all {
        // By its name, such as "Mark(Dynamic(", and for a sign by what it is
        let mut kind = format!("{:?}", i.what);
        kind.retain(|c| !c.is_ascii_digit());
        if let Selected::Sign(s) = i.what {
            kind = format!(
                "{:?}",
                e.score()
                    .get(s.link)
                    .map(|o| std::mem::discriminant(&o.data))
            );
        }
        if kinds.insert(kind) && !matches!(i.what, Selected::Note(_)) {
            found.push(vec![i.what]);
        }
    }
    found
}

fn click(e: &mut Editor, tool: &Tool, down: PagePoint, up: PagePoint, keys: u8) {
    let mouse = MouseDrag {
        down,
        pitch_y: up.y,
        accident: keys % 6,
        up,
        extend: keys & 1 != 0,
        add: keys & 2 != 0,
    };
    let _ = e.click(tool, mouse);
}

fn arrow() -> &'static Tool {
    TOOLS.iter().find(|t| t.name == "Select").unwrap()
}

/// Select what is at these, with clicks.
fn select_all_of(e: &mut Editor, what: &[Selected]) {
    let items = select::items(e.score(), None);
    let chosen = items.iter().filter(|i| what.contains(&i.what));
    for (n, i) in chosen.enumerate() {
        let at = PagePoint {
            page: i.rect.page,
            x: (i.rect.left + i.rect.right) / 2.0,
            y: (i.rect.top + i.rect.bottom) / 2.0,
        };
        click(e, arrow(), at, at, if n == 0 { 0 } else { 2 });
    }
}

#[test]
fn everything() {
    let mut problems = commands();
    problems.extend(tools());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn commands() -> Vec<String> {
    let codes = codes();
    let mut problems = Vec::new();
    for name in &SCORES {
        for mode in 0..3 {
            let mut s = Sweep::new(name);
            let choices = match mode {
                0 => selections(&s.e),
                _ => vec![Vec::new()],
            };
            for chosen in choices {
                // All answers, where the score is small
                let thorough = THOROUGH.contains(name);
                s.mode(MODES[mode as usize]);
                if chosen.len() > 8 {
                    s.e.select_all();
                }
                for &code in &codes {
                    let select = |e: &mut Editor| {
                        if chosen.len() <= 8 && mode == 0 {
                            select_all_of(e, &chosen);
                        } else {
                            e.select_all();
                        }
                    };
                    let form = s.e.form(code);
                    let all = form.as_ref().map(|f| answers(f, thorough));
                    for a in all.iter().flatten() {
                        select(&mut s.e);
                        s.run(code, Some(a));
                        let what = format!("{code} {a:?}, mode {mode}");
                        if !thorough {
                            look(&s.e);
                        }
                        if mode == 0 && s.e.can_undo() && a == &all.as_ref().unwrap()[0] {
                            s.check_file(&what);
                        }
                        s.stay(mode);
                        s.forget(code, mode);
                        s.restore(&what);
                    }
                    select(&mut s.e);
                    s.run(code, None);
                    s.stay(mode);
                    s.forget(code, mode);
                    s.restore(&format!("{code}, mode {mode}"));
                }
                prefs::set(Preferences::default()).unwrap();
                problems.append(&mut s.problems);
                s = Sweep::new(name);
            }
        }
    }
    problems
}

/// Every tool at one of each kind of thing, beside it, and dragged from there to other places
fn tools() -> Vec<String> {
    let mut problems = Vec::new();
    for name in SCORES {
        let mut s = Sweep::new(name);
        let mut places = Vec::new();
        for chosen in selections(&s.e).into_iter().skip(2) {
            let items = select::items(s.e.score(), None);
            let first = items.iter().find(|i| Some(&i.what) == chosen.first());
            places.extend(first.map(|i| PagePoint {
                page: i.rect.page,
                x: (i.rect.left + i.rect.right) / 2.0,
                y: (i.rect.top + i.rect.bottom) / 2.0,
            }));
        }
        let page = places[0].page;
        places.push(PagePoint {
            page,
            x: 5.0,
            y: 5.0,
        });
        for tool in TOOLS {
            for (n, &at) in places.iter().enumerate() {
                for (m, (dx, dy)) in [
                    (0.0, 0.0),
                    (0.0, -9.0),
                    (60.0, 4.0),
                    (-70.0, 90.0),
                    (200.0, -30.0),
                ]
                .into_iter()
                .enumerate()
                {
                    let up = PagePoint {
                        x: at.x + dx,
                        y: at.y + dy,
                        ..at
                    };
                    let what = format!("{} {at:?} {up:?}", tool.name);
                    s.e.attached_with(tool.kind, at, up);
                    let keys = (n + m) as u8;
                    let mouse = MouseDrag {
                        down: at,
                        pitch_y: up.y,
                        accident: 0,
                        up,
                        extend: false,
                        add: false,
                    };
                    let _ = s.e.check_text(tool, mouse);
                    s.e.feedback_note(tool, mouse);
                    s.e.drag_rect(at, up);
                    click(&mut s.e, tool, at, up, keys);
                    look(&s.e);
                    if s.e.can_undo() {
                        s.check_file(&what);
                    }
                    s.restore(&what);
                }
            }
        }
        // By hand: what is there is grabbed, pulled about, and let go or dropped.
        for (n, &at) in places.iter().enumerate() {
            s.e.attachments_at(at);
            for (dx, dy, shift, option) in [
                (12.0, 3.0, false, false),
                (-30.0, -20.0, true, false),
                (2.0, 40.0, false, true),
            ] {
                click(&mut s.e, arrow(), at, at, 0);
                let handles = s.e.handles();
                let from = handles.get(n % handles.len().max(1)).copied().unwrap_or(at);
                if s.e.grab(from, option) {
                    let to = PagePoint {
                        x: from.x + dx,
                        y: from.y + dy,
                        ..from
                    };
                    s.e.pull(to, shift, option);
                    s.e.picture().draw(&mut CommandRenderer::new());
                    if n % 2 == 0 {
                        let _ = s.e.let_go();
                    } else {
                        s.e.drop_it();
                    }
                }
                let _ = s.e.nudge(dx as i32, dy as i32, 1.5);
                s.restore("dragging");
            }
        }
        for what in [
            PlayWhat::Entire,
            PlayWhat::FromSelection,
            PlayWhat::Selection,
        ] {
            s.e.perform(what);
        }
        problems.append(&mut s.problems);
    }
    problems
}
