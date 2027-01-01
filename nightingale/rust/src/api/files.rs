// Bridge API: what a browser has instead of the system's files. The files are in memory, see
// nightingale_core::files. Elsewhere, none of this does anything.

/// A file that the engine has written
#[derive(Debug, Clone)]
pub struct WrittenDto {
    pub path: String,
    pub data: Vec<u8>,
}

/// Put a file where the engine can read it.
#[flutter_rust_bridge::frb(sync)]
pub fn put_file(path: String, data: Vec<u8>) {
    #[cfg(target_family = "wasm")]
    nightingale_core::files::put(path.as_ref(), data);
    #[cfg(not(target_family = "wasm"))]
    let _ = (path, data);
}

/// A file that was put here, or that the engine has written. `None` if there is none.
#[flutter_rust_bridge::frb(sync)]
pub fn read_kept(path: String) -> Option<Vec<u8>> {
    #[cfg(target_family = "wasm")]
    return nightingale_core::files::read(path.as_ref()).ok();
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = path;
        None
    }
}

/// Where the app keeps what is its own, such as the preferences
#[flutter_rust_bridge::frb(sync)]
pub fn own_folder() -> String {
    let place = nightingale_core::prefs::usual_place();
    let folder = place.as_deref().and_then(|p| p.parent());
    folder.map_or(String::new(), |f| f.to_string_lossy().into_owned())
}

/// The files that the engine has written since this was last called, to be downloaded.
#[flutter_rust_bridge::frb(sync)]
pub fn written_files() -> Vec<WrittenDto> {
    #[cfg(target_family = "wasm")]
    {
        use nightingale_core::{files, prefs};
        let ours = prefs::usual_place();
        let paths = files::take_written().into_iter();
        let paths = paths.filter(|p| Some(p) != ours.as_ref());
        let read = |path: std::path::PathBuf| {
            let data = files::read(&path).ok()?;
            let path = path.to_string_lossy().into_owned();
            Some(WrittenDto { path, data })
        };
        paths.filter_map(read).collect()
    }
    #[cfg(not(target_family = "wasm"))]
    Vec::new()
}

/// Open a page of the web in another tab.
#[flutter_rust_bridge::frb(sync)]
pub fn open_tab(address: String) {
    #[cfg(target_family = "wasm")]
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target(&address, "_blank");
    }
    #[cfg(not(target_family = "wasm"))]
    let _ = address;
}

/// Whether this is a page in a browser's tab, and not in a window of its own, as when it is
/// installed.
#[flutter_rust_bridge::frb(sync)]
pub fn is_in_tab() -> bool {
    #[cfg(target_family = "wasm")]
    return web_sys::window()
        .and_then(|w| w.match_media("(display-mode: browser)").ok()?)
        .is_some_and(|m| m.matches());
    #[cfg(not(target_family = "wasm"))]
    false
}

/// Whether this browser has Web MIDI
#[flutter_rust_bridge::frb(sync)]
pub fn has_midi() -> bool {
    #[cfg(target_family = "wasm")]
    return crate::keyboard::is_possible();
    #[cfg(not(target_family = "wasm"))]
    true
}

/// Bring back the preferences that the browser has kept, and have it keep later ones. Also have
/// it ask before the page is closed with changes that haven't been saved.
#[cfg(target_family = "wasm")]
pub(crate) fn begin(has_changes: fn() -> bool) {
    use nightingale_core::{files, prefs};
    use std::path::Path;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;

    // None if the user lets sites keep nothing
    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }
    fn keep(path: &Path, bytes: &[u8]) {
        if prefs::usual_place().as_deref() != Some(path) {
            return;
        }
        let (name, text) = (path.to_string_lossy(), String::from_utf8_lossy(bytes));
        if let Some(storage) = storage() {
            let _ = storage.set_item(&format!("nightingale{name}"), &text);
        }
    }

    if let Some(place) = prefs::usual_place() {
        let name = format!("nightingale{}", place.to_string_lossy());
        let kept = storage().and_then(|s| s.get_item(&name).ok()?);
        if let Some(text) = kept {
            files::put(&place, text.into_bytes());
        }
    }
    files::on_write(keep);

    // Rust can't go on after this in a browser: nothing would do anything, and not say why.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        if let Some(window) = web_sys::window() {
            let _ = window.alert_with_message(
                "Nightingale has made a mistake and can't go on. Load the page again. Changes \
                 that were not saved are lost, sorry.",
            );
        }
    }));

    let ask = Closure::<dyn FnMut(_)>::new(move |event: web_sys::Event| {
        if has_changes() {
            event.prevent_default();
        }
    });
    if let Some(window) = web_sys::window() {
        window.set_onbeforeunload(Some(ask.as_ref().unchecked_ref()));
    }
    // For as long as the page is there
    ask.forget();
}
