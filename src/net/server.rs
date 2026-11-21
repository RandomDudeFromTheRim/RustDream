//! Single-threaded TCP game server. One thread owns the listener and every
//! client socket (all non-blocking), so no locks are needed and the VM on the
//! main thread can drive it between polls.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::bytes::le32;
use super::cipher::{decrypt_body, encrypt_body};
use super::frame::{encode_frame, C2sFrameReader, C2sMode, Frame};
use super::handshake::{make_reply_plain, Handshake, nonce_for_key, session_key};
use super::messages::*;
use super::resource::{bundle_plain_size, make_bundle_offer, make_data, make_offer, build_bundle, BundleFile};
use super::view::ClientView;
use super::wire::{
    eye_state_for_vm, live_object_kind, map_appearance_body, wire_ref_map, EyeState, Viewport,
    WireHud, WireHudDiff, WireObject, WireRefMap, WireWorld,
};
use super::world;
use crate::runtime::{MapMutation, Vm};

/// Stock DD streams resource bundles in ~512 KiB packets. Small chunks work on
/// the wire but need tens of thousands of client pulls for TG's RSC.
const RES_CHUNK: usize = 512 * 1024;
/// Pre-map timing frames: `[tick ms][client frame ms]`. Without the second
/// frame DreamSeeker has no repaint interval and leaves the map control black.
const INIT_TIMING_50_50: &[u8] = &[0x32, 0x00, 0x00, 0x00, 0x32, 0x00, 0x00, 0x00];
const INIT_TIMING_50_10: &[u8] = &[0x32, 0x00, 0x00, 0x00, 0x0a, 0x00, 0x00, 0x00];
/// Stock DreamSeeker holds a skin-dependent winget for up to three seconds and
/// then refuses it with an empty answer. Mirror that deadline so a proc parked
/// on a query the desktop client never answers cannot stall the UI forever.
/// How long a `winget`/`winexists` query may wait for its answer. The client
/// answers everything eventually, but a client that is busy pulling resource
/// bundles answers late — stock TG's login asks seven `winexists` while the
/// resource stream is still running, and those replies land well over three
/// seconds later. Timing them out resumed the parked proc with an empty string,
/// and `winexists` maps that to "control does not exist", which is what made TG
/// fall back to custom-skin mode with dead tgui panes. The proc must wait for
/// the real answer, so this is a safety net for a dead client, not a poll.
const WINGET_TIMEOUT: Duration = Duration::from_secs(30);
/// Live client-appearance refreshes use ids this far above the world snapshot's
/// high-water mark. HUD screen atoms allocate from that same low range on every
/// snapshot; without a gap a late snapshot can hand their ids to the bound
/// client appearance and overwrite its verb list in DreamSeeker.
const DYNAMIC_APPID_GAP: u32 = 0x8000;

fn wire_log_enabled() -> bool {
    std::env::var_os("RUSTYOND_WIRE_LOG").is_some()
}

fn hex_dump(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 3);
    for x in b {
        s.push_str(&format!("{x:02x} "));
    }
    s
}

/// Read the icon resource ordinal from a generated `0x0026` record:
/// `[id u32][name\0][mouse u8][icon u32]`. Used as the fallback when a
/// flick target is a map atom with no `client.screen` placement.
fn appearance_icon(body: &[u8]) -> u32 {
    let Some(rest) = body.get(4..) else { return 0xffff };
    let Some(name_end) = rest.iter().position(|&b| b == 0) else { return 0xffff };
    let icon_at = 4 + name_end + 2;
    body.get(icon_at..icon_at + 4).and_then(le32).unwrap_or(0xffff)
}

/// The `0x0081` body is a NUL-terminated href. Keep it as text; the VM's
/// `params2list` performs BYOND's percent/plus decoding when it builds href_list.
fn topic_href(body: &[u8]) -> String {
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    String::from_utf8_lossy(&body[..end]).into_owned()
}

/// Read one query value from a `0x0081` topic href. Only used by the optional
/// captured-fixture fallback; real topic dispatch decodes in the VM.
fn topic_param<'a>(body: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    let href = body[..end].strip_prefix(b"?").unwrap_or(&body[..end]);
    let mut part_iter = href.split(|&b| b == b'&').skip_while(|part| {
        part.len() <= key.len() || &part[..key.len()] != key || part[key.len()] != b'='
    });
    part_iter.next().map(|part| &part[key.len() + 1..])
}

/// The 0x001a body starts with the client's cstring key. An unauthenticated
/// DreamSeeker sends `/`; use a readable guest identity in that case so `who`
/// and the client prefs have something stable to key on.
fn login_ckey(body: &[u8]) -> String {
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    let key = String::from_utf8_lossy(&body[..end]).trim().to_string();
    if key.is_empty() || key == "/" { "Guest".to_owned() } else { key }
}

/// DreamSeeker's unauthenticated key is `Guest-<computer id>`. The login body
/// used by our captures has the fixed guest computer id below; named accounts
/// keep their key.
const GUEST_COMPUTER_ID: &str = "3600859478";

fn login_display_key(ckey: &str) -> String {
    if ckey == "Guest" {
        format!("Guest-{GUEST_COMPUTER_ID}")
    } else {
        ckey.to_owned()
    }
}

#[derive(Clone, Debug)]
pub struct ResourceFile {
    pub id: u32,
    pub name: String,
    pub kind: u8,
    pub data: Vec<u8>,
}

impl ResourceFile {
    pub fn new(name: &str, data: Vec<u8>) -> Self {
        Self { id: super::resource::res_id(&data), name: name.into(), kind: 0, data }
    }
}

/// A decoded status-panel/command-bar verb click waiting for the VM tick.
#[derive(Clone, Debug)]
pub struct VerbIvocation {
    pub client: usize,
    /// Stable connection id, so a VM client can be found even if the connection
    /// vector has shifted since the click was decoded.
    pub connection: u64,
    pub id: u16,
    pub src_kind: u8,
    pub src_ref: u32,
    pub self_ref: u32,
    pub args: Vec<VerbArg>,
    /// Wire refs this client was sent, mapped back to VM object ids.
    pub refs: WireRefMap,
}

/// A decoded c2s mouse command waiting for the VM's `/client` mouse proc.
#[derive(Clone, Debug)]
pub struct MouseInvocation {
    pub client: usize,
    /// Stable connection id, for the same reason as `VerbIvocation`.
    pub connection: u64,
    pub self_ref: u32,
    pub command: MouseCommand,
    /// Wire refs this client was sent, mapped back to VM object ids.
    pub refs: WireRefMap,
}

/// A decoded c2s `0x0081` topic href waiting for `/client/Topic` dispatch.
#[derive(Clone, Debug)]
pub struct TopicInvocation {
    pub client: usize,
    /// Stable connection id, for the same reason as `VerbIvocation`.
    pub connection: u64,
    pub href: String,
}

/// A decoded arrow-key step. The VM performs the move through the atom's real
/// `Move()` chain; the server only serializes the resulting position.
#[derive(Clone, Debug)]
pub struct MoveIntent {
    pub client: usize,
    pub connection: u64,
    pub dir: u8,
}

/// A prompt the VM parked on, as seen by the wire layer. Choices are kept in
/// wire order with the `(kind, value)` pair later echoed by a `0x0039`.
struct PromptRegistration {
    client: u32,
    choices: Vec<(String, u8, u32)>,
}

/// A completed 0x001a login, ready for the VM to create and start a real
/// `/client` object. The connection id stays valid if the client vector shifts.
#[derive(Clone, Debug)]
pub struct ClientLogin {
    pub connection: u64,
    pub index: usize,
    pub ckey: String,
    pub addr: SocketAddr,
    pub build: u32,
}

#[derive(Clone)]
pub struct ServerConfig {
    pub listen: SocketAddr,
    /// Server protocol major version reported in the handshake reply.
    pub version: u32,
    /// FormatFlags word in the 0x003b config frame.
    pub world_flags: u32,
    pub skin: String,
    pub hub: String,
    /// The world's resource availability list. Ordinals are indices in this vec.
    pub resources: Vec<ResourceFile>,
    /// Full `0x003b` body for this world. `broadcast_config` patches its
    /// FormatFlags word when the world changes its mouse subscriptions.
    pub config_body: Vec<u8>,
    /// Resource id of the world's `.dmf` skin, or `0xffff_ffff` when it has none.
    pub skin_id: u32,
    /// `client.script` body (`0x008d`) read from the `/client` class defaults.
    pub client_script: Vec<u8>,
    /// Synthesized `0x0011` frames built from this DMB's verb proc metadata.
    pub verb_frames: Vec<Vec<u8>>,
    /// Every buildable `0x0011` frame, indexed by proc id. DreamSeeker asks for
    /// missing ids with c2s `0x0010`; TG adds proc paths to `verbs` that are not
    /// marked `/verb/` in the DMB, so the login burst cannot predict all of them.
    pub verb_definitions: HashMap<u16, Vec<u8>>,
    /// Lines sent as 0x00a7 output to the default control after login.
    pub motd: Vec<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:4000".parse().unwrap(),
            version: 516,
            world_flags: 0x2100,
            skin: String::new(),
            hub: String::new(),
            resources: Vec::new(),
            config_body: world_config(
                0x2100,
                0,
                super::messages::BYOND_BUILD,
                Some("Commands"),
            ),
            skin_id: 0xffff_ffff,
            client_script: Vec::new(),
            verb_frames: Vec::new(),
            verb_definitions: HashMap::new(),
            motd: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Handshake,
    AwaitingLogin,
    Active,
}

struct Transfer {
    total: u32,
    payload: Vec<u8>,
}

struct Client {
    conn_id: u64,
    stream: TcpStream,
    addr: SocketAddr,
    reader: C2sFrameReader,
    out: Vec<u8>,
    /// UI frames the VM emits during client login. DreamSeeker has no skin yet
    /// at that point, so winsets would produce "Element ... not found" and the
    /// browse bodies would be dropped. They are replayed once 0x00af is sent.
    pending_ui: Vec<Vec<u8>>,
    skin_sent: bool,
    phase: Phase,
    key: Option<u32>,
    seq: u16,
    res_ordinals: Vec<u32>,
    transfers: HashMap<u32, Transfer>,
    sent_refresh: bool,
    vm_bound: bool,
    /// The generated `client.screen` HUD for this connection, if any.
    hud: Option<WireHud>,
    /// Whether the first HUD batch (op 2) has been sent; later ones use op 3.
    hud_sent: bool,
    keepalive: u16,
    last_keepalive: Instant,
    connected: Instant,
    peer_log: Vec<String>,
    player_x: u16,
    player_y: u16,
    player_z: u16,
    player_dir: u8,
    /// The view the server last serialized to this connection, so a desired
    /// view that has not actually been sent is still delivered.
    view_sent: Option<ClientView>,
    view: Option<ClientView>,
    /// Record ids the client currently holds for this connection's view, so a
    /// viewport scroll can retract the ones that fell outside it.
    view_objects: Vec<u32>,
    /// Appearance bodies already published to this connection. A VM snapshot
    /// can be replaced after login, and a viewport can move outside the cache
    /// footprint the snapshot was built around; both need fresh `0x0026`s.
    sent_appids: HashSet<u32>,
    /// Live `/client/mob` identity last published with `0x0009`. The boot
    /// snapshot's player body is only a placeholder until the VM creates the
    /// real mob, so name/verb refreshes must follow `client.mob` changes.
    identity_mob: Option<u32>,
    identity_appid: Option<u32>,
    identity_body: Option<Vec<u8>>,
    /// The VM has supplied this connection's login mob position. Production
    /// servers must not send the world burst before this happens; otherwise the
    /// desktop centres the map on the snapshot's pre-login fallback position.
    player_ready: bool,
    pending_world: bool,
    self_ref: u32,
    ckey: String,
    /// The key DS uses as the mob's display name in `0x0026`.
    display_key: String,
    build: u32,
    vm_client: Option<u32>,
}

/// Frames that address named skin controls. Before 0x00af the client has no
/// interface, so these either error ("Element ... not found") or are dropped.
fn skin_dependent(typ: u16) -> bool {
    matches!(
        typ,
        S2C_OUTPUT | S2C_BROWSE | S2C_WINSET | S2C_WINGET | S2C_BROWSE_RSC
    )
}

