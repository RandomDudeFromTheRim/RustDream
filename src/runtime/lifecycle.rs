//! World shutdown, engine calls that may sleep, and the login verdicts the
//! engine takes from DM procs.
//!
//! `del world`, `shutdown()` (opcode 0x05d, or 0x0b6 with a null address) and
//! the built-in `world/Del` behind `..()` all ask for a shutdown. As on
//! DreamDaemon the request is recorded and the calling proc carries on; the
//! shutdown itself runs at the next scheduler pass: `world/Del` is called once,
//! then the process ends (the serve loop closes its links first).
//!
//! The engine calls some procs and acts on their result (`world/IsBanned`,
//! `client/New`). When such a proc sleeps, DreamDaemon waits for it and acts
//! when it returns. `hook_suspended_call` tags the sleeping call; when the
//! scheduler finishes it, the result is queued for `take_hook_results`.

use super::state::*;
use crate::net::byond_file::TopicFile;
use std::cell::{Cell, RefCell};

/// A decimal port prefix, as accepted by 32-bit DreamDaemon's strtol.
fn port_number(text: &str) -> u32 {
    let text = text.trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    if end == 0 {
        return 0;
    }
    let prefix = &text[..text.len() - digits.len() + end];
    prefix.parse::<i32>().unwrap_or(if text.starts_with('-') { i32::MIN } else { i32::MAX }) as u32
}

#[derive(Default)]
pub(crate) struct WorldLifecycle {
    ban_keys: RefCell<Vec<String>>,
    bans_dirty: Cell<bool>,
    shutdown: Cell<bool>,
    reboot: Cell<bool>,
    del_complete: Cell<bool>,
    del_hook: Cell<Option<u32>>,
    del_deadline: Cell<Option<std::time::Instant>>,
    /// `world/Del` already ran for this shutdown.
    del_ran: Cell<bool>,
    /// The network serve loop ends the world itself (it closes links first).
    serve_loop: Cell<bool>,
    next_hook: Cell<u32>,
    /// Engine calls that slept and have since returned: (hook id, result).
    hook_results: RefCell<Vec<(u32, Val)>>,
    topic_file: Cell<Option<TopicFile>>,
}

pub(crate) struct TopicFileScope<'a> {
    context: &'a Cell<Option<TopicFile>>,
    previous: Option<TopicFile>,
}

impl Drop for TopicFileScope<'_> {
    fn drop(&mut self) {
        self.context.set(self.previous);
    }
}

impl WorldLifecycle {
    pub(crate) fn for_each_hook_value(&self, mut visit: impl FnMut(Val)) -> bool {
        let Ok(results) = self.hook_results.try_borrow() else { return false };
        for &(_, value) in results.iter() { visit(value); }
        true
    }
}

/// What `world/IsBanned` decided for a login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BanVerdict {
    Allow,
    /// Refuse; the text, when present, follows "Banned by host: ".
    Deny(Option<String>),
}

/// One entry of an `IsBanned` result list, as the verdict reads it.
#[derive(Clone, Debug, Default)]
pub(crate) struct BanEntry {
    pub(crate) truthy: bool,
    /// The entry's text, when it is a string.
    pub(crate) text: Option<String>,
}

/// The verdict for an `IsBanned` result: `truthy` is the result's truth and
/// `entry` reads one entry of it when it is a list (None when it is not).
/// A false result allows the login. A true one refuses it, unless it is a
/// list whose `"Login"` entry is true. A refusing list's `"message"` entry
/// (or, when that is false, its `"desc"` entry) is the text shown, when it
/// is non-empty text.
pub(crate) fn decide_ban(truthy: bool, entry: Option<&dyn Fn(&str) -> BanEntry>) -> BanVerdict {
    if !truthy {
        return BanVerdict::Allow;
    }
    let Some(entry) = entry else { return BanVerdict::Deny(None) };
    if entry("Login").truthy {
        return BanVerdict::Allow;
    }
    let mut message = entry("message");
    if !message.truthy {
        message = entry("desc");
    }
    BanVerdict::Deny(message.text.filter(|text| !text.is_empty()))
}

