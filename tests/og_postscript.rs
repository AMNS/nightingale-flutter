//! Compare what is drawn with the PostScript that original Nightingale 5.3 saved of the
//! same scores, symbol by symbol. Both are in DDIST, 1/16 point.

use nightingale_core::context::get_context_at;
use nightingale_core::draw::draw_high_level::render_score;
use nightingale_core::draw::draw_utils::sonata_char_to_smufl;
use nightingale_core::edit::{EditOp, EditSession, NoteRef};
use nightingale_core::midi::export::export_to_midi;
use nightingale_core::ngl::interpret::{InterpretedScore, ObjData};
use nightingale_core::ngl::writer::NglWriter;
use nightingale_core::ngl::{interpret_heap, NglFile};
use nightingale_core::obj_types::ANote;
use nightingale_core::pitch_utils::{clef_middle_c_half_ln, qd2half_ln};
use nightingale_core::render::{types::BarLineType, CommandRenderer, MusicGlyph, RenderCommand};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A character of the music font, by its SMuFL code.
    Glyph(u32),
    Stem,
    Barline,
    StaffLine,
    LedgerLine,
    Beam,
    Slur,
}

/// Something drawn on a page, and the points that say where.
#[derive(Debug, Clone, PartialEq)]
struct Mark {
    page: usize,
    kind: Kind,
    at: Vec<f32>,
}

/// The numbers and the string at the end of `line`, before its operator.
fn numbers(text: &str) -> Vec<f32> {
    text.split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect()
}

/// Read a string in parentheses. Returns it and what follows it.
fn string(text: &str) -> Option<(Vec<u8>, &str)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut i = 1;
    loop {
        match *bytes.get(i)? {
            b')' => return Some((found, &text[i + 1..])),
            b'\\' if bytes.get(i + 1)?.is_ascii_digit() => {
                found.push(u8::from_str_radix(text.get(i + 1..i + 4)?, 8).ok()?);
                i += 4;
            }
            b'\\' => {
                found.push(*bytes.get(i + 1)?);
                i += 2;
            }
            b => {
                found.push(b);
                i += 1;
            }
        }
    }
}

/// About where a stem up is, from the left of its notehead. OG leaves it to the font.
const STEM_UP: f32 = 85.5;

fn og_glyph(ch: u8) -> Option<u32> {
    match ch {
        b'0'..=b'9' => Some(0xE080 + (ch - b'0') as u32),
        0xA3 => Some(0xE883),
        _ => sonata_char_to_smufl(ch),
    }
}

fn read_postscript(text: &str) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    let mut page = 0;
    let mut started = false;
    let mut music = false;
    let mut slur = Vec::new();
    for line in text.lines() {
        if line.starts_with("%%Page:") {
            page += started as usize;
            started = true;
        }
        if !started {
            continue;
        }
        let op = line.split_whitespace().last().unwrap_or("");
        match op {
            "NF" => music = false,
            "MF" => music = true,
            _ if line.ends_with("SQW") => music = true,
            _ => {}
        }
        let mut add = |kind, at: Vec<f32>| marks.push(Mark { page, kind, at });
        if line.starts_with('(') {
            let Some((chars, rest)) = string(line) else {
                continue;
            };
            let n = numbers(rest);
            if !music || n.len() < 2 {
                continue;
            }
            if let [ch] = chars[..] {
                if let Some(code) = og_glyph(ch) {
                    add(Kind::Glyph(code), vec![n[0], n[1]]);
                }
            }
            if matches!(op, "SD" | "SDI") && n.len() == 6 {
                add(Kind::Stem, vec![n[4], n[3].min(n[5]), n[3].max(n[5])]);
            }
            continue;
        }
        let n = numbers(line);
        match (op, n.len()) {
            // From the last notehead, whose width OG adds
            ("SU", 3) => {
                let head = marks.last().map(|m| m.at.clone()).unwrap_or_default();
                marks.push(Mark {
                    page,
                    kind: Kind::Stem,
                    at: vec![head[0] + STEM_UP, n[1], head[1] + n[2]],
                });
            }
            ("BL", 4) => add(Kind::Barline, vec![n[0], n[1].min(n[3]), n[1].max(n[3])]),
            ("SFL", 4) => add(Kind::StaffLine, vec![n[0].min(n[2]), n[1], n[0].max(n[2])]),
            ("LL", 4) => add(Kind::LedgerLine, vec![n[0].min(n[2]), n[1], n[0].max(n[2])]),
            ("BM", 5) => add(Kind::Beam, n),
            ("MC", 8) => slur = n,
            // x1 y1 x2 y2 x3 y3 with the start before them
            ("SL", 6) if slur.len() == 8 => add(Kind::Slur, slur.clone()),
            _ => {}
        }
    }
    marks
}

fn read(bytes: &[u8]) -> InterpretedScore {
    interpret_heap(&NglFile::read_from_bytes(bytes).unwrap()).unwrap()
}

fn open(name: &str) -> InterpretedScore {
    read(&std::fs::read(format!("tests/fixtures/{name}.ngl")).unwrap())
}

