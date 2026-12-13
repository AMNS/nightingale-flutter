//! Enable state for the Work on Format menu.
//!
//! Port of `FixFormatMenu` (OG `CFilesBoth/Menu.cp`, lines 3263-3282). It works
//! only while Work on Format is open. The caller counts the visible and
//! invisible staves in the selected range (the original scan over
//! `doc->selStartL` to `doc->selEndL`).

use super::file_menu::DocFlags;

/// Inputs `FixFormatMenu` reads, besides the document flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// Visible staves in the selected range.
    pub n_vis: i32,
    /// Invisible staves in the selected range.
    pub n_invis: i32,
}

/// Work on Format menu command codes (`NResourceID.h` `FT_*`).
pub mod cmd {
    pub const INVISIFY: usize = 1;
    pub const SHOW_INVIS: usize = 2;
}

/// Result of `FixFormatMenu` for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatMenuState {
    enabled: [Option<bool>; 3],
}

impl FormatMenuState {
    /// `Some(true/false)` if `FixFormatMenu` sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }
}

/// Compute the Work on Format menu state. Outside Work on Format, nothing is set.
pub fn format_menu_state(ctx: &FormatContext) -> FormatMenuState {
    let mut enabled = [None; 3];
    if !matches!(ctx.doc, Some(d) if d.show_format) {
        return FormatMenuState { enabled };
    }
    enabled[cmd::INVISIFY] = Some(ctx.n_vis >= 2);
    enabled[cmd::SHOW_INVIS] = Some(ctx.n_invis >= 1);
    FormatMenuState { enabled }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::menus::load_menus;

    fn format_doc() -> DocFlags {
        DocFlags {
            show_format: true,
            named: true,
            ..DocFlags::default()
        }
    }

    fn ctx(n_vis: i32, n_invis: i32) -> FormatContext {
        FormatContext {
            doc: Some(format_doc()),
            n_vis,
            n_invis,
        }
    }

    #[test]
    fn nothing_is_set_outside_work_on_format() {
        let normal = DocFlags {
            named: true,
            ..DocFlags::default()
        };
        let c = FormatContext {
            doc: Some(normal),
            n_vis: 5,
            n_invis: 5,
        };
        assert_eq!(format_menu_state(&c).is_enabled(cmd::INVISIFY), None);
        let none = FormatContext {
            doc: None,
            n_vis: 5,
            n_invis: 5,
        };
        assert_eq!(format_menu_state(&none).is_enabled(cmd::SHOW_INVIS), None);
    }

    #[test]
    fn invisify_needs_two_visible_staves() {
        assert_eq!(
            format_menu_state(&ctx(1, 0)).is_enabled(cmd::INVISIFY),
            Some(false)
        );
        assert_eq!(
            format_menu_state(&ctx(2, 0)).is_enabled(cmd::INVISIFY),
            Some(true)
        );
    }

    #[test]
    fn show_invisible_needs_one_invisible_staff() {
        assert_eq!(
            format_menu_state(&ctx(0, 0)).is_enabled(cmd::SHOW_INVIS),
            Some(false)
        );
        assert_eq!(
            format_menu_state(&ctx(0, 1)).is_enabled(cmd::SHOW_INVIS),
            Some(true)
        );
    }

    #[test]
    fn menu_matches_the_command_enum() {
        // NResourceID.h "Format menu": FT_Invisify = 1, FT_ShowInvis = 2.
        let all = load_menus().expect("menus parse");
        let menu = all
            .iter()
            .find(|m| m.title == "Format")
            .expect("Format menu present");
        assert_eq!(menu.items.len(), 2);
    }
}
