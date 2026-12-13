//! Enable state for the Groups menu.
//!
//! Port of the top level of `FixGroupsMenu` (OG `CFilesBoth/Menu.cp`, lines
//! 3052-3080). The item rules for beams, tuplets and ottavas live in
//! `FixBeamCommands`, `FixTupletCommands` and `FixOttavaCommands`. Those depend
//! on layout and are ported separately, so the caller passes their results in
//! `GroupsSubState`.

use super::file_menu::DocFlags;
use super::groups_commands::{groups_command_state, SelectionFacts};

/// Inputs `FixGroupsMenu` reads, besides the document flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupsContext {
    /// `None` when no score is open.
    pub doc: Option<DocFlags>,
    /// `ObjTypeSel(doc, SYNCtype, 0) != NILINK`.
    pub note_sel: bool,
    /// `ObjTypeSel(doc, GRSYNCtype, 0) != NILINK`.
    pub gr_note_sel: bool,
}

/// Results from `FixBeamCommands`, `FixTupletCommands` and `FixOttavaCommands`.
/// Only used when the gate lets those routines run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupsSubState {
    pub beam: bool,
    pub break_beam: bool,
    pub flip_fractional: bool,
    pub tuplet: bool,
    pub fancy_tuplet: bool,
    pub ottava: bool,
}

/// Groups menu command codes (1-based positions, `NResourceID.h` `GM_*`).
pub mod cmd {
    pub const AUTOMATIC_BEAM: usize = 1;
    pub const BEAM: usize = 2;
    pub const BREAK_BEAM: usize = 3;
    pub const FLIP_FRACTIONAL: usize = 4;
    pub const TUPLET: usize = 6;
    pub const FANCY_TUPLET: usize = 7;
    pub const OTTAVA: usize = 9;
}

/// Result of the Groups gate for one context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupsMenuState {
    enabled: [Option<bool>; 10],
}

impl GroupsMenuState {
    /// `Some(true/false)` if the gate sets this item, `None` otherwise.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        self.enabled.get(command_code).copied().flatten()
    }
}

/// Compute the Groups menu state from selection facts. The beam, tuplet and
/// ottava routines run only when the gate lets them, as in OG.
pub fn groups_menu_state_from_facts(
    ctx: &GroupsContext,
    facts: &SelectionFacts,
) -> GroupsMenuState {
    groups_menu_state(ctx, Some(groups_command_state(facts).sub))
}

