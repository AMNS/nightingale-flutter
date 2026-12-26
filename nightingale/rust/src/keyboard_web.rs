//! Listens to MIDI keyboards in a browser that has Web MIDI. See keyboard.rs.

use crate::audio;
use nightingale_core::edit::record::{key_event, KeyEvent};
use nightingale_core::midi::player::Request;
use nightingale_core::prefs;
use std::cell::RefCell;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{MidiAccess, MidiInput, MidiMessageEvent};

/// Messages, and when they came, in milliseconds on the page's clock.
pub type Messages = Vec<(f64, Vec<u8>)>;

#[derive(Default)]
struct Keyboards {
    /// What the browser gives once the user has allowed it
    access: Option<MidiAccess>,
    open: bool,
    messages: Messages,
}

thread_local! {
    static KEYBOARDS: RefCell<Keyboards> = RefCell::default();
    static HEARD: Closure<dyn FnMut(MidiMessageEvent)> = Closure::new(heard);
}

const NONE_HERE: &str = "This browser can't use MIDI keyboards. Chrome, Edge and Firefox can, on \
     a computer. Safari can't, and nor can browsers on an iPhone or iPad. The Nightingale \
     application can too.";
const NOT_ALLOWED: &str = "The browser doesn't let Nightingale use MIDI keyboards. Allow it in \
     the browser's settings for this page, and try again.";

/// Whether the browser has Web MIDI
pub fn is_possible() -> bool {
    let name = JsValue::from("requestMIDIAccess");
    let navigator = web_sys::window().map(|w| w.navigator());
    navigator.is_some_and(|n| js_sys::Reflect::has(&n, &name).unwrap_or(false))
}

/// Have the browser ask the user whether this page may use MIDI. Returns the text of an alert
/// if it may not, or empty.
pub async fn allow() -> String {
    if KEYBOARDS.with_borrow(|k| k.access.is_some()) {
        return String::new();
    }
    let Some(navigator) = web_sys::window().map(|w| w.navigator()) else {
        return NONE_HERE.into();
    };
    if !is_possible() {
        return NONE_HERE.into();
    }
    let asked = navigator.request_midi_access().map(JsFuture::from);
    let answer = match asked {
        Ok(asked) => asked.await,
        Err(e) => Err(e),
    };
    let Ok(access) = answer.map(|a| a.unchecked_into::<MidiAccess>()) else {
        return NOT_ALLOWED.into();
    };
    // One that is plugged in later
    let changed = Closure::<dyn FnMut()>::new(|| {
        KEYBOARDS.with_borrow(|k| {
            if k.open {
                k.listen(true);
            }
        })
    });
    access.set_onstatechange(Some(changed.as_ref().unchecked_ref()));
    changed.forget();
    KEYBOARDS.with_borrow_mut(|k| k.access = Some(access));
    String::new()
}

impl Keyboards {
    /// Listen to all keyboards, or to none. Returns how many there are.
    fn listen(&self, on: bool) -> usize {
        let Some(access) = &self.access else {
            return 0;
        };
        // It is like a JavaScript Map.
        let inputs = access.inputs().unchecked_into::<js_sys::Map>();
        let mut count = 0;
        for input in inputs.values().into_iter().flatten() {
            let input = input.unchecked_into::<MidiInput>();
            // Linux has one that only sends back what is sent to it.
            if (input.name()).is_some_and(|n| n.starts_with("Midi Through")) {
                continue;
            }
            count += 1;
            HEARD.with(|heard| {
                input.set_onmidimessage(on.then(|| heard.as_ref().unchecked_ref()));
            });
        }
        count
    }
}

fn heard(message: MidiMessageEvent) {
    let Ok(data) = message.data() else {
        return;
    };
    let Some(event) = key_event(&data) else {
        return;
    };
    KEYBOARDS.with_borrow_mut(|k| k.messages.push((message.time_stamp(), data)));
    if prefs::with(|p| p.recording.thru) {
        audio::request(match event {
            KeyEvent::Down(k) => Request::Thru(k.number, Some(k.velocity)),
            KeyEvent::Up(key) => Request::Thru(key, None),
        });
    }
}

/// Listen to all keyboards that are connected, after `allow`.
pub fn open() -> Result<(), String> {
    close();
    KEYBOARDS.with_borrow_mut(|k| {
        if k.listen(true) == 0 {
            return Err(
                "There is no MIDI keyboard connected. Connect one, or turn it on, and \
                        try again."
                    .into(),
            );
        }
        k.open = true;
        Ok(())
    })
}

/// Stop listening.
pub fn close() {
    let was_open = KEYBOARDS.with_borrow_mut(|k| {
        k.listen(false);
        k.messages.clear();
        std::mem::take(&mut k.open)
    });
    if was_open {
        for key in 0..128 {
            audio::request(Request::Thru(key, None));
        }
    }
}

pub fn now() -> f64 {
    audio::page_time()
}

pub fn has_messages() -> bool {
    KEYBOARDS.with_borrow(|k| !k.messages.is_empty())
}

/// What time it is now, and what has come since this was last called.
pub fn take() -> (f64, Messages) {
    let messages = KEYBOARDS.with_borrow_mut(|k| std::mem::take(&mut k.messages));
    (now(), messages)
}
