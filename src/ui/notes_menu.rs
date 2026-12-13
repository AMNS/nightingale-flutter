//! Enable and checkmark state for the Notes menu.
//!
//! Port of `FixNotesMenu` (OG `CFilesBoth/Menu.cp`, lines 2777-2815). The
//! selection scans (`ObjTypeSel`, `MBRestSel`) depend on the object list, so
//! the caller supplies their results. Fill Empty Measures is not set by this
//! routine and returns `None`.

use super::file_menu::DocFlags;

/// Selection facts that `FixNotesMenu` gets from `ObjTypeSel` and `MBRestSel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotesSelection {
    /// A SYNC (notes) object is selected: `ObjTypeSel(doc, SYNCtype, 0)`.
    pub note_sel: bool,
    /// A GRSYNC (grace notes) object is selected.
    pub gr_note_sel: bool,
    /// A chord-symbol graphic is selected.
    pub chord_sym_sel: bool,
    /// A slur is selected.
    pub slur_sel: bool,
    /// `MBRestSel(doc) != NILINK`: a multi-measure rest candidate is selected.
    pub mb_rest_sel: bool,
    /// The selection starts before the first object (`beforeFirst`).
    pub before_first: bool,
}

/// Document facts that `FixNotesMenu` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotesContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// `doc->insertMode`.
    pub insert_mode: bool,
    pub selection: NotesSelection,
}

/// Notes menu command codes (1-based positions, `NResourceID.h` `NM_*`).
pub mod cmd {
    pub const SET_DURATION: usize = 1;
    pub const COMPACT_V: usize = 2;
    pub const INSERT_BY_POS: usize = 3;
    pub const CLARIFY_RHYTHM: usize = 4;
    pub const SET_MB_REST: usize = 6;
    pub const TRANSPOSE: usize = 9;
    pub const DIATONIC_TRANSPOSE: usize = 10;
    pub const TRANSPOSE_KEY: usize = 11;
    pub const RESPELL: usize = 12;
    pub const ACCIDENT: usize = 13;
    pub const ADD_ACCIDENT: usize = 14;
    pub const CHECK_RANGE: usize = 15;
    pub const ADD_MODIFIERS: usize = 17;
    pub const STRIP_MODIFIERS: usize = 18;
    pub const MULTIVOICE: usize = 20;
    pub const FLIP: usize = 21;
}

/// Result of `FixNotesMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesMenuState {
    /// `UpdateMenu(notesMenu, ...)`: whether the menu as a whole is enabled.
    pub menu_enabled: bool,
    enabled: [Option<bool>; 22],
    checked: [Option<bool>; 22],
}

impl NotesMenuState {
    /// `Some(true/false)` if `FixNotesMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }

    /// `Some(true/false)` if the item has a checkmark rule, `None` otherwise.
    pub fn is_checked(&self, command_code: usize) -> Option<bool> {
        self.checked.get(command_code).copied().flatten()
    }
}

