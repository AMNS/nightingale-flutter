//! Noteheads that OG doesn't have: any character of SMuFL, which is in a modifier that OG doesn't draw.
//! There are 25 codes for the pages of 256 characters there are, with `data` for the place in one. The
//! note's own head is the one of OG's that is most like it, so that is what OG shows.

use crate::basic_types::NILINK;
use crate::defs::{HALF_L_DUR, WHOLE_L_DUR};
use crate::edit::clipboard::notes_mut;
use crate::edit::{marks, note_at, NoteRef};
use crate::ngl::interpret::InterpretedScore;
use crate::obj_types::{ANote, HeadShape};

/// Those that have names in MusicXML, and so in our menu
#[derive(Debug)]
pub(crate) struct Head {
    pub name: &'static str,
    /// For a whole note, a half note and shorter ones
    glyphs: [u32; 3],
    pub musicxml: &'static str,
    /// The one of OG's that is most like it
    pub like: HeadShape,
}

const fn head(
    name: &'static str,
    glyphs: [u32; 3],
    musicxml: &'static str,
    like: HeadShape,
) -> Head {
    Head {
        name,
        glyphs,
        musicxml,
        like,
    }
}

use HeadShape::{NormalVis, XShape};
pub(crate) const HEADS: [Head; 7] = [
    head("circled X", [0xE0B1, 0xE0B2, 0xE0B3], "circle-x", XShape),
    head("plus", [0xE0AD, 0xE0AE, 0xE0AF], "cross", XShape),
    head("triangle", [0xE0BB, 0xE0BC, 0xE0BE], "triangle", NormalVis),
    head(
        "inverted triangle",
        [0xE0C4, 0xE0C5, 0xE0C7],
        "inverted triangle",
        NormalVis,
    ),
    head("slashed", [0xE0D3, 0xE0D1, 0xE0CF], "slashed", NormalVis),
    head(
        "back slashed",
        [0xE0D4, 0xE0D2, 0xE0D0],
        "back slashed",
        NormalVis,
    ),
    head("circled", [0xE0E6, 0xE0E5, 0xE0E4], "circled", NormalVis),
];

/// The one that MusicXML has by this name
pub(crate) fn by_name(musicxml: &str) -> Option<&'static Head> {
    HEADS.iter().find(|h| h.musicxml == musicxml)
}

/// The one that a character is
pub(crate) fn of(character: u32) -> Option<&'static Head> {
    HEADS.iter().find(|h| h.glyphs.contains(&character))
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

/// The code of a modifier that hides an accidental, as for the second note of a unison. `data` has which one: when
/// the note gets another, that is seen.
const MOD_HIDES_ACCIDENTAL: u8 = 127;

/// Modifiers that aren't signs of their own, but say how the note looks
pub(crate) fn is_look(mod_code: u8) -> bool {
    is_head(mod_code) || mod_code == MOD_HIDES_ACCIDENTAL
}

pub(crate) fn hides_accidental(score: &InterpretedScore, note: &ANote) -> bool {
    let mods = score.modnrs.get(&note.first_mod);
    let mut mods = mods
        .filter(|_| note.first_mod != NILINK)
        .into_iter()
        .flatten();
    mods.any(|m| m.mod_code == MOD_HIDES_ACCIDENTAL && m.data == note.accident as i8)
}

pub(crate) fn hide_accidental(score: &mut InterpretedScore, at: NoteRef, hide: bool) {
    let accident = note_at(score, at).map_or(0, |n| n.accident as i8);
    let new = (hide && accident > 0).then_some((MOD_HIDES_ACCIDENTAL, accident));
    set_look(score, at, |code| code == MOD_HIDES_ACCIDENTAL, new);
}

/// Give a note a character for its head, or none of its own.
pub(crate) fn set_character(score: &mut InterpretedScore, at: NoteRef, to: Option<u32>) {
    set_look(score, at, is_head, to.and_then(to_modifier));
}

