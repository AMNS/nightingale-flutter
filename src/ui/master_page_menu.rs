//! Enable state for the Master Page menu.
//!
//! Port of `FixMasterPgMenu` (OG `CFilesBoth/Menu.cp`, lines 3226-3261). It
//! works only while the Master Page is open. The item text for Add Part
//! ("Add Parts Above" or "at Bottom") depends on the layout, so it is not
//! ported here. Combine Parts is commented out in the original, so it stays
//! unset here.

use super::file_menu::DocFlags;

/// Inputs `FixMasterPgMenu` reads, besides the document flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MasterPageContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// `GroupIsSel(doc)`.
    pub group_is_sel: bool,
    /// `doc->nstavesMP`.
    pub n_staves_mp: i32,
    /// `PartIsSel(doc)`.
    pub part_is_sel: bool,
    /// `PartRangeIsSel(doc)`.
    pub part_range_is_sel: bool,
}

/// Master Page menu command codes (1-based positions, `NResourceID.h` `MP_*`).
pub mod cmd {
    pub const ADD_PART: usize = 1;
    pub const DELETE_PART: usize = 2;
    pub const GROUP_PARTS: usize = 4;
    pub const UNGROUP_PARTS: usize = 5;
    pub const SPLIT_PART: usize = 6;
    pub const DISTRIBUTE_STAVES: usize = 7;
    pub const STAFF_SIZE: usize = 9;
    pub const STAFF_LINES: usize = 10;
    pub const EDIT_MARGINS: usize = 11;
    pub const INSTRUMENT: usize = 13;
}

/// Result of `FixMasterPgMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MasterPageMenuState {
    enabled: [Option<bool>; 14],
}

impl MasterPageMenuState {
    /// `Some(true/false)` if `FixMasterPgMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }
}

/// Compute the Master Page menu state. Outside the Master Page, nothing is set.
pub fn master_page_menu_state(ctx: &MasterPageContext) -> MasterPageMenuState {
    let mut enabled = [None; 14];
    if !matches!(ctx.doc, Some(d) if d.master_view) {
        return MasterPageMenuState { enabled };
    }

    let has_staves = ctx.n_staves_mp > 0;
    enabled[cmd::DELETE_PART] = Some(ctx.part_is_sel);
    enabled[cmd::GROUP_PARTS] = Some(!ctx.group_is_sel && ctx.part_range_is_sel && has_staves);
    enabled[cmd::UNGROUP_PARTS] = Some(ctx.group_is_sel && has_staves);
    enabled[cmd::SPLIT_PART] = Some(ctx.part_is_sel);
    enabled[cmd::DISTRIBUTE_STAVES] = Some(ctx.part_is_sel);
    enabled[cmd::STAFF_SIZE] = Some(has_staves);
    enabled[cmd::STAFF_LINES] = Some(has_staves);
    enabled[cmd::EDIT_MARGINS] = Some(has_staves);
    enabled[cmd::INSTRUMENT] = Some(has_staves && ctx.part_is_sel);

    MasterPageMenuState { enabled }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::menus::load_menus;

    fn master() -> DocFlags {
        DocFlags {
            master_view: true,
            named: true,
            ..DocFlags::default()
        }
    }

    fn ctx(doc: Option<DocFlags>) -> MasterPageContext {
        MasterPageContext {
            doc,
            group_is_sel: false,
            n_staves_mp: 4,
            part_is_sel: false,
            part_range_is_sel: false,
        }
    }

    #[test]
    fn nothing_is_set_outside_the_master_page() {
        let normal = DocFlags {
            named: true,
            ..DocFlags::default()
        };
        assert_eq!(
            master_page_menu_state(&ctx(None)).is_enabled(cmd::DELETE_PART),
            None
        );
        assert_eq!(
            master_page_menu_state(&ctx(Some(normal))).is_enabled(cmd::DELETE_PART),
            None
        );
    }

    #[test]
    fn part_commands_need_a_part_selection() {
        let mut c = ctx(Some(master()));
        assert_eq!(
            master_page_menu_state(&c).is_enabled(cmd::SPLIT_PART),
            Some(false)
        );
        c.part_is_sel = true;
        let s = master_page_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::SPLIT_PART), Some(true));
        assert_eq!(s.is_enabled(cmd::DISTRIBUTE_STAVES), Some(true));
        assert_eq!(s.is_enabled(cmd::INSTRUMENT), Some(true));
    }

    #[test]
    fn group_and_ungroup_are_exclusive() {
        let mut c = ctx(Some(master()));
        c.part_range_is_sel = true;
        let grouping = master_page_menu_state(&c);
        assert_eq!(grouping.is_enabled(cmd::GROUP_PARTS), Some(true));
        assert_eq!(grouping.is_enabled(cmd::UNGROUP_PARTS), Some(false));
        c.group_is_sel = true;
        let grouped = master_page_menu_state(&c);
        assert_eq!(grouped.is_enabled(cmd::GROUP_PARTS), Some(false));
        assert_eq!(grouped.is_enabled(cmd::UNGROUP_PARTS), Some(true));
    }

    #[test]
    fn an_empty_master_page_disables_staff_commands() {
        let mut c = ctx(Some(master()));
        c.n_staves_mp = 0;
        c.part_is_sel = true;
        let s = master_page_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::STAFF_SIZE), Some(false));
        assert_eq!(s.is_enabled(cmd::EDIT_MARGINS), Some(false));
        assert_eq!(s.is_enabled(cmd::INSTRUMENT), Some(false));
        // Add Part is not set here, since its label depends on layout.
        assert_eq!(s.is_enabled(cmd::ADD_PART), None);
    }

    #[test]
    fn menu_matches_the_command_enum() {
        // NResourceID.h "Master Page menu": MP_AddPart = 1 ... MP_Instrument = 13.
        let all = load_menus().expect("menus parse");
        let menu = all
            .iter()
            .find(|m| m.title == "Master Page")
            .expect("Master Page menu present");
        assert_eq!(menu.items.len(), 13);
        assert!(menu.item_for_command(8).unwrap().is_separator());
    }
}
