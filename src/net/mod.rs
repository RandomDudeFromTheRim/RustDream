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
pub mod messages;
pub mod resource;
pub mod server;
pub mod tg_login;
pub mod view;
pub mod wire;
pub mod world;
