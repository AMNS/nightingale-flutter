//! What a score sounds like: Standard MIDI Files, and playing it.
//!
//! Playing needs no MIDI device or synthesizer of the system's, so it is the same
//! everywhere. [`performance`] says which notes sound when, and [`player`] turns them into
//! samples with [`synth`]. The front end only has to pass those on to the speakers.

pub mod align;

pub mod dynamics;
pub mod export;
pub mod feathers;
pub mod glide;
pub mod graces;
pub mod import;
pub mod kept;
pub mod live;
pub mod map;
pub mod ornaments;
pub mod performance;
pub mod player;
pub mod recording;
pub mod repeats;
#[cfg(not(target_family = "wasm"))]
pub mod sound_file;
pub mod swell;
pub mod synth;
pub mod techniques;
pub(crate) mod tempi;

#[cfg(test)]
mod performance_tests;

pub use export::{export_to_midi, MidiExporter};
