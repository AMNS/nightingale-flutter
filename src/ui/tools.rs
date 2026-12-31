//! The tool palette: what each tool is, where it is, and which key picks it.
//!
//! Ports `symtable` (OG Headers/vars.h:177), and the parts of
//! CFilesBoth/ToolPalette.cp that map cells and keys to tools.

use crate::edit::slurs::{HAMMER, PULL};
use crate::ornaments::*;
use crate::prefs;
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
    /// Draw a tie or slur from one note to another, or a slur with a letter from `slurs`.
    Slur(Option<u8>),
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
    /// Enter a dynamic mark or hairpin of this type, from `DynamicType`.
    Dynamic(i8),
    /// Attach this to a note; from `ModCode`.
    Modifier(u8),
    /// Have a note be muted, or not any more. OG has x-shaped heads in dialogs only.
    Muted,
    /// Attach tremolo slashes to a note, after asking how many.
    Tremolo,
    /// Text of any kind, at the object clicked on or on the page.
    Text,
    Rehearsal,
    ChordSymbol,
    ChordFrame,
    /// An arpeggio sign, or a bracket for no arpeggio.
    Arpeggio(bool),
    /// A line between two notes.
    Line,
    Tempo,
    Ending,
    /// A slash in place of a chord, a quarter note long
    ChordSlash,
    /// "Ped." or, if false, its end
    Pedal(bool),
    /// A MIDI program change, after asking which.
    Patch,
    /// A MIDI pan setting, after asking where to.
    Pan,
    /// Space as wide as it is dragged, on the staves it is dragged over
    Space,
    /// Selects all that it is dragged over.
    Threader,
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
    Arrow, AugmentationDot, Barline, Clef, DottedBar, Drag, Dynamic, Grace, KeySignature, Modifier,
    Note, Rest, Slur, TimeSignature, Tremolo,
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
    tool(0xB8, "ppp", Dynamic(2)),
    tool(0xB9, "pp", Dynamic(3)),
    tool(b'p', "p", Dynamic(4)),
    tool(b'P', "mp", Dynamic(5)),
    tool(b'F', "mf", Dynamic(6)),
    tool(b'f', "f", Dynamic(7)),
    tool(0xC4, "ff", Dynamic(8)),
    tool(0xEC, "fff", Dynamic(9)),
    tool(b'S', "sf", Dynamic(15)),
    tool(b'>', "Diminuendo hairpin", Dynamic(22)),
    tool(b'<', "Crescendo hairpin", Dynamic(23)),
    tool(b'6', "Chord slash", ToolKind::ChordSlash),
    tool(b'`', "Slur or tie", Slur(None)),
    tool(b'U', "Fermata", Modifier(10)),
    tool(b'u', "Trill", Modifier(11)),
    tool(b'\'', "Accent", Modifier(12)),
    tool(b'^', "Heavy accent", Modifier(13)),
    tool(b';', "Staccato", Modifier(14)),
    tool(0xB7, "Wedge", Modifier(15)),
    tool(b'-', "Tenuto", Modifier(16)),
    tool(0xB5, "Mordent", Modifier(17)),
    tool(b'm', "Inverted mordent", Modifier(18)),
    tool(0xA3, "Long inverted mordent", Modifier(31)),
    tool(0xA0, "Turn", Modifier(19)),
    tool(b'+', "Plus", Modifier(20)),
    tool(b'o', "Circle", Modifier(21)),
    tool(b'V', "Up bow", Modifier(22)),
    tool(b'D', "Down bow", Modifier(23)),
    tool(b'/', "Tremolo", Tremolo),
    tool(0xDF, "Heavy accent and staccato", Modifier(30)),
    tool(b'0', "Fingering 0", Modifier(0)),
    tool(b'1', "Fingering 1", Modifier(1)),
    tool(b'2', "Fingering 2", Modifier(2)),
    tool(b'3', "Fingering 3", Modifier(3)),
    tool(b'4', "Fingering 4", Modifier(4)),
    tool(b'5', "Fingering 5", Modifier(5)),
    tool(b'A', "Text", ToolKind::Text),
    tool(b'c', "Rehearsal mark", ToolKind::Rehearsal),
    tool(b'z', "MIDI patch change", ToolKind::Patch),
    tool(b'7', "Chord symbol", ToolKind::ChordSymbol),
    tool(b'g', "Arpeggio sign", ToolKind::Arpeggio(false)),
    tool(b'G', "Non-arpeggio sign", ToolKind::Arpeggio(true)),
    tool(b'_', "Line", ToolKind::Line),
    tool(0xB6, "Pedal down", ToolKind::Pedal(true)),
    tool(0xFA, "Pedal up", ToolKind::Pedal(false)),
    tool(0x7C, "MIDI pan", ToolKind::Pan),
    tool(0xB1, "Chord frame", ToolKind::ChordFrame),
    tool(b'M', "Tempo mark", ToolKind::Tempo),
    tool(b'O', "Space", ToolKind::Space),
    tool(b'!', "Ending", ToolKind::Ending),
    tool(b'd', "Threader", ToolKind::Threader),
    tool(b'j', "Drag", Drag),
    // OG doesn't have these. They are in cells that it leaves empty, and in two rows below.
    tool(b',', "Scoop", Modifier(MOD_SCOOP)),
    tool(b':', "Plop", Modifier(MOD_PLOP)),
    tool(b'\\', "Fall", Modifier(MOD_FALL)),
    tool(b'J', "Doit", Modifier(MOD_DOIT)),
    tool(b'n', "Bend", Modifier(MOD_BEND)),
    tool(b'(', "Hammer-on", Slur(Some(HAMMER))),
    tool(b')', "Pull-off", Slur(Some(PULL))),
    tool(b'*', "Muted", ToolKind::Muted),
    tool(b'9', "Breath", Modifier(MOD_BREATH)),
    tool(b'%', "Caesura", Modifier(MOD_CAESURA)),
    tool(b'$', "Snap pizzicato", Modifier(MOD_SNAP)),
    tool(b'N', "Inverted turn", Modifier(MOD_INV_TURN)),
    tool(b'k', "Palm mute", Modifier(MOD_PALM_MUTE)),
    tool(b'L', "Let ring", Modifier(MOD_LET_RING)),
    tool(b'i', "Laissez vibrer tie", Modifier(MOD_LAISSEZ_VIBRER)),
    tool(b'K', "Tap", Modifier(MOD_TAP)),
    tool(b'Z', "Slap", Modifier(MOD_SLAP)),
    tool(b'C', "Ghost note", Modifier(MOD_GHOST)),
    tool(b'I', "Artificial harmonic", Modifier(MOD_ARTIFICIAL)),
    tool(b'v', "Vibrato bar dive", Modifier(MOD_BAR_DIVE)),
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

