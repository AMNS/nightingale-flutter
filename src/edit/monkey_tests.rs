//! All sorts of things done to real scores in a random order: any tool anywhere, any menu
//! command, any answers. Whatever happens, the score must stay sound, be the same once it has
//! been saved, and be as it was when everything is undone.
//!
//! `MONKEYS=200 cargo test --release monkeys` tries many more orders than usual, and
//! `MONKEY=15_selfsame_twin:7` only one of them, saying what it does.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::{Editor, MouseDrag, PasteProblem};
use super::form::{Form, Kind};
use super::place::PagePoint;
use super::reformat_tests::{bad_structure, drawing};
use super::select::{self, Selected};
use super::sign_tests::contradictions;
use crate::ngl::interpret::InterpretedScore;
use crate::ui::tools::TOOLS;

/// Not these: settings for all scores, which other tests need as they are; other files; what
/// waits for a MIDI keyboard; and what shows another score in place of this one.
const NOT_THESE: [i32; 16] = [
    code::CLIPBOARD,
    code::SEARCH_PATTERN,
    code::GRAPH_MODE,
    code::SEARCH_FILES,
    code::FLOW_IN,
    code::EXTRACT,
    806,
    809,
    810,
    811,
    815,
    816,
    817,
    818,
    819,
    225,
];

/// xorshift
struct Random(u64);

impl Random {
    fn up_to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.up_to(n) == 0
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        all.get(self.up_to(all.len()))
    }

    /// Mostly what a form suggests
    fn answers(&mut self, form: &Form) -> Vec<String> {
        let asked = form.fields.iter();
        let asked = asked.filter(|f| !matches!(f.kind, Kind::Note));
        let mut answer = |f: &super::form::Field| {
            if !self.one_in(3) {
                return f.value.clone();
            }
            match &f.kind {
                Kind::Number { min, max } => {
                    let now: i32 = f.value.parse().unwrap_or(0);
                    let new = now.saturating_add(self.up_to(9) as i32 - 4);
                    new.clamp(*min, *max).to_string()
                }
                Kind::Decimal { min, max } => {
                    let now: f64 = f.value.parse().unwrap_or(0.0);
                    let new = now + (self.up_to(9) as f64 - 4.0) / 8.0;
                    new.clamp(*min, *max).to_string()
                }
                Kind::Check => self.up_to(2).to_string(),
                Kind::Radio(all) | Kind::Menu(all) => self.up_to(all.len()).to_string(),
                Kind::Combo { options, .. } => self.of(options).cloned().unwrap_or_default(),
                Kind::Text | Kind::Lines | Kind::Note | Kind::Copedent => f.value.clone(),
            }
        };
        asked.map(&mut answer).collect()
    }
}

struct Monkey {
    e: Editor,
    r: Random,
    done: Vec<String>,
}

impl Monkey {
    fn say(&mut self, what: String) {
        if std::env::var("MONKEY").is_ok() {
            eprintln!("{what}");
        }
        self.done.push(what);
    }

    /// Somewhere on the pages: mostly at something
    fn place(&mut self, items: &[select::Item]) -> PagePoint {
        let near = self.r.of(items).map(|i| i.rect);
        let (dx, dy) = match self.r.one_in(3) {
            true => (
                self.r.up_to(60) as f32 - 30.0,
                self.r.up_to(40) as f32 - 20.0,
            ),
            false => (0.0, 0.0),
        };
        near.map_or(
            PagePoint {
                page: 0,
                x: 300.0,
                y: 300.0,
            },
            |r| PagePoint {
                page: r.page,
                x: (r.left + r.right) / 2.0 + dx,
                y: (r.top + r.bottom) / 2.0 + dy,
            },
        )
    }

    fn mouse(&mut self) {
        let items = select::items(self.e.score(), None);
        let down = self.place(&items);
        let up = match self.r.up_to(3) {
            0 => PagePoint {
                page: down.page,
                ..self.place(&items)
            },
            1 => PagePoint {
                x: down.x + self.r.up_to(80) as f32,
                y: down.y + self.r.up_to(20) as f32 - 10.0,
                ..down
            },
            _ => down,
        };
        let arrow = self.r.one_in(2) || self.e.mode() != 0;
        let tool = match arrow {
            true => TOOLS.iter().find(|t| t.name == "Select").unwrap(),
            false => self.r.of(TOOLS).unwrap(),
        };
        let mouse = MouseDrag {
            down,
            pitch_y: up.y,
            accident: if self.r.one_in(4) {
                self.r.up_to(6) as u8
            } else {
                0
            },
            up,
            extend: self.r.one_in(4),
            add: self.r.one_in(6),
        };
        self.say(format!("{} {down:?} {up:?} {}", tool.name, mouse.accident));
        let _ = self.e.click(tool, mouse);
    }

    fn select(&mut self) {
        let items = select::items(self.e.score(), None);
        if items.is_empty() {
            return;
        }
        let from = self.r.up_to(items.len());
        let to = (from + 1 + self.r.up_to(30)).min(items.len());
        let some = self.r.one_in(2);
        let mut chosen: Vec<Selected> = Vec::new();
        for i in &items[from..to] {
            if !some || self.r.one_in(2) {
                chosen.push(i.what);
            }
        }
        self.say(format!("select {chosen:?}"));
        self.e.set_selected(chosen);
    }

    fn command(&mut self) {
        let mut all = self.e.commands();
        all.retain(|c| !NOT_THESE.contains(c));
        // Editing does more than playing and looking.
        let Some(&code) = self.r.of(&all) else { return };
        self.run(code, 0);
    }