impl Client {
    fn new(stream: TcpStream, addr: SocketAddr, conn_id: u64) -> Self {
        Self {
            conn_id,
            stream,
            addr,
            reader: C2sFrameReader::new(),
            out: Vec::new(),
            pending_ui: Vec::new(),
            skin_sent: false,
            phase: Phase::Handshake,
            key: None,
            seq: 1,
            res_ordinals: Vec::new(),
            transfers: HashMap::new(),
            sent_refresh: false,
            vm_bound: false,
            hud: None,
            hud_sent: false,
            keepalive: 0,
            last_keepalive: Instant::now(),
            connected: Instant::now(),
            peer_log: Vec::new(),
            player_x: world::START_X,
            player_y: world::START_Y,
            player_z: 0,
            player_dir: world::DIR_SOUTH,
            view_sent: None,
            view: None,
            view_objects: Vec::new(),
            sent_appids: HashSet::new(),
            identity_mob: None,
            identity_appid: None,
            identity_body: None,
            player_ready: false,
            pending_world: false,
            self_ref: 0,
            ckey: String::new(),
            display_key: String::new(),
            build: 0,
            vm_client: None,
        }
    }

    fn log(&mut self, s: impl Into<String>) {
        let s = s.into();
        if self.peer_log.len() < 64 {
            self.peer_log.push(s);
        }
    }

    /// Queue an encrypted s2c frame. Skin-dependent UI traffic is held until
    /// the interface itself has been installed, matching DD's login ordering.
    fn send(&mut self, typ: u16, plain: &[u8]) {
        let Some(key) = self.key else { return };
        let body = encrypt_body(plain, key);
        if let Some(frame) = encode_frame(typ, &body) {
            if wire_log_enabled() {
                eprintln!("[net] -> {} type=0x{typ:04x} {}", self.addr, hex_dump(&frame));
            }
            if !self.skin_sent && skin_dependent(typ) {
                self.pending_ui.push(frame);
            } else {
                self.out.extend_from_slice(&frame);
            }
        }
    }

    /// The skin is on the wire now, so release any login UI the VM queued.
    fn skin_installed(&mut self) {
        if self.skin_sent {
            return;
        }
        self.skin_sent = true;
        for frame in self.pending_ui.drain(..) {
            self.out.extend_from_slice(&frame);
        }
    }

    fn send_raw_frame(&mut self, typ: u16, encrypted_body: Vec<u8>) {
        if let Some(frame) = encode_frame(typ, &encrypted_body) {
            if wire_log_enabled() {
                eprintln!("[net] -> {} type=0x{typ:04x} {}", self.addr, hex_dump(&frame));
            }
            self.out.extend_from_slice(&frame);
        }
    }

    /// Flush as much of the output buffer as the socket accepts.
    fn flush(&mut self) -> io::Result<()> {
        while !self.out.is_empty() {
            match self.stream.write(&self.out) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::BrokenPipe, "connection closed")),
                Ok(n) => {
                    self.out.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// Called on the server thread for every plaintext c2s frame after login.
pub type FrameHook = dyn FnMut(usize, u16, &[u8]);

pub struct Server {
    listener: TcpListener,
    config: Arc<ServerConfig>,
    clients: Vec<Client>,
    hook: Option<Box<FrameHook>>,
    /// One long-lived mutable wire scene. VM journal entries patch it in place
    /// instead of replacing it with a fresh full snapshot after every tick.
    world: Option<WireWorld>,
    verbs: Vec<VerbIvocation>,
    /// Decoded arrow-key steps waiting for the VM's real `Move()` chain.
    moves: Vec<MoveIntent>,
    /// Decoded mouse commands waiting for the VM's `/client` mouse procs.
    mouse: Vec<MouseInvocation>,
    /// Decoded topic hrefs waiting for the VM's `/client/Topic`.
    topics: Vec<TopicInvocation>,
    /// Completed logins waiting for the VM to start their `/client/New`.
    logins: Vec<ClientLogin>,
    next_conn_id: u64,
    /// c2s 0x00a9 winget answers: (req id, decoded value), oldest first.
    winget_replies: Vec<(u32, String)>,
    /// Outstanding s2c winget queries and when each was sent, for the refusal
    /// deadline in `poll`.
    winget_sent: Vec<(u32, Instant)>,
    /// Decoded `input()`/`alert()` answers waiting for the VM.
    prompt_replies: Vec<PromptReply>,
    /// Parked prompts by id, with the choices the client may ask for.
    prompts: HashMap<u32, PromptRegistration>,
    /// Resources stamped after boot (browse_rsc of files outside the .rsc).
    /// Their ordinals continue after `config.resources`.
    dynamic_resources: Vec<ResourceFile>,
    /// Monotonic appearance-id allocator for runtime updates. It must live on
    /// the server, not be recomputed from the immutable boot snapshot, or two
    /// flushes would reuse the same id.
    next_dynamic_appid: u32,
    /// Mobs whose arrow-key move was already serialized by `apply_moved_mob`.
    /// The journal also records the VM loc change, but sending the teleport form
    /// a second time would duplicate the movement frames.
    key_moved_mobs: HashSet<u32>,
    /// VM `/client` ids whose wire connection closed, waiting for the VM to run
    /// their `/client/Del` and destroy the object.
    closed_clients: Vec<u32>,
}

/// Flat VM grid cells occupied by one turf object, including default-turf
/// instances that the wire scene represents with the shared id `0`.
fn vm_turf_cells(vm: &Vm<'_>, turf: u32) -> Vec<usize> {
    let grid = vm.world.grid.borrow();
    grid.turfs.iter().enumerate()
        .filter_map(|(i, &id)| (id == turf).then_some(i))
        .collect()
}

impl Server {
    pub fn bind(config: ServerConfig) -> io::Result<Self> {
        let listener = TcpListener::bind(config.listen)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener, config: Arc::new(config), clients: Vec::new(), hook: None, world: None,
            verbs: Vec::new(), moves: Vec::new(), mouse: Vec::new(), topics: Vec::new(), logins: Vec::new(), next_conn_id: 1,
            winget_replies: Vec::new(), winget_sent: Vec::new(),
            prompt_replies: Vec::new(), prompts: HashMap::new(), dynamic_resources: Vec::new(),
            next_dynamic_appid: 5,
            key_moved_mobs: HashSet::new(),
            closed_clients: Vec::new(),
        })
    }

    /// Install the initial VM-derived wire scene. Live updates patch this scene
    /// in place; a full snapshot should only be installed once at boot.
    pub fn set_world(&mut self, world: WireWorld) {
        // Ids already sent to a live client are still bound there. Never walk
        // the HUD allocator back to the boot snapshot's low range.
        self.next_dynamic_appid = self.next_dynamic_appid
            .max(world.next_appid().saturating_add(DYNAMIC_APPID_GAP));
        for client in &mut self.clients {
            if client.phase == Phase::Handshake {
                client.player_x = world.player.x;
                client.player_y = world.player.y;
                client.player_z = world.player.z;
                client.player_dir = world.player.dir;
                client.view = Some(ClientView::new(&world));
            } else if let Some(view) = client.view.as_mut() {
                // Keep the live viewport negotiated from `client.view`. A fresh
                // snapshot is built from the DMB's compile-time view size and
                // would otherwise undo TG's runtime square/widescreen/zoom
                // changes. New connections still take `ClientView::new` below.
                if view.view_w == 0 || view.view_h == 0 {
                    view.set_world_dimensions(&world);
                }
                // The replacement snapshot has different appids and map data.
                // Force the next view sync to republish it instead of treating
                // the old coordinates as already sent. Appids can be reused for
                // different visuals, so the "already published" set must reset
                // as well; otherwise the client keeps a stale body for an id
                // the new grids reference.
                client.view_sent = None;
                client.sent_appids.clear();
            }
            // The replacement snapshot owns a different player appid and name.
            // Refpublish the live identity on the next sync instead of leaving
            // the client bound to the old snapshot's boot mob.
            client.identity_mob = None;
            client.identity_appid = None;
            client.identity_body = None;
        }
        self.world = Some(world);
    }

    /// Allocate an appearance id in the high range reserved for live client
    /// refreshes. It cannot collide with boot/HUD ids or an earlier refresh,
    /// including after a later world snapshot resets the low-range allocator.
    pub fn alloc_appid(&mut self) -> u32 {
        let id = self.next_dynamic_appid;
        self.next_dynamic_appid = self.next_dynamic_appid.saturating_add(1);
        id
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub fn world(&self) -> Option<&WireWorld> {
        self.world.as_ref()
    }

    /// Bound address, useful when `config.listen` uses port 0.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn set_frame_hook(&mut self, hook: Box<FrameHook>) {
        self.hook = Some(hook);
    }

    /// Verbs decoded since the previous poll, for the main thread to dispatch.
    pub fn take_verbs(&mut self) -> Vec<VerbIvocation> {
        std::mem::take(&mut self.verbs)
    }

    /// Arrow-key steps decoded since the previous poll, for the VM's `Move()`.
    pub fn take_moves(&mut self) -> Vec<MoveIntent> {
        std::mem::take(&mut self.moves)
    }

    /// Mouse commands decoded since the previous poll, for the main thread.
    pub fn take_mouse(&mut self) -> Vec<MouseInvocation> {
        std::mem::take(&mut self.mouse)
    }

    /// Topic hrefs decoded since the previous poll, for `/client/Topic`.
    pub fn take_topics(&mut self) -> Vec<TopicInvocation> {
        std::mem::take(&mut self.topics)
    }

    /// Winget answers decoded since the previous poll: (req id, value).
    pub fn take_winget_replies(&mut self) -> Vec<(u32, String)> {
        std::mem::take(&mut self.winget_replies)
    }

    /// `input()`/`alert()` answers decoded since the previous poll.
    pub fn take_prompt_replies(&mut self) -> Vec<PromptReply> {
        std::mem::take(&mut self.prompt_replies)
    }

    /// Completed logins since the previous poll, for the VM to start.
    pub fn take_logins(&mut self) -> Vec<ClientLogin> {
        std::mem::take(&mut self.logins)
    }

    /// Bind a freshly created VM `/client` to one live connection.
    pub fn bind_vm_client(&mut self, connection: u64, object: u32) -> bool {
        let Some(client) = self.clients.iter_mut().find(|c| c.conn_id == connection) else {
            return false;
        };
        client.vm_client = Some(object);
        true
    }

    /// Refresh the desktop's self/player record after `client.mob` changes.
    ///
    /// `appid` is the current snapshot's player appid, which its inview record
    /// already names. Refreshing that record in place avoids a duplicate self
    /// atom; `0x0009` then points DreamSeeker's context menu and `usr` at the
    /// new mob's name, icon and verbs.
    pub fn set_player_identity(
        &mut self,
        connection: u64,
        mob: u32,
        appid: u32,
        body: &[u8],
    ) -> bool {
        let Some(idx) = self.clients.iter().position(|c| c.conn_id == connection) else {
            return false;
        };
        let c = &mut self.clients[idx];
        if c.identity_mob == Some(mob)
            && c.identity_appid == Some(appid)
            && c.identity_body.as_deref() == Some(body)
        {
            return false;
        }
        c.send(S2C_APPEARANCE, body);
        let mut rebind = Vec::with_capacity(9);
        rebind.extend_from_slice(&0u32.to_le_bytes());
        rebind.extend_from_slice(&appid.to_le_bytes());
        rebind.push(0);
        c.send(S2C_REFBIND, &rebind);
        c.sent_appids.insert(appid);
        c.identity_mob = Some(mob);
        c.identity_appid = Some(appid);
        c.identity_body = Some(body.to_vec());
        true
    }

    fn reserve_hud_appids(&mut self, hud: &WireHud) {
        let ids: Vec<u32> = hud.appearances.iter()
            .map(|(id, _)| *id)
            .chain(hud.placements.iter().map(|p| p.appid))
            .collect();
        // The HUD allocator started at the boot high-water mark. Journaled map
        // visuals must continue after the ids it claimed, or a later turf
        // update overwrites a screen atom's appearance in DreamSeeker.
        let high = self.world.as_mut()
            .map(|world| world.reserve_appids(ids.iter().copied()))
            .unwrap_or_else(|| ids.iter().copied().max().unwrap_or(0));
        self.next_dynamic_appid = self.next_dynamic_appid.max(high.saturating_add(1));
    }

