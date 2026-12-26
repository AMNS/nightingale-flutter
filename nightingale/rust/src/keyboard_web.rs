//! MIDI keyboards in a browser: none, for now. See keyboard.rs.

/// Messages, and when they came
pub type Messages = Vec<(f64, Vec<u8>)>;

pub fn open() -> Result<(), String> {
    Err("Nightingale can't record from MIDI in a browser yet.".into())
}

pub fn close() {}

pub fn now() -> f64 {
    0.0
}

pub fn has_messages() -> bool {
    false
}

pub fn take() -> (f64, Messages) {
    (0.0, Vec::new())
}
