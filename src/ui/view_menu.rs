//! Enable and checkmark state for the View menu.
//!
//! Port of `FixViewMenu` (OG `CFilesBoth/Menu.cp`, lines 3122-3162). Unlike
//! the other menus, this routine does not return early when there is no
//! score, so each rule is written with the document checks it needs.
//! Reduce and Enlarge read the magnification limits from `NLimits.h`.
//! Reduce/Enlarge To (`VM_ReduceEnlargeTo`) is not set by this routine and
//! returns `None`.

use super::file_menu::DocFlags;

/// `MIN_MAGNIFY` and `MAX_MAGNIFY` from `Precomps/NLimits.h`.
pub const MIN_MAGNIFY: i32 = -4;
pub const MAX_MAGNIFY: i32 = 5;

/// Inputs `FixViewMenu` reads, besides the document flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// `doc->magnify`.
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
    /// `doc->colorVoices != COLORVOICES_NONE`.
    pub color_voices: bool,
    /// `IsWindowVisible(palettes[TOOL_PALETTE])`.
    pub tool_palette_visible: bool,
}

/// View menu command codes (1-based positions, `NResourceID.h` `VM_*`).
pub mod cmd {
    pub const GO_TO: usize = 1;
    pub const GOTO_SEL: usize = 2;
    pub const REDUCE: usize = 4;
    pub const ENLARGE: usize = 5;
    pub const LOOK_AT_V: usize = 8;
    pub const LOOK_AT_ALL_V: usize = 9;
    pub const SHOW_DUR_PROB: usize = 10;
    pub const SHOW_SYNC_L: usize = 11;
    pub const SHOW_INVIS: usize = 12;
    pub const SHOW_SYSTEMS: usize = 13;
    pub const COLOR_VOICES: usize = 14;
    pub const GRAPH_MODE: usize = 15;
    pub const SHOW_CLIPBOARD: usize = 19;
    pub const TOOL_PALETTE: usize = 20;
    pub const SHOW_SEARCH_PATTERN: usize = 21;
}

/// Result of `FixViewMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewMenuState {
    /// `UpdateMenu(viewMenu, doc != NULL)`.
    pub menu_enabled: bool,
    enabled: [Option<bool>; 22],
    checked: [Option<bool>; 22],
}

impl ViewMenuState {
    /// `Some(true/false)` if `FixViewMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }

    /// `Some(true/false)` if the item has a checkmark rule, `None` otherwise.
    pub fn is_checked(&self, command_code: usize) -> Option<bool> {
        self.checked.get(command_code).copied().flatten()
    }
}