    /// Install a fresh generated `client.screen` snapshot for one connection.
    /// Call this before releasing the world burst.
    pub fn set_client_hud(&mut self, connection: u64, hud: WireHud) -> bool {
        self.reserve_hud_appids(&hud);
        let Some(client) = self.clients.iter_mut().find(|c| c.conn_id == connection) else {
            return false;
        };
        client.hud = Some(hud);
        true
    }

    /// The last generated `client.screen` snapshot for a connection.
    pub fn client_hud(&self, connection: u64) -> Option<WireHud> {
        self.clients.iter()
            .find(|c| c.conn_id == connection)
            .and_then(|c| c.hud.clone())
    }

    /// Reverse refs for the snapshots a connection has actually been sent.
    fn client_ref_map(&self, idx: usize) -> WireRefMap {
        wire_ref_map(
            self.world.as_ref(),
            self.clients.get(idx).and_then(|c| c.hud.as_ref()),
        )
    }

    /// Send only what changed between the stored and new `client.screen`
    /// snapshot: updated appearances, then `0x0076` removals and adds.
    pub fn update_client_hud(&mut self, connection: u64, hud: WireHud) -> bool {
        let Some(idx) = self.clients.iter().position(|c| c.conn_id == connection) else {
            return false;
        };
        self.reserve_hud_appids(&hud);
        // The first batch belongs in the world burst, which sends it as op 2
        // exactly once. A tick refresh can regenerate the HUD before that
        // burst runs; unchanged atoms then have no new bodies, so keep the
        // pending bodies for every appid the placements still reference.
        if !self.clients[idx].sent_refresh {
            let referenced: std::collections::HashSet<u32> = hud.placements.iter()
                .map(|p| p.appid).collect();
            let mut appearances: Vec<(u32, Vec<u8>)> = self.clients[idx].hud.as_ref()
                .map(|old| old.appearances.iter()
                    .filter(|(id, _)| referenced.contains(id))
                    .cloned()
                    .collect())
                .unwrap_or_default();
            for (id, body) in &hud.appearances {
                if let Some(slot) = appearances.iter_mut().find(|(old, _)| old == id) {
                    slot.1 = body.clone();
                } else {
                    appearances.push((*id, body.clone()));
                }
            }
            appearances.sort_by_key(|(id, _)| *id);
            self.clients[idx].hud = Some(WireHud { appearances, ..hud });
            return true;
        }
        let old = self.clients[idx].hud.clone();
        if old.as_ref() == Some(&hud) {
            return true;
        }
        // Stock DD emits one `0x0076` frame: old-list updates/removals first,
        // then new-list additions. Appearance bodies go out in that same order
        // before the frame that references them.
        let diff = WireHudDiff::between(old.as_ref(), &hud);
        let mut appearances = 0usize;
        for appid in &diff.appids {
            let new_body = hud.appearances.iter()
                .find(|(id, _)| id == appid)
                .map(|(_, body)| body);
            let old_body = old.as_ref().and_then(|o| o.appearances.iter()
                .find(|(id, _)| id == appid)
                .map(|(_, body)| body));
            if let Some(body) = new_body.filter(|body| Some(*body) != old_body) {
                self.clients[idx].send(S2C_APPEARANCE, body);
                self.clients[idx].sent_appids.insert(*appid);
                appearances += 1;
            }
        }
        if !diff.body.is_empty() {
            self.clients[idx].send(S2C_HUD, &diff.body);
        }
        // A generated snapshot only carries bodies that changed on this tick.
        // Keep the old bodies for placements that still reference them, or the
        // next `hud_from_vm` loses its cache and needlessly allocates fresh ids.
        let referenced: std::collections::HashSet<u32> = hud.placements.iter()
            .map(|p| p.appid).collect();
        let mut stored_appearances: Vec<(u32, Vec<u8>)> = old.as_ref()
            .map(|old| old.appearances.iter()
                .filter(|(id, _)| referenced.contains(id))
                .cloned()
                .collect())
            .unwrap_or_default();
        for (id, body) in &hud.appearances {
            if let Some(slot) = stored_appearances.iter_mut().find(|(old, _)| old == id) {
                slot.1 = body.clone();
            } else {
                stored_appearances.push((*id, body.clone()));
            }
        }
        stored_appearances.sort_by_key(|(id, _)| *id);
        self.clients[idx].hud = Some(WireHud { appearances: stored_appearances, ..hud });
        self.clients[idx].hud_sent = true;
        if wire_log_enabled()
            && (appearances + diff.removals + diff.adds + diff.updates) > 0
        {
            eprintln!(
                "[hud] conn={} appearances={} removals={} adds={} updates={}",
                connection, appearances, diff.removals, diff.adds, diff.updates
            );
        }
        true
    }

    /// Active connections paired with their VM `/client` object, for syncing
    /// each client's view after VM work.
    pub fn active_vm_clients(&self) -> Vec<(u64, u32)> {
        self.clients.iter()
            .filter(|c| c.phase == Phase::Active)
            .filter_map(|c| c.vm_client.map(|id| (c.conn_id, id)))
            .collect()
    }

    fn viewport_for(&self, idx: usize, snapshot: Option<&WireWorld>, radius: (u16, u16)) -> Viewport {
        if radius.0 > 0 && radius.1 > 0 {
            Viewport::from_view(radius.0, radius.1)
        } else {
            self.clients[idx].view.as_ref()
                .filter(|view| view.view_w > 0 && view.view_h > 0)
                .map(|view| view.viewport())
                .or_else(|| snapshot.map(|world| world.viewport()))
                .unwrap_or_else(|| Viewport::from_view(15, 15))
        }
    }

    /// Bring one client's view in line with its bound mob. Movement already
    /// updates the view, so this only sends a refresh when the mob, position,
    /// z or `client.view` changed underneath the client.
    pub fn resync_view(
        &mut self,
        vm: &Vm<'_>,
        connection: u64,
        mob: u32,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        radius: (u16, u16),
    ) -> bool {
        let Some(snapshot) = self.world.clone() else {
            return false;
        };
        let Some(idx) = self.clients.iter().position(|c| c.conn_id == connection) else {
            return false;
        };
        let viewport = self.viewport_for(idx, Some(&snapshot), radius);
        let Some(c) = self.clients.get_mut(idx) else {
            return false;
        };
        // The snapshot caches appearance bodies around one estimated player,
        // which is not necessarily where this client's eye is. Publish any body
        // this viewport references before the grids that name its appid.
        let mut needed = snapshot.view_appids_with(x, y, z, viewport);
        needed.insert(snapshot.player.appid);
        needed.insert(snapshot.client_appid);
        let missing: Vec<(u32, Vec<u8>)> = snapshot.appearances.iter()
            .filter(|(id, _)| needed.contains(id) && !c.sent_appids.contains(id))
            .cloned()
            .collect();
        for (id, body) in missing {
            c.send(S2C_APPEARANCE, &body);
            c.sent_appids.insert(id);
        }
        c.player_x = x;
        c.player_y = y;
        c.player_z = z;
        c.player_dir = dir;
        let view = c.view.get_or_insert_with(|| ClientView::from_viewport(mob, x, y, z, dir, viewport));
        view.focus_mob(mob);
        if let Some(eye) = eye_state_for_vm(vm, mob, snapshot.view_mode) {
            view.eye_state = eye;
        }
        view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
        view.dir = dir;
        view.set_viewport(viewport);
        // Compare against what was *sent*, not against an older desired state:
        // binding a real mob over the lobby snapshot changes the target without
        // the previous comparison noticing.
        let bounds_changed = c.view_sent.as_ref()
            .map_or(false, |sent| sent.viewport() != viewport);
        if c.view_sent.as_ref() == Some(view) || !c.sent_refresh {
            return true;
        }
        let sent = view.clone();
        let eye = sent.eye_state;
        // The client is already in the world; send the new viewport rather than
        // waiting for it to move again. A direction-only change still needs the
        // world state so the sprite turns.
        if bounds_changed {
            c.send(0x003e, &snapshot.bounds_body_with(true, viewport));
        }
        c.send(S2C_MAPGRID, &snapshot.map_grid_body_with(x, y, z, viewport));
        c.send(S2C_TURFGRID, &snapshot.turf_grid_body_with(x, y, z, viewport));
        c.send(S2C_INVIEW, &snapshot.inview_body_with(x, y, z, viewport));
        c.send(
            S2C_WORLDSTATE,
            &snapshot.worldstate_body_with_eye(x, y, z, dir, false, viewport, &eye),
        );
        c.view_sent = Some(sent);
        if wire_log_enabled() {
            c.log(format!("resync view mob={mob} to ({x},{y},{z}) viewport={}x{}", viewport.view_w, viewport.view_h));
        }
        Self::retract_offview(c, &snapshot, x, y, z, viewport);
        true
    }

    /// Retract the records this connection holds that are no longer inside its
    /// view, then remember the new visible set.
    ///
    /// `inview_body` only ever *adds* records, so without this an atom that
    /// leaves the viewport stays drawn where it was. Stock DD retracts it with
    /// an OffView `pos` (see `WireWorld::offview_body`), keeping the record so
    /// a later re-entry is a move rather than a new atom.
    fn retract_offview(c: &mut Client, snapshot: &WireWorld, x: u16, y: u16, z: u16, viewport: Viewport) {
        let visible = snapshot.visible_ids_with(x, y, z, viewport);
        let gone: Vec<u32> = c
            .view_objects
            .iter()
            .copied()
            .filter(|id| !visible.contains(id))
            .collect();
        for id in gone {
            c.send(S2C_INVIEW, &snapshot.offview_body(id));
        }
        c.view_objects = visible;
    }

    /// Bind a client to the mob its `/client/New` created or reused, so map
    /// refreshes and movement follow the real player instead of the lobby
    /// fixture's stand-in mob.
    ///
    /// This also releases a world burst that was deferred because the VM had
    /// not yet said where the client's mob is: stock DD centres the viewport on
    /// the client's own mob, so sending the burst earlier parks the map at the
    /// snapshot's pre-login fallback position.
    pub fn bind_vm_mob(
        &mut self,
        vm: &Vm<'_>,
        connection: u64,
        mob: u32,
        x: u16,
        y: u16,
        z: u16,
        dir: u8,
        radius: (u16, u16),
    ) -> bool {
        let Some(idx) = self.clients.iter().position(|c| c.conn_id == connection) else {
            return false;
        };
        let eye = self.world.as_ref()
            .and_then(|world| eye_state_for_vm(vm, mob, world.view_mode));
        let viewport = self.viewport_for(idx, self.world.as_ref(), radius);
        {
            let client = &mut self.clients[idx];
            client.player_x = x;
            client.player_y = y;
            client.player_z = z;
            client.player_dir = dir;
            client.player_ready = true;
            let view = client.view.get_or_insert_with(|| {
                ClientView::from_viewport(mob, x, y, z, dir, viewport)
            });
            view.focus_mob(mob);
            if let Some(eye) = eye {
                view.eye_state = eye;
            }
            view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
            view.dir = dir;
            view.set_viewport(viewport);
            // Binding usually follows the lobby snapshot, which was sent for a
            // different position. Invalidate the "what the client received" record
            // so the next sync actually refreshes the map.
            client.view_sent = None;
        }
        if self.clients[idx].pending_world {
            self.send_world_burst(idx);
        }
        true
    }

    /// The VM `/client` object owned by a connection, for verb routing.
    pub fn vm_client_for(&self, connection: u64) -> Option<u32> {
        self.clients.iter().find(|c| c.conn_id == connection)?.vm_client
    }

