//! The tool palette: what each tool is, where it is, and which key picks it.
//!
//! Ports `symtable` (OG Headers/vars.h:177), and the parts of
//! CFilesBoth/ToolPalette.cp that map cells and keys to tools.

use serde::Deserialize;
use std::sync::OnceLock;

/// `CH_ENTER`: the arrow, which selects.
pub const ARROW: u8 = 0x03;
const NO_TOOL: u8 = b' ';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// Select notes.
    Arrow,
    /// Enter a note of this duration code.
    Note(i8),
    /// Enter a rest of this duration code.
    Rest(i8),
    /// Enter a grace note of this duration code.
    Grace(i8),
    /// Add a dot to a note, rest or chord.
    AugmentationDot,
    /// Draw a tie or slur from one note to another.
    Slur,
    /// Move notes up and down.
    Drag,
    /// Enter a clef of this type, from `ClefType`.
    Clef(i8),
    /// Enter a key signature, which the user is asked for.
    KeySignature,
    /// Enter a time signature, which the user is asked for.
    TimeSignature,
    /// Enter a barline of this type, from `BarlineType`.
    Barline(i8),
    /// Enter a dotted bar, which is never a barline.
    DottedBar,
    /// Nothing happens yet.
    NotYet,
}

/// One entry of the symbol table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    /// Mac Roman input code.
    pub code: u8,
    pub name: &'static str,
    pub kind: ToolKind,
}

const fn tool(code: u8, name: &'static str, kind: ToolKind) -> Tool {
    Tool { code, name, kind }
}

use ToolKind::{
    Arrow, AugmentationDot, Barline, Clef, DottedBar, Drag, Grace, KeySignature, NotYet, Note,
    Rest, Slur, TimeSignature,
};

