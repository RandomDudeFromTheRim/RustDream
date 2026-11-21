//! BYOND wire protocol, server side.
//!
//! The formats here mirror `toomykins/fugue`'s `net/` and `proto/` modules so that
//! both Fugue and stock DreamSeeker can connect to this server.
//!
//! Wire summary (from Fugue's `net/frame.h`):
//!   s2c: [type u16 BE][len u16 BE][body]
//!   c2s: [seq u16 BE][type u16 BE][len u16 BE][body]
//!   extended escape (either direction): [00a0][0006][realType u16 BE][realLen u32 BE][body]
//!
//! Frame bodies after the handshake are encrypted with the self-keying additive
//! stream cipher in `cipher.rs`. The handshake reply is encrypted with the base
//! session key; all later frames use K_login.

pub mod appearance;
pub mod bytes;
pub mod cipher;
pub mod frame;
pub mod handshake;
pub mod ids;
pub mod messages;
pub mod resource;
pub mod server;
pub mod view;
pub mod wire;
pub mod world;

/// `RUSTYOND_WIRE_LOG` tracing, by category. The variable holds a comma list of
/// `net` (frames and per-client events), `ui` (outbound browse/output/winset,
/// topics, verbs, mouse) and `map` (every map, journal and visual mutation: one
/// line per turf change, millions during a /tg/station boot). `1` means
/// `net,ui`; `all` adds `map`.
pub fn trace(category: &str) -> bool {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<Vec<String>> = OnceLock::new();
    let enabled = ENABLED.get_or_init(|| {
        let Some(value) = std::env::var_os("RUSTYOND_WIRE_LOG") else { return Vec::new() };
        let value = value.to_string_lossy().to_ascii_lowercase();
        let list: Vec<String> = match value.trim() {
            "all" => vec!["net".into(), "ui".into(), "map".into()],
            "" | "1" => vec!["net".into(), "ui".into()],
            other => other.split(',').map(|s| s.trim().to_string()).collect(),
        };
        list
    });
    enabled.iter().any(|c| c == category)
}