/// Compute the Notes menu state.
pub fn notes_menu_state(ctx: &NotesContext) -> NotesMenuState {
    let mut enabled = [None; 22];
    let mut checked = [None; 22];

    // The whole menu is off with no score, on the clipboard, or in Master Page.
    let active = matches!(ctx.doc, Some(d) if !d.is_clipboard && !d.master_view);
    if !active {
        return NotesMenuState {
            menu_enabled: false,
            enabled,
            checked,
        };
    }

    let s = ctx.selection;
    let note = s.note_sel;
    let gr = s.gr_note_sel;
    let chord = s.chord_sym_sel;

    enabled[cmd::SET_DURATION] = Some(note);
    enabled[cmd::COMPACT_V] = Some(note);
    enabled[cmd::INSERT_BY_POS] = Some(true);
    checked[cmd::INSERT_BY_POS] = Some(ctx.insert_mode);
    enabled[cmd::CLARIFY_RHYTHM] = Some(note);
    // Set MB Rest needs a note selection, and then a multi-measure rest candidate.
    enabled[cmd::SET_MB_REST] = Some(note && s.mb_rest_sel);
    enabled[cmd::TRANSPOSE_KEY] = Some(s.before_first);
    enabled[cmd::TRANSPOSE] = Some(note || gr || chord);
    enabled[cmd::DIATONIC_TRANSPOSE] = Some(note || gr || chord);
    enabled[cmd::RESPELL] = Some(note || gr || chord);
    enabled[cmd::ACCIDENT] = Some(note || gr);
    enabled[cmd::ADD_ACCIDENT] = Some(note || gr);
    enabled[cmd::CHECK_RANGE] = Some(note || gr);
    enabled[cmd::ADD_MODIFIERS] = Some(note);
    enabled[cmd::STRIP_MODIFIERS] = Some(note);
    enabled[cmd::MULTIVOICE] = Some(note);
    enabled[cmd::FLIP] = Some(s.slur_sel || note || gr);

    NotesMenuState {
        menu_enabled: true,
        enabled,
        checked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::menus::{find_menu, load_menus, Menu};

    fn score() -> DocFlags {
        DocFlags {
            named: true,
            ..DocFlags::default()
        }
    }

    fn ctx(sel: NotesSelection) -> NotesContext {
        NotesContext {
            doc: Some(score()),
            insert_mode: false,
            selection: sel,
        }
    }

    #[test]
    fn inactive_without_a_normal_score() {
        for doc in [
            None,
            Some(DocFlags {
                is_clipboard: true,
                ..score()
            }),
            Some(DocFlags {
                master_view: true,
                ..score()
            }),
        ] {
            let c = NotesContext {
                doc,
                insert_mode: false,
                selection: NotesSelection {
                    note_sel: true,
                    ..NotesSelection::default()
                },
            };
            let s = notes_menu_state(&c);
            assert!(!s.menu_enabled);
            assert_eq!(s.is_enabled(cmd::FLIP), None);
        }
    }

    #[test]
    fn note_selection_enables_note_commands() {
        let s = notes_menu_state(&ctx(NotesSelection {
            note_sel: true,
            ..NotesSelection::default()
        }));
        assert_eq!(s.is_enabled(cmd::SET_DURATION), Some(true));
        assert_eq!(s.is_enabled(cmd::ADD_MODIFIERS), Some(true));
        assert_eq!(s.is_enabled(cmd::FLIP), Some(true));
        assert_eq!(s.is_enabled(cmd::TRANSPOSE), Some(true));
    }

    #[test]
    fn no_selection_disables_note_commands_but_not_insert_by_pos() {
        let s = notes_menu_state(&ctx(NotesSelection::default()));
        assert_eq!(s.is_enabled(cmd::SET_DURATION), Some(false));
        assert_eq!(s.is_enabled(cmd::INSERT_BY_POS), Some(true));
        assert_eq!(s.is_enabled(cmd::TRANSPOSE_KEY), Some(false));
    }

    #[test]
    fn grace_notes_skip_the_note_only_commands() {
        let s = notes_menu_state(&ctx(NotesSelection {
            gr_note_sel: true,
            ..NotesSelection::default()
        }));
        assert_eq!(s.is_enabled(cmd::ACCIDENT), Some(true));
        assert_eq!(s.is_enabled(cmd::TRANSPOSE), Some(true));
        // Modifiers and multivoice are for notes only.
        assert_eq!(s.is_enabled(cmd::ADD_MODIFIERS), Some(false));
        assert_eq!(s.is_enabled(cmd::MULTIVOICE), Some(false));
    }

    #[test]
    fn chord_symbol_enables_transpose_only() {
        let s = notes_menu_state(&ctx(NotesSelection {
            chord_sym_sel: true,
            ..NotesSelection::default()
        }));
        assert_eq!(s.is_enabled(cmd::TRANSPOSE), Some(true));
        assert_eq!(s.is_enabled(cmd::RESPELL), Some(true));
        assert_eq!(s.is_enabled(cmd::ACCIDENT), Some(false));
    }

    #[test]
    fn flip_also_applies_to_a_slur() {
        let s = notes_menu_state(&ctx(NotesSelection {
            slur_sel: true,
            ..NotesSelection::default()
        }));
        assert_eq!(s.is_enabled(cmd::FLIP), Some(true));
    }

    #[test]
    fn set_mb_rest_needs_a_note_and_a_candidate() {
        let only_rest = notes_menu_state(&ctx(NotesSelection {
            mb_rest_sel: true,
            ..NotesSelection::default()
        }));
        assert_eq!(only_rest.is_enabled(cmd::SET_MB_REST), Some(false));
        let both = notes_menu_state(&ctx(NotesSelection {
            note_sel: true,
            mb_rest_sel: true,
            ..NotesSelection::default()
        }));
        assert_eq!(both.is_enabled(cmd::SET_MB_REST), Some(true));
    }

    #[test]
    fn insert_by_pos_checkmark_follows_insert_mode() {
        let mut c = ctx(NotesSelection::default());
        assert_eq!(
            notes_menu_state(&c).is_checked(cmd::INSERT_BY_POS),
            Some(false)
        );
        c.insert_mode = true;
        assert_eq!(
            notes_menu_state(&c).is_checked(cmd::INSERT_BY_POS),
            Some(true)
        );
    }

    #[test]
    fn notes_menu_has_the_same_items_as_the_command_enum() {
        // NResourceID.h "Notes menu": NM_SetDuration = 1 ... NM_Flip = 21.
        let all = load_menus().expect("menus parse");
        let notes: &Menu = find_menu(&all, 6).expect("Notes menu present");
        assert_eq!(notes.title, "Notes/Rests");
        assert_eq!(notes.items.len(), 21);
        assert_eq!(
            notes.item_for_command(cmd::FLIP).unwrap().text,
            "Flip Direction"
        );
        assert!(notes.item_for_command(5).unwrap().is_separator());
    }
}
