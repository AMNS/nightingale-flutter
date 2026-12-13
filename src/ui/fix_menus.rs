//! Compute every menu's state from one set of inputs.
//!
//! Port of the dispatcher `FixMenus` (OG `CFilesBoth/Menu.cp`, lines 2336-2387),
//! which calls each `Fix*Menu` in turn. The original gathers its inputs from the
//! current document and the clipboard, and this does the same from `MenuInputs`.
//! The score-walking facts (selection counts, beamable runs, layout) are
//! computed by the caller. Each one is named after the OG variable it replaces.

use super::edit_menu::{edit_menu_state, CopyType, EditContext, EditMenuState};
use super::file_menu::{file_menu_state, DocFlags, FileMenuState};
use super::format_menu::{format_menu_state, FormatContext, FormatMenuState};
use super::groups_commands::SelectionFacts;
use super::groups_menu::{groups_menu_state_from_facts, GroupsContext, GroupsMenuState};
use super::master_page_menu::{master_page_menu_state, MasterPageContext, MasterPageMenuState};
use super::move_meas_sys::{move_meas_sys_state, MoveFacts};
use super::notes_menu::{notes_menu_state, NotesContext, NotesMenuState, NotesSelection};
use super::play_record_menu::{play_record_menu_state, PlayRecordContext, PlayRecordMenuState};
use super::score_menu::{score_menu_state, with_move_items, ScoreContext, ScoreMenuState};
use super::view_menu::{view_menu_state, ViewContext, ViewMenuState};

/// Every fact the menu routines read. Field names follow the OG variables
/// they replace where there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuInputs {
    /// The top document (`theDoc`). `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// `nInRange` from `CountSelection`.
    pub n_in_range: i32,
    /// `nSel` from `CountSelection`.
    pub n_sel: i32,
    /// `beforeFirst` from `BeforeFirstMeas`.
    pub before_first: bool,
    /// `continSel` from `ContinSelection`.
    pub continuous_sel: bool,
    /// `config.autoRespace` for the Score menu checkmark.
    pub auto_respace: bool,
    /// Note insert mode (`insertMode` in the Notes menu).
    pub insert_mode: bool,
    /// Selected-object facts for the Notes menu and the Groups gate.
    pub notes: NotesSelection,
    /// Facts for beams, tuplets and ottavas (`FixBeamCommands` etc.).
    pub groups_facts: SelectionFacts,
    /// Whether the clipboard can cut or copy (`clipboard->canCutCopy`).
    pub clipboard_can_cut_copy: bool,
    /// `doc->canCutCopy`.
    pub doc_can_cut_copy: bool,
    /// Whether there is an undoable change.
    pub can_undo: bool,
    /// What the clipboard last received.
    pub last_copy: CopyType,
    /// The selection starts after the first measure.
    pub sel_after_first_measure: bool,
    /// The selection can be cleared.
    pub selection_clearable: bool,
    /// Set mode is available.
    pub set_enabled: bool,
    /// Sync is selected.
    pub sync_selected: bool,
    /// The score has any objects.
    pub has_objects: bool,
    /// Zoom level (`doc->magnify`).
    pub magnify: i32,
    /// `doc->showDurProb`.
    pub show_dur_prob: bool,
    /// `doc->showSyncs`.
    pub show_syncs: bool,
    /// `doc->showInvis`.
    pub show_invis: bool,
    /// `doc->frameSystems`.
    pub frame_systems: bool,
    /// `doc->graphMode`.
    pub graph_mode: bool,
    /// `doc->colorVoices` is not `COLORVOICES_NONE`.
    pub color_voices: bool,
    /// The tool palette is visible.
    pub tool_palette_visible: bool,
    /// A MIDI output is set up (`useWhichMIDI != MIDIDR_NONE`).
    pub have_midi: bool,
    /// `doc->transposed`.
    pub transposed: bool,
    /// `GroupIsSel(doc)`.
    pub group_is_sel: bool,
    /// `doc->nstavesMP`.
    pub n_staves_mp: i32,
    /// `PartIsSel(doc)`.
    pub part_is_sel: bool,
    /// `PartRangeIsSel(doc)`.
    pub part_range_is_sel: bool,
    /// Visible staves in the selected range (Work on Format).
    pub n_vis: i32,
    /// Invisible staves in the selected range (Work on Format).
    pub n_invis: i32,
    /// Layout facts for Move Measures and Move System.
    pub move_facts: MoveFacts,
}

/// The state of every menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuStates {
    pub file: FileMenuState,
    pub edit: EditMenuState,
    pub score: ScoreMenuState,
    pub notes: NotesMenuState,
    pub groups: GroupsMenuState,
    pub view: ViewMenuState,
    pub play_record: PlayRecordMenuState,
    pub master_page: MasterPageMenuState,
    pub format: FormatMenuState,
}