/// Compute the Groups menu state.
///
/// `sub` is the result of the beam, tuplet and ottava routines. It is `None`
/// when the gate returns early, so those items stay unset (the original leaves
/// them as they were).
pub fn groups_menu_state(ctx: &GroupsContext, sub: Option<GroupsSubState>) -> GroupsMenuState {
    let mut enabled = [None; 10];
    let disable_whole = !matches!(ctx.doc, Some(d) if !d.master_view && !d.is_clipboard);
    if disable_whole {
        return GroupsMenuState { enabled };
    }

    enabled[cmd::AUTOMATIC_BEAM] = Some(ctx.note_sel);

    if !ctx.note_sel {
        enabled[cmd::TUPLET] = Some(false);
        enabled[cmd::FANCY_TUPLET] = Some(false);
        if !ctx.gr_note_sel {
            enabled[cmd::BEAM] = Some(false);
            enabled[cmd::BREAK_BEAM] = Some(false);
            enabled[cmd::FLIP_FRACTIONAL] = Some(false);
            enabled[cmd::OTTAVA] = Some(false);
            return GroupsMenuState { enabled };
        }
    }

    if let Some(s) = sub {
        enabled[cmd::BEAM] = Some(s.beam);
        enabled[cmd::BREAK_BEAM] = Some(s.break_beam);
        enabled[cmd::FLIP_FRACTIONAL] = Some(s.flip_fractional);
        enabled[cmd::TUPLET] = Some(s.tuplet);
        enabled[cmd::FANCY_TUPLET] = Some(s.fancy_tuplet);
        enabled[cmd::OTTAVA] = Some(s.ottava);
    }

    GroupsMenuState { enabled }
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

    fn ctx(note_sel: bool, gr_note_sel: bool) -> GroupsContext {
        GroupsContext {
            doc: Some(score()),
            note_sel,
            gr_note_sel,
        }
    }

    fn all_on() -> GroupsSubState {
        GroupsSubState {
            beam: true,
            break_beam: true,
            flip_fractional: true,
            tuplet: true,
            fancy_tuplet: true,
            ottava: true,
        }
    }

    #[test]
    fn disabled_without_score_clipboard_or_master_page() {
        let none = GroupsContext {
            doc: None,
            note_sel: true,
            gr_note_sel: false,
        };
        assert_eq!(
            groups_menu_state(&none, Some(all_on())).is_enabled(cmd::BEAM),
            None
        );
        let clip = GroupsContext {
            doc: Some(DocFlags {
                is_clipboard: true,
                ..score()
            }),
            ..ctx(true, false)
        };
        assert_eq!(
            groups_menu_state(&clip, Some(all_on())).is_enabled(cmd::BEAM),
            None
        );
        let master = GroupsContext {
            doc: Some(DocFlags {
                master_view: true,
                ..score()
            }),
            ..ctx(true, false)
        };
        assert_eq!(
            groups_menu_state(&master, Some(all_on())).is_enabled(cmd::BEAM),
            None
        );
    }

    #[test]
    fn automatic_beam_follows_note_selection() {
        assert_eq!(
            groups_menu_state(&ctx(false, false), None).is_enabled(cmd::AUTOMATIC_BEAM),
            Some(false)
        );
        assert_eq!(
            groups_menu_state(&ctx(true, false), None).is_enabled(cmd::AUTOMATIC_BEAM),
            Some(true)
        );
    }

    #[test]
    fn no_notes_or_grace_notes_disables_the_group_commands() {
        let s = groups_menu_state(&ctx(false, false), Some(all_on()));
        assert_eq!(s.is_enabled(cmd::BEAM), Some(false));
        assert_eq!(s.is_enabled(cmd::TUPLET), Some(false));
        assert_eq!(s.is_enabled(cmd::OTTAVA), Some(false));
    }

    #[test]
    fn grace_notes_only_lets_the_tuplet_routine_decide() {
        // With no notes, the gate disables tuplets, but FixTupletCommands runs
        // afterwards in OG and may set them again. Until that routine is ported,
        // the caller-supplied sub result is authoritative here.
        let s = groups_menu_state(&ctx(false, true), Some(all_on()));
        assert_eq!(s.is_enabled(cmd::TUPLET), Some(true));
        let s = groups_menu_state(&ctx(false, true), Some(GroupsSubState::default()));
        assert_eq!(s.is_enabled(cmd::TUPLET), Some(false));
        assert_eq!(s.is_enabled(cmd::BEAM), Some(false));
    }

    #[test]
    fn notes_selected_passes_sub_results_through() {
        let sub = GroupsSubState {
            beam: true,
            ottava: false,
            ..GroupsSubState::default()
        };
        let s = groups_menu_state(&ctx(true, false), Some(sub));
        assert_eq!(s.is_enabled(cmd::BEAM), Some(true));
        assert_eq!(s.is_enabled(cmd::OTTAVA), Some(false));
    }

    #[test]
    fn facts_path_sets_tuplets_even_in_the_grace_only_case() {
        let facts = SelectionFacts {
            tupleable: true,
            ..SelectionFacts::default()
        };
        let s = groups_menu_state_from_facts(&ctx(false, true), &facts);
        assert_eq!(s.is_enabled(cmd::TUPLET), Some(true));
        assert_eq!(s.is_enabled(cmd::FANCY_TUPLET), Some(true));
    }

    #[test]
    fn sub_rules_are_left_unset_when_the_gate_returns_early() {
        let s = groups_menu_state(&ctx(false, false), None);
        assert_eq!(s.is_enabled(cmd::FLIP_FRACTIONAL), Some(false));
        let s = groups_menu_state(&ctx(true, false), None);
        assert_eq!(s.is_enabled(cmd::BEAM), None);
    }
}