    /// VM clients whose connection closed since the previous call.
    pub fn take_closed_clients(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.closed_clients)
    }

    /// Close the connection owned by one VM `/client` (a DM-side kick such as
    /// setting the attached mob's key empty).
    pub fn disconnect_vm_client(&mut self, object: u32) -> bool {
        let Some(i) = self.clients.iter().position(|c| c.vm_client == Some(object)) else {
            return false;
        };
        let mut client = self.clients.remove(i);
        client.send(S2C_DISCONNECT, &[]);
        let _ = client.flush();
        eprintln!("[net] kicked {} ({:?})", client.addr, client.connected.elapsed());
        true
    }

    /// Send a frame to the clients a VM outbound action targets: the ids name
    /// `/client` objects; an empty slice is a `world` broadcast.
    pub fn send_to_clients(&mut self, targets: &[u32], typ: u16, body: &[u8]) {
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if targets.is_empty() || c.vm_client.is_some_and(|id| targets.contains(&id)) {
                c.send(typ, body);
            }
        }
    }

    /// Consume the arrow-key move marker written by `apply_moved_mob`.
    pub fn take_key_move(&mut self, mob: u32) -> bool {
        self.key_moved_mobs.remove(&mob)
    }

    /// Drop markers whose move produced no journal record, so a later teleport
    /// of the same mob is not mistaken for a duplicate.
    pub fn clear_key_moves(&mut self) {
        self.key_moved_mobs.clear();
    }

    fn publish_appearance(&mut self, appid: u32, body: &[u8]) {
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            c.send(S2C_APPEARANCE, body);
            c.sent_appids.insert(appid);
        }
    }

    /// Apply one VM journal entry to the long-lived wire scene.
    pub fn apply_map_mutation(&mut self, vm: &Vm<'_>, mutation: MapMutation) {
        match mutation {
            MapMutation::Visual(object) => self.apply_visual_mutation(vm, object),
            MapMutation::Created(object) => self.apply_created_mutation(vm, object),
            MapMutation::Deleted(object) => self.apply_deleted_mutation(object),
            MapMutation::Moved { id, to: Some(turf), .. } => self.apply_teleport_mutation(vm, id, turf),
            MapMutation::Moved { .. } => {}
            MapMutation::WorldResized => self.apply_world_resize(vm),
        }
    }

    fn apply_world_resize(&mut self, vm: &Vm<'_>) {
        let Some(world) = self.world.as_mut() else { return };
        if !world.resize_from_vm(vm) {
            return;
        }
        for client in &mut self.clients {
            if client.phase != Phase::Active {
                continue;
            }
            // Keep the runtime-negotiated viewport: a full snapshot resize must
            // not put the DMB's compile-time view dimensions back on the wire.
            let viewport = client.view.as_ref()
                .filter(|view| view.view_w > 0 && view.view_h > 0)
                .map(|view| view.viewport())
                .unwrap_or_else(|| world.viewport());
            client.send(0x003e, &world.bounds_body_with(true, viewport));
            // The map cache origin depends on world dimensions, so an already
            // connected client cannot reuse its last viewport refresh.
            client.view_sent = None;
        }
        if std::env::var_os("RUSTYOND_WIRE_LOG").is_some() {
            eprintln!("[map] world resized");
        }
    }

    fn apply_visual_mutation(&mut self, vm: &Vm<'_>, object: u32) {
        let trace = std::env::var_os("RUSTYOND_WIRE_LOG").is_some();
        let Some(kind) = live_object_kind(vm, object) else {
            if trace { eprintln!("[map] visual={object} no kind"); }
            return;
        };
        if kind != 0x0a && kind != 0x0b {
            if trace { eprintln!("[map] visual={object} ignored kind={kind:#x}"); }
            return;
        }
        let config = Arc::clone(&self.config);
        let Some(world) = self.world.as_mut() else { return };
        // Default turf instances share wire id 0, so a mutation cannot rely on
        // `visual_appids` alone. Resolve the VM grid cells first and fall back to
        // the cached appid of the cell being changed.
        let cells = vm_turf_cells(vm, object);
        let old_appid = world.visual_appid(object)
            .or_else(|| cells.first().and_then(|&cell| world.turf_appids.get(cell).copied()));
        if trace {
            eprintln!("[map] visual={object} kind={kind:#x} old={old_appid:?} cells={}", cells.len());
        }
        let Some(old_appid) = old_appid else { return };
        // Stock republishes an area's appearance silently in a world with no
        // visible area cells; there is no post-login frame for the minimal area
        // probe, so keep its id stable and only refresh the cached body.
        if kind == 0x0b {
            if let Some(body) = map_appearance_body(vm, &config.resources, object, old_appid) {
                world.set_appearance_body(old_appid, body);
            }
            return;
        }
        let appid = world.alloc_dynamic_appid();
        let Some(body) = map_appearance_body(vm, &config.resources, object, appid) else { return };
        let cells: Vec<(u32, u32, u32)> = cells.into_iter()
            .filter_map(|cell| {
                let area = *world.turf_area_index.get(cell)?;
                world.set_turf_appid(cell, appid);
                Some((cell as u32, appid, area))
            })
            .collect();
        world.set_visual_appid(object, appid);
        world.set_appearance_body(appid, body.clone());
        if cells.is_empty() {
            return;
        }
        self.publish_appearance(appid, &body);
        let refresh = WireWorld::cell_refresh_body(&cells);
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_CELL_REFRESH, &refresh);
            }
        }
        if std::env::var_os("RUSTYOND_WIRE_LOG").is_some() {
            eprintln!("[map] turf={object} appid={appid} cells={:?}", cells.iter().map(|c| c.0).collect::<Vec<_>>());
        }
    }

    fn apply_created_mutation(&mut self, vm: &Vm<'_>, object: u32) {
        let Some(kind) = live_object_kind(vm, object) else { return };
        if kind != 0x08 && kind != 0x09 {
            return;
        }
        let Some((mx, my, mz)) = vm.object_coords(object) else { return };
        if mx < 1 || my < 1 || mz < 1 {
            return;
        }
        let config = Arc::clone(&self.config);
        let Some(world) = self.world.as_mut() else { return };
        let appid = world.alloc_dynamic_appid();
        let Some(body) = map_appearance_body(vm, &config.resources, object, appid) else { return };
        let wire = WireObject {
            object_id: object,
            appid,
            x: mx as u16 - 1,
            y: my as u16 - 1,
            z: mz as u16 - 1,
            dir: 2,
            kind,
            reference: world.next_object_ref,
            key: world.next_object_key,
        };
        let reference = wire.reference;
        let key = wire.key;
        let inview = WireWorld::object_add_body(&wire);
        world.add_dynamic_object(wire);
        world.set_visual_appid(object, appid);
        world.set_appearance_body(appid, body.clone());
        self.publish_appearance(appid, &body);
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_INVIEW, &inview);
            }
        }
        if std::env::var_os("RUSTYOND_WIRE_LOG").is_some() {
            eprintln!("[map] created object={object} appid={appid} ref={reference} key={key}");
        }
    }

    fn apply_deleted_mutation(&mut self, object: u32) {
        let Some(world) = self.world.as_mut() else { return };
        let Some(removed) = world.remove_dynamic_object(object) else { return };
        world.visual_appids.remove(&object);
        let inview = WireWorld::object_delete_body(removed.reference, removed.key);
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_INVIEW, &inview);
            }
        }
    }

    fn apply_teleport_mutation(&mut self, vm: &Vm<'_>, id: u32, turf: u32) {
        let Some(world) = self.world.as_ref() else { return };
        let Some(cell) = vm_turf_cells(vm, turf).into_iter().next() else { return };
        let Some((x, y, z)) = world.cell_wire_coords(cell) else { return };
        let key = if world.player.key != 0 { world.player.key } else { 1 };
        let preamble = WireWorld::teleport_preamble_body();
        let stat = WireWorld::teleport_stat_body();
        let mut moved = false;
        for c in &mut self.clients {
            if c.phase != Phase::Active || c.view.as_ref().map_or(true, |v| v.mob != id) {
                continue;
            }
            let eye = c.view.as_ref().map(|view| view.eye_state)
                .unwrap_or_else(|| world.eye_state());
            let worldstate = world.teleport_worldstate_body_with_eye(x, y, z, key, &eye);
            c.player_x = x;
            c.player_y = y;
            c.player_z = z;
            if let Some(view) = c.view.as_mut() {
                view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
            }
            c.send(S2C_INVIEW, &preamble);
            c.send(S2C_WORLDSTATE, &worldstate);
            c.send(S2C_STAT_PANEL, &stat);
            if let Some(view) = c.view.clone() {
                // The compact frames already moved the camera; do not let the
                // generic view sync send a second full viewport refresh.
                c.view_sent = Some(view);
            }
            moved = true;
        }
        if moved {
            if let Some(world) = self.world.as_mut() {
                if world.player.object_id == id {
                    world.player.x = x;
                    world.player.y = y;
                    world.player.z = z;
                }
            }
            if std::env::var_os("RUSTYOND_WIRE_LOG").is_some() {
                eprintln!("[map] teleport mob={id} to ({x},{y},{z})");
            }
        }
    }

    /// Send the `0x00c7`/`0x006c` frame pair for a VM `flick()`. Screen atoms
    /// resolve through this client's live HUD snapshot; map atoms fall back to
    /// the generated world snapshot. Both frames must name the same placement
    /// key/version and appearance id, or DreamSeeker ignores the flick.
    pub fn send_flick(&mut self, targets: &[u32], object: u32, kind: u8, state: &str) {
        let world = self.world.clone();
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if !targets.is_empty() && !c.vm_client.is_some_and(|id| targets.contains(&id)) {
                continue;
            }
            let mut target_kind = kind;
            let mut ref_id = object;
            let mut aux = 1u16;
            let mut appid = 0xffffu32;
            let mut icon = 0xffffu32;
            let mut found = false;
            if let Some(hud) = &c.hud {
                if let Some(p) = hud.placements.iter().find(|p| p.object_id == object) {
                    target_kind = p.kind;
                    ref_id = p.ref_id;
                    aux = p.ver;
                    appid = p.appid;
                    icon = p.icon;
                    found = true;
                }
            }
            if !found {
                if let Some(w) = &world {
                    let is_player = w.player.object_id == object;
                    let mapped = if is_player {
                        Some((w.player.reference, w.player_appid(c.player_dir)))
                    } else {
                        w.objects.iter().find(|o| o.object_id == object)
                            .map(|o| (o.reference, o.appid))
                    };
                    if let Some((mapped_ref, mapped_appid)) = mapped {
                        ref_id = mapped_ref;
                        aux = 1;
                        appid = mapped_appid;
                        icon = w.appearances.iter().find(|(id, _)| *id == appid)
                            .map(|(_, body)| appearance_icon(body))
                            .unwrap_or(0xffff);
                        found = true;
                    }
                }
            }
            if !found {
                continue;
            }
            // Stock sends the target bind for objs/mobs; turfs and areas get
            // only the state frame. Mob state frames use kind 0, not 3.
            if target_kind == 2 || target_kind == 3 {
                c.send(S2C_FLICK_TARGET, &flick_target(target_kind, ref_id, aux, appid));
            }
            let state_kind = if target_kind == 3 { 0 } else { target_kind };
            c.send(S2C_FLICK_STATE, &flick_state(state, state_kind, ref_id, icon, aux));
        }
    }

    /// Re-send the `0x0011` definitions for a refreshed appearance. Stock DD's
    /// appearance sender calls ServerSendVerbMsg for every verb id before it
    /// writes the id into the `0x0026` record, so every runtime `verbs` change
    /// must be preceded by the matching definitions. Without this the client
    /// resolves the verb from the login burst once, then drops it after the
    /// appearance is rebound.
    pub fn send_client_verb_definitions(&mut self, object: u32, ids: &[u16]) -> usize {
        let frames: Vec<Vec<u8>> = ids.iter()
            .filter_map(|id| self.config.verb_definitions.get(id).cloned())
            .collect();
        let sent = frames.len();
        if let Some(client) = self.clients.iter_mut().find(|c| c.vm_client == Some(object) && c.phase == Phase::Active) {
            for frame in frames {
                client.send(0x0011, &frame);
            }
            if wire_log_enabled() {
                client.log(format!("refreshed {} verb definitions", sent));
            }
        }
        sent
    }

    /// Send a refreshed client appearance plus the `0x0038` clientbind that
    /// rebinds the desktop to it. `object` names the VM `/client` whose `verbs`
    /// list changed; stock DD emits this pair for every runtime verb assignment.
    pub fn send_client_appearance(&mut self, object: u32, appid: u32, body: &[u8]) -> bool {
        let Some(client) = self.clients.iter_mut().find(|c| c.vm_client == Some(object) && c.phase == Phase::Active) else {
            return false;
        };
        client.send(S2C_APPEARANCE, body);
        let mut rebind = Vec::with_capacity(12);
        rebind.extend_from_slice(&appid.to_le_bytes());
        rebind.extend_from_slice(&[0u8; 8]);
        client.send(S2C_CLIENTBIND, &rebind);
        true
    }

    /// Stamp a runtime file (browse_rsc) into the resource manifest after boot.
    /// Returns its absolute ordinal; declaration answers serve it from here.
    pub fn add_dynamic_resource(&mut self, file: &ResourceFile) -> u32 {
        let ordinal = (self.config.resources.len() + self.dynamic_resources.len()) as u32;
        self.dynamic_resources.push(file.clone());
        ordinal
    }

    /// Announce a new dynamic resource with an incremental `0x000e`. Stock DD
    /// does this immediately before each `0x00fe` browse_rsc record; without it
    /// DreamSeeker never allocates the ordinal that the client declares back in
    /// `0x003c`, so the referenced file is never pulled.
    pub fn send_resource_declaration(&mut self, targets: &[u32], id: u32, kind: u8) {
        let body = res_list(&[(id, kind)]);
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if targets.is_empty() || c.vm_client.is_some_and(|client| targets.contains(&client)) {
                c.send(S2C_RESLIST, &body);
            }
        }
    }

    /// The absolute ordinal of a resource by content id, across the static and
    /// dynamic manifests. `None` when the bytes were never stamped.
    pub fn resource_ordinal(&self, id: u32) -> Option<u32> {
        self.config.resources.iter().position(|r| r.id == id).map(|i| i as u32)
            .or_else(|| {
                self.dynamic_resources.iter().position(|r| r.id == id)
                    .map(|i| (self.config.resources.len() + i) as u32)
            })
    }

    /// 0x00fe browse_rsc record: [ordinal u32][cache name cstring]. The client
    /// caches the file under `name` and pulls the bytes by ordinal. `targets`
    /// names the VM `/client` objects; empty means every active connection.
    pub fn send_browse_rsc(&mut self, targets: &[u32], ordinal: u32, name: &str) {
        let body = browse_rsc(&[(ordinal, name)]);
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if targets.is_empty() || c.vm_client.is_some_and(|client| targets.contains(&client)) {
                c.send(S2C_BROWSE_RSC, &body);
            }
        }
    }

    /// s2c 0x00a9 winget/winexists query; the client's answer resumes the parked
    /// VM task. `flag` is 0 for winget and 1 for winexists. Only the connection
    /// that owns the querying `/client` gets the question.
    pub fn send_winget_query(&mut self, client: u32, control: &str, prop: &str, req: u32, flag: u8) {
        let body = winget_query(control, prop, req, flag);
        let mut delivered = false;
        for c in &mut self.clients {
            if c.phase == Phase::Active && c.vm_client == Some(client) {
                c.send(S2C_WINGET, &body);
                delivered = true;
            }
        }
        if delivered {
            self.winget_sent.retain(|&(id, _)| id != req);
            self.winget_sent.push((req, Instant::now()));
        }
    }

    /// s2c 0x0062 `input()` prompt. Only the connection that owns the parked
    /// `/client` sees the dialog; its `in <list>` choices are registered so
    /// 0x0064 and 0x0063 can be answered without going back into the VM.
    #[allow(clippy::too_many_arguments)]
    pub fn send_input_prompt(
        &mut self,
        client: u32,
        id: u32,
        title: &str,
        default: &str,
        message: &str,
        mask: u32,
        filter: u8,
        filter_kind: u8,
        choices: &[(String, u8, u32)],
    ) {
        let body = input_prompt(title, default, message, mask, filter, filter_kind, id);
        self.prompts.insert(id, PromptRegistration {
            client,
            choices: choices.to_vec(),
        });
        for c in &mut self.clients {
            if c.phase == Phase::Active && c.vm_client == Some(client) {
                c.send(S2C_INPUT_PROMPT, &body);
            }
        }
    }

    /// s2c 0x0092 `alert()` request, with stock's three button slots.
    pub fn send_alert_request(&mut self, client: u32, id: u32, message: &str, title: &str, buttons: &[String]) {
        let body = alert_request(id, message, title, buttons);
        self.prompts.insert(id, PromptRegistration {
            client,
            choices: Vec::new(),
        });
        for c in &mut self.clients {
            if c.phase == Phase::Active && c.vm_client == Some(client) {
                c.send(S2C_ALERT, &body);
            }
        }
    }

    pub fn client_count(&self) -> usize {
        self.clients.len()
    }

    pub fn client_addr(&self, i: usize) -> Option<SocketAddr> {
        self.clients.get(i).map(|c| c.addr)
    }

    /// One pass: accept new clients, read and handle frames, send keepalives, flush.
    pub fn poll(&mut self, timeout: Duration) -> io::Result<()> {
        let mut had_work = false;
        loop {
            match self.listener.accept() {
                Ok((s, addr)) => {
                    s.set_nonblocking(true)?;
                    let _ = s.set_nodelay(true);
                    let conn_id = self.next_conn_id;
                    self.next_conn_id = self.next_conn_id.wrapping_add(1);
                    let c = Client::new(s, addr, conn_id);
                    eprintln!("[net] connect {} id={conn_id}", c.addr);
                    self.clients.push(c);
                    had_work = true;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }

        let mut closed = Vec::new();
        let mut drop_frames = Vec::new();

        // 1. Read bytes into each client's frame reader. EOF only means no more
        //    bytes will arrive; frames already buffered must still be handled.
        for (i, client) in self.clients.iter_mut().enumerate() {
            let mut buf = [0u8; 65536];
            loop {
                match client.stream.read(&mut buf) {
                    Ok(0) => {
                        if !closed.contains(&i) {
                            closed.push(i);
                        }
                        break;
                    }
                    Ok(n) => {
                        if wire_log_enabled() {
                            eprintln!("[net] <- {} {}", client.addr, hex_dump(&buf[..n]));
                        }
                        client.reader.feed(&buf[..n]);
                        had_work = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        if wire_log_enabled() {
                            eprintln!("[net] !! {} read error: {e}", client.addr);
                        }
                        client.log(format!("read error: {e}"));
                        if !closed.contains(&i) {
                            closed.push(i);
                        }
                        break;
                    }
                }
            }
        }

        // 2. Drain complete frames. Collect them first so the mutable borrow of
        //    `self.clients` ends before `handle_frame` mutably borrows `self`.
        let mut frames: Vec<Vec<(u16, Frame)>> = vec![Vec::new(); self.clients.len()];
        for (i, client) in self.clients.iter_mut().enumerate() {
            loop {
                match client.reader.next() {
                    Ok(Some(item)) => frames[i].push(item),
                    Ok(None) => break,
                    Err(e) => {
                        if wire_log_enabled() {
                            eprintln!("[net] !! {} framing error: {e}", client.addr);
                        }
                        client.log(format!("framing error: {e}"));
                        drop_frames.push(i);
                        if !closed.contains(&i) {
                            closed.push(i);
                        }
                        break;
                    }
                }
            }
        }
        for (i, fs) in frames.into_iter().enumerate() {
            if drop_frames.contains(&i) {
                continue;
            }
            for (seq, f) in fs {
                let err = self.handle_frame(i, seq, f);
                if let Err(e) = err {
                    if wire_log_enabled() {
                        eprintln!("[net] !! {} handle error: {e}", self.clients[i].addr);
                    }
                    self.clients[i].log(e);
                    if !closed.contains(&i) {
                        closed.push(i);
                    }
                    break;
                }
            }
        }

        // 2b. Stock DS holds a skin-dependent winget for three seconds and then
        //     answers it with an empty string. Do the same for queries it never
        //     answers so a DM proc parked on winget/winexists cannot stall the
        //     login UI indefinitely.
        let now = Instant::now();
        let mut expired = Vec::new();
        self.winget_sent.retain(|&(req, sent)| {
            if now.duration_since(sent) >= WINGET_TIMEOUT {
                expired.push(req);
                false
            } else {
                true
            }
        });
        for req in expired {
            if wire_log_enabled() {
                eprintln!("[net] winget timeout req={req}");
            }
            self.winget_replies.push((req, String::new()));
        }

        // 3. Keepalives and writes. A client that reached EOF may still have
        //    queued replies (for example the handshake answer); flush those too.
        let has_world = self.world.is_some();
        for (i, client) in self.clients.iter_mut().enumerate() {
            if !closed.contains(&i)
                && client.phase == Phase::Active
                && client.last_keepalive.elapsed() >= Duration::from_secs(2)
            {
                client.last_keepalive = Instant::now();
                client.keepalive = client.keepalive.wrapping_add(1);
                // Stock DD does not repeat 0x0007 on its idle tick. Sending a
                // full eye frame here moves the viewport back to the boot tile
                // after every movement and leaves stray world-state records in
                // the client; the boot frame already established the eye.
                if !has_world {
                    client.send(S2C_WORLDSTATE, &[0u8; 12]);
                }
            }
            if let Err(e) = client.flush() {
                if wire_log_enabled() {
                    eprintln!("[net] !! {} write error: {e}", client.addr);
                }
                client.log(format!("write error: {e}"));
                if !closed.contains(&i) {
                    closed.push(i);
                }
            }
        }

        for i in closed.into_iter().rev() {
            let c = self.clients.remove(i);
            if let Some(object) = c.vm_client {
                self.closed_clients.push(object);
            }
            eprintln!("[net] disconnect {} ({:?})", c.addr, c.connected.elapsed());
        }

        if !had_work {
            std::thread::sleep(timeout.min(Duration::from_millis(20)));
        }
        Ok(())
    }

    pub fn run_forever(&mut self, mut tick: impl FnMut(&mut Server)) -> io::Result<()> {
        loop {
            self.poll(Duration::from_millis(20))?;
            tick(self);
        }
    }

    fn handle_frame(&mut self, idx: usize, seq: u16, f: Frame) -> Result<(), String> {
        let typ = f.typ;

        // The first handshake is unsequenced and unencrypted. C2sFrameReader
        // strips the 2-byte sequence from every later frame.
        if self.clients[idx].phase == Phase::Handshake {
            if typ != C2S_HANDSHAKE {
                return Err(format!("expected handshake, got 0x{typ:04x}"));
            }
            self.on_handshake(idx, seq, &f.payload)?;
            return Ok(());
        }

        // All other bodies are encrypted with K_login, including a reboot
        // re-handshake (0x0001) on the same connection.
        let key = self.clients[idx].key.ok_or("no session key")?;
        let plain = decrypt_body(&f.payload, key).map_err(|_| "bad body checksum".to_string())?;
        if typ == C2S_HANDSHAKE {
            self.on_rehandshake(idx, &plain);
            return Ok(());
        }
        if self.clients[idx].phase == Phase::AwaitingLogin {
            if typ != C2S_LOGIN {
                return Err(format!("expected 0x1a login, got 0x{typ:04x}"));
            }
            self.on_login(idx, &plain);
            return Ok(());
        }

        self.on_command(idx, typ, &plain);
        if let Some(hook) = self.hook.as_mut() {
            hook(idx, typ, &plain);
        }
        Ok(())
    }

    fn on_handshake(&mut self, idx: usize, seq: u16, body: &[u8]) -> Result<(), String> {
        let hs = Handshake::decode(body).ok_or("malformed handshake body")?;
        let base = session_key(&hs);
        let seq = if seq != 0 { seq } else { hs.first_seq().max(1) };
        self.establish_key(idx, &hs, seq);
        let key = self.clients[idx].key.unwrap();
        self.clients[idx].log(format!(
            "handshake proto={} build={} seq={} base={:08x} key={:08x}",
            hs.proto, hs.build(), seq, base, key
        ));
        Ok(())
    }

    /// Send the encrypted 0x0001 reply and install K_login for both directions.
    fn establish_key(&mut self, idx: usize, hs: &Handshake, seq: u16) {
        let base = session_key(hs);
        self.clients[idx].build = hs.build();
        // Pick a K_login we control and encode the nonce so Fugue derives exactly it.
        let key = base.wrapping_add(0x1357_9bdf);
        let nonce = nonce_for_key(base, key);
        // Stock-style reply: field2=490 and all three flag bytes set. Fugue's
        // fake-stock servers use exactly this shape, including a 16-byte nonce.
        // Stock 516.1667 TG sends [1, 1, 3]; the last bit is what makes the
        // client honour the skin resource in 0x00ef and request missing assets.
        let reply = make_reply_plain(self.config.version, 490, [1, 1, 3], &nonce);
        let c = &mut self.clients[idx];
        c.send_raw_frame(S2C_HANDSHAKE, encrypt_body(&reply, base));
        c.reader.set_mode(C2sMode::Sequenced);
        c.key = Some(key);
        c.seq = seq;
        c.phase = Phase::AwaitingLogin;
    }

    /// World reboot: Fugue re-handshakes on the same connection, with the
    /// 0x0001 body encrypted under the previous K_login.
    fn on_rehandshake(&mut self, idx: usize, plain: &[u8]) {
        let Some(hs) = Handshake::decode(plain) else {
            self.clients[idx].log("malformed reboot handshake");
            return;
        };
        let seq = self.clients[idx].seq;
        self.establish_key(idx, &hs, seq);
        self.clients[idx].sent_refresh = false;
        self.clients[idx].vm_bound = false;
        self.clients[idx].transfers.clear();
        self.clients[idx].log("re-handshake (reboot)");
        self.send_init_burst(idx);
    }

    fn on_login(&mut self, idx: usize, body: &[u8]) {
        {
            let c = &mut self.clients[idx];
            c.phase = Phase::Active;
            c.ckey = login_ckey(body);
            c.display_key = login_display_key(&c.ckey);
            c.log(format!("login 0x1a ckey={:?} ({} bytes)", c.ckey, body.len()));
        }
        let c = &self.clients[idx];
        self.logins.push(ClientLogin {
            connection: c.conn_id,
            index: idx,
            ckey: c.ckey.clone(),
            addr: c.addr,
            build: c.build,
        });
        self.send_init_burst(idx);
    }

    /// First half of the stock login sequence: config, skin-by-resource,
    /// resource list, then the empty 0x00cd "continue" frame. Stock DreamDaemon
    /// sends these before it expects the client's 0x003c resource declaration.
    fn send_init_burst(&mut self, idx: usize) {
        {
            let c = &mut self.clients[idx];
            // The skin resource id is handshake metadata: the desktop client
            // needs it before it will declare resources and send 0x00b7.
            c.send(S2C_CONFIG, &self.config.config_body);
            let hub_flags = skin_hub_flags(&self.config.hub);
            c.send(S2C_SKIN_RES, &skin_resource(self.config.skin_id, &self.config.hub, hub_flags));
        }
        let res_entries: Vec<(u32, u8)> = self.config.resources.iter().map(|r| (r.id, r.kind)).collect();
        let verb_frames = self.config.verb_frames.clone();
        if !res_entries.is_empty() {
            let c = &mut self.clients[idx];
            c.res_ordinals = res_entries.iter().map(|&(id, _)| id).collect();
            // Split large lists so each frame stays well below the extended-escape threshold.
            for chunk in res_entries.chunks(1000) {
                c.send(S2C_RESLIST, &res_list(chunk));
            }
        }
        {
            let c = &mut self.clients[idx];
            c.send(S2C_CLIENT_READY, &[]);
            for line in &self.config.motd {
                c.send(S2C_OUTPUT, &output(line, ""));
            }
            // Stock DD's appearance sender calls ServerSendVerbMsg for every
            // unseen verb id before writing that id into a 0x0026 record. TG
            // refreshes the client appearance before the world burst, so the
            // definitions have to be in the login burst already.
            for frame in &verb_frames {
                c.send(0x0011, frame);
            }
            c.last_keepalive = Instant::now();
        }
        if res_entries.is_empty() {
            self.send_world_burst(idx);
        }
    }

    /// Second half of world init, sent after the client has declared/preloaded
    /// resources (its 0x00b7). Every body is derived from the VM snapshot and
    /// the DMB/RSC data: viewport grids, appearances, the player binding and
    /// the full world state.
    fn send_world_burst(&mut self, idx: usize) {
        if self.clients[idx].sent_refresh {
            return;
        }
        // A production snapshot is centred on each client's own login mob. If
        // the VM has not created that mob yet, wait instead of sending a burst
        // that would park the viewport at the snapshot's fallback position.
        if self.world.is_some() && !self.clients[idx].player_ready {
            self.clients[idx].pending_world = true;
            return;
        }
        let Some(snapshot) = self.world.clone() else {
            // Regression-fixture path used by the protocol tests, which do not
            // boot a VM. Production listen mode always installs a snapshot.
            let c = &mut self.clients[idx];
            c.sent_refresh = true;
            c.player_x = world::START_X;
            c.player_y = world::START_Y;
            c.player_dir = world::DIR_SOUTH;
            c.player_ready = true;
            c.pending_world = false;
            c.send(0x0037, world::INIT_CONFIG_EXT);
            c.send(0x00c8, world::INIT_TILE_SIZE);
            c.send(0x003e, world::INIT_BOUNDS_1);
            c.send(0x008d, world::INIT_EMPTY_8D);
            c.send(S2C_SKIN_TEXT, world::INIT_SKIN_TEXT);
            c.skin_installed();
            c.send(0x0072, &world_info("Rustyond Test"));
            c.send(S2C_SELFREF, world::INIT_SELF_REF);
            c.send(S2C_APPEARANCE, world::APP_MOB);
            c.send(S2C_REFBIND, world::BIND_MOB);
            c.send(S2C_APPEARANCE, world::APP_CLIENT);
            c.send(S2C_CLIENTBIND, world::BIND_CLIENT);
            c.send(0x003e, world::INIT_BOUNDS_2);
            c.send(S2C_APPEARANCE, world::APP_FLOOR);
            c.send(S2C_MAPGRID, world::MAP_GRID);
            c.send(S2C_APPEARANCE, world::APP_AREA);
            c.send(S2C_TURFGRID, world::TURF_GRID);
            c.send(S2C_APPEARANCE, world::APP_OBSTACLE);
            c.send(S2C_INVIEW, world::INVIEW_OBSTACLE);
            c.send(S2C_WORLDSTATE, world::WORLDSTATE_INIT);
            c.send(S2C_STAT_PANEL, world::STAT_INITIAL);
            c.last_keepalive = Instant::now();
            return;
        };

        let (x, y, z, dir) = {
            let c = &self.clients[idx];
            (c.player_x, c.player_y, c.player_z, c.player_dir)
        };
        let viewport = self.viewport_for(idx, Some(&snapshot), (0, 0));
        let player_appid = snapshot.player.appid;
        let client_appid = snapshot.client_appid;
        let area_appids: std::collections::HashSet<u32> = snapshot.area_appids.iter()
            .map(|(_, appid)| *appid)
            .collect();
        let turf_appids: std::collections::HashSet<u32> = snapshot.turf_appids.iter()
            .copied()
            .collect();
        let visible_appids = snapshot.view_appids_with(x, y, z, viewport);
        let mut map_bodies: Vec<(u32, Vec<u8>)> = snapshot.appearances.iter()
            .filter(|(id, _)| {
                visible_appids.contains(id)
                    && *id != player_appid
                    && *id != client_appid
                    && !area_appids.contains(id)
            })
            .cloned()
            .collect();
        map_bodies.sort_by_key(|(id, _)| *id);
        // Stock publishes appearances at the point the matching grid is built:
        // turfs before 0x0061, areas before 0x0020, and loose movables after it.
        let mut turf_bodies: Vec<(u32, Vec<u8>)> = map_bodies.iter()
            .filter(|(id, _)| turf_appids.contains(id))
            .cloned()
            .collect();
        let mut obj_bodies: Vec<(u32, Vec<u8>)> = map_bodies.iter()
            .filter(|(id, _)| !turf_appids.contains(id))
            .cloned()
            .collect();
        let mut area_bodies: Vec<(u32, Vec<u8>)> = snapshot.appearances.iter()
            .filter(|(id, _)| area_appids.contains(id) && visible_appids.contains(id))
            .cloned()
            .collect();
        turf_bodies.sort_by_key(|(id, _)| *id);
        obj_bodies.sort_by_key(|(id, _)| *id);
        area_bodies.sort_by_key(|(id, _)| *id);
        // Stock publishes the screen atoms with the rest of the boot burst:
        // their appearances and 0x0076 records come before the map grids, and
        // their sentinel-position inview records share the first 0x0008 frame.
        let hud_snapshot = self.clients[idx].hud.clone();
        let hud_objects: Vec<WireObject> = hud_snapshot.as_ref()
            .map(|hud| hud.placements.iter().map(|p| WireObject {
                object_id: p.object_id,
                reference: p.ref_id,
                key: p.key,
                appid: p.appid,
                x: u16::MAX,
                y: u16::MAX,
                z: u16::MAX,
                dir: 2,
                kind: p.kind,
            }).collect())
            .unwrap_or_default();
        let mut inview_items = snapshot.visible_objects_with(x, y, z, viewport);
        inview_items.extend(hud_objects.iter());
        let display_key = self.clients[idx].display_key.clone();

        let skin = self.config.skin.clone();
        let hub = self.config.hub.clone();
        let script = self.config.client_script.clone();
        let c = &mut self.clients[idx];
        c.sent_refresh = true;
        c.pending_world = false;
        c.vm_bound = true;
        c.player_x = x;
        c.player_y = y;
        c.player_z = z;
        c.player_dir = dir;
        c.self_ref = 0;
        // Timing and tile size must precede the viewport grids or DreamSeeker
        // never starts its repaint timer.
        c.send(0x0037, INIT_TIMING_50_50);
        c.send(0x00c8, &tile_size(snapshot.tile_w, snapshot.tile_h, snapshot.map_format));
        c.send(0x003e, &snapshot.bounds_body_with(false, viewport));
        if script.is_empty() {
            c.send(0x008d, world::INIT_EMPTY_8D);
        } else {
            c.send(0x008d, &script);
        }
        // Stock always declares the skin before world info. An empty body tells
        // DreamSeeker to load its default interface; without it the client
        // creates its windows hidden and never shows the map.
        if !skin.is_empty() {
            c.send(S2C_SKIN_TEXT, &skin_text(&skin, &hub, Some(skin_hub_flags(&hub))));
        } else {
            c.send(S2C_SKIN_TEXT, world::INIT_SKIN_TEXT);
        }
        // No-skin fixtures never name controls, but still release any queued UI
        // so the connection cannot hang with a full pending buffer.
        c.skin_installed();
        c.send(0x0072, &world_info(&snapshot.world_name));
        c.send(0x0037, INIT_TIMING_50_10);
        c.send(S2C_SELFREF, &snapshot.self_ref_body());
        if let Some(body) = snapshot.appearance_body(player_appid) {
            let body = WireWorld::appearance_with_name(body, &display_key);
            c.send(S2C_APPEARANCE, &body);
            c.sent_appids.insert(player_appid);
        }
        c.send(S2C_REFBIND, &snapshot.refbind_body());
        if let Some(body) = snapshot.appearance_body(client_appid) {
            c.send(S2C_APPEARANCE, body);
            c.sent_appids.insert(client_appid);
        }
        c.send(S2C_CLIENTBIND, &snapshot.clientbind_body());
        if let Some(hud) = &hud_snapshot {
            for (id, body) in &hud.appearances {
                c.send(S2C_APPEARANCE, body);
                c.sent_appids.insert(*id);
            }
            let body = hud.placement_body(2);
            if !body.is_empty() {
                c.send(S2C_HUD, &body);
                c.hud_sent = true;
            }
        }
        c.send(0x003e, &snapshot.bounds_body_with(true, viewport));
        for (id, body) in &turf_bodies {
            c.send(S2C_APPEARANCE, body);
            c.sent_appids.insert(*id);
        }
        c.send(S2C_MAPGRID, &snapshot.map_grid_body_with(x, y, z, viewport));
        for (id, body) in &area_bodies {
            c.send(S2C_APPEARANCE, body);
            c.sent_appids.insert(*id);
        }
        c.send(S2C_TURFGRID, &snapshot.turf_grid_body_with(x, y, z, viewport));
        for (id, body) in &obj_bodies {
            c.send(S2C_APPEARANCE, body);
            c.sent_appids.insert(*id);
        }
        c.send(S2C_INVIEW, &snapshot.initial_inview_body_for_with(&inview_items, viewport));
        let eye = c.view.as_ref().map(|view| view.eye_state)
            .unwrap_or_else(|| snapshot.eye_state());
        c.send(
            S2C_WORLDSTATE,
            &snapshot.worldstate_body_with_eye(x, y, z, dir, true, viewport, &eye),
        );
        c.send(S2C_STAT_PANEL, world::STAT_INITIAL);
        c.last_keepalive = Instant::now();
        c.view_objects = snapshot.visible_ids_with(x, y, z, viewport);
        let sent = c.view.get_or_insert_with(|| ClientView::from_viewport(0, x, y, z, dir, viewport));
        sent.focus_mob(if sent.mob == 0 { snapshot.player.object_id } else { sent.mob });
        sent.set_viewport(viewport);
        c.view_sent = Some(sent.clone());
        if wire_log_enabled() {
            c.log(format!(
                "world burst: {}x{} spawn=({x},{y}) {} appearances, {} verbs",
                snapshot.width,
                snapshot.height,
                map_bodies.len() + area_bodies.len() + 2,
                self.config.verb_frames.len()
            ));
        }
    }

    /// Queue one arrow-key step for the VM. The server no longer invents a
    /// position: `Vm::walk_client_mob` runs the real `Move()` chain and
    /// `apply_moved_mob` serializes whatever the DM world actually did.
    fn move_player(&mut self, idx: usize, dir: u8) {
        let connection = self.clients[idx].conn_id;
        self.moves.push(MoveIntent { client: idx, connection, dir });
    }

    /// Serialize a VM-confirmed mob move to the owning connection. `turf` is the
    /// mob's new turf; wire coordinates are zero-based while the VM's are 1-based.
    pub fn apply_moved_mob(&mut self, connection: u64, mob: u32, turf: u32, dir: u8) -> bool {
        let Some(coords) = self.turf_wire_coords(turf) else {
            if let Some(c) = self.clients.iter_mut().find(|c| c.conn_id == connection) {
                c.log(format!("move mob={mob} to unknown turf={turf}"));
            }
            return false;
        };
        let (x, y, z) = coords;
        let Some(c) = self.clients.iter_mut().find(|c| c.conn_id == connection) else {
            return false;
        };
        c.player_x = x;
        c.player_y = y;
        c.player_z = z;
        c.player_dir = dir;
        let view = c.view.get_or_insert_with(|| {
            self.world.as_ref().map_or_else(
                || ClientView {
                    mob, eye: mob, x, y, z, dir,
                    eye_state: EyeState::default(),
                    view_w: 0, view_h: 0, win_w: 0, win_h: 0,
                },
                |world| ClientView::new(world),
            )
        });
        view.focus_mob(mob);
        view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
        view.dir = dir;
        let Some(snapshot) = self.world.clone() else {
            c.send(S2C_APPEARANCE, world::appearance_for_dir(dir));
            c.send(S2C_WORLDSTATE, &world::worldstate_for_move(dir, x, y));
            c.send(S2C_STAT_PANEL, world::stat_for_dir(dir));
            return true;
        };
        // The no-snapshot fixture path above is the only caller without a z, and
        // it returns before this point.
        let z = c.player_z;
        // The lobby fixture binds the client to the captured player. Rebind to
        // the real VM mob the first time the desktop player moves.
        if !c.vm_bound {
            c.send(S2C_REFBIND, &snapshot.refbind_body());
            c.vm_bound = true;
        }
        let appid = snapshot.player_appid(dir);
        if let Some(body) = snapshot.appearance_body(appid) {
            c.send(S2C_APPEARANCE, body);
        }
        let viewport = c.view.as_ref()
            .filter(|view| view.view_w > 0 && view.view_h > 0)
            .map(|view| view.viewport())
            .unwrap_or_else(|| snapshot.viewport());
        let eye = c.view.as_ref().map(|view| view.eye_state)
            .unwrap_or_else(|| snapshot.eye_state());
        c.send(
            S2C_WORLDSTATE,
            &snapshot.worldstate_body_with_eye(x, y, z, dir, false, viewport, &eye),
        );
        c.send(S2C_INVIEW, &snapshot.inview_body_with(x, y, z, viewport));
        c.send(S2C_STAT_PANEL, world::stat_for_dir(dir));
        Self::retract_offview(c, &snapshot, x, y, z, viewport);
        if let Some(view) = c.view.clone() {
            c.view_sent = Some(view);
        }
        if wire_log_enabled() {
            c.log(format!("move mob={mob} dir={dir} to ({x},{y},{z})"));
        }
        // The VM journal also records the loc change. Keep a marker so the map
        // delta flush skips it; the frames above are the movement frames.
        self.key_moved_mobs.insert(mob);
        true
    }

    /// Wire coordinates for a VM turf id, through the snapshot's grid.
    fn turf_wire_coords(&self, turf: u32) -> Option<(u16, u16, u16)> {
        let snapshot = self.world.as_ref()?;
        let index = snapshot.turf_index_of(turf)?;
        let width = snapshot.width as usize;
        let height = snapshot.height as usize;
        let z = index / (width * height);
        let rest = index % (width * height);
        let y = rest / width;
        let x = rest % width;
        Some((x as u16, y as u16, z as u16))
    }

    fn on_command(&mut self, idx: usize, typ: u16, body: &[u8]) {
        match typ {
            C2S_RESDECLARE => {
                let ords = parse_res_declare(body);
                self.answer_declaration(idx, &ords);
            }
            C2S_RESOURCE => {
                if let Some(pull) = parse_resource_pull(body) {
                    self.answer_pull(idx, &pull);
                }
            }
            C2S_VERB_REQUEST => {
                let requested: Vec<u16> = body.chunks_exact(4)
                    .filter_map(le32)
                    .filter_map(|id| u16::try_from(id).ok())
                    .collect();
                let answers: Vec<Vec<u8>> = requested.iter()
                    .filter_map(|id| self.config.verb_definitions.get(id).cloned())
                    .collect();
                let c = &mut self.clients[idx];
                for frame in &answers {
                    c.send(0x0011, frame);
                }
                if wire_log_enabled() {
                    c.log(format!(
                        "verb request ids={} answered={}",
                        requested.len(),
                        answers.len()
                    ));
                }
            }
            C2S_KEEPALIVE => { /* 0x16 echoes keepalive state; nothing to send */ }
            C2S_IDLE_REPLY => { /* 0x90 answers our 0x8f */ }
            C2S_PRODUCED => {
                // Stock DD waits for this before continuing world init.
                self.send_world_burst(idx);
            }
            0x000d => {
                // Stock DD repeats the self mob binding once the client reports
                // itself ready. The no-VM fixture uses a captured body; a live
                // world uses the player appid from its own snapshot.
                let world = self.world.clone();
                let has_world = world.is_some();
                let c = &mut self.clients[idx];
                if let Some(world) = world.filter(|_| c.sent_refresh) {
                    c.send(S2C_REFBIND, &world.refbind_body());
                } else if !has_world {
                    c.send(S2C_REFBIND, world::BIND_MOB);
                } else {
                    return;
                }
                c.send(0x0018, &[]);
            }
            C2S_TOPIC => {
                let href = topic_href(body);
                let connection = self.clients[idx].conn_id;
                self.topics.push(TopicInvocation { client: idx, connection, href: href.clone() });
                self.clients[idx].log(format!("topic {href:?}"));
            }
            0x00a9 => {
                // Reply to our winget query: [value\0][reqid u32], backslashes
                // doubled. The stock client must answer or the DM proc parks.
                if wire_log_enabled() {
                    eprintln!(
                        "[net] winget answer body len={} {}",
                        body.len(),
                        hex_dump(body)
                    );
                }
                if let Some(value_end) = body.iter().position(|&b| b == 0) {
                    let raw = String::from_utf8_lossy(&body[..value_end]);
                    let value = raw.replace("\\\\", "\\");
                    let req_id = body
                        .get(value_end + 1..value_end + 5)
                        .and_then(le32);
                    if let Some(req_id) = req_id {
                        if wire_log_enabled() {
                            eprintln!(
                                "[net] winget answer req={req_id} value={value:?}"
                            );
                        }
                        self.winget_sent.retain(|&(id, _)| id != req_id);
                        self.winget_replies.push((req_id, value));
                    } else if wire_log_enabled() {
                        eprintln!("[net] winget answer with unreadable req id");
                    }
                }
            }
            C2S_INPUT_EXPAND => {
                // [00][id u32][u32 0]: stock asks an in-list prompt for its choices.
                if let Some(id) = parse_input_expand(body) {
                    let owner = self.clients[idx].vm_client;
                    let body = self.prompts.get(&id)
                        .filter(|p| owner.is_some_and(|client| client == p.client))
                        .map(|p| input_choices(&p.choices.iter().map(|c| c.0.clone()).collect::<Vec<_>>()))
                        .unwrap_or_else(|| input_choices(&[]));
                    self.clients[idx].log(format!("prompt choices id={id}"));
                    self.clients[idx].send(S2C_INPUT_CHOICES, &body);
                }
            }
            C2S_INPUT_RESOLVE => {
                // [choice\0][id u32][u32 0]: answer with the registered DMValue.
                if let Some(req) = parse_input_resolve(body) {
                    // DreamSeeker sends the choice already escaped by listPickText:
                    // DM-escaped, spaces as '-', one trailing space. Compare that
                    // directly with the same transformation of each shown choice.
                    let wanted = req.choice.as_str();
                    let owner = self.clients[idx].vm_client;
                    let body = self.prompts.get(&req.id)
                        .filter(|p| owner.is_some_and(|client| client == p.client))
                        .and_then(|p| p.choices.iter().find(|(shown, _, _)| input_choice_text(shown) == wanted))
                        .map(|(_, kind, value)| input_resolved(*kind, *value))
                        .unwrap_or_else(|| input_resolved(0, 0x0000_ffff));
                    self.clients[idx].log(format!("prompt resolve id={} choice={:?}", req.id, req.choice));
                    self.clients[idx].send(S2C_INPUT_RESOLVED, &body);
                }
            }
            0x0092 => {
                // Alert answer: [id u32][answer\0].
                if let Some(reply) = parse_alert_reply(body) {
                    let owner = self.clients[idx].vm_client;
                    if self.prompts.get(&reply.id)
                        .is_some_and(|p| owner.is_some_and(|client| client == p.client))
                    {
                        self.clients[idx].log(format!("alert answer id={} {:?}", reply.id, reply.answer));
                        self.prompts.remove(&reply.id);
                        self.prompt_replies.push(reply);
                    }
                }
            }
            S2C_INPUT_PROMPT => {
                // Input answer: [kind u8][value][id u32]. Map an in-list value
                // back to its registered index before handing it to the VM.
                if let Some(mut reply) = parse_input_reply(body) {
                    let owner = self.clients[idx].vm_client;
                    if self.prompts.get(&reply.id)
                        .is_some_and(|p| owner.is_some_and(|client| client == p.client))
                    {
                        if let PromptAnswer::Choice { kind, value } = &reply.answer {
                            let (kind, value) = (*kind, *value);
                            let index = self.prompts.get(&reply.id).and_then(|p| {
                                p.choices.iter().position(|(_, k, v)| *k == kind && *v == value)
                            });
                            reply.answer = index.map(PromptAnswer::Index).unwrap_or(PromptAnswer::Null);
                        }
                        self.clients[idx].log(format!("input answer id={} {:?}", reply.id, reply.answer));
                        self.prompts.remove(&reply.id);
                        self.prompt_replies.push(reply);
                    }
                }
            }
            0x00fc => {
                if let Some(req) = parse_measure_text(body) {
                    let w = (req.text.chars().count() * 8).min(req.width.max(1) as usize).min(0xffff) as u16;
                    self.clients[idx].send(S2C_MEASURE_TEXT, &measure_text_reply(w, 16, req.id));
                }
            }
            C2S_INPUT => {
                if let Some(cmd) = parse_input(body) {
                    self.clients[idx].log(format!("input {cmd:?}"));
                    let refs = self.client_ref_map(idx);
                    match cmd {
                        InputCommand::Move { dir } => self.move_player(idx, dir),
                        InputCommand::Mouse(command) => {
                            self.mouse.push(MouseInvocation {
                                client: idx,
                                connection: self.clients[idx].conn_id,
                                self_ref: self.clients[idx].self_ref,
                                command,
                                refs,
                            });
                        }
                        InputCommand::Verb { id, src_kind, src_ref, args } => {
                            let self_ref = self.clients[idx].self_ref;
                            self.clients[idx].log(format!(
                                "verb id={id} src_kind={src_kind} src_ref={src_ref} self={}",
                                src_ref == self_ref
                            ));
                            self.verbs.push(VerbIvocation {
                                client: idx,
                                connection: self.clients[idx].conn_id,
                                id,
                                src_kind,
                                src_ref,
                                self_ref,
                                args,
                                refs,
                            });
                        }
                        _ => {}
                    }
                }
            }
            C2S_CERT_ANSWER => { /* guest server: ignore hub certificates */ }
            _ => {
                if wire_log_enabled() {
                    self.clients[idx].log(format!("unhandled c2s type=0x{typ:04x} len={}", body.len()));
                }
            }
        }
    }

    fn answer_declaration(&mut self, idx: usize, ords: &[u32]) {
        if ords.is_empty() {
            return;
        }
        let static_count = self.config.resources.len();
        let files: Vec<BundleFile> = ords
            .iter()
            .filter_map(|&ord| {
                self.config.resources.get(ord as usize)
                    .or_else(|| self.dynamic_resources.get(ord as usize - static_count))
            })
            .map(|r| BundleFile { id: r.id, name: r.name.clone(), data: r.data.clone() })
            .collect();
        if files.is_empty() {
            return;
        }
        let payload = build_bundle(&files);
        let total = 1 + ((payload.len() + RES_CHUNK - 1) / RES_CHUNK) as u32;
        let rid = files[0].id;
        let c = &mut self.clients[idx];
        c.send(
            S2C_RESOURCE,
            &make_bundle_offer(
                rid,
                total,
                bundle_plain_size(&files) as u32,
                payload.len() as u32,
            ),
        );
        c.transfers.insert(rid, Transfer { total, payload });
    }

    fn answer_pull(&mut self, idx: usize, pull: &ResourcePull) {
        let c = &mut self.clients[idx];
        let Some(t) = c.transfers.get(&pull.rid) else { return };
        let total = t.total;
        let payload_len = t.payload.len();
        if pull.next_pkt == 0 || pull.next_pkt >= total {
            return;
        }
        let pkt = pull.next_pkt;
        let off = ((pkt - 1) as usize) * RES_CHUNK;
        let end = (off + RES_CHUNK).min(payload_len);
        if off >= payload_len {
            return;
        }
        let body = make_data(pull.rid, pkt, total, off as u32, &t.payload[off..end]);
        c.send(S2C_RESOURCE, &body);
        if pkt + 1 >= total {
            c.transfers.remove(&pull.rid);
        }
    }

    // ---- broadcast helpers -------------------------------------------------

    pub fn broadcast_output(&mut self, value: &str, control: &str) {
        let body = output(value, control);
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_OUTPUT, &body);
            }
        }
    }

    pub fn broadcast_winset(&mut self, control: &str, props: &str) {
        let body = winset(control, props);
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_WINSET, &body);
            }
        }
    }

    pub fn broadcast_browse(&mut self, html: &str, params: &str) {
        let body = browse(html, params, false);
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_BROWSE, &body);
            }
        }
    }

    pub fn broadcast_config(&mut self, flags: u32) {
        // Reuse the world's own 0x003b body so every field except FormatFlags
        // stays in sync with init.
        let mut body = self.config.config_body.clone();
        if body.len() >= 16 {
            body[12..16].copy_from_slice(&flags.to_le_bytes());
        }
        for c in &mut self.clients {
            if c.phase == Phase::Active {
                c.send(S2C_CONFIG, &body);
            }
        }
    }

    /// Send a whole-file resource push (0x009f offer + packets) with an optional
    /// "##action=..." directive in the offer params.
    pub fn push_resource(&mut self, file: &ResourceFile, params: &str) {
        let payload = file.data.clone();
        let total = 1 + ((payload.len() + RES_CHUNK - 1) / RES_CHUNK) as u32;
        let offer = make_offer(file.id, total, payload.len() as u32, file.kind, &file.name, params);
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            c.send(S2C_RESOURCE, &offer);
            c.transfers.insert(file.id, Transfer { total, payload: payload.clone() });
        }
    }

    /// Send a world reboot / session-end frame to every client.
    pub fn broadcast_session_end(&mut self, reason: u16, version: u32) {
        let body = session_end(reason, version);
        for c in &mut self.clients {
            c.send(S2C_SESSION_END, &body);
        }
    }

    pub fn broadcast_reboot(&mut self) {
        for c in &mut self.clients {
            c.send(S2C_DISCONNECT, &[]);
        }
    }

    pub fn peer_log(&self, idx: usize) -> &[String] {
        self.clients.get(idx).map(|c| c.peer_log.as_slice()).unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::cipher::decrypt_body;
    use super::super::frame::{encode_c2s, encode_frame, FrameReader};
    use super::super::handshake::login_key;
    use super::super::resource::make_pull;

    fn recv_frame(stream: &mut TcpStream, reader: &mut FrameReader) -> Frame {
        loop {
            if let Some(f) = reader.next().unwrap() {
                return f;
            }
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            assert_ne!(n, 0, "server closed the connection");
            reader.feed(&buf[..n]);
        }
    }

    #[test]
    fn mock_client_handshake_login_and_resource_pull() {
        let data = vec![0x5a; 3000];
        let res = ResourceFile::new("icon.dmi", data.clone());
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            resources: vec![res.clone()],
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut reader = FrameReader::new();

        // 1. Unsequenced, unencrypted 0x0001 handshake.
        let hs = Handshake {
            proto: 516,
            field2: 276,
            field3: 0x1122_3344,
            tail: 0x4000,
            extended: true,
            extra1: (0x0694 << 16) | 7,
            extra2: 0,
        };
        let base = session_key(&hs);
        stream.write_all(&encode_frame(C2S_HANDSHAKE, &hs.encode()).unwrap()).unwrap();
        server.poll(Duration::ZERO).unwrap();

        let reply = recv_frame(&mut stream, &mut reader);
        assert_eq!(reply.typ, S2C_HANDSHAKE);
        let plain = decrypt_body(&reply.payload, base).expect("handshake reply must decrypt under base key");
        assert!(plain.len() >= 11);
        let nonce = &plain[11..];
        let key = login_key(base, nonce);
        assert_eq!(key, base.wrapping_add(0x1357_9bdf));

        // 2. Sequenced, encrypted 0x1a login.
        stream
            .write_all(&encode_c2s(7, C2S_LOGIN, b"guest", key).unwrap())
            .unwrap();
        server.poll(Duration::ZERO).unwrap();

        let mut init_types = Vec::new();
        for _ in 0..8 {
            let f = recv_frame(&mut stream, &mut reader);
            let body = decrypt_body(&f.payload, key).unwrap();
            init_types.push(f.typ);
            if f.typ == S2C_RESLIST {
                assert_eq!(body.len(), 5);
                assert_eq!(le32(&body[..4]), Some(res.id));
                assert_eq!(body[4], res.kind);
            }
            if init_types.contains(&S2C_RESLIST)
                && init_types.contains(&S2C_CONFIG)
                && init_types.contains(&S2C_CLIENT_READY)
            {
                break;
            }
        }
        assert!(init_types.contains(&S2C_RESLIST), "{init_types:?}");
        assert!(init_types.contains(&S2C_CONFIG), "{init_types:?}");
        assert!(init_types.contains(&S2C_CLIENT_READY), "{init_types:?}");

        // The client's 0x00b7 after resource preload releases the rest of init.
        stream
            .write_all(&encode_c2s(7, C2S_PRODUCED, &[], key).unwrap())
            .unwrap();
        server.poll(Duration::ZERO).unwrap();
        let mut world_types = Vec::new();
        for _ in 0..20 {
            let f = recv_frame(&mut stream, &mut reader);
            let _ = decrypt_body(&f.payload, key).unwrap();
            world_types.push(f.typ);
            if f.typ == S2C_STAT_PANEL {
                break;
            }
        }
        assert!(world_types.contains(&S2C_SELFREF), "{world_types:?}");
        assert!(world_types.contains(&S2C_MAPGRID), "{world_types:?}");
        assert!(world_types.contains(&S2C_TURFGRID), "{world_types:?}");
        assert!(world_types.contains(&S2C_WORLDSTATE), "{world_types:?}");
        assert_eq!(world_types.last(), Some(&S2C_STAT_PANEL), "{world_types:?}");

        // 3. Declare ordinal 0, then answer the offer's pull requests.
        stream
            .write_all(&encode_c2s(8, C2S_RESDECLARE, &0u32.to_le_bytes(), key).unwrap())
            .unwrap();
        server.poll(Duration::ZERO).unwrap();

        let offer = recv_frame(&mut stream, &mut reader);
        assert_eq!(offer.typ, S2C_RESOURCE);
        let offer_body = decrypt_body(&offer.payload, key).unwrap();
        assert_eq!(le32(&offer_body[..4]), Some(res.id));
        assert_eq!(le32(&offer_body[8..12]), Some(0)); // packet 0 = offer
        let total = le32(&offer_body[12..16]).unwrap();
        assert!(total > 1);
        assert_eq!(&offer_body[22..22 + "resources".len()], b"resources");
        assert_eq!(&offer_body[32..32 + "##action=load_rsc".len()], b"##action=load_rsc");

        let expected = build_bundle(&[BundleFile {
            id: res.id,
            name: res.name.clone(),
            data: data.clone(),
        }]);
        let mut reassembled = Vec::new();
        for pkt in 1..total {
            stream
                .write_all(&encode_c2s(8 + pkt as u16, C2S_RESOURCE, &make_pull(res.id, pkt), key).unwrap())
                .unwrap();
            server.poll(Duration::ZERO).unwrap();
            let f = recv_frame(&mut stream, &mut reader);
            assert_eq!(f.typ, S2C_RESOURCE);
            let body = decrypt_body(&f.payload, key).unwrap();
            assert_eq!(le32(&body[..4]), Some(res.id));
            assert_eq!(le32(&body[8..12]), Some(pkt));
            assert_eq!(le32(&body[12..16]), Some(total));
            reassembled.extend_from_slice(&body[20..]);
        }
        assert_eq!(reassembled, expected);

        // A runtime browse_rsc must announce its new resource with 0x000e
        // before the 0x00fe record, or the client never declares the ordinal.
        let dynamic_data = vec![0xa5; 256];
        let file = ResourceFile::new("tgui.bundle.js", dynamic_data.clone());
        let ordinal = server.add_dynamic_resource(&file);
        server.send_resource_declaration(&[], file.id, file.kind);
        server.send_browse_rsc(&[], ordinal, &file.name);
        server.poll(Duration::ZERO).unwrap();

        let declaration = recv_frame(&mut stream, &mut reader);
        assert_eq!(declaration.typ, S2C_RESLIST);
        assert_eq!(
            decrypt_body(&declaration.payload, key).unwrap(),
            res_list(&[(file.id, file.kind)])
        );
        let named = recv_frame(&mut stream, &mut reader);
        assert_eq!(named.typ, S2C_BROWSE_RSC);
        let named_body = decrypt_body(&named.payload, key).unwrap();
        assert_eq!(le32(&named_body[..4]), Some(ordinal));
        assert_eq!(&named_body[4..], b"tgui.bundle.js\0");

        let mut seq = 8 + total as u16;
        stream
            .write_all(&encode_c2s(seq, C2S_RESDECLARE, &ordinal.to_le_bytes(), key).unwrap())
            .unwrap();
        seq += 1;
        server.poll(Duration::ZERO).unwrap();

        let offer = recv_frame(&mut stream, &mut reader);
        assert_eq!(offer.typ, S2C_RESOURCE);
        let offer_body = decrypt_body(&offer.payload, key).unwrap();
        let rid = le32(&offer_body[..4]).unwrap();
        assert_eq!(rid, file.id);
        let dynamic_total = le32(&offer_body[12..16]).unwrap();
        let mut reassembled = Vec::new();
        for pkt in 1..dynamic_total {
            stream
                .write_all(&encode_c2s(seq, C2S_RESOURCE, &make_pull(rid, pkt), key).unwrap())
                .unwrap();
            seq += 1;
            server.poll(Duration::ZERO).unwrap();
            let f = recv_frame(&mut stream, &mut reader);
            let body = decrypt_body(&f.payload, key).unwrap();
            reassembled.extend_from_slice(&body[20..]);
        }
        assert_eq!(
            reassembled,
            build_bundle(&[BundleFile {
                id: file.id,
                name: file.name.clone(),
                data: dynamic_data,
            }])
        );
    }
}
