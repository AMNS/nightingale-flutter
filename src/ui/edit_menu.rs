//! Enable/disable state for the Edit menu.
//!
//! Port of `FixEditMenu` (OG `CFilesBoth/Menu.cp`, lines 2472-2597), enable
//! rules only. Item labels (Undo's text, "Copy 3 Pages" and so on) are not
//! ported here. The whole routine is skipped while a Master Page or Work on
//! Format view is open, so those commands return `None`.

use super::file_menu::DocFlags;

/// What the clipboard last received (`lastCopy` in the original).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyType {
    Content,
    System,
    Page,
}

/// Document and selection facts that `FixEditMenu` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// The open document's `canCutCopy` flag.
    pub doc_can_cut_copy: bool,
    /// `undo.lastCommand != U_NoOp && undo.canUndo`.
    pub can_undo: bool,
    /// Selection starts before the first object (`beforeFirst`).
    pub before_first: bool,
    /// The clipboard score's `canCutCopy` flag.
    pub clipboard_can_cut_copy: bool,
    pub last_copy: CopyType,
    /// Number of selected objects (`nSel`).
    pub n_sel: i32,
    /// `IsAfter(selStartL, first measure)`.
    pub sel_after_first_measure: bool,
    /// `BFSelClearable(doc, beforeFirst)`.
    pub selection_clearable: bool,
    /// `IsSetEnabled(doc)`; false when no score is open.
    pub set_enabled: bool,
    /// Selection start is a sync (`SyncTYPE(selStartL)`).
    pub sync_selected: bool,
    /// The score has objects beyond its head and tail sentinels.
    pub has_objects: bool,
}

/// Edit menu command codes (1-based positions, `NResourceID.h` `EM_*`).
pub mod cmd {
    pub const UNDO: usize = 1;
    pub const CUT: usize = 3;
    pub const COPY: usize = 4;
    pub const PASTE: usize = 5;
    pub const MERGE: usize = 6;
    pub const CLEAR: usize = 7;
    pub const DOUBLE: usize = 9;
    pub const CLEAR_SYSTEM: usize = 11;
    pub const COPY_SYSTEM: usize = 12;
    pub const CLEAR_PAGE: usize = 13;
    pub const COPY_PAGE: usize = 14;
    pub const SEL_ALL: usize = 16;
    pub const EXTEND_SEL: usize = 17;
    pub const SET: usize = 19;
    pub const GET_INFO: usize = 20;
    pub const MODIFIER_INFO: usize = 21;
    pub const SEARCH_MELODY: usize = 23;
    pub const SEARCH_AGAIN: usize = 24;
}

/// Result of `FixEditMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditMenuState {
    /// `UpdateMenu(editMenu, ...)`: whether the menu as a whole is enabled.
    pub menu_enabled: bool,
    enabled: [Option<bool>; 27],
}

impl EditMenuState {
    /// `Some(true/false)` if `FixEditMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }
}

