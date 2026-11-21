//! World shutdown and the login verdicts the engine takes from DM procs.
//!
//! `del world`, `shutdown()` (opcode 0x05d, or 0x0b6 with a null address) and
//! the built-in `world/Del` behind `..()` all ask for a shutdown, as DD's
//! `ShutdownWorld` does: the request is recorded and the calling proc carries
//! on. The shutdown itself runs at the next scheduler pass: `world/Del` is
//! called once, then the process ends (the serve loop closes its links first).

use super::state::*;
use std::cell::Cell;

#[derive(Default)]
pub(crate) struct WorldLifecycle {
    shutdown: Cell<bool>,
    /// `world/Del` already ran for this shutdown.
    del_ran: Cell<bool>,
    /// The network serve loop ends the world itself (it closes links first).
    serve_loop: Cell<bool>,
}

/// What `world/IsBanned` decided for a login (DD's `CheckBans_Finish`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BanVerdict {
    Allow,
    /// Refuse; the text, when present, follows "Banned by host: ".
    Deny(Option<String>),
}

impl Vm<'_> {
    /// DD's `ShutdownWorld`: idempotent, deferred to the next scheduler pass.
    pub(crate) fn request_shutdown(&self) {
        self.lifecycle.shutdown.set(true);
    }

    pub(crate) fn shutdown_pending(&self) -> bool {
        self.lifecycle.shutdown.get()
    }

    /// Run `world/Del` for the pending shutdown, once. It may not hold the
    /// shutdown up: a `world/Del` that sleeps is left behind (DD instead lets
    /// it sleep for up to 30 seconds).
    pub(crate) fn run_world_del(&self) {
        if self.lifecycle.del_ran.replace(true) {
            return;
        }
        let Some(proc) = self.world_proc("Del") else { return };
        let suspended = self.suspended.replace(false);
        if let Err(error) = self.call_as(proc, Vec::new(), 0, WORLD, Val::null()) {
            eprintln!("world/Del error: {error}");
        }
        if self.suspended.get() {
            eprintln!("[rustyond] world/Del slept; the shutdown does not wait for it (dd.exe waits up to 30 s)");
        }
        self.suspended.set(suspended);
    }

    /// The network serve loop takes over shutting down (`shutdown_pending`).
    pub(crate) fn hand_shutdown_to_serve_loop(&self) {
        self.lifecycle.serve_loop.set(true);
    }

    /// Headless runs end the process once the shutdown's `world/Del` ran.
    /// The serve loop handles its own shutdown (it closes the links first).
    pub(crate) fn finish_headless_shutdown(&self) {
        if !self.shutdown_pending() || self.lifecycle.serve_loop.get() {
            return;
        }
        self.run_world_del();
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        std::process::exit(0);
    }

    /// The built-in `/world` procs reached through `..()` or a call with no
    /// DM override, where rustyond implements them.
    pub(crate) fn world_builtin(&self, name: &str, src: Val) -> Option<Result<Val, String>> {
        if src != WORLD {
            return None;
        }
        match name {
            // Default action: shut the world down.
            "Del" => {
                self.request_shutdown();
                Some(Ok(Val::null()))
            }
            _ => None,
        }
    }

    /// Read a `world/IsBanned` result the way DD's `CheckBans_Finish` does.
    /// Null, 0 and "" allow the login. Any other value refuses it, unless it is
    /// a list whose `"Login"` entry is true. A refusing list's `"message"`
    /// (or, when that is empty, its `"desc"`) is the text shown.
    pub(crate) fn ban_verdict(&self, result: Val) -> BanVerdict {
        if !self.truthy(&result) {
            return BanVerdict::Allow;
        }
        if result.tag != 0x28 {
            return BanVerdict::Deny(None);
        }
        let entry = |key: &str| {
            let key = Val { tag: 0x06, data: self.alloc_string(key.to_owned()) };
            self.lists().get(result.data, key).unwrap_or(Val::null())
        };
        if self.truthy(&entry("Login")) {
            return BanVerdict::Allow;
        }
        let mut message = entry("message");
        if !self.truthy(&message) {
            message = entry("desc");
        }
        let text = (message.tag == 0x06)
            .then(|| self.string_of(message.data))
            .filter(|text| !text.is_empty());
        BanVerdict::Deny(text)
    }
}
