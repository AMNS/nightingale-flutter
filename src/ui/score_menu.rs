//! Enable and checkmark state for the Score menu.
//!
//! Port of `FixScoreMenu` (OG `CFilesBoth/Menu.cp`, lines 2701-2723), with
//! the rules that depend only on document flags. Not ported here:
//! - Add System / Add Page label text, which depends on the insert point.
//! - Move Measures and Move System. Set them with `with_move_items`, using the
//!   result of `move_meas_sys::move_meas_sys_state`.
//! - Combine Parts. The original sets it with `XableItem(fileMenu, ...)`,
//!   using the Score command code on the File menu. That looks like a bug,
//!   so it is left for a decision rather than copied.

use super::file_menu::DocFlags;

/// Document and selection facts that `FixScoreMenu` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoreContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// `doc->autoRespace`.
    pub auto_respace: bool,
    /// Number of selected objects (`nSel`).
    pub n_sel: i32,
}

/// Score menu command codes (1-based positions, `NResourceID.h` `SM_*`).
pub mod cmd {
    pub const MASTER_SHEET: usize = 1;
    pub const SHOW_FORMAT: usize = 2;
    pub const ADD_SYSTEM: usize = 10;
    pub const ADD_PAGE: usize = 11;
    pub const FLOW_IN: usize = 13;
    pub const RESPACE: usize = 15;
    pub const REFORMAT: usize = 16;
    pub const JUSTIFY: usize = 17;
    pub const REALIGN: usize = 18;
    pub const AUTO_RESPACE: usize = 19;
    pub const MOVE_MEAS_UP: usize = 21;
    pub const MOVE_MEAS_DOWN: usize = 22;
    pub const MOVE_SYSTEM_UP: usize = 23;
    pub const MOVE_SYSTEM_DOWN: usize = 24;
}

/// Result of `FixScoreMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreMenuState {
    /// `UpdateMenu(scoreMenu, ...)`: whether the menu as a whole is enabled.
    pub menu_enabled: bool,
    enabled: [Option<bool>; 25],
    checked: [Option<bool>; 25],
}

impl ScoreMenuState {
    /// `Some(true/false)` if `FixScoreMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }

    /// `Some(true/false)` if the item has a checkmark rule, `None` otherwise.
    pub fn is_checked(&self, command_code: usize) -> Option<bool> {
        self.checked.get(command_code).copied().flatten()
    }
}

/// Layer the Move Measures and Move System results from
/// `move_meas_sys::move_meas_sys_state` onto a Score menu state. Those items
/// are not set by `score_menu_state`, so they stay `None` until this is applied.
pub fn with_move_items(
    mut state: ScoreMenuState,
    moves: crate::ui::move_meas_sys::MoveMeasSysState,
) -> ScoreMenuState {
    if state.menu_enabled {
        state.enabled[cmd::MOVE_MEAS_UP] = Some(moves.move_meas_up);
        state.enabled[cmd::MOVE_MEAS_DOWN] = Some(moves.move_meas_down);
        state.enabled[cmd::MOVE_SYSTEM_UP] = Some(moves.move_system_up);
        state.enabled[cmd::MOVE_SYSTEM_DOWN] = Some(moves.move_system_down);
    }
    state
}