/// Columns and rows of the palette: `maxAcross` and `maxDown`. OG has 12 rows.
pub const ACROSS: usize = 8;
pub const DOWN: usize = 14;

/// The usual cell that is in each place of the palette, row by row, now
fn order() -> Vec<usize> {
    let mut order = prefs::with(|p| p.palette.order.clone());
    let mut all = order.clone();
    all.sort_unstable();
    if !all.into_iter().eq(0..ACROSS * DOWN) {
        order = (0..ACROSS * DOWN).collect();
    }
    order
}

/// The palette's cells, row by row: the tool in each, or `None`, and the cell of the picture
/// that shows it.
pub fn palette() -> Vec<(Option<&'static Tool>, usize)> {
    let usual: Vec<u8> = data().grid.iter().flatten().copied().collect();
    let cell = |at: usize| (tool_for_code(usual[at]).filter(|t| t.code != NO_TOOL), at);
    order().into_iter().map(cell).collect()
}

/// How many columns and rows of the palette are shown
pub fn palette_size() -> (usize, usize) {
    prefs::with(|p| {
        let (across, down) = (p.palette.across, p.palette.down);
        (across.clamp(1, ACROSS), down.clamp(1, DOWN))
    })
}

/// `ChangeToolSize`
pub fn set_palette_size(across: usize, down: usize) -> Result<(), String> {
    let mut new = prefs::get();
    new.palette.across = across.clamp(1, ACROSS);
    new.palette.down = down.clamp(1, DOWN);
    prefs::set(new)
}

/// Where the palette floats in the window
pub fn palette_place() -> (i32, i32) {
    prefs::with(|p| (p.palette.left, p.palette.top))
}

pub fn set_palette_place(left: i32, top: i32) -> Result<(), String> {
    let mut new = prefs::get();
    (new.palette.left, new.palette.top) = (left, top);
    prefs::set(new)
}

/// `SwapTools`: have what is in two places of the palette change places. OG asks when it quits
/// whether to keep this; here it is kept.
pub fn swap_tools(one: usize, other: usize) -> Result<(), String> {
    let mut order = order();
    if one.max(other) >= order.len() {
        return Ok(());
    }
    order.swap(one, other);
    if order.iter().copied().eq(0..order.len()) {
        order.clear();
    }
    let mut new = prefs::get();
    new.palette.order = order;
    prefs::set(new)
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
        // DYN_STEP is the same. To the right is louder, from ppp to fff.
        Dynamic(kind @ 2..=9) => Dynamic((kind + steps).clamp(2, 9)),
        _ => return tool,
    };
    TOOLS.iter().find(|t| t.kind == dragged).unwrap_or(tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_dragged() {
        let tool = |kind| TOOLS.iter().find(|t| t.kind == kind).unwrap();
        let drag = |kind, dx| drag_duration(tool(kind), dx).kind;
        // 4 pixels a step, and to the right is longer
        assert_eq!(drag(Note(4), 3.0), Note(4));
        assert_eq!(drag(Note(4), 8.0), Note(2));
        assert_eq!(drag(Note(4), -4.0), Note(5));
        assert_eq!(
            (drag(Note(4), 400.0), drag(Note(4), -400.0)),
            (Note(1), Note(9))
        );
        assert_eq!(
            (drag(Grace(5), 99.0), drag(Grace(5), -99.0)),
            (Grace(4), Grace(7))
        );
        assert_eq!(
            (drag(Dynamic(4), 4.0), drag(Dynamic(4), -99.0)),
            (Dynamic(5), Dynamic(2))
        );
        assert_eq!(drag(Arrow, 40.0), Arrow);
    }

    #[test]
    fn every_cell_is_a_known_tool_or_empty() {
        let grid = &data().grid;
        assert_eq!((grid.len(), grid[0].len()), (DOWN, ACROSS));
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
        assert_eq!(tool_for_key(b'U'), None, "mapped to no tool");
    }
}