/// Compute the View menu state.
pub fn view_menu_state(ctx: &ViewContext) -> ViewMenuState {
    let mut enabled = [None; 22];
    let mut checked = [None; 22];

    let open = ctx.doc.is_some();
    let d = ctx.doc.unwrap_or_default();
    // doc != NULL, doc != clipboard, and the usual master-page exclusion.
    let real = open && !d.is_clipboard;
    let not_master = open && !d.master_view;

    enabled[cmd::GO_TO] = Some(not_master);
    enabled[cmd::GOTO_SEL] = Some(not_master);
    enabled[cmd::REDUCE] = Some(open && ctx.magnify > MIN_MAGNIFY);
    enabled[cmd::ENLARGE] = Some(open && ctx.magnify < MAX_MAGNIFY);

    enabled[cmd::LOOK_AT_V] = Some(not_master && !d.show_format);
    enabled[cmd::LOOK_AT_ALL_V] = Some(not_master && !d.show_format);
    enabled[cmd::SHOW_DUR_PROB] = Some(not_master);
    enabled[cmd::SHOW_SYNC_L] = Some(not_master);
    enabled[cmd::SHOW_INVIS] = Some(real && !d.master_view);
    enabled[cmd::SHOW_SYSTEMS] = Some(real);
    enabled[cmd::GRAPH_MODE] = Some(not_master);

    enabled[cmd::SHOW_CLIPBOARD] = Some(real);
    enabled[cmd::TOOL_PALETTE] = Some(!ctx.tool_palette_visible);
    // SEARCH_CONTENT is compiled out in this build.
    enabled[cmd::SHOW_SEARCH_PATTERN] = Some(false);

    checked[cmd::GO_TO] = Some(open && d.overview);
    checked[cmd::COLOR_VOICES] = Some(open && ctx.color_voices);
    checked[cmd::SHOW_DUR_PROB] = Some(open && ctx.show_dur_prob);
    checked[cmd::SHOW_SYNC_L] = Some(open && ctx.show_syncs);
    checked[cmd::SHOW_INVIS] = Some(open && ctx.show_invis);
    checked[cmd::SHOW_SYSTEMS] = Some(open && ctx.frame_systems);
    checked[cmd::GRAPH_MODE] = Some(open && ctx.graph_mode);

    ViewMenuState {
        menu_enabled: open,
        enabled,
        checked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::menus::{find_menu, load_menus};

    fn score() -> DocFlags {
        DocFlags {
            named: true,
            ..DocFlags::default()
        }
    }

    fn ctx(doc: Option<DocFlags>) -> ViewContext {
        ViewContext {
            doc,
            magnify: 0,
            show_dur_prob: false,
            show_syncs: false,
            show_invis: false,
            frame_systems: false,
            graph_mode: false,
            color_voices: false,
            tool_palette_visible: true,
        }
    }

    #[test]
    fn no_score_still_lets_the_palette_toggle() {
        let s = view_menu_state(&ctx(None));
        assert!(!s.menu_enabled);
        assert_eq!(s.is_enabled(cmd::GO_TO), Some(false));
        assert_eq!(s.is_enabled(cmd::SHOW_CLIPBOARD), Some(false));
        // The palette rule does not depend on a score.
        assert_eq!(s.is_enabled(cmd::TOOL_PALETTE), Some(false));
        let hidden = ViewContext {
            tool_palette_visible: false,
            ..ctx(None)
        };
        assert_eq!(
            view_menu_state(&hidden).is_enabled(cmd::TOOL_PALETTE),
            Some(true)
        );
    }

    #[test]
    fn zoom_stops_at_the_magnification_limits() {
        let mut c = ctx(Some(score()));
        c.magnify = MIN_MAGNIFY;
        let s = view_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::REDUCE), Some(false));
        assert_eq!(s.is_enabled(cmd::ENLARGE), Some(true));
        c.magnify = MAX_MAGNIFY;
        let s = view_menu_state(&c);
        assert_eq!(s.is_enabled(cmd::REDUCE), Some(true));
        assert_eq!(s.is_enabled(cmd::ENLARGE), Some(false));
    }

    #[test]
    fn master_page_hides_layout_views() {
        let master = DocFlags {
            master_view: true,
            ..score()
        };
        let s = view_menu_state(&ctx(Some(master)));
        assert_eq!(s.is_enabled(cmd::GO_TO), Some(false));
        assert_eq!(s.is_enabled(cmd::LOOK_AT_V), Some(false));
        assert_eq!(s.is_enabled(cmd::GRAPH_MODE), Some(false));
        assert_eq!(s.is_enabled(cmd::SHOW_INVIS), Some(false));
        // Systems and clipboard are still available.
        assert_eq!(s.is_enabled(cmd::SHOW_SYSTEMS), Some(true));
    }

    #[test]
    fn look_at_voices_is_off_in_work_on_format() {
        let format = DocFlags {
            show_format: true,
            ..score()
        };
        let s = view_menu_state(&ctx(Some(format)));
        assert_eq!(s.is_enabled(cmd::LOOK_AT_V), Some(false));
        assert_eq!(s.is_enabled(cmd::SHOW_DUR_PROB), Some(true));
    }

    #[test]
    fn clipboard_cannot_show_invisibles_or_clipboard() {
        let clip = DocFlags {
            is_clipboard: true,
            ..score()
        };
        let s = view_menu_state(&ctx(Some(clip)));
        assert_eq!(s.is_enabled(cmd::SHOW_INVIS), Some(false));
        assert_eq!(s.is_enabled(cmd::SHOW_SYSTEMS), Some(false));
        assert_eq!(s.is_enabled(cmd::SHOW_CLIPBOARD), Some(false));
    }

    #[test]
    fn checkmarks_follow_document_settings() {
        let d = DocFlags {
            overview: true,
            ..score()
        };
        let c = ViewContext {
            show_syncs: true,
            frame_systems: true,
            color_voices: true,
            ..ctx(Some(d))
        };
        let s = view_menu_state(&c);
        assert_eq!(s.is_checked(cmd::GO_TO), Some(true));
        assert_eq!(s.is_checked(cmd::SHOW_SYNC_L), Some(true));
        assert_eq!(s.is_checked(cmd::SHOW_SYSTEMS), Some(true));
        assert_eq!(s.is_checked(cmd::COLOR_VOICES), Some(true));
        assert_eq!(s.is_checked(cmd::GRAPH_MODE), Some(false));
    }

    #[test]
    fn search_pattern_is_off_and_reduce_to_is_not_governed() {
        let s = view_menu_state(&ctx(Some(score())));
        assert_eq!(s.is_enabled(cmd::SHOW_SEARCH_PATTERN), Some(false));
        assert_eq!(s.is_enabled(6), None); // Reduce/Enlarge To
    }

    #[test]
    fn view_menu_has_the_command_enum_layout() {
        // NResourceID.h "View menu": VM_GoTo = 1 ... VM_ShowSearchPattern = 21.
        let all = load_menus().expect("menus parse");
        let view = find_menu(&all, 7).expect("View menu present");
        assert_eq!(view.title, "View");
        assert_eq!(view.items.len(), 21);
        assert_eq!(
            view.item_for_command(cmd::TOOL_PALETTE).unwrap().text,
            "Show Palette"
        );
    }
}
