//! MusicXML 4.0 import/export for Nightingale scores.
//!
//! Export: walks an InterpretedScore and produces a valid MusicXML file.
//! Import: reads a MusicXML file (`Editor::open_musicxml`) as a Notelist, which becomes a score
//! as others do, and then adds what Notelists don't have.

pub mod export;
pub(crate) mod file;
mod harmony;
pub(crate) mod import;
pub(crate) mod xml;

pub use export::export_musicxml;
pub use file::is_musicxml;
