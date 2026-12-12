//! Enable/disable state for the File menu.
//!
//! Port of `FixFileMenu` (OG `CFilesBoth/Menu.cp`, lines 2389-2431). Only the
//! items that function governs are answered; the rest return `None`, meaning
//! another routine decides them.

/// Document flags that `FixFileMenu` reads from the `Document` struct.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocFlags {
    pub read_only: bool,
    pub changed: bool,
    /// The document is the clipboard score (`doc == clipboard`).
    pub is_clipboard: bool,
    pub master_view: bool,
    pub show_format: bool,
    /// Has been saved under a name (`doc->named`).
    pub named: bool,
    /// Was converted from another format (`doc->converted`).
    pub converted: bool,
    pub overview: bool,
}

/// File menu command codes (1-based positions, `NResourceID.h` `FM_*`).
pub mod cmd {
    pub const CLOSE: usize = 4;
    pub const CLOSE_ALL: usize = 5;
    pub const SAVE: usize = 7;
    pub const SAVE_AS: usize = 8;
    pub const REVERT: usize = 9;
    pub const EXTRACT: usize = 10;
    pub const EXPORT: usize = 12;
    pub const GET_SCAN: usize = 13;
    pub const GET_ETF: usize = 14;
    pub const OPEN_MIDI_MAP: usize = 16;
    pub const SHEET_SETUP: usize = 18;
    pub const PAGE_SETUP: usize = 19;
    pub const PRINT: usize = 20;
    pub const SAVE_POSTSCRIPT: usize = 21;
    pub const SAVE_TEXT: usize = 22;
    pub const SCORE_INFO: usize = 24;
    pub const PREFERENCES: usize = 25;
    pub const SEARCH_IN_FILES: usize = 26;
}

/// Result of `FixFileMenu` for one document state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMenuState {
    /// Indexed by command code; `None` for codes this routine does not set.
    enabled: [Option<bool>; 28],
}

impl FileMenuState {
    /// `Some(true/false)` if `FixFileMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }
}

