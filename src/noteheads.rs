//! Noteheads that OG doesn't have, which are mostly for percussion. A note has 5 bits for its head, of
//! which OG uses 0 to 10 (`HeadShape`). It draws any others as ordinary ones.
//!
//! A head can also be any character of SMuFL. That is in a modifier, which OG doesn't draw: 25 codes
//! for the pages of 256 characters there are, with `data` for the place in one.

use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::{HALF_L_DUR, WHOLE_L_DUR};
use crate::edit::clipboard::notes_mut;
use crate::edit::notes::{fix_sync_voice, qd2d};
use crate::edit::place::notes_of;
use crate::edit::{marks, note_at, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, HeadShape};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::tablature::tuning_at;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub(crate) struct Head {
    /// `head_shape`
    pub code: u8,
    pub name: &'static str,
    /// SMuFL's characters for a whole note, a half note and shorter ones
    glyphs: [u32; 3],
    pub musicxml: &'static str,
    /// The one of OG's that is most like it
    pub like: HeadShape,
}

const fn head(
    code: u8,
    name: &'static str,
    glyphs: [u32; 3],
    musicxml: &'static str,
    like: HeadShape,
) -> Head {
    Head {
        code,
        name,
        glyphs,
        musicxml,
        like,
    }
}

/// A chord that is written as one slash on the middle line, with the pitches it is played with. OG's
/// slash is a silent note of its own.
pub(crate) const RHYTHM: u8 = 18;
/// How it is told from that in MusicXML
pub(crate) const RHYTHM_SMUFL: &str = "noteheadSlashHorizontalEnds";

use HeadShape::{NormalVis, SlashShape, XShape};
pub(crate) const HEADS: [Head; 8] = [
    head(
        11,
        "circled X",
        [0xE0B1, 0xE0B2, 0xE0B3],
        "circle-x",
        XShape,
    ),
    head(12, "plus", [0xE0AD, 0xE0AE, 0xE0AF], "cross", XShape),
    head(
        13,
        "triangle",
        [0xE0BB, 0xE0BC, 0xE0BE],
        "triangle",
        NormalVis,
    ),
    head(
        14,
        "inverted triangle",
        [0xE0C4, 0xE0C5, 0xE0C7],
        "inverted triangle",
        NormalVis,
    ),
    head(
        15,
        "slashed",
        [0xE0D3, 0xE0D1, 0xE0CF],
        "slashed",
        NormalVis,
    ),
    head(
        16,
        "back slashed",
        [0xE0D4, 0xE0D2, 0xE0D0],
        "back slashed",
        NormalVis,
    ),
    head(
        17,
        "circled",
        [0xE0E6, 0xE0E5, 0xE0E4],
        "circled",
        NormalVis,
    ),
    head(
        RHYTHM,
        "rhythm slash",
        [0xE102, 0xE103, 0xE100],
        "slash",
        SlashShape,
    ),
];

/// The highest `head_shape` there is
pub(crate) const LAST: u8 = HEADS[HEADS.len() - 1].code;

pub(crate) fn of(shape: u8) -> Option<&'static Head> {
    HEADS.iter().find(|h| h.code == shape)
}

impl Head {
    pub fn glyph(&self, l_dur: i8) -> u32 {
        match l_dur {
            HALF_L_DUR => self.glyphs[1],
            l if l <= WHOLE_L_DUR => self.glyphs[0],
            _ => self.glyphs[2],
        }
    }
}

/// The head of OG's that stands for one
pub(crate) fn like(shape: u8) -> u8 {
    of(shape).map_or(shape, |h| h.like as u8)
}

/// The first of the codes of modifiers that are heads
const MOD_HEAD: u8 = 102;
const FIRST_CODE: u32 = 0xE000;
const PAGES: u32 = 25;

pub(crate) fn is_head(mod_code: u8) -> bool {
    (MOD_HEAD as u32..MOD_HEAD as u32 + PAGES).contains(&(mod_code as u32))
}

/// A character as a modifier's code and `data`
pub(crate) fn to_modifier(character: u32) -> Option<(u8, i8)> {
    let at = character.checked_sub(FIRST_CODE)?;
    (at < PAGES * 256).then_some((MOD_HEAD + (at / 256) as u8, (at % 256) as u8 as i8))
}

/// The character that is a note's head, if it has one of its own
pub(crate) fn character(score: &InterpretedScore, note: &ANote) -> Option<u32> {
    let mods = score
        .modnrs
        .get(&note.first_mod)
        .filter(|_| note.first_mod != NILINK)?;
    let m = mods.iter().find(|m| is_head(m.mod_code))?;
    Some(FIRST_CODE + (m.mod_code - MOD_HEAD) as u32 * 256 + m.data as u8 as u32)
}