/// Compute the Score menu state.
pub fn score_menu_state(ctx: &ScoreContext) -> ScoreMenuState {
    let mut enabled = [None; 25];
    let mut checked = [None; 25];

    // Works only on a real score: no score, or the clipboard, leaves
    // everything as it was.
    let real = matches!(ctx.doc, Some(d) if !d.is_clipboard);
    let Some(d) = ctx.doc.filter(|_| real) else {
        return ScoreMenuState {
            menu_enabled: false,
            enabled,
            checked,
        };
    };

    let not_master = !d.master_view;

    // Master Page can't be entered from Work on Format, and vice versa.
    enabled[cmd::MASTER_SHEET] = Some(!d.show_format);
    checked[cmd::MASTER_SHEET] = Some(d.master_view);

    enabled[cmd::SHOW_FORMAT] = Some(not_master);
    checked[cmd::SHOW_FORMAT] = Some(d.show_format);

    enabled[cmd::ADD_SYSTEM] = Some(not_master);
    enabled[cmd::ADD_PAGE] = Some(not_master);

    enabled[cmd::FLOW_IN] = Some(not_master);
    enabled[cmd::RESPACE] = Some(not_master);
    enabled[cmd::REALIGN] = Some(not_master && ctx.n_sel > 0);
    enabled[cmd::AUTO_RESPACE] = Some(not_master);
    checked[cmd::AUTO_RESPACE] = Some(ctx.auto_respace);
    enabled[cmd::JUSTIFY] = Some(not_master);
    enabled[cmd::REFORMAT] = Some(not_master);

    ScoreMenuState {
        menu_enabled: true,
        enabled,
        checked,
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

    fn ctx(doc: Option<DocFlags>) -> ScoreContext {
        ScoreContext {
            doc,
            auto_respace: false,
            n_sel: 0,
        }
    }

    #[test]
    fn move_items_are_layered_on_when_the_score_is_real() {
        use crate::ui::move_meas_sys::{move_meas_sys_state, MoveFacts};
        let moves = move_meas_sys_state(&MoveFacts {
            same_system: true,
            sys_found: true,
            end_bar_found: true,
            meas_sys_end: true,
            ..MoveFacts::default()
        });
        let s = with_move_items(score_menu_state(&ctx(Some(score()))), moves);
        assert_eq!(s.is_enabled(cmd::MOVE_MEAS_DOWN), Some(true));
        assert_eq!(s.is_enabled(cmd::MOVE_MEAS_UP), Some(false));
        let none = with_move_items(score_menu_state(&ctx(None)), moves);
        assert_eq!(none.is_enabled(cmd::MOVE_MEAS_DOWN), None);
    }

    #[test]
    fn no_score_or_clipboard_is_untouched() {
        for doc in [
            None,
            Some(DocFlags {
                is_clipboard: true,
                ..score()
            }),
        ] {
            let s = score_menu_state(&ctx(doc));
            assert!(!s.menu_enabled);
            assert_eq!(s.is_enabled(cmd::RESPACE), None);
            assert_eq!(s.is_checked(cmd::SHOW_FORMAT), None);
        }
    }

    #[test]
    fn normal_view_enables_layout_commands() {
        let s = score_menu_state(&ctx(Some(score())));
        assert!(s.menu_enabled);
        for code in [
            cmd::ADD_SYSTEM,
            cmd::ADD_PAGE,
            cmd::FLOW_IN,
            cmd::RESPACE,
            cmd::AUTO_RESPACE,
            cmd::JUSTIFY,
            cmd::REFORMAT,
        ] {
            assert_eq!(s.is_enabled(code), Some(true), "code {code}");
        }
        assert_eq!(s.is_enabled(cmd::MASTER_SHEET), Some(true));
        assert_eq!(s.is_checked(cmd::MASTER_SHEET), Some(false));
    }

    #[test]
    fn master_page_disables_layout_commands_and_checks_itself() {
        let master = DocFlags {
            master_view: true,
            ..score()
        };
        let s = score_menu_state(&ctx(Some(master)));
        assert_eq!(s.is_enabled(cmd::ADD_SYSTEM), Some(false));
        assert_eq!(s.is_enabled(cmd::RESPACE), Some(false));
        assert_eq!(s.is_enabled(cmd::SHOW_FORMAT), Some(false));
        assert_eq!(s.is_checked(cmd::MASTER_SHEET), Some(true));
    }

    #[test]
    fn show_format_blocks_master_page_and_checks_itself() {
        let format = DocFlags {
            show_format: true,
            ..score()
        };
        let s = score_menu_state(&ctx(Some(format)));
        assert_eq!(s.is_enabled(cmd::MASTER_SHEET), Some(false));
        assert_eq!(s.is_checked(cmd::SHOW_FORMAT), Some(true));
        // Layout commands stay on in Work on Format.
        assert_eq!(s.is_enabled(cmd::RESPACE), Some(true));
    }

    #[test]
    fn realign_needs_a_selection() {
        let mut c = ctx(Some(score()));
        assert_eq!(score_menu_state(&c).is_enabled(cmd::REALIGN), Some(false));
        c.n_sel = 4;
        assert_eq!(score_menu_state(&c).is_enabled(cmd::REALIGN), Some(true));
    }

    #[test]
    fn auto_respace_checkmark_follows_the_document() {
        let mut c = ctx(Some(score()));
        assert_eq!(
            score_menu_state(&c).is_checked(cmd::AUTO_RESPACE),
            Some(false)
        );
        c.auto_respace = true;
        assert_eq!(
            score_menu_state(&c).is_checked(cmd::AUTO_RESPACE),
            Some(true)
        );
    }

    #[test]
    fn move_items_and_combine_parts_are_not_governed() {
        let s = score_menu_state(&ctx(Some(score())));
        assert_eq!(s.is_enabled(cmd::MOVE_MEAS_UP), None);
        assert_eq!(s.is_enabled(cmd::MOVE_SYSTEM_DOWN), None);
        assert_eq!(s.is_enabled(3), None); // Combine Parts
    }
}
