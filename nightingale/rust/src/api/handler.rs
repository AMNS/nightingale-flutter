// flutter_rust_bridge finds this by its name, and has it run the calls from Dart.

use crate::handler::{new, Handler};
use std::sync::LazyLock;

pub static FLUTTER_RUST_BRIDGE_HANDLER: LazyLock<Handler> = LazyLock::new(new);
