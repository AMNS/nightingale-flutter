//! Enable state and labels for the beam, tuplet and ottava items in the Groups menu.
//!
//! Port of `FixBeamCommands` (OG `CFilesBoth/Menu.cp`, lines 2851-2927),
//! `FixTupletCommands` (2928-2988) and `FixOttavaCommands` (2989-3050).
//!
//! Each routine sets its items on every path, so the results here replace
//! the gate's own sub-state. The selection scans and beamable/tuplable counts
//! depend on the score, so the caller computes them as `SelectionFacts`.

use super::groups_menu::GroupsSubState;

/// Facts the three routines read from the score. Each one is a single boolean
/// that the caller computes with the same scan the original uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelectionFacts {
    /// A selected note is beamed (`hasBeam`).
    pub has_beam: bool,
    /// A selected grace note is beamed (`hasGRBeam`).
    pub has_gr_beam: bool,
    /// Some voice has more than one beamable note in the range, honouring
    /// the `beforeFirst` rule (`nBeamable > 1 || nGRBeamable > 1`).
    pub beamable: bool,
    /// A selected note is in a tuplet (`hasTuplet`).
    pub has_tuplet: bool,
    /// The selection range contains a measure (`MeasureTYPE`).
    pub crosses_measure: bool,
    /// Some voice has a tuplable range (`tupleNum >= 2`), honouring `beforeFirst`.
    pub tupleable: bool,
    /// `continSel`: the caller allows octave signs.
    pub continuous_sel: bool,
    /// A selected note or grace note is inside an octave sign (`hasOttava`).
    pub has_ottava: bool,
    /// Some staff can take a new octave sign (`ottavaNum > 0` after the staff loop).
    pub ottava_creatable: bool,
}

/// Label for the Beam item. OG sets it to "Unbeam Notes" or "Beam Notes".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeamLabel {
    Unbeam,
    Beam,
    /// The item is disabled; the label is left as it was.
    Unchanged,
}

/// Label for the Tuplet item. OG sets it to "Remove Tuplet" or "Create Tuplet".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TupletLabel {
    Remove,
    Create,
    Unchanged,
}

/// Label for the Ottava item. OG sets it to "Remove Octave Sign" or "Create Octave Sign".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OttavaLabel {
    Remove,
    Create,
    Unchanged,
}

/// Result of the three routines for one selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupsCommandState {
    pub sub: GroupsSubState,
    pub beam_label: BeamLabel,
    pub tuplet_label: TupletLabel,
    pub ottava_label: OttavaLabel,
}

/// Compute the beam, tuplet and ottava items from the selection facts.
pub fn groups_command_state(f: &SelectionFacts) -> GroupsCommandState {
    // FixBeamCommands. Break Beam and Flip Fractional follow hasBeam. Beam is
    // disabled first, then enabled as Unbeam or Beam, or left disabled.
    let (beam, beam_label) = if f.has_beam || f.has_gr_beam {
        (true, BeamLabel::Unbeam)
    } else if f.beamable {
        (true, BeamLabel::Beam)
    } else {
        (false, BeamLabel::Unchanged)
    };

    // FixTupletCommands. Every path sets both items.
    let (tuplet, fancy, tuplet_label) = if f.has_tuplet {
        (true, false, TupletLabel::Remove)
    } else if f.crosses_measure {
        (false, false, TupletLabel::Unchanged)
    } else if f.tupleable {
        (true, true, TupletLabel::Create)
    } else {
        (false, false, TupletLabel::Unchanged)
    };

    // FixOttavaCommands. Without continSel the item is disabled.
    let (ottava, ottava_label) = if !f.continuous_sel {
        (false, OttavaLabel::Unchanged)
    } else if f.has_ottava {
        (true, OttavaLabel::Remove)
    } else if f.ottava_creatable {
        (true, OttavaLabel::Create)
    } else {
        (false, OttavaLabel::Unchanged)
    };

    GroupsCommandState {
        sub: GroupsSubState {
            beam,
            break_beam: f.has_beam,
            flip_fractional: f.has_beam,
            tuplet,
            fancy_tuplet: fancy,
            ottava,
        },
        beam_label,
        tuplet_label,
        ottava_label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beamed_notes_offer_unbeam_and_break_beam() {
        let s = groups_command_state(&SelectionFacts {
            has_beam: true,
            ..SelectionFacts::default()
        });
        assert!(s.sub.beam);
        assert!(s.sub.break_beam);
        assert!(s.sub.flip_fractional);
        assert_eq!(s.beam_label, BeamLabel::Unbeam);
    }

    #[test]
    fn beamed_grace_notes_offer_unbeam_without_break_beam() {
        let s = groups_command_state(&SelectionFacts {
            has_gr_beam: true,
            ..SelectionFacts::default()
        });
        assert!(s.sub.beam);
        assert!(!s.sub.break_beam);
        assert_eq!(s.beam_label, BeamLabel::Unbeam);
    }

    #[test]
    fn unbeamed_but_beamable_offers_beam() {
        let s = groups_command_state(&SelectionFacts {
            beamable: true,
            ..SelectionFacts::default()
        });
        assert!(s.sub.beam);
        assert!(!s.sub.break_beam);
        assert_eq!(s.beam_label, BeamLabel::Beam);
    }

    #[test]
    fn nothing_beamed_or_beamable_disables_beam() {
        let s = groups_command_state(&SelectionFacts::default());
        assert!(!s.sub.beam);
        assert_eq!(s.beam_label, BeamLabel::Unchanged);
    }

    #[test]
    fn tuplets_remove_when_selected_and_create_when_tupleable() {
        let removing = groups_command_state(&SelectionFacts {
            has_tuplet: true,
            ..SelectionFacts::default()
        });
        assert!(removing.sub.tuplet);
        assert!(!removing.sub.fancy_tuplet);
        assert_eq!(removing.tuplet_label, TupletLabel::Remove);

        let creating = groups_command_state(&SelectionFacts {
            tupleable: true,
            ..SelectionFacts::default()
        });
        assert!(creating.sub.tuplet);
        assert!(creating.sub.fancy_tuplet);
        assert_eq!(creating.tuplet_label, TupletLabel::Create);
    }

    #[test]
    fn measure_boundary_blocks_tuplets_even_when_tupleable() {
        let s = groups_command_state(&SelectionFacts {
            crosses_measure: true,
            tupleable: true,
            ..SelectionFacts::default()
        });
        assert!(!s.sub.tuplet);
        assert!(!s.sub.fancy_tuplet);
    }

    #[test]
    fn ottava_needs_continuous_selection() {
        let s = groups_command_state(&SelectionFacts {
            ottava_creatable: true,
            continuous_sel: false,
            ..SelectionFacts::default()
        });
        assert!(!s.sub.ottava);
        let s = groups_command_state(&SelectionFacts {
            ottava_creatable: true,
            continuous_sel: true,
            ..SelectionFacts::default()
        });
        assert!(s.sub.ottava);
        assert_eq!(s.ottava_label, OttavaLabel::Create);
    }

    #[test]
    fn ottava_removal_takes_priority_over_creation() {
        let s = groups_command_state(&SelectionFacts {
            continuous_sel: true,
            has_ottava: true,
            ottava_creatable: true,
            ..SelectionFacts::default()
        });
        assert!(s.sub.ottava);
        assert_eq!(s.ottava_label, OttavaLabel::Remove);
    }
}