/// Put a modifier in place of those with such a code, or none.
fn set_look(
    score: &mut InterpretedScore,
    at: NoteRef,
    is_it: fn(u8) -> bool,
    new: Option<(u8, i8)>,
) {
    let Ok(first) = note_at(score, at).map(|n| n.first_mod) else {
        return;
    };
    if let Some(mods) = score.modnrs.get_mut(&first).filter(|_| first != NILINK) {
        mods.retain(|m| !is_it(m.mod_code));
        if mods.is_empty() {
            score.modnrs.remove(&first);
            let note = notes_mut(score, at.sync).and_then(|n| n.get_mut(at.index));
            if let Some(n) = note {
                n.first_mod = NILINK;
            }
        }
    }
    let Some((code, data)) = new else {
        return;
    };
    if marks::add_with_data(score, at, code, data).is_ok() {
        let first = note_at(score, at).map_or(NILINK, |n| n.first_mod);
        let mods = score.modnrs.get_mut(&first).into_iter().flatten();
        for m in mods.filter(|m| is_it(m.mod_code)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::draw_utils::notehead_glyph;
    use crate::edit::editor::Editor;
    use crate::edit::place::notes_of;

    /// OG's are SMuFL's noteheadXBlack, DiamondHalf, SquareWhite, SquareBlack, DiamondWhite,
    /// DiamondBlack and Half. Ours come back from a file and from MusicXML.
    #[test]
    fn heads_with_names() {
        let ogs = [0xE0A9, 0xE0D9, 0xE0B8, 0xE0B9, 0xE0DD, 0xE0DB, 0xE0A3];
        for (shape, glyph) in (2..).zip(ogs) {
            assert_eq!(notehead_glyph(shape, 4), glyph, "{shape}");
        }
        let named = |h: &Head| format!("<notehead>{}</notehead>", h.musicxml);
        let notes: String = HEADS.iter().map(|h| note("G4", false, &named(h))).collect();
        let first = open(&notes);
        let of = |e: &Editor| -> Vec<_> {
            let of = |at: NoteRef| {
                let n = note_at(e.score(), at).unwrap();
                (character(e.score(), n), n.head_shape)
            };
            refs(e.score()).into_iter().map(of).collect()
        };
        let wanted = HEADS.iter().map(|h| (Some(h.glyphs[2]), h.like as u8));
        let wanted: Vec<_> = wanted.collect();
        assert_eq!(of(&first), wanted);
        assert_eq!(
            of(&Editor::open(&first.to_bytes().unwrap()).unwrap()),
            wanted
        );
        let xml = first.to_musicxml("");
        assert!(HEADS.iter().all(|h| xml.contains(&named(h))));
        assert_eq!(
            of(&Editor::open_musicxml(xml.as_bytes()).unwrap().0),
            wanted
        );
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

    /// It is hidden until the note gets another one, also once saved.
    #[test]
    fn hidden_accidentals() {
        let sharp = "<pitch><step>F</step><alter>1</alter>";
        let notes = note("F4", false, "<accidental>sharp</accidental>");
        let e = open(&notes.replace("<pitch><step>F</step>", sharp));
        let mut score = e.score().clone();
        let at = refs(&score)[0];
        let is_drawn = |s: &InterpretedScore| glyphs(s).contains(&0xE262);
        assert!(is_drawn(&score));
        hide_accidental(&mut score, at, true);
        assert!(!is_drawn(&score) && note_at(&score, at).unwrap().accident == 4);
        score.heaps_raw = None;
        let saved = Editor::open(&Editor::of(score.clone()).to_bytes().unwrap()).unwrap();
        assert!(!is_drawn(saved.score()));
        assert!(!saved.to_musicxml("").contains("<accidental>"));
        let natural = |n: &mut ANote| n.accident = 3;
        natural(&mut notes_mut(&mut score, at.sync).unwrap()[at.index]);
        assert!(glyphs(&score).contains(&0xE261));
        natural(&mut notes_mut(&mut score, at.sync).unwrap()[at.index]);
        hide_accidental(&mut score, at, false);
        assert_eq!(note_at(&score, at).unwrap().first_mod, NILINK);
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
            set_character(&mut score, *at, to);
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
        for at in &all {
            set_character(&mut score, *at, None);
        }
        assert_eq!(of(&score), [None; 4]);
        let marks = score.modnrs.values().flatten();
        assert_eq!(marks.map(|m| m.mod_code).collect::<Vec<_>>(), [1; 4]);
        assert!(asked("noteheadHeavyX").unwrap() == Some(0xE0F8) && asked(" ").unwrap().is_none());
        assert!(asked("noteheadNone").unwrap_err().contains("noteheadNone"));
    }
}