impl Vm<'_> {
    pub(super) fn has_ban_hub(&self) -> bool {
        self.static_string_id("hub").is_some_and(|id| {
            let hub = self.world.get(id);
            hub.tag == 6 && self.string_of(hub.data).bytes().any(|b| b.is_ascii_alphanumeric())
        })
    }

    pub(super) fn mark_bans_dirty(&self) {
        self.lifecycle.bans_dirty.set(true);
    }

    // SetConfig changes the text immediately. HostBansUpdated refreshes
    // the lookup index on the next timer pass, including after removal.
    pub(super) fn refresh_bans(&self) {
        if self.lifecycle.bans_dirty.replace(false) {
            let mut keys = self.lifecycle.ban_keys.borrow_mut();
            keys.clear();
            if let Some(entries) = self.config_sets.borrow().get("ban") {
                keys.extend(entries.keys().cloned());
                keys.sort_unstable();
            }
        }
    }

    pub(crate) fn configured_ban(&self, key: &str, address: &str, computer: &str) -> Val {
        let keys = self.lifecycle.ban_keys.borrow();
        if keys.is_empty() || !self.has_ban_hub() {
            return Val::null();
        }
        let canonical = super::text::ckey(key);
        let exact = |s: &str| keys.iter().find(|k| !s.is_empty() && k.eq_ignore_ascii_case(s));
        let matched = exact(&canonical).or_else(|| exact(address))
            .or_else(|| exact(computer))
            .or_else(|| {
                let ip = address.parse::<std::net::Ipv4Addr>().ok()?;
                keys.iter().find(|k| matches_ban_mask(k, ip.octets()))
            });
        let Some(name) = matched else { return Val::null(); };
        let value = self.config_sets.borrow().get("ban").and_then(|set| set.get(name)).copied();
        let text = value.map(|v| self.render_val(&v)).unwrap_or_default();
        self.params2list(&text)
    }

    pub(crate) fn topic_file_scope(&self, file: Option<TopicFile>) -> TopicFileScope<'_> {
        let context = &self.lifecycle.topic_file;
        TopicFileScope { context, previous: context.replace(file) }
    }

    pub(super) fn take_topic_file(&self) -> Option<TopicFile> {
        self.lifecycle.topic_file.take()
    }

    /// Ask for a shutdown: idempotent, deferred to the next scheduler pass.
    pub(crate) fn request_shutdown(&self) {
        self.lifecycle.shutdown.set(true);
    }

    pub(crate) fn shutdown_pending(&self) -> bool {
        self.lifecycle.shutdown.get()
    }

    pub(crate) fn request_reboot(&self) {
        if !self.lifecycle.shutdown.replace(true) {
            self.lifecycle.reboot.set(true);
            self.run_world_del();
        }
    }

    pub(crate) fn reboot_pending(&self) -> bool {
        self.lifecycle.reboot.get()
    }

    /// The deletion callback may yield; its completion gates teardown.
    pub(crate) fn run_world_del(&self) {
        if self.lifecycle.del_ran.replace(true) {
            return;
        }
        self.lifecycle.del_deadline.set(Some(std::time::Instant::now()
            + std::time::Duration::from_secs(30)));
        let Some(proc) = self.world_proc("Del") else {
            self.lifecycle.del_complete.set(true);
            return;
        };
        let suspended = self.suspended.replace(false);
        if let Err(error) = self.call_as(proc, Vec::new(), 0, WORLD, Val::null()) {
            eprintln!("world/Del error: {error}");
        }
        if self.suspended.get() {
            let hook = self.hook_suspended_call();
            self.lifecycle.del_hook.set(hook);
            self.lifecycle.del_complete.set(hook.is_none());
        } else {
            self.lifecycle.del_complete.set(true);
        }
        self.suspended.set(suspended);
    }

    pub(crate) fn shutdown_ready(&self) -> bool {
        if !self.shutdown_pending() {
            return false;
        }
        self.run_world_del();
        self.lifecycle.del_complete.get() || (!self.reboot_pending() && self.lifecycle.del_deadline.get()
            .is_some_and(|deadline| std::time::Instant::now() >= deadline))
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
        if self.reboot_pending() || !self.shutdown_ready() {
            return;
        }
        // process::exit skips destructors: close the databases first.
        self.database_store.close_all();
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        std::process::exit(0);
    }

    /// Tag the call that just slept (the newest pending task's outermost
    /// frame) so its return value is reported by `take_hook_results`.
    pub(crate) fn hook_suspended_call(&self) -> Option<u32> {
        let id = self.lifecycle.next_hook.get().wrapping_add(1);
        self.lifecycle.next_hook.set(id);
        let mut pending = self.pending.borrow_mut();
        let frame = pending.last_frames_mut().and_then(|frames| frames.last_mut())?;
        frame.hook = Some(id);
        Some(id)
    }

    /// A hooked call slept again while resuming: its outermost frame is now the
    /// newest task's last frame.
    pub(crate) fn rehook_newest_task(&self, id: u32) {
        let mut pending = self.pending.borrow_mut();
        if let Some(frame) = pending.last_frames_mut().and_then(|frames| frames.last_mut()) {
            frame.hook = Some(id);
        }
    }

    pub(crate) fn deliver_hook(&self, id: u32, value: Val) {
        if self.lifecycle.del_hook.get() == Some(id) {
            self.lifecycle.del_complete.set(true);
        } else {
            self.lifecycle.hook_results.borrow_mut().push((id, value));
        }
    }

    /// Hooked calls that returned since the previous call.
    pub(crate) fn take_hook_results(&self) -> impl Iterator<Item = (u32, Val)> + '_ {
        let results = std::mem::take(&mut *self.lifecycle.hook_results.borrow_mut());
        let roots = (!results.is_empty()).then(|| self.world.native_root_scopes.hold(
            &self.world.ref_counts, results.iter().map(|&(_, value)| value).collect()));
        let mut results = results.into_iter();
        std::iter::from_fn(move || {
            // The whole batch must survive callbacks while earlier results are consumed.
            let _keep_alive = &roots;
            results.next()
        })
    }

    fn open_world_port(&self, arg: Val) -> Val {
        let Some(listener) = &self.world_listener else { return Val::num(0.0) };
        match arg.tag {
            0x06 => {
                let text = self.string_of(arg.data);
                let request = text.split('\0').next().unwrap_or_default();
                if !request.eq_ignore_ascii_case("auto") {
                    let port = if request.eq_ignore_ascii_case("none") || request.eq_ignore_ascii_case("local") {
                        None
                    } else {
                        Some(port_number(request))
                    };
                    let _ = listener.change_port(port);
                }
            }
            0x2a => {
                // DD truncates to a signed 32-bit integer before parsing the
                // port. The unrestricted listener uses its low 16 bits.
                let port = (arg.as_f32() as i32).max(-i32::MAX) as u32;
                let _ = listener.change_port(Some(port));
            }
            _ => {
                let _ = listener.change_port(Some(0));
            }
        }
        // DD returns the current port, including zero after a close or a bind
        // failure. Read it from the actual listener before DM continues.
        let port = listener.local_addr().map_or(0, |address| address.port());
        let result = Val::num(f32::from(port));
        if let Some(id) = self.strings.iter().position(|name| name == "port") {
            self.world.set(id as u32, result);
        }
        result
    }

    pub(crate) fn open_port_after_load(&self) {
        let Some(listener) = &self.world_listener else { return };
        let Some(proc) = self.world_proc("OpenPort") else { return };
        let port = listener.local_addr().map_or(0, |address| address.port());
        let saved = self.suspended.replace(false);
        let _ = self.call_as(proc, vec![Val::num(f32::from(port))], 0, WORLD, Val::null());
        self.suspended.set(saved);
    }

    /// The built-in `/world` procs reached through `..()` or a call with no
    /// DM override, where rustyond implements them.
    pub(crate) fn world_builtin(&self, name: &str, src: Val, argv: &[Val], f: &Frame) -> Option<Result<Val, String>> {
        if src != WORLD {
            return None;
        }
        match name {
            "Profile" => Some(Ok(self.world_profile(f, argv))),
            "OpenPort" => Some(Ok(self.open_world_port(argv.first().copied().unwrap_or(Val::null())))),
            // Default action: shut the world down.
            "Del" => {
                self.request_shutdown();
                Some(Ok(Val::null()))
            }
            "Reboot" => {
                self.request_reboot();
                Some(Ok(Val::null()))
            }
            "IsBanned" => {
                let arg = |i: usize| argv.get(i).map(|v| self.render_val(v)).unwrap_or_default();
                Some(Ok(self.configured_ban(&arg(0), &arg(1), &arg(2))))
            }
            _ => None,
        }
    }

    /// The verdict for a `world/IsBanned` result (`decide_ban`).
    pub(crate) fn ban_verdict(&self, result: Val) -> BanVerdict {
        let entry = |key: &str| {
            let key = Val { tag: 0x06, data: self.alloc_string(key.to_owned()) };
            let value = self.lists().get(result.data, key).unwrap_or(Val::null());
            BanEntry {
                truthy: self.truthy(&value),
                text: (value.tag == 0x06).then(|| self.string_of(value.data)),
            }
        };
        let list = (result.tag == 0x28).then_some(&entry as &dyn Fn(&str) -> BanEntry);
        decide_ban(self.truthy(&result), list)
    }
}

