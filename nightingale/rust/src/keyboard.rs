//! Listens to MIDI keyboards, the same way on every system.

use crate::audio;
use midir::{Ignore, MidiInput, MidiInputConnection};
use nightingale_core::edit::record::{key_event, KeyEvent};
use nightingale_core::midi::player::Request;
use nightingale_core::prefs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

const NAME: &str = "Nightingale";

/// Messages, and when they came, in milliseconds since the keyboards were opened.
pub type Messages = Vec<(f64, Vec<u8>)>;

struct Keyboards {
    _open: Vec<MidiInputConnection<()>>,
    since: Instant,
    messages: Arc<Mutex<Messages>>,
}

static KEYBOARDS: Mutex<Option<Keyboards>> = Mutex::new(None);

/// Whether there is one that only `pretend` plays
static PRETENDED: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn hear(message: &[u8], since: Instant, messages: &Mutex<Messages>) {
    let Some(event) = key_event(message) else {
        return;
    };
    let now = since.elapsed().as_secs_f64() * 1000.0;
    lock(messages).push((now, message.to_vec()));
    if prefs::with(|p| p.recording.thru) {
        audio::request(match event {
            KeyEvent::Down(k) => Request::Thru(k.number, Some(k.velocity)),
            KeyEvent::Up(key) => Request::Thru(key, None),
        });
    }
}

/// For tests, on computers without a MIDI keyboard: from now on there is one, and it sends this.
pub fn pretend(message: &[u8]) {
    PRETENDED.store(true, Ordering::Relaxed);
    let open = lock(&KEYBOARDS);
    let since = open.as_ref().map(|k| (k.since, k.messages.clone()));
    drop(open);
    if let Some((since, messages)) = since {
        hear(message, since, &messages);
    }
}

/// Listen to all keyboards that are connected.
///
/// OG has the user choose one. On a Mac this must be called on the main thread, or it will
/// not hear of a keyboard that is plugged in later.
pub fn open() -> Result<(), String> {
    close();
    let since = Instant::now();
    let messages = Arc::new(Mutex::new(Messages::new()));
    let open = match connect(since, &messages) {
        Err(_) if PRETENDED.load(Ordering::Relaxed) => Vec::new(),
        connected => connected?,
    };
    *lock(&KEYBOARDS) = Some(Keyboards {
        _open: open,
        since,
        messages,
    });
    Ok(())
}

/// Returns why, if there is none.
fn connect(
    since: Instant,
    messages: &Arc<Mutex<Messages>>,
) -> Result<Vec<MidiInputConnection<()>>, String> {
    let failed = |e: String| format!("Nightingale can't record from MIDI: {e}.");
    let ports = MidiInput::new(NAME).map_err(|e| failed(e.to_string()))?;
    let (mut opened, mut problem) = (Vec::new(), None);
    for port in ports.ports() {
        // Linux has one that only sends back what is sent to it.
        let is_keyboard = |name: String| !name.starts_with("Midi Through");
        if !ports.port_name(&port).is_ok_and(is_keyboard) {
            continue;
        }
        let mut input = MidiInput::new(NAME).map_err(|e| failed(e.to_string()))?;
        input.ignore(Ignore::All);
        let messages = messages.clone();
        let heard = move |_: u64, message: &[u8], _: &mut ()| hear(message, since, &messages);
        match input.connect(&port, NAME, heard, ()) {
            Ok(connection) => opened.push(connection),
            Err(e) => problem = Some(e.to_string()),
        }
    }
    match (opened.is_empty(), problem) {
        (false, _) => Ok(opened),
        (true, Some(e)) => Err(failed(e)),
        (true, None) => Err(
            "There is no MIDI keyboard connected. Connect one, or turn it on, and try again."
                .into(),
        ),
    }
}

/// Stop listening.
pub fn close() {
    // Closing may wait for a message that is being heard, so not while it is locked.
    let open = lock(&KEYBOARDS).take();
    if open.is_some() {
        drop(open);
        for key in 0..128 {
            audio::request(Request::Thru(key, None));
        }
    }
}

/// Milliseconds since the keyboards were opened
pub fn now() -> f64 {
    let open = lock(&KEYBOARDS);
    let since = open.as_ref().map(|k| k.since);
    since.map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0)
}

pub fn has_messages() -> bool {
    let open = lock(&KEYBOARDS);
    open.as_ref().is_some_and(|k| !lock(&k.messages).is_empty())
}

/// What time it is now, and what has come since this was last called.
pub fn take() -> (f64, Messages) {
    let open = lock(&KEYBOARDS);
    let Some(k) = open.as_ref() else {
        return (0.0, Vec::new());
    };
    let messages = std::mem::take(&mut *lock(&k.messages));
    (k.since.elapsed().as_secs_f64() * 1000.0, messages)
}