#[rustfmt::skip]
pub const TOOLS: &[Tool] = &[
    tool(ARROW, "Select", Arrow),
    tool(0xDD, "Double whole note", Note(1)),
    tool(b'w', "Whole note", Note(2)),
    tool(b'h', "Half note", Note(3)),
    tool(b'q', "Quarter note", Note(4)),
    tool(b'e', "Eighth note", Note(5)),
    tool(b'x', "16th note", Note(6)),
    tool(b'r', "32nd note", Note(7)),
    tool(b't', "64th note", Note(8)),
    tool(b'y', "128th note", Note(9)),
    tool(b'@', "Double whole rest", Rest(1)),
    tool(b'W', "Whole rest", Rest(2)),
    tool(b'H', "Half rest", Rest(3)),
    tool(b'Q', "Quarter rest", Rest(4)),
    tool(b'E', "Eighth rest", Rest(5)),
    tool(b'X', "16th rest", Rest(6)),
    tool(b'R', "32nd rest", Rest(7)),
    tool(b'T', "64th rest", Rest(8)),
    tool(b'Y', "128th rest", Rest(9)),
    tool(b'.', "Augmentation dot", AugmentationDot),
    tool(0xCE, "Quarter grace note", Grace(4)),
    tool(0xE4, "Eighth grace note", Grace(5)),
    tool(0xF4, "16th grace note", Grace(6)),
    tool(0xE5, "32nd grace note", Grace(7)),
    tool(b'&', "Treble clef", Clef(3)),
    tool(b'B', "C clef", Clef(6)),
    tool(b'?', "Bass clef", Clef(10)),
    tool(b'=', "Percussion clef", Clef(12)),
    tool(0xE0, "Treble clef with 8 below", Clef(7)),
    tool(b'a', "Treble clef with 8 above", Clef(1)),
    tool(b'b', "Bass clef with 8 below", Clef(11)),
    tool(b'#', "Key signature", KeySignature),
    tool(b'8', "Time signature", TimeSignature),
    tool(b'l', "Barline", Barline(1)),
    tool(0xD5, "Double barline", Barline(2)),
    tool(0xD3, "Final double barline", Barline(3)),
    tool(0xF1, "Dotted barline", DottedBar),
    tool(b'[', "Left repeat", Barline(5)),
    tool(b']', "Right repeat", Barline(6)),
    tool(b'{', "Two-way repeat", Barline(7)),
    tool(0xB8, "ppp", NotYet),
    tool(0xB9, "pp", NotYet),
    tool(b'p', "p", NotYet),
    tool(b'P', "mp", NotYet),
    tool(b'F', "mf", NotYet),
    tool(b'f', "f", NotYet),
    tool(0xC4, "ff", NotYet),
    tool(0xEC, "fff", NotYet),
    tool(b'S', "sf", NotYet),
    tool(b'>', "Diminuendo hairpin", NotYet),
    tool(b'<', "Crescendo hairpin", NotYet),
    tool(b'6', "Chord slash", NotYet),
    tool(b'`', "Slur or tie", Slur),
    tool(b'U', "Fermata", NotYet),
    tool(b'u', "Trill", NotYet),
    tool(b'\'', "Accent", NotYet),
    tool(b'^', "Heavy accent", NotYet),
    tool(b';', "Staccato", NotYet),
    tool(0xB7, "Wedge", NotYet),
    tool(b'-', "Tenuto", NotYet),
    tool(0xB5, "Mordent", NotYet),
    tool(b'm', "Inverted mordent", NotYet),
    tool(0xA3, "Long inverted mordent", NotYet),
    tool(0xA0, "Turn", NotYet),
    tool(b'+', "Plus", NotYet),
    tool(b'o', "Circle", NotYet),
    tool(b'V', "Up bow", NotYet),
    tool(b'D', "Down bow", NotYet),
    tool(b'/', "Tremolo", NotYet),
    tool(0xDF, "Heavy accent and staccato", NotYet),
    tool(b'0', "Fingering 0", NotYet),
    tool(b'1', "Fingering 1", NotYet),
    tool(b'2', "Fingering 2", NotYet),
    tool(b'3', "Fingering 3", NotYet),
    tool(b'4', "Fingering 4", NotYet),
    tool(b'5', "Fingering 5", NotYet),
    tool(b'A', "Text", NotYet),
    tool(b'c', "Rehearsal mark", NotYet),
    tool(b'z', "MIDI patch change", NotYet),
    tool(b'7', "Chord symbol", NotYet),
    tool(b'g', "Arpeggio sign", NotYet),
    tool(b'G', "Non-arpeggio sign", NotYet),
    tool(b'_', "Line", NotYet),
    tool(0xB6, "Pedal down", NotYet),
    tool(0xFA, "Pedal up", NotYet),
    tool(0x7C, "MIDI pan", NotYet),
    tool(0xB1, "Chord frame", NotYet),
    tool(b'M', "Tempo mark", NotYet),
    tool(b'O', "Space", NotYet),
    tool(b'!', "Ending", NotYet),
    tool(b'd', "Threader", NotYet),
    tool(b'j', "Drag", Drag),
];

/// The tool with this input code.
pub fn tool_for_code(code: u8) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.code == code)
}

#[derive(Deserialize)]
struct PaletteData {
    grid: Vec<Vec<u8>>,
    keys: Vec<(u8, u8)>,
    cursors: Vec<(u8, u8, u8, u8)>,
}

fn data() -> &'static PaletteData {
    static DATA: OnceLock<PaletteData> = OnceLock::new();
    DATA.get_or_init(|| {
        toml::from_str(include_str!("../../assets/og-ui/tools.toml"))
            .expect("tools.toml is checked by a test")
    })
}

/// The palette's rows of cells. Empty cells are `None`.
pub fn palette() -> Vec<Vec<Option<&'static Tool>>> {
    let row = |codes: &Vec<u8>| codes.iter().map(|&c| tool_for_code(c)).collect();
    data().grid.iter().map(row).collect()
}

