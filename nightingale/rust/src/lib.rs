pub mod api;
#[cfg_attr(target_family = "wasm", path = "audio_web.rs")]
mod audio;
mod frb_generated;
mod handler;
#[cfg_attr(target_family = "wasm", path = "keyboard_web.rs")]
mod keyboard;