/// Compute the Edit menu enable state.
pub fn edit_menu_state(ctx: &EditContext) -> EditMenuState {
    let mut e = [None; 27];

    // The routine only runs when there is no score, or the score is in the
    // normal view (not Master Page or Work on Format).
    let active = match ctx.doc {
        None => true,
        Some(d) => !d.master_view && !d.show_format,
    };
    if !active {
        return EditMenuState {
            menu_enabled: false,
            enabled: e,
        };
    }

    let open = ctx.doc.is_some();
    // doc != NULL && doc != clipboard
    let real = matches!(ctx.doc, Some(d) if !d.is_clipboard);
    let not_before = !ctx.before_first;
    let cut_copy = real && ctx.doc_can_cut_copy && not_before;
    let mut set = |code: usize, on: bool| e[code] = Some(on);

    set(cmd::UNDO, open && ctx.can_undo);
    set(cmd::CUT, cut_copy);
    set(cmd::COPY, cut_copy);
    set(
        cmd::CLEAR,
        real && ctx.doc_can_cut_copy && ctx.selection_clearable,
    );

    // Paste's rule depends on what the clipboard holds.
    let paste = match ctx.last_copy {
        CopyType::Content => real && ctx.clipboard_can_cut_copy && not_before,
        CopyType::System | CopyType::Page => real && not_before,
    };
    set(cmd::PASTE, paste);
    set(
        cmd::MERGE,
        real && ctx.last_copy == CopyType::Content && ctx.clipboard_can_cut_copy && not_before,
    );
    set(cmd::DOUBLE, real && not_before && ctx.n_sel > 0);

    // Clear System / Clear Page are off when the selection starts after the
    // first measure, and need a real score otherwise.
    let clear_ok = real && !ctx.sel_after_first_measure;
    set(cmd::CLEAR_SYSTEM, clear_ok);
    set(cmd::CLEAR_PAGE, clear_ok);
    set(cmd::COPY_SYSTEM, real);
    set(cmd::COPY_PAGE, real);

    set(cmd::SEL_ALL, real && ctx.has_objects);
    set(cmd::EXTEND_SEL, real && ctx.n_sel > 0);
    set(
        cmd::SET,
        !matches!(ctx.doc, Some(d) if d.is_clipboard) && ctx.set_enabled,
    );
    set(cmd::GET_INFO, open && ctx.n_sel == 1);
    set(
        cmd::MODIFIER_INFO,
        open && ctx.n_sel == 1 && ctx.sync_selected,
    );

    // SEARCH_CONTENT is not defined in the build, so these stay off.
    set(cmd::SEARCH_MELODY, false);
    set(cmd::SEARCH_AGAIN, false);

    EditMenuState {
        menu_enabled: open,
        enabled: e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score() -> DocFlags {
        DocFlags {
            named: true,
            ..DocFlags::default()
        }
    }

    fn ctx(doc: Option<DocFlags>) -> EditContext {
        EditContext {
            doc,
            doc_can_cut_copy: true,
            can_undo: false,
            before_first: false,
            clipboard_can_cut_copy: true,
            last_copy: CopyType::Content,
            n_sel: 0,
            sel_after_first_measure: false,
            selection_clearable: true,
            set_enabled: true,
            sync_selected: false,
            has_objects: true,
        }
    }

    #[test]
    fn no_score_leaves_only_undo_and_paste_off() {
        let mut c = ctx(None);
        c.set_enabled = false; // IsSetEnabled(NULL) is false
        let s = edit_menu_state(&c);
        assert!(!s.menu_enabled);
        assert_eq!(s.is_enabled(cmd::UNDO), Some(false));
        assert_eq!(s.is_enabled(cmd::CUT), Some(false));
        assert_eq!(s.is_enabled(cmd::PASTE), Some(false));
        assert_eq!(s.is_enabled(cmd::CLEAR_SYSTEM), Some(false));
        assert_eq!(s.is_enabled(cmd::SET), Some(false));
        assert_eq!(s.is_enabled(cmd::GET_INFO), Some(false));
    }

    #[test]
    fn master_page_and_format_views_are_not_governed() {
        for d in [
            DocFlags {
                master_view: true,
                ..score()
            },
            DocFlags {
                show_format: true,
                ..score()
            },
        ] {
            let s = edit_menu_state(&ctx(Some(d)));
            assert!(!s.menu_enabled);
            assert_eq!(s.is_enabled(cmd::CUT), None);
            assert_eq!(s.is_enabled(cmd::PASTE), None);
        }
    }

    #[test]
    fn cut_copy_need_a_selection_and_a_cuttable_score() {
        let mut c = ctx(Some(score()));
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::CUT), Some(true));
        c.before_first = true;
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::CUT), Some(false));
        c.before_first = false;
        c.doc_can_cut_copy = false;
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::COPY), Some(false));
    }

    #[test]
    fn clipboard_score_cannot_be_edited_from_the_menu() {
        let clip = DocFlags {
            is_clipboard: true,
            ..score()
        };
        let mut c = ctx(Some(clip));
        c.n_sel = 1;
        let s = edit_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::CUT), Some(false));
        assert_eq!(s.is_enabled(cmd::COPY_SYSTEM), Some(false));
        assert_eq!(s.is_enabled(cmd::SET), Some(false));
        // Get Info only asks for the selection count.
        assert_eq!(s.is_enabled(cmd::GET_INFO), Some(true));
    }

    #[test]
    fn paste_follows_what_the_clipboard_holds() {
        let mut c = ctx(Some(score()));
        c.clipboard_can_cut_copy = false;
        // Content paste needs a cuttable clipboard...
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::PASTE), Some(false));
        // ...but a system or page paste does not.
        c.last_copy = CopyType::System;
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::PASTE), Some(true));
    }

    #[test]
    fn merge_only_after_content_copy() {
        let mut c = ctx(Some(score()));
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::MERGE), Some(true));
        c.last_copy = CopyType::Page;
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::MERGE), Some(false));
    }

    #[test]
    fn clear_system_and_page_stop_after_the_first_measure() {
        let mut c = ctx(Some(score()));
        c.sel_after_first_measure = true;
        let s = edit_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::CLEAR_SYSTEM), Some(false));
        assert_eq!(s.is_enabled(cmd::CLEAR_PAGE), Some(false));
        // Copy System/Page do not depend on the selection position.
        assert_eq!(s.is_enabled(cmd::COPY_SYSTEM), Some(true));
    }

    #[test]
    fn double_and_extend_need_a_selection() {
        let mut c = ctx(Some(score()));
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::DOUBLE), Some(false));
        c.n_sel = 2;
        let s = edit_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::DOUBLE), Some(true));
        assert_eq!(s.is_enabled(cmd::EXTEND_SEL), Some(true));
    }

    #[test]
    fn modifier_info_needs_one_sync() {
        let mut c = ctx(Some(score()));
        c.n_sel = 1;
        assert_eq!(
            edit_menu_state(&c).is_enabled(cmd::MODIFIER_INFO),
            Some(false)
        );
        c.sync_selected = true;
        assert_eq!(
            edit_menu_state(&c).is_enabled(cmd::MODIFIER_INFO),
            Some(true)
        );
    }

    #[test]
    fn undo_and_search_items() {
        let mut c = ctx(Some(score()));
        assert_eq!(edit_menu_state(&c).is_enabled(cmd::UNDO), Some(false));
        c.can_undo = true;
        let s = edit_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::UNDO), Some(true));
        // SEARCH_CONTENT is compiled out.
        assert_eq!(s.is_enabled(cmd::SEARCH_MELODY), Some(false));
        assert_eq!(s.is_enabled(cmd::SEARCH_AGAIN), Some(false));
    }
}
