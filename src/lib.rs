//! Nightingale music notation engine — Rust port.
//!
//! Ported from the C++ codebase at <https://github.com/AMNS/Nightingale>
//! (branch: `develop`, commit 969e320).
//!
//! This crate provides:
//! - Binary .ngl file reading (N103/N105 formats)
//! - Score data model (object list with typed heaps)
//! - Engraving algorithms (beams, slurs, spacing, etc.)
//! - Platform-agnostic rendering commands
//!
//! See CLAUDE.md for architecture decisions and porting plan.
//! See PROGRESS.md for current status and next steps.

/// Safe stderr logging that won't panic on broken pipe (release .app bundles).
/// Use this instead of `eprintln!` in any code that may run from the Flutter bridge.
#[macro_export]
macro_rules! log_debug {
    ($($arg:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

pub mod accidentals;
pub mod basic_types;
pub mod beam;
pub mod chord_frame;
pub mod comparison;
pub mod context;
pub mod copedent;
pub mod defs;
pub mod doc_types;
pub mod draw;
pub mod drums;
pub mod duration;
pub mod edit;
pub mod files;
pub mod follow;
pub mod guitar_pro;
pub mod harp;
pub mod layout;
pub mod limits;
pub mod meter;
pub mod midi;
pub mod music_font;
pub mod musicxml;
pub mod ngl;
pub mod noteheads;
pub mod notelist;
pub mod obj_types;
pub mod objects;
pub mod og_render;
pub mod omr;
pub mod ornaments;
pub mod pitch_utils;
pub mod prefs;
pub mod render;
mod repeat_measures;
pub mod respace;
pub(crate) mod smufl;
pub mod space_time;
pub mod tablature;
pub mod time_stamps;
mod tremolo_pairs;
pub mod ui;
pub mod utility;

#[cfg(test)]
mod test_scores;