/// Compute the File menu state. `doc` is `None` when no document is open;
/// `n_sel` is the number of selected objects (only Save Text reads it).
pub fn file_menu_state(doc: Option<DocFlags>, n_sel: i32) -> FileMenuState {
    let mut e = [None; 28];
    let mut set = |code: usize, on: bool| e[code] = Some(on);

    // doc != NULL, and doc != clipboard
    let open = doc.is_some();
    let real = matches!(doc, Some(d) if !d.is_clipboard);
    let d = doc.unwrap_or_default();

    // Always disabled until removed from the resource entirely.
    set(cmd::GET_ETF, false);
    set(cmd::GET_SCAN, false);
    set(cmd::SEARCH_IN_FILES, false);

    set(cmd::CLOSE, open);
    set(cmd::CLOSE_ALL, open);
    set(
        cmd::SAVE,
        open && !d.read_only && d.changed && real && !d.master_view,
    );
    set(cmd::SAVE_AS, real && !d.master_view);
    set(cmd::EXTRACT, real);
    set(
        cmd::SAVE_POSTSCRIPT,
        real && !d.master_view && !d.show_format,
    );
    set(
        cmd::SAVE_TEXT,
        real && !d.master_view && !d.show_format && n_sel > 0,
    );
    set(
        cmd::REVERT,
        open && d.changed && !d.read_only && real && d.named && !d.converted,
    );
    set(cmd::EXPORT, real && !d.master_view);
    set(cmd::OPEN_MIDI_MAP, real);
    set(cmd::SHEET_SETUP, real && !d.overview);
    set(cmd::PAGE_SETUP, real);
    set(cmd::PRINT, real && !d.show_format);
    set(cmd::SCORE_INFO, open);
    set(cmd::PREFERENCES, real);

    FileMenuState { enabled: e }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved_doc() -> DocFlags {
        DocFlags {
            named: true,
            ..DocFlags::default()
        }
    }

    #[test]
    fn no_document_disables_document_commands() {
        let s = file_menu_state(None, 0);
        for code in [
            cmd::CLOSE,
            cmd::CLOSE_ALL,
            cmd::SAVE,
            cmd::SAVE_AS,
            cmd::PRINT,
            cmd::SCORE_INFO,
            cmd::PREFERENCES,
        ] {
            assert_eq!(s.is_enabled(code), Some(false), "code {code}");
        }
    }

    #[test]
    fn always_disabled_items_stay_disabled() {
        let d = DocFlags {
            changed: true,
            named: true,
            ..saved_doc()
        };
        let s = file_menu_state(Some(d), 1);
        assert_eq!(s.is_enabled(cmd::GET_ETF), Some(false));
        assert_eq!(s.is_enabled(cmd::GET_SCAN), Some(false));
        assert_eq!(s.is_enabled(cmd::SEARCH_IN_FILES), Some(false));
    }

    #[test]
    fn save_needs_a_changed_writable_document() {
        let clean = file_menu_state(Some(saved_doc()), 0);
        assert_eq!(clean.is_enabled(cmd::SAVE), Some(false));
        assert_eq!(clean.is_enabled(cmd::REVERT), Some(false));

        let dirty = DocFlags {
            changed: true,
            ..saved_doc()
        };
        let s = file_menu_state(Some(dirty), 0);
        assert_eq!(s.is_enabled(cmd::SAVE), Some(true));
        assert_eq!(s.is_enabled(cmd::REVERT), Some(true));

        let read_only = DocFlags {
            read_only: true,
            ..dirty
        };
        let s = file_menu_state(Some(read_only), 0);
        assert_eq!(s.is_enabled(cmd::SAVE), Some(false));
        assert_eq!(s.is_enabled(cmd::REVERT), Some(false));
    }

    #[test]
    fn revert_needs_a_name_and_an_unconverted_document() {
        let unnamed = DocFlags {
            changed: true,
            ..DocFlags::default()
        };
        assert_eq!(
            file_menu_state(Some(unnamed), 0).is_enabled(cmd::REVERT),
            Some(false)
        );
        let converted = DocFlags {
            changed: true,
            converted: true,
            ..saved_doc()
        };
        assert_eq!(
            file_menu_state(Some(converted), 0).is_enabled(cmd::REVERT),
            Some(false)
        );
    }

    #[test]
    fn master_page_blocks_save_and_export() {
        let master = DocFlags {
            changed: true,
            master_view: true,
            ..saved_doc()
        };
        let s = file_menu_state(Some(master), 0);
        assert_eq!(s.is_enabled(cmd::SAVE), Some(false));
        assert_eq!(s.is_enabled(cmd::SAVE_AS), Some(false));
        assert_eq!(s.is_enabled(cmd::EXPORT), Some(false));
        // Close is not affected by master view.
        assert_eq!(s.is_enabled(cmd::CLOSE), Some(true));
    }

    #[test]
    fn clipboard_is_not_a_real_document() {
        let clip = DocFlags {
            is_clipboard: true,
            changed: true,
            ..saved_doc()
        };
        let s = file_menu_state(Some(clip), 1);
        assert_eq!(s.is_enabled(cmd::CLOSE), Some(true));
        assert_eq!(s.is_enabled(cmd::SAVE), Some(false));
        assert_eq!(s.is_enabled(cmd::EXTRACT), Some(false));
        assert_eq!(s.is_enabled(cmd::PRINT), Some(false));
    }

    #[test]
    fn save_text_needs_a_selection() {
        assert_eq!(
            file_menu_state(Some(saved_doc()), 0).is_enabled(cmd::SAVE_TEXT),
            Some(false)
        );
        assert_eq!(
            file_menu_state(Some(saved_doc()), 3).is_enabled(cmd::SAVE_TEXT),
            Some(true)
        );
    }

    #[test]
    fn items_outside_fixfilemenu_are_not_governed() {
        let s = file_menu_state(Some(saved_doc()), 0);
        assert_eq!(s.is_enabled(1), None); // New
        assert_eq!(s.is_enabled(2), None); // Open
        assert_eq!(s.is_enabled(27), None); // Quit
    }
}