/// Compute every menu's state, in the order `FixMenus` calls them.
pub fn fix_menus(i: &MenuInputs) -> MenuStates {
    let file = file_menu_state(i.doc, i.n_sel);

    let edit = edit_menu_state(&EditContext {
        doc: i.doc,
        doc_can_cut_copy: i.doc_can_cut_copy,
        can_undo: i.can_undo,
        before_first: i.before_first,
        clipboard_can_cut_copy: i.clipboard_can_cut_copy,
        last_copy: i.last_copy,
        n_sel: i.n_sel,
        sel_after_first_measure: i.sel_after_first_measure,
        selection_clearable: i.selection_clearable,
        set_enabled: i.set_enabled,
        sync_selected: i.sync_selected,
        has_objects: i.has_objects,
    });

    let score = with_move_items(
        score_menu_state(&ScoreContext {
            doc: i.doc,
            auto_respace: i.auto_respace,
            n_sel: i.n_sel,
        }),
        move_meas_sys_state(&i.move_facts),
    );

    let notes = notes_menu_state(&NotesContext {
        doc: i.doc,
        insert_mode: i.insert_mode,
        selection: i.notes,
    });

    let groups = groups_menu_state_from_facts(
        &GroupsContext {
            doc: i.doc,
            note_sel: i.notes.note_sel,
            gr_note_sel: i.notes.gr_note_sel,
        },
        &i.groups_facts,
    );

    let view = view_menu_state(&ViewContext {
        doc: i.doc,
        magnify: i.magnify,
        show_dur_prob: i.show_dur_prob,
        show_syncs: i.show_syncs,
        show_invis: i.show_invis,
        frame_systems: i.frame_systems,
        graph_mode: i.graph_mode,
        color_voices: i.color_voices,
        tool_palette_visible: i.tool_palette_visible,
    });

    let play_record = play_record_menu_state(&PlayRecordContext {
        doc: i.doc,
        n_sel: i.n_sel,
        have_midi: i.have_midi,
        note_sel: i.notes.note_sel,
        transposed: i.transposed,
    });

    let master_page = master_page_menu_state(&MasterPageContext {
        doc: i.doc,
        group_is_sel: i.group_is_sel,
        n_staves_mp: i.n_staves_mp,
        part_is_sel: i.part_is_sel,
        part_range_is_sel: i.part_range_is_sel,
    });

    let format = format_menu_state(&FormatContext {
        doc: i.doc,
        n_vis: i.n_vis,
        n_invis: i.n_invis,
    });

    MenuStates {
        file,
        edit,
        score,
        notes,
        groups,
        view,
        play_record,
        master_page,
        format,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> MenuInputs {
        MenuInputs {
            doc: None,
            n_in_range: 0,
            n_sel: 0,
            before_first: false,
            continuous_sel: false,
            auto_respace: false,
            insert_mode: false,
            notes: NotesSelection::default(),
            groups_facts: SelectionFacts::default(),
            clipboard_can_cut_copy: false,
            doc_can_cut_copy: false,
            can_undo: false,
            last_copy: CopyType::Content,
            sel_after_first_measure: false,
            selection_clearable: false,
            set_enabled: false,
            sync_selected: false,
            has_objects: false,
            magnify: 0,
            show_dur_prob: false,
            show_syncs: false,
            show_invis: false,
            frame_systems: false,
            graph_mode: false,
            color_voices: false,
            tool_palette_visible: false,
            have_midi: false,
            transposed: false,
            group_is_sel: false,
            n_staves_mp: 0,
            part_is_sel: false,
            part_range_is_sel: false,
            n_vis: 0,
            n_invis: 0,
            move_facts: MoveFacts::default(),
        }
    }

    #[test]
    fn with_no_score_only_menus_that_work_without_one_are_set() {
        let s = fix_menus(&base());
        // Play/Record, Master Page and Format are disabled with no score.
        assert_eq!(
            s.play_record
                .is_enabled(super::super::play_record_menu::cmd::PLAY_ENTIRE),
            Some(false)
        );
        assert_eq!(
            s.format
                .is_enabled(super::super::format_menu::cmd::INVISIFY),
            None
        );
        assert!(!s.score.menu_enabled);
    }

    #[test]
    fn a_score_with_a_selection_enables_the_note_commands() {
        let mut i = base();
        i.doc = Some(DocFlags {
            named: true,
            ..DocFlags::default()
        });
        i.n_sel = 2;
        i.notes = NotesSelection {
            note_sel: true,
            ..NotesSelection::default()
        };
        i.have_midi = true;
        let s = fix_menus(&i);
        assert_eq!(
            s.play_record
                .is_enabled(super::super::play_record_menu::cmd::PLAY_SELECTION),
            Some(true)
        );
        assert_eq!(
            s.play_record
                .is_enabled(super::super::play_record_menu::cmd::QUANTIZE),
            Some(true)
        );
        assert_eq!(
            s.groups
                .is_enabled(super::super::groups_menu::cmd::AUTOMATIC_BEAM),
            Some(true)
        );
    }

    #[test]
    fn move_items_come_from_the_layout_facts() {
        let mut i = base();
        i.doc = Some(DocFlags {
            named: true,
            ..DocFlags::default()
        });
        i.move_facts = MoveFacts {
            same_system: true,
            sys_found: true,
            end_bar_found: true,
            meas_sys_end: true,
            ..MoveFacts::default()
        };
        let s = fix_menus(&i);
        assert_eq!(
            s.score
                .is_enabled(super::super::score_menu::cmd::MOVE_MEAS_DOWN),
            Some(true)
        );
    }
}
