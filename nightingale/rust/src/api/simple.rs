#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    // In a browser this would have everything that libraries log, which is slow. Panics are
    // told without it.
    #[cfg(not(target_family = "wasm"))]
    flutter_rust_bridge::setup_default_user_utils();
}
