//! Notelist (.nl) parser module.
//!
//! Parses text-based Notelist files (V1 and V2 format) that serve as a
//! human-readable representation of Nightingale scores. Used as a test oracle
//! to validate binary .ngl file parsing.
//!
//! ## Format
//!
//! Notelist V2 format is line-based with key=value pairs:
//! - Header: `%%Notelist-V2 file='<name>' partstaves=<n> <staves...> startmeas=<n>`
//! - Records: N (note), R (rest), G (grace note), / (barline), C (clef),
//!   K (key sig), T (time sig), D (dynamic), A (text), M (tempo), P (tuplet),
//!   B (beam), % (comment)

pub mod editable;
pub mod parser;
pub mod save;
pub mod to_score;

pub use parser::{parse_notelist, Notelist, NotelistRecord, ParseError};
pub use to_score::{notelist_to_score, notelist_to_score_with_config, NotelistLayoutConfig};
// Re-export LayoutConfig so callers can construct NotelistLayoutConfig's layout field.
pub use crate::layout::LayoutConfig;
// Pitch/accidental re-exports: canonical location is now crate::pitch_utils,
// but kept here for backward compatibility with existing callers.
pub use crate::pitch_utils::{
    clef_middle_c_half_ln, nl_midi_to_half_ln, AC_DBLFLAT, AC_DBLSHARP, AC_FLAT, AC_NATURAL,
    AC_SHARP,
};