fn matches_ban_mask(pattern: &str, ip: [u8; 4]) -> bool {
    if !pattern.contains('.') { return false; }
    let mut parts = pattern.split('.').peekable();
    for octet in ip {
        let Some(part) = parts.next() else { return false; };
        if parts.peek().is_none() {
            if part == "*" { return true; }
            if let Some((a, b)) = part.split_once('-') {
                let (Ok(a), Ok(b)) = (a.parse::<u8>(), b.parse::<u8>()) else { return false; };
                return (octet ^ a) & !(a ^ b) == 0;
            }
        }
        if part.parse::<u8>() != Ok(octet) { return false; }
    }
    parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn verdict(entries: &[(&str, BanEntry)]) -> BanVerdict {
        let map: HashMap<&str, BanEntry> = entries.iter().cloned().collect();
        let entry = move |key: &str| map.get(key).cloned().unwrap_or_default();
        decide_ban(true, Some(&entry))
    }

    fn text(s: &str) -> BanEntry {
        BanEntry { truthy: !s.is_empty(), text: Some(s.to_owned()) }
    }

    fn num(n: f32) -> BanEntry {
        BanEntry { truthy: n != 0.0, text: None }
    }

    #[test]
    fn false_results_allow_and_true_non_lists_refuse_silently() {
        // null, 0 and "" are false.
        assert_eq!(decide_ban(false, None), BanVerdict::Allow);
        // 1, "yes", an object: refused with no text.
        assert_eq!(decide_ban(true, None), BanVerdict::Deny(None));
    }

    #[test]
    fn list_login_entry_admits_a_banned_key() {
        assert_eq!(verdict(&[("Login", num(1.0)), ("message", text("x"))]), BanVerdict::Allow);
        // A false Login entry does not.
        assert_eq!(verdict(&[("Login", num(0.0)), ("message", text("x"))]), BanVerdict::Deny(Some("x".into())));
    }

    #[test]
    fn list_message_then_desc_is_the_shown_text() {
        assert_eq!(verdict(&[("message", text("go away"))]), BanVerdict::Deny(Some("go away".into())));
        assert_eq!(
            verdict(&[("message", text("")), ("desc", text("from desc"))]),
            BanVerdict::Deny(Some("from desc".into()))
        );
        // A non-text message shows nothing; an empty list refuses silently.
        assert_eq!(verdict(&[("message", num(5.0))]), BanVerdict::Deny(None));
        assert_eq!(verdict(&[]), BanVerdict::Deny(None));
    }
}