/// `TranslatePalChar`: the tool a key picks, given the Mac Roman code typed. OG
/// leaves the current tool alone if there is none.
pub fn tool_for_key(key: u8) -> Option<&'static Tool> {
    let mapped = data().keys.iter().find(|(from, _)| *from == key);
    let code = mapped.map_or(key, |(_, to)| *to);
    tool_for_code(code).filter(|t| t.code != NO_TOOL)
}

/// A tool's mouse cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// Its cell in `tool_cursors.png`.
    pub cell: u8,
    /// The pixel in it that is at the mouse position.
    pub hot_x: u8,
    pub hot_y: u8,
}

/// `cursorList`: the cursor for a tool. The arrow has none here, since it uses the
/// system's.
pub fn cursor(tool: &Tool) -> Option<Cursor> {
    let mut cursors = data().cursors.iter();
    let found = cursors.find(|c| c.0 == tool.code);
    found.map(|&(_, cell, hot_x, hot_y)| Cursor { cell, hot_x, hot_y })
}

/// `DUR_STEP` (TrackVMove.cp): screen pixels dragged between durations.
const DUR_STEP: f32 = 4.0;

/// `CalcNewDurIndex`: the note tool that a drag of `dx` screen pixels with the
/// Command key down changes this one to. To the right is longer.
pub fn drag_duration(tool: &'static Tool, dx: f32) -> &'static Tool {
    let steps = (dx / DUR_STEP) as i8;
    let dragged = match tool.kind {
        Note(l_dur) => Note((l_dur - steps).clamp(1, 9)),
        Grace(l_dur) => Grace((l_dur - steps).clamp(4, 7)),
        _ => return tool,
    };
    TOOLS.iter().find(|t| t.kind == dragged).unwrap_or(tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cell_is_a_known_tool_or_empty() {
        let grid = &data().grid;
        assert_eq!((grid.len(), grid[0].len()), (12, 8));
        for (row, cells) in grid.iter().enumerate() {
            for &code in cells {
                let known = tool_for_code(code).is_some();
                assert!(known || code == NO_TOOL, "row {row}: code {code:#x}");
            }
        }
    }

    #[test]
    fn every_tool_is_on_the_palette_once() {
        let codes: Vec<u8> = data().grid.iter().flatten().copied().collect();
        for t in TOOLS {
            let n = codes.iter().filter(|c| **c == t.code).count();
            assert_eq!(n, 1, "{} ({:#x})", t.name, t.code);
        }
    }

    #[test]
    fn every_tool_but_the_arrow_has_a_cursor() {
        for t in TOOLS {
            assert_eq!(cursor(t).is_none(), t.code == ARROW, "{}", t.name);
        }
        let quarter = cursor(tool_for_code(b'q').unwrap()).unwrap();
        assert_eq!((quarter.hot_x, quarter.hot_y), (6, 14), "on the notehead");
    }

    #[test]
    fn dragging_changes_the_duration() {
        let quarter = tool_for_code(b'q').unwrap();
        let after = |dx| drag_duration(quarter, dx).name;
        assert_eq!(after(3.0), "Quarter note");
        assert_eq!(after(4.0), "Half note");
        assert_eq!(after(-8.0), "16th note");
        assert_eq!(after(500.0), "Double whole note");
        let rest = tool_for_code(b'Q').unwrap();
        assert_eq!(drag_duration(rest, 8.0), rest);
    }

    #[test]
    fn keys_pick_tools() {
        let kind = |key| tool_for_key(key).map(|t| t.kind);
        assert_eq!(kind(b'q'), Some(Note(4)));
        assert_eq!(kind(b'Q'), Some(Rest(4)));
        assert_eq!(kind(b'.'), Some(AugmentationDot));
        // In the shipped map, 1 is staccato and 4 is a time signature.
        assert_eq!(tool_for_key(b'1').map(|t| t.name), Some("Staccato"));
        assert_eq!(tool_for_key(b'4').map(|t| t.name), Some("Time signature"));
        assert_eq!(tool_for_key(b'l'), None, "mapped to no tool");
    }
}