fn drawn(score: &InterpretedScore) -> Vec<Mark> {
    let mut renderer = CommandRenderer::new();
    render_score(score, &mut renderer);
    let mut marks = Vec::new();
    let mut page = 0;
    let mut started = false;
    let d = |v: &f32| v * 16.0;
    let half_space = half_space(score);
    for c in renderer.commands() {
        let mut add = |kind, at: &[f32]| {
            let at = at.iter().map(d).collect();
            marks.push(Mark { page, kind, at })
        };
        match c {
            RenderCommand::BeginPage(_) => {
                page += started as usize;
                started = true;
            }
            RenderCommand::MusicChar { x, y, glyph, .. } => {
                let code = match glyph {
                    MusicGlyph::Smufl(code) => Some(*code),
                    MusicGlyph::Sonata(ch) => sonata_char_to_smufl(*ch),
                };
                if let Some(code) = code {
                    add(Kind::Glyph(code), &[*x, *y]);
                }
            }
            RenderCommand::NoteStem {
                x, y_top, y_bottom, ..
            } => add(
                Kind::Stem,
                &[*x, y_top.min(*y_bottom), y_top.max(*y_bottom)],
            ),
            RenderCommand::BarLine {
                top,
                bottom,
                x,
                bar_type,
            } => {
                // Where the thin lines are
                let across = half_space / 16.0;
                let thin: &[f32] = match bar_type {
                    BarLineType::Double => &[0.0, across],
                    BarLineType::RepeatLeft => &[across],
                    BarLineType::RepeatBoth => &[],
                    _ => &[0.0],
                };
                for dx in thin {
                    add(Kind::Barline, &[x + dx, *top, *bottom])
                }
            }

            RenderCommand::StaffLine { y, x0, x1 } => add(Kind::StaffLine, &[*x0, *y, *x1]),
            RenderCommand::Staff {
                y,
                x0,
                x1,
                n_lines,
                line_spacing,
            } => {
                for i in 0..*n_lines {
                    add(Kind::StaffLine, &[*x0, y + i as f32 * line_spacing, *x1]);
                }
            }
            RenderCommand::LedgerLine {
                y,
                x_center,
                half_width,
            } => add(
                Kind::LedgerLine,
                &[x_center - half_width, *y, x_center + half_width],
            ),
            RenderCommand::Beam {
                x0,
                y0,
                x1,
                y1,
                thickness,
                ..
            } => add(Kind::Beam, &[*x0, *y0, *x1, *y1, *thickness]),
            RenderCommand::Slur { p0, c1, c2, p3, .. } => add(
                Kind::Slur,
                &[c1.x, c1.y, c2.x, c2.y, p3.x, p3.y, p0.x, p0.y],
            ),
            _ => {}
        }
    }
    marks
}

fn half_space(score: &InterpretedScore) -> f32 {
    let staff = score.walk().find_map(|o| match o.data {
        ObjData::Staff(_) => score.staffs[&o.header.first_sub_obj].first(),
        _ => None,
    });
    staff.map_or(0.0, |s| (s.staff_height / 8) as f32)
}

