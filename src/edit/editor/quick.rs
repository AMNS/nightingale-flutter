//! QuickChange (OG CFilesEditor/SetCommand.cp): change one property of everything selected of
//! one kind. OG has menus for the kind and the property in one dialog; here one dialog asks for
//! both, and the next for the value.

use super::commands::code;
use super::{Done, Editor, PasteProblem};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::draw::line_look::LineLook;
use crate::edit::clipboard::{part_of, voice_in_part};
use crate::edit::form::{Answers, Form};
use crate::edit::notes::{fix_dots, fix_sync_voice, part_and_voice};
use crate::edit::place::SignRef;
use crate::edit::select::Selected;
use crate::edit::{barlines, marks, note_at, slurs, spans, texts, MarkRef, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::noteheads::{set_character, HEADS};
use crate::obj_types::GraphicType;

/// Kinds of text
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Words {
    Text,
    Lyric,
    ChordSymbol,
    Tempo,
}

/// What can be changed
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quick {
    Voice,
    Staff,
    Velocity,
    Appearance,
    Size,
    StemLength,
    Accidental,
    SlurShape,
    SlurAppearance,
    Above(Words),
    Below(Words),
    Across(Words),
    Style(Words),
    Metronome,
    BarVisible,
    BarType,
    DynamicVisible,
    DynamicSize,
    DynamicSubito,
    ClefVisible,
    KeyVisible,
    TimeVisible,
    Bracket,
    Numerals,
    BeamThickness,
    LineThickness,
    LineAppearance,
    PatchVisible,
    PanVisible,
}

const VISIBLE: [&str; 2] = ["visible", "invisible"];
const SIZES: [&str; 2] = ["normal", "small"];

/// Note shapes in OG's order, and their codes
const SHAPES: [(&str, u8); 11] = [
    ("normal", 1),
    ("X - shape", 2),
    ("harmonic", 3),
    ("chord slash", 9),
    ("hollow square", 4),
    ("filled square", 5),
    ("hollow diamond", 6),
    ("filled diamond", 7),
    ("halfnote", 8),
    ("head invisible", 0),
    ("all invisible", 10),
];
/// Barlines in OG's order, and their codes
const BARS: [(&str, i8); 8] = [
    ("Single", 1),
    ("Double", 2),
    ("Final Double", 3),
    ("Repeat ||:", 5),
    ("Repeat :||", 6),
    ("Repeat :||:", 7),
    ("Dotted", barlines::BAR_DOTTED),
    ("Dashed", barlines::BAR_DASHED),
];

/// What is selected, by kind
#[derive(Default)]
struct Chosen {
    notes: Vec<NoteRef>,
    slurs: Vec<(Link, usize)>,
    texts: Vec<Link>,
    lyrics: Vec<Link>,
    chord_symbols: Vec<Link>,
    tempos: Vec<Link>,
    lines: Vec<Link>,
    patches: Vec<Link>,
    pans: Vec<Link>,
    dynamics: Vec<Link>,
    bars: Vec<SignRef>,
    clefs: Vec<SignRef>,
    keys: Vec<SignRef>,
    times: Vec<SignRef>,
    tuplets: Vec<Link>,
    beams: Vec<Link>,
}

impl Chosen {
    fn words(&self, kind: Words) -> &[Link] {
        match kind {
            Words::Text => &self.texts,
            Words::Lyric => &self.lyrics,
            Words::ChordSymbol => &self.chord_symbols,
            Words::Tempo => &self.tempos,
        }
    }
}

impl Editor {
    fn chosen(&self) -> Chosen {
        let score = self.score();
        let mut all = Chosen::default();
        for s in &self.selected {
            let data = score.get(s.link()).map(|o| &o.data);
            match (s, data) {
                (Selected::Note(n), Some(ObjData::Sync(_))) => all.notes.push(*n),
                (Selected::Sign(s), Some(ObjData::Measure(_))) => all.bars.push(*s),
                (Selected::Sign(s), Some(ObjData::Clef(_))) => all.clefs.push(*s),
                (Selected::Sign(s), Some(ObjData::KeySig(_))) => all.keys.push(*s),
                (Selected::Sign(s), Some(ObjData::TimeSig(_))) => all.times.push(*s),
                (Selected::Mark(MarkRef::Slur(l, i)), _) => all.slurs.push((*l, *i)),
                (Selected::Mark(MarkRef::Dynamic(l)), _) => all.dynamics.push(*l),
                (Selected::Mark(MarkRef::Span(l)), Some(ObjData::Tuplet(_))) => {
                    all.tuplets.push(*l)
                }
                (Selected::Mark(MarkRef::Span(l)), Some(ObjData::BeamSet(_))) => all.beams.push(*l),
                (Selected::Mark(MarkRef::Text(l)), Some(ObjData::Tempo(_))) => all.tempos.push(*l),
                (Selected::Mark(MarkRef::Text(l)), Some(ObjData::Graphic(g))) => {
                    let is = |kind: GraphicType| g.graphic_type == kind as i8;
                    if is(GraphicType::GrString) {
                        all.texts.push(*l);
                    } else if is(GraphicType::GrLyric) {
                        all.lyrics.push(*l);
                    } else if is(GraphicType::GrChordSym) {
                        all.chord_symbols.push(*l);
                    } else if is(GraphicType::GrDraw) {
                        all.lines.push(*l);
                    } else if is(GraphicType::GrMidiPatch) {
                        all.patches.push(*l);
                    } else if is(GraphicType::GrMidiPan) {
                        all.pans.push(*l);
                    }
                }
                _ => {}
            }
        }
        // Tuplets and beams aren't selected with their notes here, as they are in OG.
        if !all.notes.is_empty() {
            let syncs: std::collections::HashSet<(Link, i8)> = all
                .notes
                .iter()
                .filter_map(|n| Some((n.sync, note_at(score, *n).ok()?.voice)))
                .collect();
            for o in score.walk() {
                let has = |voice: i8| {
                    let mut inside = spans::members(score, o.index).into_iter();
                    inside.any(|s| syncs.contains(&(s, voice)))
                };
                match &o.data {
                    ObjData::Tuplet(t) if has(t.voice) && !all.tuplets.contains(&o.index) => {
                        all.tuplets.push(o.index)
                    }
                    ObjData::BeamSet(b)
                        if b.grace == 0 && has(b.voice) && !all.beams.contains(&o.index) =>
                    {
                        all.beams.push(o.index)
                    }
                    _ => {}
                }
            }
        }
        all
    }

    /// What OG's menus would offer for what is selected.
    fn quick_choices(&self) -> Vec<(String, Quick)> {
        let c = self.chosen();
        let mut all: Vec<(String, Quick)> = Vec::new();
        let mut offer = |there: bool, kind: &str, some: &[(&str, Quick)]| {
            if there {
                all.extend(some.iter().map(|(name, q)| (format!("{kind} {name}"), *q)));
            }
        };
        offer(
            !c.notes.is_empty(),
            "Note/Rest",
            &[
                ("voice", Quick::Voice),
                ("staff", Quick::Staff),
                ("velocity", Quick::Velocity),
                ("appearance", Quick::Appearance),
                ("size", Quick::Size),
                ("stem length", Quick::StemLength),
                ("accidental", Quick::Accidental),
            ],
        );
        offer(
            !c.slurs.is_empty(),
            "Slur/Tie",
            &[
                ("shape/position", Quick::SlurShape),
                ("appearance", Quick::SlurAppearance),
            ],
        );
        for (name, words) in [
            ("Text", Words::Text),
            ("Lyric", Words::Lyric),
            ("Chord Sym", Words::ChordSymbol),
            ("Tempo Mark", Words::Tempo),
        ] {
            let there = !c.words(words).is_empty();
            offer(
                there,
                name,
                &[
                    ("v-pos above", Quick::Above(words)),
                    ("v-pos below", Quick::Below(words)),
                    ("h-pos offset", Quick::Across(words)),
                ],
            );
            match words {
                Words::Text | Words::Lyric => {
                    offer(there, name, &[("style", Quick::Style(words))]);
                }
                Words::Tempo => offer(there, name, &[("M.M. visibility", Quick::Metronome)]),
                Words::ChordSymbol => {}
            }
        }
        offer(
            !c.bars.is_empty(),
            "Barline",
            &[("visibility", Quick::BarVisible), ("type", Quick::BarType)],
        );
        offer(
            !c.dynamics.is_empty(),
            "Dynamic",
            &[
                ("visibility", Quick::DynamicVisible),
                ("size", Quick::DynamicSize),
                ("subito", Quick::DynamicSubito),
            ],
        );
        let visible = "visibility";
        offer(
            !c.clefs.is_empty(),
            "Clef",
            &[(visible, Quick::ClefVisible)],
        );
        offer(
            !c.keys.is_empty(),
            "Key Signature",
            &[(visible, Quick::KeyVisible)],
        );
        offer(
            !c.times.is_empty(),
            "Time Signature",
            &[(visible, Quick::TimeVisible)],
        );
        offer(
            !c.tuplets.is_empty(),
            "Tuplet",
            &[("bracket", Quick::Bracket), ("numerals", Quick::Numerals)],
        );
        offer(
            !c.beams.is_empty(),
            "Beamset",
            &[("thickness", Quick::BeamThickness)],
        );
        offer(
            !c.lines.is_empty(),
            "Line",
            &[
                ("thickness", Quick::LineThickness),
                ("appearance", Quick::LineAppearance),
            ],
        );
        offer(
            !c.patches.is_empty(),
            "Patch Change",
            &[(visible, Quick::PatchVisible)],
        );
        offer(!c.pans.is_empty(), "Pan", &[(visible, Quick::PanVisible)]);
        all
    }

    pub(super) fn can_quick_change(&self) -> bool {
        !self.selected.is_empty()
    }

    pub(super) fn quick_form(&self) -> Option<Form> {
        let names: Vec<String> = self.quick_choices().into_iter().map(|c| c.0).collect();
        let last = names.iter().position(|n| *n == self.quick).unwrap_or(0);
        (!names.is_empty()).then(|| {
            Form::new("QuickChange")
                .menu("Change", names, last)
                .ok("Continue\u{2026}")
        })
    }

    pub(super) fn choose_quick(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        if let Some((name, _)) = self.quick_choices().into_iter().nth(asked.choice()) {
            self.quick = name;
            self.next = Some(code::QUICK_VALUE);
        }
        Ok(Done::default())
    }

    fn quick_now(&self) -> Option<Quick> {
        let mut all = self.quick_choices().into_iter();
        all.find(|c| c.0 == self.quick).map(|c| c.1)
    }

    pub(super) fn quick_value_form(&self) -> Option<Form> {
        let what = self.quick_now()?;
        let form = Form::new("QuickChange").note(format!("Change {}", self.quick));
        let c = self.chosen();
        let score = self.score();
        let number = |form: Form, to: i32, min: i32, max: i32| form.number("to", to, min, max);
        let first = c.notes.first().and_then(|n| note_at(score, *n).ok());
        Some(match what {
            Quick::Voice => {
                let now = first.and_then(|n| part_and_voice(score, n.voice));
                number(form, now.map_or(1, |v| v.1) as i32, 1, 31)
            }
            Quick::Staff => {
                let now = first.map_or(1, |n| {
                    let part = score.part_infos.get(part_of(score, n.header.staffn));
                    n.header.staffn - part.map_or(1, |p| p.first_staff) + 1
                });
                number(form, now as i32, 1, 64)
            }
            Quick::Velocity => number(form, first.map_or(75, |n| n.on_velocity) as i32, 0, 127),
            Quick::Appearance => {
                let names = SHAPES.iter().map(|s| s.0);
                let names = names.chain(HEADS.iter().map(|h| h.name));
                let names = names.map(str::to_string).collect();
                form.menu("to", names, 0)
                    .text("or to any character of SMuFL", "")
                    .note(
                        "By name or number, such as noteheadHeavyX or U+E0F8. This goes before the \
                         choice above, and the notes sound as they did.",
                    )
            }
            Quick::Size | Quick::DynamicSize => form.radio("to", &SIZES, 0),
            Quick::DynamicSubito => form.radio("to", &["none", "before", "after"], 0),
            Quick::StemLength => number(form, 14, 0, 127).after("qtr-spaces"),
            Quick::Accidental => form.radio("to", &["normal", "in ()", "hidden"], 0),
            Quick::SlurShape => form.note("to default"),
            Quick::SlurAppearance => form.radio("to", &["solid", "dashed"], 0),
            Quick::Above(_) | Quick::Below(_) => number(form, 12, -511, 511).after("qtr-spaces"),
            Quick::Across(_) => number(form, 0, -511, 511).after("qtr-spaces"),
            Quick::Style(_) => {
                let names = (1..=9).map(|n| format!("Style {n}")).collect();
                form.menu("to", names, 0)
            }
            Quick::Metronome
            | Quick::BarVisible
            | Quick::DynamicVisible
            | Quick::ClefVisible
            | Quick::KeyVisible
            | Quick::TimeVisible
            | Quick::PatchVisible
            | Quick::PanVisible
            | Quick::Bracket => form.radio("to", &VISIBLE, 0),
            Quick::BarType => form.menu("to", BARS.map(|b| b.0.to_string()).to_vec(), 0),
            Quick::Numerals => form.radio(
                "to",
                &["Both visible", "Left only visible", "Neither visible"],
                1,
            ),
            Quick::BeamThickness => form.radio("to", &["Normal", "Thin"], 0),
            Quick::LineThickness => number(form, 20, 1, 127).after("% of a space"),
            Quick::LineAppearance => {
                let line = c.lines.first().and_then(|l| score.get(*l)).map(|o| &o.data);
                let now = match line {
                    Some(ObjData::Graphic(g)) => LineLook::of(g) as usize,
                    _ => 0,
                };
                form.radio("to", &LineLook::ALL.map(|l| l.1), now)
            }
        })
    }

    /// `DoSet`
    pub(super) fn quick_change(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let Some(what) = self.quick_now() else {
            return Ok(Done::default());
        };
        let c = self.chosen();
        if what == Quick::Voice {
            return self.change_voice(&c.notes, asked.number());
        }
        if what == Quick::Staff {
            let mut score = self.score().clone();
            crate::edit::staves::move_to_staff(&mut score, &c.notes, asked.number())
                .map_err(PasteProblem::Alert)?;
            return self.change_selected(|old| {
                *old = score;
                Ok(String::new())
            });
        }
        if let (Quick::Velocity, n) = (what, asked.clone().number()) {
            if !(0..=127).contains(&n) {
                return Err(PasteProblem::Alert(
                    "Velocity must be between 0 and 127.".into(),
                ));
            }
        }
        let (mut ours, mut character) = (None, None);
        if what == Quick::Appearance {
            let mut asked = asked.clone();
            let choice = asked.choice();
            ours = choice.checked_sub(SHAPES.len()).and_then(|i| HEADS.get(i));
            character = crate::noteheads::asked(asked.text()).map_err(PasteProblem::Alert)?;
        }
        self.change_selected(|score| {
            apply(score, what, &c, &mut asked)?;
            if what == Quick::Appearance {
                for at in &c.notes {
                    let Ok(n) = note_at(score, *at) else { continue };
                    // One with a name has another character for other durations.
                    let named = ours.map(|h| h.glyph(n.header.sub_type));
                    let new = character.or(named).filter(|_| !n.rest);
                    set_character(score, *at, new);
                }
            }
            Ok(String::new())
        })
    }

    /// `SetSelVoice`. The notes of a chord go together.
    fn change_voice(&mut self, notes: &[NoteRef], number: i32) -> Result<Done, PasteProblem> {
        let alert = |text: &str| Err(PasteProblem::Alert(text.to_string()));
        if !(1..=31).contains(&number) {
            return alert("Voice number must be from 1 to 31.");
        }
        let mut score = self.score().clone();
        let mut moves: std::collections::BTreeMap<(Link, i8), i8> = Default::default();
        for at in notes {
            let Ok(n) = note_at(&score, *at).cloned() else {
                continue;
            };
            let part = part_of(&score, n.header.staffn);
            let to = voice_in_part(&mut score, part, number as i8);
            if to != n.voice {
                moves.insert((at.sync, n.voice), to);
            }
        }
        for (&(sync, from), &to) in &moves {
            let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
            let all = score.get_notes(key);
            let ours = || all.iter().filter(|n| n.voice == from);
            let tied = |n: &crate::obj_types::ANote| {
                n.tied_l || n.tied_r || n.slurred_l || n.slurred_r || n.beamed || n.in_tuplet
            };
            if ours().any(tied) {
                return alert(
                    "QuickChange can't change the voice of beamed, slurred, tied, or tupleted notes.",
                );
            }
            if all.iter().any(|n| n.voice == to) {
                return alert(
                    "QuickChange can't move notes into a voice that's already used in the same Sync.",
                );
            }
            // Those that come from other voices: `SSVCheck`
            let others = || {
                let goes_there = |n: &&crate::obj_types::ANote| {
                    n.voice != from && moves.get(&(sync, n.voice)) == Some(&to)
                };
                all.iter().filter(goes_there)
            };
            if others().any(|b| b.rest || ours().any(|a| a.rest)) {
                return alert("You can't have a chord containing a rest.");
            }
            let differ = |a: &crate::obj_types::ANote| {
                others().any(|b| (a.header.sub_type, a.ndots) != (b.header.sub_type, b.ndots))
            };
            if ours().any(differ) {
                return alert("You can't move notes of different durations into a chord.");
            }
        }
        if moves.is_empty() {
            return Ok(Done::default());
        }
        self.change_selected(|old| {
            for &(sync, _) in moves.keys() {
                let key = score.get(sync).map_or(NILINK, |o| o.header.first_sub_obj);
                for n in score.notes.get_mut(&key).into_iter().flatten() {
                    n.voice = moves.get(&(sync, n.voice)).copied().unwrap_or(n.voice);
                }
            }
            for (&(sync, from), &to) in &moves {
                for voice in [from, to] {
                    fix_sync_voice(&mut score, sync, voice);
                    fix_dots(&mut score, sync, voice);
                }
                if let Some(m) = crate::time_stamps::measure_of(&score, sync) {
                    crate::time_stamps::fix_time_stamps(&mut score, m);
                }
            }
            *old = score;
            Ok(String::new())
        })
    }
}

/// `qd2std` and `std2d`, for the first staff
fn quarter_spaces(score: &InterpretedScore, at: Link, n: i32) -> Ddist {
    let ctx = get_context_at(score, at, 1);
    let lines = (ctx.staff_lines as i32 - 1).max(1);
    (n * ctx.staff_height as i32 / (4 * lines)) as Ddist
}

fn apply(
    score: &mut InterpretedScore,
    what: Quick,
    c: &Chosen,
    asked: &mut Answers,
) -> Result<(), crate::edit::EditError> {
    let key =
        |score: &InterpretedScore, l: Link| score.get(l).map_or(NILINK, |o| o.header.first_sub_obj);
    macro_rules! signs {
        ($refs:expr, $map:ident, $change:expr) => {
            for s in $refs {
                let key = key(score, s.link);
                for sub in score.$map.get_mut(&key).into_iter().flatten() {
                    if (s.staves.0..=s.staves.1).contains(&sub.header.staffn) {
                        #[allow(clippy::redundant_closure_call)]
                        ($change)(sub);
                    }
                }
            }
        };
    }
    match what {
        Quick::Velocity | Quick::Appearance | Quick::Size | Quick::Accidental => {
            let value = match what {
                Quick::Velocity => asked.number().clamp(0, 127) as u8,
                Quick::Appearance => {
                    let choice = asked.choice();
                    let ours = || HEADS.get(choice - SHAPES.len()).map(|h| h.like as u8);
                    let own = SHAPES.get(choice).map(|s| s.1).or_else(ours).unwrap_or(1);
                    // A character that is given is instead of these.
                    if asked.text().trim().is_empty() {
                        own
                    } else {
                        1
                    }
                }
                _ => asked.choice() as u8,
            };
            for at in &c.notes {
                let key = key(score, at.sync);
                let note = score.notes.get_mut(&key).and_then(|n| n.get_mut(at.index));
                let Some(n) = note else { continue };
                match what {
                    Quick::Velocity if !n.rest => n.on_velocity = value,
                    // Rests can only be visible or not.
                    Quick::Appearance if !n.rest || matches!(value, 0 | 1 | 10) => {
                        n.head_shape = value;
                    }
                    Quick::Size => n.small = value != 0,
                    Quick::Accidental if n.accident != 0 => n.courtesy_acc = (value == 1) as u8,
                    _ => {}
                }
            }
            if matches!(what, Quick::Accidental) {
                for at in &c.notes {
                    crate::noteheads::hide_accidental(score, *at, value == 2);
                }
            }
            if matches!(what, Quick::Appearance) {
                crate::drums::settle(score, &c.notes);
            }
        }
        Quick::StemLength => {
            let length = asked.number();
            for at in &c.notes {
                let Ok(voice) = note_at(score, *at).map(|n| n.voice) else {
                    continue;
                };
                let key = key(score, at.sync);
                let Some(main) = marks::main_note(score, key, voice) else {
                    continue;
                };
                let by = match length {
                    // The shortest that isn't none
                    0 => 16,
                    n => quarter_spaces(score, at.sync, n),
                };
                let notes = score.get_notes(key);
                let yds = notes.iter().filter(|n| n.voice == voice).map(|n| n.yd);
                let (top, bottom) =
                    yds.fold((Ddist::MAX, Ddist::MIN), |(a, b), y| (a.min(y), b.max(y)));
                let Some(n) = score.notes.get_mut(&key).and_then(|n| n.get_mut(main)) else {
                    continue;
                };
                if !n.rest && n.ystem != n.yd {
                    // Beyond the note at the other end of a chord
                    n.ystem = if n.ystem > n.yd {
                        bottom + by
                    } else {
                        top - by
                    };
                }
            }
        }
        Quick::SlurShape => {
            for &(slur, _) in &c.slurs {
                slurs::shape_slur(score, slur);
            }
        }
        Quick::SlurAppearance => {
            let dashed = asked.choice() == 1;
            for &(slur, index) in &c.slurs {
                let key = key(score, slur);
                if let Some(s) = score.slurs.get_mut(&key).and_then(|s| s.get_mut(index)) {
                    s.dashed = dashed;
                }
            }
        }
        Quick::Above(words) | Quick::Below(words) => {
            let n = asked.number();
            for &link in c.words(words) {
                let by = quarter_spaces(score, link, n);
                let yd = match what {
                    Quick::Above(_) => -by,
                    _ => by + get_context_at(score, link, 1).staff_height,
                };
                if let Some(o) = score.get_mut(link) {
                    o.header.yd = yd;
                }
            }
        }
        Quick::Across(words) => {
            let n = asked.number();
            for &link in c.words(words) {
                let xd = quarter_spaces(score, link, n);
                if let Some(o) = score.get_mut(link) {
                    o.header.xd = xd;
                }
            }
        }
        Quick::Style(words) => {
            let style = texts::regular_styles().nth(asked.choice()).unwrap_or(4);
            let look = score.text_styles.get(style as usize - 1).cloned();
            let Some(look) = look else { return Ok(()) };
            for &link in c.words(words) {
                texts::set_style(score, link, style, &look);
            }
        }
        Quick::Metronome => {
            let hide = asked.choice() == 1;
            for &link in &c.tempos {
                if let Some(ObjData::Tempo(t)) = score.get_mut(link).map(|o| &mut o.data) {
                    t.hide_mm = hide;
                }
            }
        }
        Quick::BarVisible => {
            let visible = asked.choice() == 0;
            signs!(&c.bars, measures, |m: &mut crate::obj_types::AMeasure| m
                .header
                .visible =
                visible);
        }
        Quick::BarType => {
            let kind = BARS[asked.choice().min(BARS.len() - 1)].1;
            signs!(&c.bars, measures, |m| barlines::set_kind(m, kind));
        }
        Quick::ClefVisible => {
            let visible = asked.choice() == 0;
            signs!(&c.clefs, clefs, |s: &mut crate::obj_types::AClef| s
                .header
                .visible =
                visible);
        }
        Quick::KeyVisible => {
            let visible = asked.choice() == 0;
            signs!(&c.keys, keysigs, |s: &mut crate::obj_types::AKeySig| s
                .header
                .visible =
                visible);
        }
        Quick::TimeVisible => {
            let visible = asked.choice() == 0;
            signs!(&c.times, timesigs, |s: &mut crate::obj_types::ATimeSig| s
                .header
                .visible =
                visible);
        }
        Quick::PatchVisible | Quick::PanVisible => {
            let visible = asked.choice() == 0;
            let which = match what {
                Quick::PatchVisible => &c.patches,
                _ => &c.pans,
            };
            for &link in which {
                if let Some(o) = score.get_mut(link) {
                    o.header.visible = visible;
                }
            }
        }
        Quick::DynamicVisible | Quick::DynamicSize | Quick::DynamicSubito => {
            let value = asked.choice();
            for &link in &c.dynamics {
                let key = key(score, link);
                for d in score.dynamics.get_mut(&key).into_iter().flatten() {
                    match what {
                        Quick::DynamicVisible => d.header.visible = value == 0,
                        Quick::DynamicSubito => {
                            d.d_mod_code = value as u8;
                            d.header.sub_type = 0;
                        }
                        _ => d.small = value as u8,
                    }
                }
            }
        }
        Quick::Bracket | Quick::Numerals => {
            let value = asked.choice();
            for &link in &c.tuplets {
                if let Some(ObjData::Tuplet(t)) = score.get_mut(link).map(|o| &mut o.data) {
                    match what {
                        Quick::Bracket => t.brack_vis = (value == 0) as u8,
                        _ => {
                            t.num_vis = (value < 2) as u8;
                            t.denom_vis = (value == 0) as u8;
                        }
                    }
                }
            }
        }
        Quick::LineAppearance => {
            let look = LineLook::ALL[asked.choice().min(3)].0;
            for &link in &c.lines {
                if let Some(ObjData::Graphic(g)) = score.get_mut(link).map(|o| &mut o.data) {
                    look.set(g);
                }
            }
        }
        Quick::BeamThickness => {
            let thin = asked.choice() as u8;
            for &link in &c.beams {
                if let Some(ObjData::BeamSet(b)) = score.get_mut(link).map(|o| &mut o.data) {
                    b.thin = thin;
                }
            }
        }
        Quick::LineThickness => {
            let thickness = asked.number().clamp(1, 127) as i16;
            for &link in &c.lines {
                if let Some(ObjData::Graphic(g)) = score.get_mut(link).map(|o| &mut o.data) {
                    g.gu_thickness = thickness;
                }
            }
        }
        Quick::Voice | Quick::Staff => {}
    }
    Ok(())
}
