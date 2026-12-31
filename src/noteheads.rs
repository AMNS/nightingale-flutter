//! Noteheads that OG doesn't have, which are mostly for percussion. A note has 5 bits for its head, of
//! which OG uses 0 to 10 (`HeadShape`). It draws any others as ordinary ones.

use crate::defs::{HALF_L_DUR, WHOLE_L_DUR};
use crate::obj_types::HeadShape;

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

use HeadShape::{NormalVis, XShape};
pub(crate) const HEADS: [Head; 7] = [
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::draw_utils::notehead_glyph;
    use crate::edit::editor::Editor;
    use crate::ngl::interpret::InterpretedScore;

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
        let names: Vec<&str> = HEADS.iter().map(|h| h.musicxml).collect();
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
        let wanted: Vec<u8> = HEADS.iter().map(|h| h.code).collect();
        let first = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        assert_eq!(shapes(first.score()), wanted);
        let saved = Editor::open(&first.to_bytes().unwrap()).unwrap();
        assert_eq!(shapes(saved.score()), wanted);
        let again = first.to_musicxml("");
        let again = Editor::open_musicxml(again.as_bytes()).unwrap().0;
        assert_eq!(shapes(again.score()), wanted);
        const { assert!(LAST < 32) } // There are 5 bits.
    }
}