fn names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir("tests/fixtures/reference_ps")
        .unwrap()
        .map(|e| {
            e.unwrap()
                .path()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Which of OG's symbols are drawn by us at the same place, and how far others are.
#[test]
fn symbols_are_where_og_drew_them() {
    // Kinds, how many units off they may be, and the percentage that must be no further.
    // Stems up and the ends of beams depend on the width of the font's noteheads.
    let expected = [
        (Kind::StaffLine, 0.0, 100.0),
        (Kind::Barline, 0.0, 100.0),
        (Kind::LedgerLine, 2.0, 99.8),
        (Kind::Stem, 24.0, 100.0),
        (Kind::Beam, 4.0, 98.9),
        (Kind::Slur, 9.0, 99.0),
        (Kind::Glyph(0xE0A2), 0.0, 100.0),  // whole notes
        (Kind::Glyph(0xE0A3), 0.0, 100.0),  // half notes
        (Kind::Glyph(0xE0A4), 0.0, 100.0),  // black noteheads
        (Kind::Glyph(0xE1E7), 0.0, 99.2),   // dots; the rest are in metronome marks
        (Kind::Glyph(0xE260), 0.0, 99.3),   // flats
        (Kind::Glyph(0xE261), 0.0, 100.0),  // naturals
        (Kind::Glyph(0xE262), 0.0, 99.8),   // sharps
        (Kind::Glyph(0xE4E4), 0.0, 100.0),  // half rests
        (Kind::Glyph(0xE4E5), 0.0, 100.0),  // quarter rests
        (Kind::Glyph(0xE4E6), 0.0, 100.0),  // eighth rests
        (Kind::Glyph(0xE520), 0.0, 100.0),  // p
        (Kind::Glyph(0xE522), 0.0, 100.0),  // f
        (Kind::Glyph(0xE52A), 0.0, 100.0),  // ppp
        (Kind::Glyph(0xE52B), 0.0, 100.0),  // pp
        (Kind::Glyph(0xE52C), 0.0, 100.0),  // mp
        (Kind::Glyph(0xE52D), 0.0, 100.0),  // mf
        (Kind::Glyph(0xE52F), 0.0, 100.0),  // ff
        (Kind::Glyph(0xE883), 12.0, 100.0), // tuplet numbers
    ];
    let mut distances: BTreeMap<Kind, Vec<f32>> = BTreeMap::new();
    for name in names() {
        let path = format!("tests/fixtures/reference_ps/{name}.ps");
        let text = std::fs::read(path).unwrap();
        // This score was changed after its first page was saved as PostScript.
        let skip = |m: &Mark| name == "wedding_01_mothers" && m.page == 0;
        let mut og = read_postscript(&String::from_utf8_lossy(&text));
        let mut ours = drawn(&open(&name));
        og.retain(|m| !skip(m));
        ours.retain(|m| !skip(m));
        for mark in &og {
            let far = |m: &Mark| {
                let each = m.at.iter().zip(&mark.at).map(|(a, b)| (a - b).abs());
                each.fold(0.0f32, f32::max)
            };
            // The nearest of ours of the same kind, which can be used only once
            let same = |m: &Mark| m.page == mark.page && m.kind == mark.kind;
            let nearest = (0..ours.len())
                .filter(|&i| same(&ours[i]))
                .min_by(|&a, &b| far(&ours[a]).total_cmp(&far(&ours[b])));
            let distance = nearest.map_or(f32::MAX, |i| far(&ours[i]));
            distances.entry(mark.kind).or_default().push(distance);
            if let Some(i) = nearest.filter(|_| distance < 40.0) {
                ours.swap_remove(i);
            }
        }
    }
    let mut failed = Vec::new();
    for (kind, allowed, percent) in expected {
        let all = &distances[&kind];
        // Both are whole numbers, but ours come from points.
        let near = all.iter().filter(|&&d| d <= allowed + 0.6).count();
        let share = 100.0 * near as f32 / all.len() as f32;
        let line = format!("{kind:X?}: {near} of {} within {allowed}", all.len());
        println!("{line}");
        if share < percent {
            failed.push(line);
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// What we save is the same score: everything is drawn where it was, which the test above
/// compares with OG, and it sounds the same. Saving that again changes nothing.
#[test]
fn saving_keeps_every_symbol_in_its_place() {
    for name in names() {
        let score = open(&name);
        let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
        let saved = read(&bytes);
        let (before, after) = (drawn(&score), drawn(&saved));
        assert_eq!(before.len(), after.len(), "{name}");
        let moved = before.iter().zip(&after).find(|(a, b)| a != b);
        assert_eq!(moved, None, "{name}");
        assert!(
            export_to_midi(&score, None) == export_to_midi(&saved, None),
            "{name}"
        );
        let again = NglWriter::new().write_to_bytes(&saved).unwrap();
        // After the version comes the time it was saved.
        let same = bytes[..4] == again[..4] && bytes[8..] == again[8..];
        assert!(same, "{name} changes when saved twice");
    }
}

/// Notes that are moved to the next line or space and back are drawn as OG drew them:
/// stem, accidental, dots and all.
#[test]
fn notes_dragged_there_and_back_are_as_og_drew_them() {
    let (mut all, mut different) = (0, 0);
    for name in names() {
        let score = open(&name);
        let mut notes = Vec::new();
        for obj in score.walk() {
            let ObjData::Sync(_) = obj.data else { continue };
            for (index, n) in score.notes[&obj.header.first_sub_obj].iter().enumerate() {
                let alone = !(n.rest || n.beamed || n.in_chord || n.tied_l || n.tied_r);
                if alone && n.header.visible && n.header.sub_type > 0 {
                    let sync = obj.index;
                    notes.push((NoteRef { sync, index }, n.clone()));
                }
            }
        }
        let mut session = EditSession::new(score);
        for (note, old) in notes {
            let context = get_context_at(session.score(), note.sync, old.header.staffn);
            let half_ln = qd2half_ln(old.yqpit) + clef_middle_c_half_ln(context.clef_type as u8);
            for half_ln in [half_ln + 1, half_ln] {
                let accident = old.accident;
                let op = EditOp::SetNotePitch {
                    note,
                    half_ln,
                    accident,
                };
                session.apply(op).unwrap();
            }
            let key = session.score().get(note.sync).unwrap().header.first_sub_obj;
            let new = &session.score().notes[&key][note.index];
            let dots = |n: &ANote| (n.ndots > 0).then_some(n.y_move_dots);
            let look = |n: &ANote| {
                (
                    n.yd,
                    n.ystem,
                    n.accident,
                    n.note_num,
                    dots(n),
                    n.yqpit,
                    n.header.staffn,
                    n.voice,
                )
            };
            all += 1;
            if look(new) != look(&old) {
                different += 1;
            }
        }
    }
    // In a few places OG's file contradicts itself, mostly dots that are not where OG
    // would put them for that line or space.
    assert!(
        all > 6000 && different * 40 <= all,
        "{different} of {all} differ"
    );
}
