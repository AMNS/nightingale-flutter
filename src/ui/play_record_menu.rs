//! Enable and checkmark state for the Play/Record menu.
//!
//! Port of `FixPlayRecordMenu` (OG `CFilesBoth/Menu.cp`, lines 3164-3224).
//! When there is no score, or the Master Page is open, every item is off.
//! Otherwise MIDI availability decides the playback items, and the note
//! selection decides Quantize. `FixPlayRecordMenu` does not set Metronome's
//! checkmark, and the MIDI Thru item is set only when the whole menu is off.

use super::file_menu::DocFlags;

/// Inputs `FixPlayRecordMenu` reads, besides the document flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayRecordContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// Number of selected objects (`nSel`).
    pub n_sel: i32,
    /// `useWhichMIDI != MIDIDR_NONE`.
    pub have_midi: bool,
    /// `ObjTypeSel(doc, SYNCtype, 0) != NILINK`.
    pub note_sel: bool,
    /// `doc->transposed`.
    pub transposed: bool,
}

/// Play/Record menu command codes (1-based positions, `NResourceID.h` `PL_*`).
pub mod cmd {
    pub const PLAY_ENTIRE: usize = 1;
    pub const PLAY_FROM_SELECTION: usize = 2;
    pub const PLAY_SELECTION: usize = 3;
    pub const MUTE_PART: usize = 4;
    pub const PLAY_VAR_SPEED: usize = 5;
    pub const SET_PLAY_DURATION: usize = 6;
    pub const ALL_NOTES_OFF: usize = 7;
    pub const RECORD_INSERT: usize = 9;
    pub const QUANTIZE: usize = 10;
    pub const RECORD_MERGE: usize = 11;
    pub const STEP_REC_INSERT: usize = 12;
    pub const STEP_REC_MERGE: usize = 13;
    pub const MIDI_SETUP: usize = 15;
    pub const METRONOME: usize = 16;
    pub const MIDI_THRU: usize = 17;
    pub const MIDI_DYN_PREFS: usize = 18;
    pub const MIDI_MOD_PREFS: usize = 19;
    pub const INSTR_MIDI: usize = 21;
    pub const TRANSPOSE: usize = 22;
}

/// Result of `FixPlayRecordMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayRecordMenuState {
    enabled: [Option<bool>; 23],
    checked: [Option<bool>; 23],
}

impl PlayRecordMenuState {
    /// `Some(true/false)` if `FixPlayRecordMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }

    /// `Some(true/false)` if the item has a checkmark rule, `None` otherwise.
    pub fn is_checked(&self, command_code: usize) -> Option<bool> {
        self.checked.get(command_code).copied().flatten()
    }
}