/// Give a note a character for its head, or none of its own.
pub(crate) fn set_character(score: &mut InterpretedScore, at: NoteRef, to: Option<u32>) {
    let Ok(first) = note_at(score, at).map(|n| n.first_mod) else {
        return;
    };
    if let Some(mods) = score.modnrs.get_mut(&first).filter(|_| first != NILINK) {
        mods.retain(|m| !is_head(m.mod_code));
        if mods.is_empty() {
            score.modnrs.remove(&first);
            let note = notes_mut(score, at.sync).and_then(|n| n.get_mut(at.index));
            if let Some(n) = note {
                n.first_mod = NILINK;
            }
        }
    }
    let Some((code, data)) = to.and_then(to_modifier) else {
        return;
    };
    if marks::add_with_data(score, at, code, data).is_ok() {
        let first = note_at(score, at).map_or(NILINK, |n| n.first_mod);
        let mods = score.modnrs.get_mut(&first).into_iter().flatten();
        for m in mods.filter(|m| is_head(m.mod_code)) {
            m.visible = false;
        }
    }
}

/// The character that a dialog was given, `None` for nothing, or why it won't do
pub(crate) fn asked(text: &str) -> Result<Option<u32>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match crate::smufl::find(text) {
        Some(c) => Ok(Some(c)),
        None => Err(format!(
            "SMuFL has no character \u{201c}{text}\u{201d}, or Bravura doesn't have it. Give its name, such as \
             noteheadHeavyX, or its number, such as U+E0F8."
        )),
    }
}

/// Let notes have a character for their heads, or the shapes that they just got.
pub(crate) fn set_all(score: &mut InterpretedScore, notes: &[NoteRef], to: Option<u32>) {
    for at in notes {
        if note_at(score, *at).is_ok_and(|n| n.rest) {
            continue;
        }
        set_character(score, *at, to);
        if to.is_some() {
            let note = notes_mut(score, at.sync).and_then(|n| n.get_mut(at.index));
            if let Some(n) = note {
                n.head_shape = HeadShape::NormalVis as u8;
            }
        }
    }
    place_slashes(score, notes);
}

pub(crate) fn is_slash(note: &ANote) -> bool {
    note.head_shape == RHYTHM && !note.rest
}

