//! The serve loop's half of the world lifecycle: the login gate
//! (`world/IsBanned`, duplicate keys), `client/New` leaving the client
//! without a mob, inbound world Topic queries, and the shutdown.
//! `net/server_lifecycle.rs` owns the link side of each.

use crate::net::server::{self, ClientLogin, Server, TopicReply};
use crate::runtime::{BanVerdict, Val, Vm, WORLD};

fn text(vm: &Vm<'_>, s: &str) -> Val {
    Val { tag: 0x06, data: vm.alloc_string(s.to_owned()) }
}

/// Call a world proc for the engine and say whether it slept. The caller's
/// suspension state is left as it was.
fn call_world(vm: &Vm<'_>, proc: usize, args: Vec<Val>) -> (Result<Val, String>, bool) {
    let saved = vm.suspended.replace(false);
    let result = vm.call_as(proc, args, 0, WORLD, Val::null());
    let slept = vm.suspended.replace(saved);
    (result, slept)
}

/// DD's `CheckBans` then `Login_KickDuplicateKey` for one completed login.
/// Returns true when the login goes on to `client/New`; the link has then
/// been sent its config, skin and resource frames.
pub fn gate_login(vm: &Vm<'_>, server: &mut Server, login: &ClientLogin) -> bool {
    let verdict = match vm.world_proc("IsBanned") {
        Some(proc) => {
            // (key, address, computer_id, type); usr is null.
            let args = vec![
                text(vm, &login.key),
                text(vm, &login.addr.ip().to_string()),
                text(vm, &login.computer_id),
                text(vm, "seeker"),
            ];
            match call_world(vm, proc, args) {
                (Ok(result), false) => vm.ban_verdict(result),
                (Ok(_), true) => {
                    eprintln!(
                        "[rustyond] world/IsBanned slept for {:?}; the login goes ahead without its answer (dd.exe waits for it)",
                        login.key
                    );
                    BanVerdict::Allow
                }
                (Err(error), _) => {
                    eprintln!("world/IsBanned error: {error}");
                    BanVerdict::Allow
                }
            }
        }
        // The built-in default reads the host's "ban" config file, which
        // rustyond does not have: nothing is banned.
        None => BanVerdict::Allow,
    };
    if let BanVerdict::Deny(message) = verdict {
        eprintln!("Denied access to '{}' connecting from {}", login.key, login.addr.ip());
        server.refuse_banned(login.connection, message.as_deref());
        return false;
    }
    if !server.resolve_duplicate_key(login.connection) {
        return false;
    }
    server.admit_login(login.connection)
}

/// DD's `Link_FinishLogin`: once `client/New` has returned, a client with no
/// mob carrying its key is sent `0x0000` reason 0 and its link ends, which
/// deletes the client (`client/Del`). Returns true when the client was
/// refused. A `client/New` that slept is checked by DD when it finishes;
/// rustyond does not check it later.
pub fn refuse_unbound_client(
    vm: &Vm<'_>,
    server: &mut Server,
    login: &ClientLogin,
    client_id: u32,
    new_slept: bool,
) -> bool {
    if new_slept {
        return false;
    }
    let mob = vm.field_by_name(Val::object(client_id), "mob").unwrap_or(Val::null());
    if mob.tag == 0x29 && vm.truthy(&mob) {
        return false;
    }
    eprintln!("[net] connection={} has no mob after client/New: ended", login.connection);
    server.end_with_reason(login.connection, server::quit::NO_MOB, false);
    vm.client_gone(client_id);
    true
}

/// Answer the world Topic queries since the last poll: `world/Topic(T, Addr,
/// Master, Keys)` with null usr, its number or text sent back on the link.
pub fn answer_world_topics(vm: &Vm<'_>, server: &mut Server) {
    for topic in server.take_world_topics() {
        // The built-in world/Topic does nothing and returns null.
        let Some(proc) = vm.world_proc("Topic") else { continue };
        let keys = match &topic.keys {
            Some(keys) => {
                let items = keys.iter().map(|k| text(vm, k)).collect();
                let id = vm.standalone_frame(WORLD, 0).push_list(items);
                Val { tag: 0x28, data: id }
            }
            None => Val::null(),
        };
        // rustyond has no parent DreamDaemon, so no sender is Master.
        let args = vec![text(vm, &topic.query), text(vm, &topic.addr), Val::null(), keys];
        let reply = match call_world(vm, proc, args) {
            (Ok(_), true) => {
                eprintln!("[rustyond] world/Topic slept; its reply is not sent (dd.exe replies when it returns)");
                continue;
            }
            (Err(error), _) => {
                eprintln!("world/Topic error: {error}");
                continue;
            }
            (Ok(value), false) => value,
        };
        let reply = match reply.tag {
            0x2a => TopicReply::Num(reply.as_f32()),
            0x06 => TopicReply::Text(vm.string_of(reply.data)),
            tag => {
                eprintln!("[rustyond] world/Topic returned a value of type 0x{tag:02x}; rustyond sends no reply for it");
                continue;
            }
        };
        server.reply_world_topic(topic.connection, &reply);
    }
    vm.drain();
}

/// The serve loop's end of a shutdown: `world/Del` once, any output it
/// queued, then every link closed.
pub fn shutdown_serve(vm: &Vm<'_>, server: &mut Server) {
    eprintln!("[net] world shutdown");
    vm.run_world_del();
    crate::flush_outbound(server, vm);
    server.close_all();
}
