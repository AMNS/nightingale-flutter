//! The original Nightingale menu bar, as recovered by `rsrc_extract`.
//!
//! Menu items are addressed the way the original code addresses them: the
//! command code is the 1-based item position within the menu, separators
//! included. The enums in `Headers/NResourceID.h` (for example `FM_Save` = 7)
//! are exactly these positions, so a click can be routed by command code.

use super::og_ui::{self, ParseError};
pub use super::og_ui::{Menu, MenuItem};

/// All MENU resources in the extracted set, in file order.
pub fn load_menus() -> Result<Vec<Menu>, ParseError> {
    Ok(og_ui::load()?.menus)
}

/// Look up a menu by its MENU resource ID (for example `FILE_MENU_ID` = 2).
pub fn find_menu(menus: &[Menu], id: i16) -> Option<&Menu> {
    menus.iter().find(|m| m.id == id)
}

/// MENU resource IDs for the pulldown menus, from `NResourceID.h`.
pub const APPLE_MENU_ID: i16 = 1;
pub const FILE_MENU_ID: i16 = 2;
pub const EDIT_MENU_ID: i16 = 3;
pub const SCORE_MENU_ID: i16 = 5;

#[cfg(test)]
mod tests {
    use super::*;

    fn menus() -> Vec<Menu> {
        load_menus().expect("embedded og-ui.txt parses")
    }

    #[test]
    fn loads_every_extracted_menu() {
        // rsrc_extract reports 58 MENU resources for Nightingale 5.6.
        assert_eq!(menus().len(), 58);
    }

    #[test]
    fn file_menu_matches_command_enum() {
        // Headers/NResourceID.h, enum "File menu": FM_New = 1 ... FM_Quit = 27.
        let all = menus();
        let file = find_menu(&all, FILE_MENU_ID).expect("File menu present");
        assert_eq!(file.title, "File");
        assert_eq!(file.items.len(), 27);
        assert_eq!(file.item_for_command(1).unwrap().text, "New");
        assert_eq!(file.item_for_command(2).unwrap().text, "Open…");
        assert_eq!(file.item_for_command(7).unwrap().text, "Save"); // FM_Save
        assert_eq!(file.item_for_command(8).unwrap().text, "Save As…"); // FM_SaveAs
        assert_eq!(file.item_for_command(27).unwrap().text, "Quit"); // FM_Quit
    }

    #[test]
    fn separators_occupy_command_positions() {
        let all = menus();
        let file = find_menu(&all, FILE_MENU_ID).unwrap();
        // FM_____________1 sits between Close All (5) and Save (7).
        assert!(file.item_for_command(6).unwrap().is_separator());
        assert!(!file.item_for_command(5).unwrap().is_separator());
    }

    #[test]
    fn out_of_range_command_is_none() {
        let all = menus();
        let file = find_menu(&all, FILE_MENU_ID).unwrap();
        assert!(file.item_for_command(0).is_none());
        assert!(file.item_for_command(28).is_none());
    }

    #[test]
    fn edit_menu_undo_has_command_key_z() {
        let all = menus();
        let edit = find_menu(&all, EDIT_MENU_ID).expect("Edit menu present");
        let undo = edit.item_for_command(1).unwrap();
        assert_eq!(undo.text, "Undo");
        assert_eq!(undo.cmd_key, Some('Z'));
    }
}
