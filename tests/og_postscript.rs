//! Compare what is drawn with the PostScript that original Nightingale 5.3 saved of the
//! same scores, symbol by symbol. Both are in DDIST, 1/16 point.

use nightingale_core::context::get_context_at;
use nightingale_core::draw::draw_high_level::render_score;
use nightingale_core::draw::draw_utils::sonata_char_to_smufl;
use nightingale_core::edit::{EditOp, EditSession, NoteRef};
use nightingale_core::midi::export::export_to_midi;
use nightingale_core::music_font::fit;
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
    /// The size of the font, in points
    size: f32,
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
        // MCH_idigits, the small numerals of tuplets
        0xBC => Some(0xE880),
        0xC1 => Some(0xE881),
        0xAA => Some(0xE882),
        0xA3 => Some(0xE883),
        0xA2 => Some(0xE884),
        0xB0 => Some(0xE885),
        0xA4 => Some(0xE886),
        0xA6 => Some(0xE887),
        0xA5 => Some(0xE888),
        0xBB => Some(0xE889),
        _ => sonata_char_to_smufl(ch),
    }
}

fn read_postscript(text: &str) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    let mut page = 0;
    let mut started = false;
    let (mut music, mut size) = (false, 0.0);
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
        let before = line.split_whitespace().take_while(|t| *t != "MF").last();
        if line.contains(" MF") {
            size = before.and_then(|t| t.parse().ok()).unwrap_or(size);
        }
        let mut add = |kind, at: Vec<f32>| {
            marks.push(Mark {
                page,
                kind,
                at,
                size,
            })
        };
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
                    size,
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
    let mut font = 0.0;
    for c in renderer.commands() {
        let mut add = |kind, at: &[f32], size| {
            let at = at.iter().map(d).collect();
            marks.push(Mark {
                page,
                kind,
                at,
                size,
            })
        };
        match c {
            RenderCommand::SetMusicSize(points) => font = *points,
            RenderCommand::BeginPage(_) => {
                page += started as usize;
                started = true;
            }
            RenderCommand::MusicChar {
                x,
                y,
                glyph,
                size_percent,
            } => {
                let size = font * size_percent / 100.0;
                let code = match glyph {
                    MusicGlyph::Smufl(code) => Some(*code),
                    MusicGlyph::Sonata(ch) => sonata_char_to_smufl(*ch),
                };
                // OG has one dot for staccato and dotted notes.
                let code = code.map(|c| match c {
                    0xE4A2 | 0xE4A3 => 0xE1E7,
                    c => c,
                });
                if let Some(code) = code {
                    add(
                        Kind::Glyph(code),
                        &[
                            x - fit(code).right * size / 4.0,
                            y - fit(code).down * size / 4.0,
                        ],
                        size,
                    );
                }
            }
            RenderCommand::NoteStem {
                x, y_top, y_bottom, ..
            } => add(
                Kind::Stem,
                &[*x, y_top.min(*y_bottom), y_top.max(*y_bottom)],
                0.0,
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
                    add(Kind::Barline, &[x + dx, *top, *bottom], 0.0)
                }
            }

            RenderCommand::StaffLine { y, x0, x1 } => add(Kind::StaffLine, &[*x0, *y, *x1], 0.0),
            RenderCommand::Staff {
                y,
                x0,
                x1,
                n_lines,
                line_spacing,
            } => {
                for i in 0..*n_lines {
                    add(
                        Kind::StaffLine,
                        &[*x0, y + i as f32 * line_spacing, *x1],
                        0.0,
                    );
                }
            }
            RenderCommand::LedgerLine {
                y,
                x_center,
                half_width,
            } => add(
                Kind::LedgerLine,
                &[x_center - half_width, *y, x_center + half_width],
                0.0,
            ),
            RenderCommand::Beam {
                x0,
                y0,
                x1,
                y1,
                thickness,
                ..
            } => add(Kind::Beam, &[*x0, *y0, *x1, *y1, *thickness], 0.0),
            RenderCommand::Slur { p0, c1, c2, p3, .. } => add(
                Kind::Slur,
                &[c1.x, c1.y, c2.x, c2.y, p3.x, p3.y, p0.x, p0.y],
                0.0,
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
    // Kinds, how many units off they may be, and exactly how many are further. Don't raise those:
    // when this was a percentage, all rests of several measures were missing unseen.
    // Stems up and the ends of beams depend on the width of the font's noteheads.
    let expected = [
        (Kind::StaffLine, 0.0, 0),
        (Kind::Barline, 0.0, 0),
        (Kind::LedgerLine, 2.0, 5),
        (Kind::Stem, 24.0, 0),
        (Kind::Beam, 4.0, 3),
        (Kind::Slur, 9.0, 1),
        (Kind::Glyph(0xE0A2), 0.0, 0),  // whole notes
        (Kind::Glyph(0xE0A3), 0.0, 0),  // half notes
        (Kind::Glyph(0xE0A4), 0.0, 0),  // black noteheads
        (Kind::Glyph(0xE1E7), 0.0, 29), // dots; the rest are in metronome marks and tuplets
        (Kind::Glyph(0xE260), 0.0, 13), // flats; the rest are in keys, rounded to points
        (Kind::Glyph(0xE261), 0.0, 0),  // naturals
        (Kind::Glyph(0xE262), 0.0, 9),  // sharps
        (Kind::Glyph(0xE4E4), 0.0, 0),  // half rests
        (Kind::Glyph(0xE4E5), 0.0, 0),  // quarter rests
        (Kind::Glyph(0xE4E6), 0.0, 0),  // eighth rests
        (Kind::Glyph(0xE520), 0.0, 0),  // p
        (Kind::Glyph(0xE522), 0.0, 0),  // f
        (Kind::Glyph(0xE52A), 0.0, 0),  // ppp
        (Kind::Glyph(0xE52B), 0.0, 0),  // pp
        (Kind::Glyph(0xE52C), 0.0, 0),  // mp
        (Kind::Glyph(0xE52D), 0.0, 0),  // mf
        (Kind::Glyph(0xE52F), 0.0, 0),  // ff
        (Kind::Glyph(0xE883), 12.0, 0), // tuplet numbers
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
    for (kind, allowed, further) in expected {
        let all = &distances[&kind];
        // Both are whole numbers, but ours come from points.
        let near = all.iter().filter(|&&d| d <= allowed + 0.6).count();
        let line = format!("{kind:X?}: {near} of {} within {allowed}", all.len());
        println!("{line}");
        if all.len() - near != further {
            failed.push(line);
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Nothing that OG drew is missing, whatever kind it is.
#[test]
fn nothing_is_missing() {
    // We say whether accents and tenutos are above or below; OG's font has one of each.
    let same = |kind| match kind {
        Kind::Glyph(c @ (0xE4A0 | 0xE4A4)) => Kind::Glyph(c + 1),
        kind => kind,
    };
    let is_known = |name: &str, kind| match kind {
        // Repeat dots come with our barlines.
        Kind::Glyph(0xE043) => true,
        // OG puts together the flags of 32nds and shorter notes from several.
        Kind::Glyph(0xE240 | 0xE241 | 0xE250 | 0xE251) => name == "og_01_notes",
        // It draws those of notes twice in a chord twice, and this slur has overflown numbers.
        Kind::LedgerLine => name.starts_with("wedding_11_penjinskya"),
        Kind::Slur => name == "wedding_12_swiss_ann_cello",
        _ => false,
    };
    let mut missing = Vec::new();
    for name in names() {
        let text = std::fs::read(format!("tests/fixtures/reference_ps/{name}.ps")).unwrap();
        let mut count: BTreeMap<(usize, Kind), i32> = BTreeMap::new();
        for m in read_postscript(&String::from_utf8_lossy(&text)) {
            *count.entry((m.page, same(m.kind))).or_default() += 1;
        }
        for m in drawn(&open(&name)) {
            *count.entry((m.page, same(m.kind))).or_default() -= 1;
        }
        let less = count
            .into_iter()
            .filter(|((_, kind), n)| *n > 0 && !is_known(&name, *kind));
        missing.extend(less.map(|((page, kind), n)| format!("{name} page {page}: {n} {kind:X?}")));
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// Rests of several measures: the thick bar, the lines at its ends, and the number, where OG drew
/// them. There are nine in the parts of one score.
#[test]
fn multibar_rests_are_as_og_drew_them() {
    let mut found = 0;
    for name in names() {
        let text = std::fs::read(format!("tests/fixtures/reference_ps/{name}.ps")).unwrap();
        let text = String::from_utf8_lossy(&text).replace('\r', "\n");
        let lines: Vec<&str> = text.lines().collect();
        let mut og = Vec::new();
        for (i, line) in lines.iter().enumerate().filter(|(_, l)| l.ends_with(" BM")) {
            let ends = &lines[i + 1..(i + 3).min(lines.len())];
            if ends.len() < 2 || !ends.iter().all(|l| l.ends_with(" ML")) {
                continue;
            }
            // Later the number, after the size of the font
            let number = lines[i + 3..].iter().find(|l| l.starts_with('('));
            let (digits, place) = string(number.unwrap()).unwrap();
            if !digits.iter().all(u8::is_ascii_digit) {
                continue;
            }
            let mut all = numbers(line);
            for end in ends {
                let n = numbers(end);
                all.extend([n[0], n[3], n[1]]);
            }
            all.extend(&numbers(place)[..2]);
            og.push((String::from_utf8(digits).unwrap(), all));
        }

        let mut renderer = CommandRenderer::new();
        render_score(&open(&name), &mut renderer);
        let commands = renderer.commands();
        let mut ours = Vec::new();
        for (i, c) in commands.iter().enumerate() {
            let RenderCommand::Beam {
                x0,
                y0,
                x1,
                y1,
                thickness,
                ..
            } = c
            else {
                continue;
            };
            let mut all = vec![*x0, *y0, *x1, *y1, *thickness];
            for c in &commands[i + 1..(i + 3).min(commands.len())] {
                if let RenderCommand::NoteStem {
                    x, y_top, y_bottom, ..
                } = c
                {
                    all.extend([*x, *y_top, *y_bottom]);
                }
            }
            let mut number = String::new();
            for c in commands.iter().skip(i + 3) {
                let RenderCommand::MusicChar { x, y, glyph, .. } = c else {
                    break;
                };
                let MusicGlyph::Smufl(code @ 0xE080..=0xE089) = glyph else {
                    break;
                };
                if number.is_empty() {
                    all.extend([*x, *y]);
                }
                number += &(code - 0xE080).to_string();
            }
            if all.len() == 13 {
                ours.push((number, all.iter().map(|v| v * 16.0).collect::<Vec<f32>>()));
            }
        }
        assert_eq!(og.len(), ours.len(), "{name}");
        for ((number, at), (our_number, our_at)) in og.iter().zip(&ours) {
            assert_eq!(number, our_number, "{name}");
            for (i, (a, b)) in at.iter().zip(our_at).enumerate() {
                // OG centers the number by its width in whole points.
                let allowed = if i == 11 { 8.0 } else { 0.6 };
                assert!(
                    (a - b).abs() <= allowed,
                    "{name} {number}: {at:?} {our_at:?}"
                );
            }
        }
        found += og.len();
    }
    assert_eq!(found, 9);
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

/// How big OG printed each symbol, and how big we do: the height of what there is to see, in
/// points. OG printed in Briard here, which has the measurements of Sonata.
#[test]
fn symbols_are_as_big_as_og_drew_them() {
    let boxes = std::fs::read_to_string("src/sonata_boxes.txt").unwrap();
    let boxes = boxes.lines().filter(|l| !l.starts_with('#')).map(numbers);
    let mut sonata: BTreeMap<u32, [f32; 2]> = BTreeMap::new();
    for b in boxes {
        if let Some(code) = og_glyph(b[0] as u8) {
            sonata.insert(code, [b[3] / 1000.0, b[5] / 1000.0]);
        }
    }
    let bravura = std::fs::read("assets/fonts/Bravura.otf").unwrap();
    let bravura = ttf_parser::Face::parse(&bravura, 0).unwrap();
    let ours_box = |code: u32| {
        let glyph = bravura.glyph_index(char::from_u32(code)?)?;
        let b = bravura.glyph_bounding_box(glyph)?;
        Some([b.y_min as f32 / 1000.0, b.y_max as f32 / 1000.0])
    };
    let mut ratios: BTreeMap<u32, Vec<[f32; 3]>> = BTreeMap::new();
    for name in names().iter().filter(|n| *n != "wedding_01_mothers") {
        let text = std::fs::read(format!("tests/fixtures/reference_ps/{name}.ps")).unwrap();
        let og = read_postscript(&String::from_utf8_lossy(&text));
        let ours = drawn(&open(name));
        for mark in &og {
            let Kind::Glyph(code) = mark.kind else {
                continue;
            };
            let far = |m: &Mark| (m.at[0] - mark.at[0]).abs() + (m.at[1] - mark.at[1]).abs();
            let same = ours
                .iter()
                .filter(|m| m.page == mark.page && m.kind == mark.kind);
            let Some(near) = same.min_by(|a, b| far(a).total_cmp(&far(b))) else {
                continue;
            };
            let (Some(theirs), Some(own)) = (sonata.get(&code), ours_box(code)) else {
                continue;
            };
            if far(near) > 30.0 {
                continue;
            }
            let (og, us) = (theirs.map(|y| y * mark.size), own.map(|y| y * near.size));
            let space = mark.size / 4.0;
            let us = us.map(|y| y - fit(code).down * near.size / 4.0);
            let ratio = (us[1] - us[0]) / (og[1] - og[0]);
            let off = [(us[0] - og[0]) / space, (us[1] - og[1]) / space];
            ratios
                .entry(code)
                .or_default()
                .push([ratio, off[0], off[1]]);
        }
    }
    assert!(ratios.len() > 25, "{}", ratios.len());
    let mut failed = Vec::new();
    for (code, all) in &mut ratios {
        all.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let [size, bottom, top] = all[all.len() / 2];
        let line = format!(
            "{code:X}, {} times: {size:.2} as high, {:+.2} spaces at the bottom, {:+.2} at the top",
            all.len(),
            bottom,
            top
        );
        println!("{line}");
        // A tenuto is a line, which is thicker in Bravura, as is a half rest. Its
        // wedges are longer, and its heavy accents, turns and bows are of another shape.
        if [0xE4A8, 0xE4A9, 0xE4AC, 0xE4AD, 0xE567, 0xE612].contains(code) {
            continue;
        }
        let thin = [0xE4A4, 0xE4A5, 0xE4E4].contains(code);
        if !(0.9..1.1).contains(&size) && !thin || bottom.abs().max(top.abs()) > 0.25 {
            failed.push(line);
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Texts that OG printed: the page, what it says, the size and the place, and the font. Musical
/// ones aren't here.
fn og_texts(text: &str) -> Vec<(usize, String, [f32; 3], String)> {
    let (mut page, mut started, mut music, mut size) = (0, false, false, 0.0);
    let mut font = String::new();
    let mut texts = Vec::new();
    for line in text.lines() {
        if line.starts_with("%%Page:") {
            page += started as usize;
            started = true;
        }
        let op = line.split_whitespace().last().unwrap_or("");
        match op {
            "NF" => {
                music = line.contains("Briard");
                let mut of = line.split_whitespace();
                font = of.next().unwrap_or("").trim_start_matches('/').into();
                let of = of.next();
                size = of.and_then(|n| n.parse().ok()).unwrap_or(0.0);
            }
            "MF" => music = true,
            "MS" if started && !music => {
                let Some((chars, rest)) = string(line) else {
                    continue;
                };
                let n = numbers(rest);
                if let (true, [x, y, ..]) = (chars.is_ascii() && !chars.is_empty(), &n[..]) {
                    let text = String::from_utf8(chars).unwrap();
                    texts.push((page, text, [size, x / 16.0, y / 16.0], font.clone()));
                }
            }
            _ if line.ends_with("SQW") => music = true,
            _ => {}
        }
    }
    texts
}

/// Texts are as large as OG's, in the same fonts and in the same places. What is centred can be off by a point, for want of Verdana.
#[test]
fn texts_are_as_og_drew_them() {
    let (mut all, mut wrong) = (0, Vec::new());
    for name in names().iter().filter(|n| *n != "wedding_01_mothers") {
        let text = std::fs::read(format!("tests/fixtures/reference_ps/{name}.ps")).unwrap();
        let og = og_texts(&String::from_utf8_lossy(&text));
        let mut renderer = CommandRenderer::new();
        render_score(&open(name), &mut renderer);
        let (mut page, mut started, mut ours) = (0, false, Vec::new());
        for c in renderer.commands() {
            match c {
                RenderCommand::BeginPage(_) => {
                    page += started as usize;
                    started = true;
                }
                RenderCommand::TextString { x, y, text, font } => {
                    let name = match &*font.name {
                        "Times New Roman" if font.italic => "Times-Italic",
                        "Times New Roman" => "Times-Roman",
                        name => name,
                    };
                    ours.push((page, text.clone(), [font.size, *x, *y], name.to_string()))
                }
                _ => {}
            }
        }
        // Their measure numbers were turned off after they were printed.
        let numbered = !["wedding_03_bride", "wedding_04_short_cue"].contains(&name.as_str());
        for (page, text, at, font) in og {
            if !numbered && text.parse::<u8>().is_ok() {
                continue;
            }
            let far = |b: &[f32; 3]| (at[1] - b[1]).abs() + (at[2] - b[2]).abs();
            let font = font.replace("ArialMT", "Helvetica");
            let same = ours.iter();
            let same = same.filter(|o| o.0 == page && o.1 == text && o.3 == font);
            let near = same.map(|o| o.2).min_by(|a, b| far(a).total_cmp(&far(b)));
            // The note and the dot of a metronome mark are as wide as Verdana's "h" and "."
            let limit = if text.starts_with(" = ") { 1.4 } else { 1.0 };
            let fine = near.is_some_and(|n| n[0] == at[0] && far(&n) <= limit);
            all += 1;
            if !fine {
                wrong.push(format!(
                    "{name}, page {page}: {text:?} in {font} at {at:?}, ours {near:?}"
                ));
            }
        }
    }
    println!("{} of {all}\n{}", wrong.len(), wrong.join("\n"));
    assert!(all > 1000 && wrong.is_empty(), "{}", wrong.join("\n"));
}