    fn run(&mut self, code: i32, depth: usize) {
        let result = match self.e.form(code) {
            Some(form) => {
                // Get Info can put things where they make no sense, as in OG.
                let answers = match code {
                    code::GET_INFO => form.answers(),
                    _ => self.r.answers(&form),
                };
                self.say(format!("{code} {answers:?}"));
                self.e.submit(code, &answers)
            }
            None => {
                self.say(format!("{code}"));
                match self.e.command(code, false) {
                    Err(PasteProblem::Ask(_)) => {
                        self.say(format!("{code} anyway"));
                        self.e.command(code, true)
                    }
                    other => other,
                }
            }
        };
        if let Err(PasteProblem::Alert(why)) = result {
            self.say(format!("  {why}"));
        }
        if let Some(next) = self.e.take_next().filter(|_| depth < 3) {
            if !NOT_THESE.contains(&next) {
                self.run(next, depth + 1);
            }
        }
    }

    fn step(&mut self) {
        match self.r.up_to(12) {
            0..=3 => self.mouse(),
            4..=5 => self.select(),
            6 => {
                self.say("undo".into());
                self.e.undo();
            }
            7 if self.r.one_in(2) => {
                self.say("redo".into());
                self.e.redo();
            }
            _ => self.command(),
        }
    }
}

/// How much is wrong with a score. Some samples were not quite right to begin with.
fn wrong(score: &InterpretedScore) -> [Vec<String>; 3] {
    [faults(score), bad_structure(score), contradictions(score)]
}

/// What is wrong, as in `faults`, whichever voice it is in
fn without_voice(fault: &str) -> String {
    let words = fault.split(' ');
    words.filter(|w| !w.ends_with(':')).collect()
}

fn contents(score: &InterpretedScore) -> Vec<String> {
    score.walk().map(|o| format!("{o:?}")).collect()
}

fn let_loose(name: &str, e: Editor, seed: u64, steps: usize) -> Result<(), String> {
    let before = (wrong(e.score()), contents(e.score()));
    let mut monkey = Monkey {
        e,
        r: Random(0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0x2545_F491_4F6C_DD1D)),
        done: Vec::new(),
    };
    let told = |m: &Monkey, what: String| {
        let from = m.done.len().saturating_sub(12);
        Err(format!(
            "{name}:{seed}: {what}\n  {}",
            m.done[from..].join("\n  ")
        ))
    };
    for i in 0..steps {
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| monkey.step()));
        if crashed.is_err() {
            return told(&monkey, "crashed".into());
        }
        if monkey.e.mode() != 0 {
            continue;
        }
        if let Some(start) = monkey.e.start() {
            if !monkey.e.score().walk().any(|o| o.index == start) {
                return told(&monkey, "the insertion point is nowhere".into());
            }
        }
        let now = wrong(monkey.e.score());
        // Where a sample says two things at once, what is added there can only copy that.
        let checks = if before.0[2].is_empty() { 3 } else { 2 };
        for (old, new) in before.0.iter().zip(&now).take(checks) {
            // Tablature below a staff has copies of its notes in another voice, with what is wrong
            // with them in the sample.
            let is_old = |n: &&String| old.iter().any(|o| without_voice(o) == without_voice(n));
            let copies = new.iter().filter(|n| is_old(n) && !old.contains(n)).count();
            if new.len() > old.len() + copies {
                let fresh: Vec<_> = new.iter().filter(|n| !is_old(n)).collect();
                return told(&monkey, format!("wrong: {fresh:?}, before: {old:?}"));
            }
        }
        if i % 8 == 7 {
            let saved = monkey.e.to_bytes().map_err(|e| format!("{e:?}"));
            let again = saved.and_then(|b| Editor::open(&b).map_err(|e| format!("{e:?}")));
            match again {
                Ok(again) => {
                    let (old, new) = (drawing(monkey.e.score()), drawing(again.score()));
                    if let Some((a, b)) = old.iter().zip(&new).find(|(a, b)| a != b) {
                        return told(&monkey, format!("is drawn otherwise once saved: {a} {b}"));
                    }
                    if old.len() != new.len() {
                        return told(&monkey, "has more or less in it once saved".into());
                    }
                }
                Err(why) => return told(&monkey, format!("can't be saved: {why}")),
            }
        }
    }
    while monkey.e.undo().is_some() {}
    if monkey.e.mode() == 0 && contents(monkey.e.score()) != before.1 {
        return told(&monkey, "isn't as it was when all is undone".into());
    }
    Ok(())
}

#[test]
fn monkeys() {
    let only = std::env::var("MONKEY").ok();
    let only = only.as_deref().and_then(|o| o.split_once(':'));
    let seeds: u64 = std::env::var("MONKEYS").map_or(2, |n| n.parse().unwrap());
    let mut problems = Vec::new();
    let steps: usize = std::env::var("MONKEY_STEPS").map_or(40, |n| n.parse().unwrap());
    // Pedals that are held, and tablature that follows a staff, hardly come about by chance.
    let tabs = ["pedal_steel", "follows"].map(|name| {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tab_examples/");
        format!("{dir}{name}.ngl").into()
    });
    let all = crate::test_scores::some().into_iter().chain(tabs);
    for path in all {
        let name = path.file_stem().unwrap().to_string_lossy();
        let bytes = std::fs::read(&path).unwrap();
        for seed in 0..seeds {
            if only.is_some_and(|o| o != (&*name, &seed.to_string())) {
                continue;
            }
            let e = Editor::open(&bytes).unwrap();
            if let Err(problem) = let_loose(&name, e, seed, steps) {
                eprintln!("{problem}\n");
                problems.push(problem);
            }
        }
    }
    assert!(problems.is_empty(), "{} went wrong", problems.len());
}