/// Put notes that are rhythm slashes on the middle line, whatever their pitches are, and those of
/// `others` that no longer are back where they belong.
pub(crate) fn place_slashes(score: &mut InterpretedScore, others: &[NoteRef]) {
    let mut wrong: BTreeMap<(Link, i8), Ddist> = BTreeMap::new();
    for obj in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
        for n in notes_of(score, obj.index).iter().filter(|n| is_slash(n)) {
            let middle = || get_context_at(score, obj.index, n.header.staffn).staff_height / 2;
            let is_done = wrong.contains_key(&(obj.index, n.voice)) || n.yd == middle();
            if !is_done && tuning_at(score, n.header.staffn, obj.index, true).is_none() {
                wrong.insert((obj.index, n.voice), middle());
            }
        }
    }
    let mut back = BTreeMap::new();
    for at in others {
        let Some(n) = notes_of(score, at.sync).get(at.index) else {
            continue;
        };
        let staffn = n.header.staffn;
        if is_slash(n) || n.rest || tuning_at(score, staffn, at.sync, true).is_some() {
            continue;
        }
        let ctx = get_context_at(score, at.sync, staffn);
        let quarters = n.yqpit as i16 + 2 * clef_middle_c_half_ln(ctx.clef_type as u8);
        let yd = qd2d(quarters, &ctx);
        if yd != n.yd {
            back.insert((at.sync, at.index), (n.voice, yd));
        }
    }
    let mut stems: BTreeSet<(Link, i8)> = wrong.keys().copied().collect();
    stems.extend(back.iter().map(|((sync, _), (voice, _))| (*sync, *voice)));
    for (sync, voice) in stems {
        let Some(notes) = notes_mut(score, sync) else {
            continue;
        };
        for (i, n) in notes
            .iter_mut()
            .enumerate()
            .filter(|(_, n)| n.voice == voice)
        {
            let new = match is_slash(n) {
                true => wrong.get(&(sync, voice)).copied(),
                false => back.get(&(sync, i)).map(|b| b.1),
            };
            let Some(yd) = new else { continue };
            if n.ystem == n.yd {
                n.ystem = yd;
            }
            n.yd = yd;
        }
        // The stems of a beam are as long as that says.
        if !notes.iter().any(|n| n.voice == voice && n.beamed) {
            fix_sync_voice(score, sync, voice);
        }
        for n in notes_mut(score, sync).into_iter().flatten() {
            if n.voice == voice && is_slash(n) {
                n.other_stem_side = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::draw_utils::notehead_glyph;
    use crate::edit::editor::Editor;

    fn shapes(score: &InterpretedScore) -> Vec<u8> {
        let syncs = score
            .walk()
            .map(|o| crate::edit::place::notes_of(score, o.index));
        syncs.flatten().map(|n| n.head_shape).collect()
    }

    /// Every shape is drawn as SMuFL has it, and comes back from a file and from MusicXML.
    #[test]
    fn heads_of_every_shape() {
        // By the names of SMuFL: noteheadXBlack, DiamondHalf, SquareWhite, SquareBlack, DiamondWhite,
        // DiamondBlack and Half
        let ogs = [0xE0A9, 0xE0D9, 0xE0B8, 0xE0B9, 0xE0DD, 0xE0DB, 0xE0A3];
        for (shape, glyph) in (2..).zip(ogs) {
            assert_eq!(notehead_glyph(shape, 4), glyph, "{shape}");
        }
        let heads = || HEADS.iter().filter(|h| h.code != RHYTHM);
        let names: Vec<&str> = heads().map(|h| h.musicxml).collect();
        let note = |name: &&str| {
            format!(
                "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration>
<voice>1</voice><type>quarter</type><notehead>{name}</notehead></note>"
            )
        };
        let notes: String = names.iter().map(note).collect();
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<time><beats>7</beats><beat-type>4</beat-type></time>
<clef><sign>G</sign><line>2</line></clef></attributes>{notes}</measure></part></score-partwise>"#
        );
        let wanted: Vec<u8> = heads().map(|h| h.code).collect();
        let first = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        assert_eq!(shapes(first.score()), wanted);
        let saved = Editor::open(&first.to_bytes().unwrap()).unwrap();
        assert_eq!(shapes(saved.score()), wanted);
        let again = first.to_musicxml("");
        let again = Editor::open_musicxml(again.as_bytes()).unwrap().0;
        assert_eq!(shapes(again.score()), wanted);
        const { assert!(LAST < 32) } // There are 5 bits.
    }

    const START: &str = r#"<score-partwise version="4.0"><part-list><score-part id="P1">
<part-name>A</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes>
<divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
<clef><sign>G</sign><line>2</line></clef></attributes>"#;
    const END: &str = "</measure></part></score-partwise>";

    fn note(pitch: &str, chord: bool, more: &str) -> String {
        let (step, octave) = pitch.split_at(1);
        let chord = if chord { "<chord/>" } else { "" };
        format!(
            "<note>{chord}<pitch><step>{step}</step><octave>{octave}</octave></pitch>
<duration>1</duration><voice>1</voice><type>quarter</type>{more}</note>"
        )
    }

    fn open(notes: &str) -> Editor {
        let xml = format!("{START}{notes}{END}");
        let (e, message) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!(message, "");
        e
    }

    fn refs(score: &InterpretedScore) -> Vec<NoteRef> {
        let all = score.walk().flat_map(|o| {
            let count = notes_of(score, o.index).len();
            (0..count).map(|index| NoteRef {
                sync: o.index,
                index,
            })
        });
        all.collect()
    }

    fn glyphs(score: &InterpretedScore) -> Vec<u32> {
        use crate::render::types::MusicGlyph;
        use crate::render::{CommandRenderer, RenderCommand};
        let mut r = CommandRenderer::new();
        crate::draw::render_score(score, &mut r);
        let all = r.commands().iter().filter_map(|c| match c {
            RenderCommand::MusicChar {
                glyph: MusicGlyph::Smufl(c),
                ..
            } => Some(*c),
            _ => None,
        });
        all.collect()
    }

    /// Any character, which is kept in a file and in MusicXML, and sounds as the note did
    #[test]
    fn heads_that_are_any_character() {
        let notes = ["G4", "A4", "B4", "C5"]
            .map(|p| note(p, false, ""))
            .concat();
        let e = open(&notes);
        let mut score = e.score().clone();
        let all = refs(&score);
        // The first page of characters, one on a later page, and the last there is
        let wanted = [Some(0xE000), Some(0xE0F8), Some(0xEF08), None];
        for (at, to) in all.iter().zip(wanted) {
            marks::add_modifier(&mut score, *at, 1, None).unwrap();
            set_all(&mut score, &[*at], to);
        }
        let of = |score: &InterpretedScore| -> Vec<Option<u32>> {
            let of = |at: NoteRef| character(score, note_at(score, at).unwrap());
            refs(score).into_iter().map(of).collect()
        };
        assert_eq!(of(&score), wanted);
        let drawn = glyphs(&score);
        for c in wanted.iter().flatten() {
            assert!(drawn.contains(c), "{c:X}");
        }
        score.heaps_raw = None;
        let e = Editor::of(score.clone());
        let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!(of(saved.score()), wanted);
        let xml = e.to_musicxml("");
        assert!(
            xml.contains("<notehead smufl=\"noteheadHeavyX\">other</notehead>"),
            "{xml}"
        );
        let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        assert_eq!(of(again.score()), wanted);
        // Without them, the other marks are still there.
        set_all(&mut score, &all, None);
        assert_eq!(of(&score), [None; 4]);
        let marks = score.modnrs.values().flatten();
        assert_eq!(marks.map(|m| m.mod_code).collect::<Vec<_>>(), [1; 4]);
        assert!(asked("noteheadHeavyX").unwrap() == Some(0xE0F8) && asked(" ").unwrap().is_none());
        assert!(asked("noteheadNone").unwrap_err().contains("noteheadNone"));
    }

    /// A chord that is a slash is drawn once, on the middle line, with no accidentals or ledger lines,
    /// and has its pitches.
    #[test]
    fn rhythm_slashes() {
        use crate::render::{CommandRenderer, RenderCommand};
        let slash = format!("<notehead smufl=\"{RHYTHM_SMUFL}\">slash</notehead>");
        let chord = |more: &str| {
            let high = more.replace("<notehead", "<accidental>sharp</accidental><notehead");
            [
                ("C4", false, more),
                ("D4", true, more),
                ("E4", true, more),
                ("C6", true, &high),
            ]
            .map(|(p, c, m)| note(p, c, m))
            .concat()
        };
        let music =
            chord(&slash) + &note("A3", false, &slash) + &chord("") + &note("F4", false, "");
        let first = open(&music);
        let plain =
            open(&(chord("") + &note("A3", false, "") + &chord("") + &note("F4", false, "")));
        let check = |score: &InterpretedScore| {
            let mut r = CommandRenderer::new();
            crate::draw::render_score(score, &mut r);
            let at = r.commands().iter().filter_map(|c| match c {
                RenderCommand::MusicChar { y, glyph, .. }
                    if *glyph == crate::render::types::MusicGlyph::Smufl(0xE100) =>
                {
                    Some(*y)
                }
                _ => None,
            });
            let at: Vec<f32> = at.collect();
            assert!(at.len() == 2 && at[0] == at[1], "{at:?}");
            let ledgers = |s: &InterpretedScore| {
                let mut r = CommandRenderer::new();
                crate::draw::render_score(s, &mut r);
                let all = r.commands().iter();
                all.filter(|c| matches!(c, RenderCommand::LedgerLine { .. }))
                    .count()
            };
            assert!(ledgers(score) < ledgers(plain.score()));
            for at in refs(score) {
                let n = note_at(score, at).unwrap();
                if is_slash(n) {
                    let height = get_context_at(score, at.sync, 1).staff_height;
                    assert_eq!(n.yd, height / 2);
                    let stem = (n.ystem - n.yd).abs();
                    assert!(stem == 0 || stem > height / 2, "{stem}");
                }
            }
        };
        let keys = |s: &InterpretedScore| -> Vec<u8> {
            refs(s)
                .iter()
                .map(|r| note_at(s, *r).unwrap().note_num)
                .collect()
        };
        check(first.score());
        let mut sorted = [keys(first.score()), keys(plain.score())];
        sorted.iter_mut().for_each(|k| k.sort_unstable());
        assert_eq!(sorted[0], sorted[1]);
        check(Editor::open(&first.to_bytes().unwrap()).unwrap().score());
        check(
            Editor::open_musicxml(first.to_musicxml("").as_bytes())
                .unwrap()
                .0
                .score(),
        );

        // Ordinary notes that become slashes, and the other way round, as the command does it
        let mut score = plain.score().clone();
        let before: Vec<_> = refs(&score)
            .iter()
            .map(|r| note_at(&score, *r).unwrap().yd)
            .collect();
        let some: Vec<NoteRef> = refs(&score).into_iter().take(5).collect();
        for shape in [RHYTHM, HeadShape::NormalVis as u8] {
            for at in &some {
                notes_mut(&mut score, at.sync).unwrap()[at.index].head_shape = shape;
            }
            set_all(&mut score, &some, None);
            if shape == RHYTHM {
                check(&score);
            }
        }
        let after: Vec<_> = refs(&score)
            .iter()
            .map(|r| note_at(&score, *r).unwrap().yd)
            .collect();
        assert_eq!(after, before);
        // Through Guitar Pro
        let file = first.to_guitar_pro("").unwrap();
        let back = Editor::open_guitar_pro(&file).unwrap().0;
        let count = |s: &InterpretedScore| {
            refs(s)
                .iter()
                .filter(|r| is_slash(note_at(s, **r).unwrap()))
                .count()
        };
        assert_eq!(count(back.score()), count(first.score()));
    }
}
