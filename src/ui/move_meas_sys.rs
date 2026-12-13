//! Enable state for the Score menu's Move Measures and Move System items.
//!
//! Port of `FixMoveMeasSys` (OG `CFilesBoth/Menu.cp`, lines 2637-2699) and
//! `DisableSMMove` (2629-2635). The original walks the object list to answer
//! layout questions (same system, first measure in system, last used measure,
//! first system in page). Those walks need the score, so the caller answers
//! them and passes the results in `MoveFacts`.

use super::score_menu::cmd;

/// Answers to the layout questions `FixMoveMeasSys` asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MoveFacts {
    /// `doc->masterView`.
    pub master_view: bool,
    /// `SameSystem(doc->selStartL, LeftLINK(doc->selEndL))`.
    pub same_system: bool,
    /// `sysL = LSSearch(selStartL, SYSTEMtype, GO_LEFT)` is not NILINK.
    pub sys_found: bool,
    /// The start measure was found and its system is linked (`startBarL && LinkLSYS(sysL)!=NILINK`).
    pub start_bar_linked: bool,
    /// `beforeFirst`: the selection starts before the first measure.
    pub before_first: bool,
    /// `FirstMeasInSys(startBarL)`.
    pub first_meas_in_sys: bool,
    /// `IsAfter(sysL, startBarL)`.
    pub sys_after_start: bool,
    /// The measure after the start measure is in the same system.
    pub meas_after_sel_start: bool,
    /// The end measure was found (`endBarL`).
    pub end_bar_found: bool,
    /// `IsLastUsedMeasInSys(doc, endBarL)`.
    pub meas_sys_end: bool,
    /// `FirstSysInPage(sysL)`.
    pub first_sys_in_page: bool,
    /// The page has a previous page (`LinkLPAGE(pageL) != NILINK`).
    pub page_has_prev: bool,
    /// `IsLastSysInPage(sysL)`.
    pub last_sys_in_page: bool,
    /// The page has a next page (`LinkRPAGE(pageL) != NILINK`).
    pub page_has_next: bool,
}

/// Enable state for the four Move items. Each is always set once the
/// function runs. `FixMoveMeasSys` either sets all four or disables all four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveMeasSysState {
    pub move_meas_up: bool,
    pub move_meas_down: bool,
    pub move_system_up: bool,
    pub move_system_down: bool,
}

impl MoveMeasSysState {
    /// Look up a Score menu item code. Returns `None` for other items.
    pub fn is_enabled(&self, command_code: usize) -> Option<bool> {
        match command_code {
            cmd::MOVE_MEAS_UP => Some(self.move_meas_up),
            cmd::MOVE_MEAS_DOWN => Some(self.move_meas_down),
            cmd::MOVE_SYSTEM_UP => Some(self.move_system_up),
            cmd::MOVE_SYSTEM_DOWN => Some(self.move_system_down),
            _ => None,
        }
    }
}

const ALL_OFF: MoveMeasSysState = MoveMeasSysState {
    move_meas_up: false,
    move_meas_down: false,
    move_system_up: false,
    move_system_down: false,
};

/// Compute the Move items for one selection.
pub fn move_meas_sys_state(f: &MoveFacts) -> MoveMeasSysState {
    // DisableSMMove on master page, or when the selection spans systems, or when
    // there is no system to the left of the selection.
    if f.master_view || !f.same_system || !f.sys_found {
        return ALL_OFF;
    }

    // Move Measures Up: the start measure is not the first system's first
    // measure, there is a later measure in the same system, and the selection
    // is not before the first measure.
    let move_meas_up = f.start_bar_linked
        && !f.before_first
        && f.first_meas_in_sys
        && f.sys_after_start
        && f.meas_after_sel_start;

    // Move Measures Down: the end measure is the last used measure in its system.
    let move_meas_down = !f.before_first && f.end_bar_found && f.meas_sys_end;

    // Move System Up and Down depend on where the system sits in its page.
    let move_system_up = f.first_sys_in_page && f.page_has_prev;
    let move_system_down = f.last_sys_in_page && f.page_has_next;

    MoveMeasSysState {
        move_meas_up,
        move_meas_down,
        move_system_up,
        move_system_down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_system() -> MoveFacts {
        MoveFacts {
            same_system: true,
            sys_found: true,
            ..MoveFacts::default()
        }
    }

    #[test]
    fn master_page_disables_all() {
        let f = MoveFacts {
            master_view: true,
            ..in_system()
        };
        let s = move_meas_sys_state(&f);
        assert_eq!(s, ALL_OFF);
    }

    #[test]
    fn selection_spanning_systems_disables_all() {
        let f = MoveFacts {
            same_system: false,
            ..in_system()
        };
        assert_eq!(move_meas_sys_state(&f), ALL_OFF);
    }

    #[test]
    fn no_system_to_the_left_disables_all() {
        let f = MoveFacts {
            sys_found: false,
            ..in_system()
        };
        assert_eq!(move_meas_sys_state(&f), ALL_OFF);
    }

    #[test]
    fn move_measures_up_needs_a_later_measure_in_the_system() {
        let base = MoveFacts {
            start_bar_linked: true,
            first_meas_in_sys: true,
            sys_after_start: true,
            ..in_system()
        };
        assert!(!move_meas_sys_state(&base).move_meas_up);
        let ok = MoveFacts {
            meas_after_sel_start: true,
            ..base
        };
        assert!(move_meas_sys_state(&ok).move_meas_up);
        let before = MoveFacts {
            before_first: true,
            ..ok
        };
        assert!(!move_meas_sys_state(&before).move_meas_up);
    }

    #[test]
    fn move_measures_down_needs_the_last_used_measure() {
        let f = MoveFacts {
            end_bar_found: true,
            meas_sys_end: true,
            ..in_system()
        };
        assert!(move_meas_sys_state(&f).move_meas_down);
        let not_last = MoveFacts {
            meas_sys_end: false,
            ..f
        };
        assert!(!move_meas_sys_state(&not_last).move_meas_down);
    }

    #[test]
    fn move_system_up_and_down_follow_the_page() {
        let first = MoveFacts {
            first_sys_in_page: true,
            page_has_prev: true,
            ..in_system()
        };
        let s = move_meas_sys_state(&first);
        assert!(s.move_system_up);
        assert!(!s.move_system_down);

        let first_of_score = MoveFacts {
            first_sys_in_page: true,
            page_has_prev: false,
            ..in_system()
        };
        assert!(!move_meas_sys_state(&first_of_score).move_system_up);

        let last = MoveFacts {
            last_sys_in_page: true,
            page_has_next: true,
            ..in_system()
        };
        assert!(move_meas_sys_state(&last).move_system_down);
    }

    #[test]
    fn is_enabled_maps_score_menu_codes() {
        let s = move_meas_sys_state(&MoveFacts {
            end_bar_found: true,
            meas_sys_end: true,
            ..in_system()
        });
        assert_eq!(s.is_enabled(cmd::MOVE_MEAS_DOWN), Some(true));
        assert_eq!(s.is_enabled(cmd::MOVE_MEAS_UP), Some(false));
        assert_eq!(s.is_enabled(cmd::RESPACE), None);
    }
}