/// Compute the Play/Record menu state.
pub fn play_record_menu_state(ctx: &PlayRecordContext) -> PlayRecordMenuState {
    let mut enabled = [None; 23];
    let mut checked = [None; 23];

    let active = matches!(ctx.doc, Some(d) if !d.master_view);
    if !active {
        for code in [
            cmd::PLAY_ENTIRE,
            cmd::PLAY_SELECTION,
            cmd::PLAY_FROM_SELECTION,
            cmd::MUTE_PART,
            cmd::PLAY_VAR_SPEED,
            cmd::SET_PLAY_DURATION,
            cmd::ALL_NOTES_OFF,
            cmd::QUANTIZE,
            cmd::RECORD_INSERT,
            cmd::RECORD_MERGE,
            cmd::STEP_REC_INSERT,
            cmd::STEP_REC_MERGE,
            cmd::MIDI_SETUP,
            cmd::METRONOME,
            cmd::MIDI_THRU,
            cmd::MIDI_DYN_PREFS,
            cmd::MIDI_MOD_PREFS,
            cmd::INSTR_MIDI,
            cmd::TRANSPOSE,
        ] {
            enabled[code] = Some(false);
        }
        checked[cmd::TRANSPOSE] = Some(false);
        return PlayRecordMenuState { enabled, checked };
    }

    let d = ctx.doc.unwrap_or_default();
    let real = !d.is_clipboard;
    let midi = ctx.have_midi;
    let with_sel = real && ctx.n_sel != 0 && midi;

    enabled[cmd::PLAY_ENTIRE] = Some(midi);
    enabled[cmd::PLAY_SELECTION] = Some(with_sel);
    enabled[cmd::PLAY_FROM_SELECTION] = Some(real && midi);
    enabled[cmd::MUTE_PART] = Some(midi);
    enabled[cmd::PLAY_VAR_SPEED] = Some(midi);
    enabled[cmd::SET_PLAY_DURATION] = Some(with_sel);
    enabled[cmd::ALL_NOTES_OFF] = Some(midi);
    enabled[cmd::QUANTIZE] = Some(ctx.note_sel);
    enabled[cmd::RECORD_INSERT] = Some(real && midi);
    enabled[cmd::RECORD_MERGE] = Some(real && midi);
    enabled[cmd::STEP_REC_INSERT] = Some(real && midi);
    enabled[cmd::STEP_REC_MERGE] = Some(real && midi);
    enabled[cmd::MIDI_SETUP] = Some(real);
    // Metronome is a global option, so it depends only on MIDI availability.
    enabled[cmd::METRONOME] = Some(midi);
    enabled[cmd::MIDI_DYN_PREFS] = Some(real);
    enabled[cmd::MIDI_MOD_PREFS] = Some(real);
    enabled[cmd::INSTR_MIDI] = Some(real);
    enabled[cmd::TRANSPOSE] = Some(real);
    checked[cmd::TRANSPOSE] = Some(ctx.transposed);

    PlayRecordMenuState { enabled, checked }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::menus::load_menus;

    fn score() -> DocFlags {
        DocFlags {
            named: true,
            ..DocFlags::default()
        }
    }

    fn ctx(doc: Option<DocFlags>) -> PlayRecordContext {
        PlayRecordContext {
            doc,
            n_sel: 0,
            have_midi: true,
            note_sel: false,
            transposed: false,
        }
    }

    #[test]
    fn no_score_or_master_page_disables_everything() {
        for doc in [
            None,
            Some(DocFlags {
                master_view: true,
                ..score()
            }),
        ] {
            let s = play_record_menu_state(&ctx(doc));
            assert_eq!(s.is_enabled(cmd::PLAY_ENTIRE), Some(false));
            assert_eq!(s.is_enabled(cmd::MIDI_THRU), Some(false));
            assert_eq!(s.is_checked(cmd::TRANSPOSE), Some(false));
        }
    }

    #[test]
    fn without_midi_the_playback_items_are_off() {
        let c = PlayRecordContext {
            have_midi: false,
            ..ctx(Some(score()))
        };
        let s = play_record_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::PLAY_ENTIRE), Some(false));
        assert_eq!(s.is_enabled(cmd::METRONOME), Some(false));
        // Preferences and Transpose do not depend on MIDI.
        assert_eq!(s.is_enabled(cmd::MIDI_SETUP), Some(true));
        assert_eq!(s.is_enabled(cmd::TRANSPOSE), Some(true));
    }

    #[test]
    fn play_selection_needs_a_selection() {
        let mut c = ctx(Some(score()));
        assert_eq!(
            play_record_menu_state(&c).is_enabled(cmd::PLAY_SELECTION),
            Some(false)
        );
        c.n_sel = 3;
        let s = play_record_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::PLAY_SELECTION), Some(true));
        assert_eq!(s.is_enabled(cmd::SET_PLAY_DURATION), Some(true));
        assert_eq!(s.is_enabled(cmd::PLAY_FROM_SELECTION), Some(true));
    }

    #[test]
    fn quantize_follows_note_selection() {
        let mut c = ctx(Some(score()));
        assert_eq!(
            play_record_menu_state(&c).is_enabled(cmd::QUANTIZE),
            Some(false)
        );
        c.note_sel = true;
        assert_eq!(
            play_record_menu_state(&c).is_enabled(cmd::QUANTIZE),
            Some(true)
        );
    }

    #[test]
    fn clipboard_cannot_record_or_play_from_selection() {
        let clip = DocFlags {
            is_clipboard: true,
            ..score()
        };
        let c = PlayRecordContext {
            n_sel: 2,
            ..ctx(Some(clip))
        };
        let s = play_record_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::RECORD_INSERT), Some(false));
        assert_eq!(s.is_enabled(cmd::PLAY_SELECTION), Some(false));
        assert_eq!(s.is_enabled(cmd::MIDI_SETUP), Some(false));
    }

    #[test]
    fn transpose_checkmark_follows_the_document() {
        let c = PlayRecordContext {
            transposed: true,
            ..ctx(Some(score()))
        };
        assert_eq!(
            play_record_menu_state(&c).is_checked(cmd::TRANSPOSE),
            Some(true)
        );
    }

    #[test]
    fn a_play_record_menu_has_a_transpose_item() {
        // NOTE: the extracted data has two "Play/Rec" menus whose item order does
        // not match the PL_* enum (22 entries) in NResourceID.h. Only the
        // presence of a Transpose item is checked here; see PR notes.
        let all = load_menus().expect("menus parse");
        let found = all
            .iter()
            .filter(|m| m.title == "Play/Rec")
            .any(|m| m.items.iter().any(|i| i.text.contains("Transpose")));
        assert!(found);
    }
}
