//! Single-threaded TCP game server. One thread owns the listener and every
//! client socket (all non-blocking), so no locks are needed and the VM on the
//! main thread can drive it between polls.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(test)]
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::appearance::{referenced_appids, wide_verb_ids, AppearanceRecord};
use super::bytes::{le32, Writer};
use super::byond_export::{SERVER_HELLO, answer_hello};
use super::byond_file::SERVER_FILE;
use super::cipher::{decrypt_body, encrypt_body};
use super::dd_auth::{self, Oracle, Stage};
use super::frame::{encode_frame, C2sFrameReader, C2sMode, Frame};
use super::handshake::{login_key, make_reply_plain, Handshake, nonce_for_key, session_key};
use super::images::WireImage;
use super::listener::WorldListener;
use super::messages::*;
use super::resource::{make_bundle_offer, make_data, BundleStream, SharedBundleFile};
#[cfg(test)]
use super::resource::{build_bundle, BundleFile};
use super::ids::Table;
use super::view::{ClientView, ViewTarget};
use super::wire::{
    animation_appearance_body, eye_state_for_vm, image_appearance_body, live_object_kind,
    map_appearance_body, screen_appearance_body, EyeRef, EyeState, LiveOverlays, SelfRec,
    SelfRecordMode, Viewport, VisionDelta, VisionSent, WireHud, WireHudDiff, WireObject, WireRefMap, WireWorld,
};
use super::animate::WireAnimStep;
use super::world;
use crate::runtime::{MapMutation, Val, Vm};

/// Stock DD streams resource bundles in ~512 KiB packets. Small chunks work on
/// the wire but need tens of thousands of client pulls for TG's RSC.
const RES_CHUNK: usize = 512 * 1024;
/// DD's empty obj/mob table refresh after an image or animation changes a
/// client's view: flags 1 and all ten record counts zero (byond-re 101e6040,
/// 101e4d00, 101d5b40). The client re-evaluates the cached appearances without
/// a movement or a full viewport resend.
const EMPTY_TABLE_BODY: [u8; 12] = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
// Small batches are faster with the short-circuiting linear scan.
const INDEX_IMAGE_UPDATES_AT: usize = 32;
type ImageUpdateFrames = HashMap<u64, Vec<(u64, WireImage)>>;
type ImageSlots = HashMap<u32, Vec<(u64, usize)>>;

/// Index only images updated in this batch. The held vectors keep their length
/// and order while snapshots are recorded; only the records at these slots change.
fn animate_image_slots(
    held: &HashMap<u64, super::images::Held>,
    images: impl Iterator<Item = u32>,
) -> ImageSlots {
    let mut slots: ImageSlots = images.map(|image| (image, Vec::new())).collect();
    if slots.is_empty() {
        return slots;
    }
    for (&conn, held) in held {
        for (index, image) in held.images.iter().enumerate() {
            if let Some(owners) = slots.get_mut(&image.object) {
                // Preserve the old first-match lookup, even for a duplicate.
                if owners.last().is_none_or(|&(owner, _)| owner != conn) {
                    owners.push((conn, index));
                }
            }
        }
    }
    slots
}

fn apply_animate_image_update(
    held: &mut HashMap<u64, super::images::Held>,
    slots: Option<&ImageSlots>,
    call_id: u64,
    record: WireImage,
    frames: &mut ImageUpdateFrames,
) {
    let mut update = |conn, slot: &mut WireImage| {
        *slot = record.clone();
        frames.entry(call_id).or_default().push((conn, record.clone()));
    };
    if let Some(slots) = slots {
        if let Some(owners) = slots.get(&record.object) {
            for &(conn, index) in owners {
                let slot = &mut held.get_mut(&conn).expect("indexed image connection").images[index];
                debug_assert_eq!(slot.object, record.object);
                update(conn, slot);
            }
        }
    } else {
        for (&conn, held) in held {
            if let Some(slot) = held.images.iter_mut().find(|image| image.object == record.object) {
                update(conn, slot);
            }
        }
    }
}

/// One `0x00f0` to send: the steps recorded by one animate() call, or the whole
/// list when a client starts holding an animated object. `continued` is DD's
/// `is_chain`, so a continued call writes chain byte 0.
struct AnimFrame {
    call_id: u64,
    continued: bool,
    steps: Vec<WireAnimStep>,
}
/// A `client.images` frame held until the net pass reaches its VM order. Adds,
/// modifies and deletes travel through a different queue than `0x00f0`, so
/// buffering them is what keeps an old message's fade ahead of a new message's
/// image create.
struct PendingImageFrame {
    order: u64,
    conn: u64,
    frame: super::images::Out,
    /// Atom records named by this frame's `vis_contents`, sent after it. Stock
    /// DD emits `0x0033`/`0x0035` before the child appearance and table frames.
    children: Vec<WireObject>,
    /// Image-only children this frame's deletes take out of view. Computed from
    /// the live image list after replay, so a child still named by another
    /// image is kept; sent with the `0x0034`, as DD's later rescan does.
    retracted: Vec<ImageRetraction>,
}

/// One image child record taken out of a connection's view.
#[derive(Clone, Copy, Debug)]
struct ImageRetraction {
    object: u32,
    table: Table,
    reference: u32,
    key: u16,
}
/// Pre-map timing frame: `[tick ms][client frame ms]`. dd.exe's world settings
/// send `[100][100]` for a 10 fps world; a live `client.fps` / `client.tick_lag`
/// write sends the follow-up frame with the client's own rate. The `[tick][10]`
/// seen in stock TG is exactly its `/client/New` `fps = 100` write, so it must
/// come from the VM hook rather than be hardcoded here.
fn init_timing(tick_ms: u32) -> Vec<u8> {
    let mut out = tick_ms.to_le_bytes().to_vec();
    out.extend_from_slice(&tick_ms.to_le_bytes());
    out
}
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
/// How long a client that has asked for the world (`0x00b7`) waits for the VM
/// to place its mob before the burst goes out anyway. A mob that never reaches
/// a turf must not leave the connection without a map, skin or UI forever.
const BURST_WAIT: Duration = Duration::from_secs(10);
/// Skin-dependent UI held back before the skin is installed. A client that
/// never finishes login must not grow this without bound.

fn wire_log_enabled() -> bool {
    crate::net::trace("net")
}

#[path = "server_intake.rs"]
mod intake;
#[path = "server_lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{quit, TopicReply, WORLD_TOPIC};

#[cfg(test)]
#[path = "parser_fuzz.rs"]
mod parser_fuzz;
#[cfg(test)]
#[path = "admission_tests.rs"]
mod admission_tests;

fn hex_dump(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 3);
    for x in b {
        s.push_str(&format!("{x:02x} "));
    }
    s
}

/// Read the icon resource ordinal from a generated `0x0026` record:
/// `[id u32][name\0][suffix\0][icon u32]`. Used as the fallback when a
/// flick target is a map atom with no `client.screen` placement.
fn appearance_icon(body: &[u8]) -> u32 {
    let Some(rest) = body.get(4..) else { return 0xffff };
    let Some(name_end) = rest.iter().position(|&b| b == 0) else { return 0xffff };
    let after_name = 4 + name_end + 1;
    let Some(suffix_len) = body.get(after_name..).and_then(|r| r.iter().position(|&b| b == 0)) else {
        return 0xffff;
    };
    let icon_at = after_name + suffix_len + 1;
    body.get(icon_at..icon_at + 4).and_then(le32).unwrap_or(0xffff)
}

/// DD drops one leading `#` or `?` from a topic href (c2s `0x0081`) and from
/// the connect URL's query in the login body before `client/Topic` sees it.
fn strip_topic_lead(s: &str) -> &str {
    s.strip_prefix(|c| c == '#' || c == '?').unwrap_or(s)
}

/// The `0x0081` body is a NUL-terminated href. Keep it as text; the VM's
/// `params2list` performs BYOND's percent/plus decoding when it builds href_list.
fn topic_href(body: &[u8]) -> String {
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    strip_topic_lead(&String::from_utf8_lossy(&body[..end])).to_owned()
}

/// What a `0x001a` login body says about the connecting client.
#[derive(Debug, PartialEq)]
struct LoginCredential {
    /// The connect URL's query (`byond://host:port?TopicData`), with one
    /// leading `#`/`?` dropped. DD hands it to `client/New(TopicData)` and on
    /// to `client/Topic`; it is never the key.
    topic: String,
    /// `client.computer_id`: the resource CRC (CRC-32/XFER) of the lowercase
    /// hex of the credential's machine digest.
    computer_id: u32,
    /// The credential's guest check word equals `CRC("Guest" + hex)`. DD
    /// refuses a guest key record without it (`0x0000` reason 6).
    guest_check: bool,
    /// Account name decoded from a mode-0 member record. This is the key DD
    /// uses before hub certification; it is not authenticated.
    account_key: Option<String>,
}

/// The fixed Tfm key applied to mode-0 account records before the world-domain
/// key (byondcore.dll VA 0x103b8790).
const LOGIN_TFM_KEY: &[u8] = &[0x3c, 0x7c, 0x33, 0x5e, 0x0a, 0x71, 0x0d, 0x5b];

/// DD's `Buf_AddIndexBytes` (102bade0): `domain[i] += i`. The transformed
/// bytes are the second Tfm key for login records; DD keeps at most 255.
pub(crate) fn login_domain_key(domain: &[u8]) -> Vec<u8> {
    domain.iter().take(u8::MAX as usize).enumerate()
        .map(|(i, &b)| b.wrapping_add(i as u8))
        .collect()
}

/// Inverse of `maybe_Tfm_DecodeWithKey` (102bae60). The key index starts on
/// the last byte, and both the running sum and byte arithmetic wrap at 8 bits.
fn tfm_decode(data: &mut [u8], key: &[u8]) {
    if key.is_empty() {
        return;
    }
    let mut sum = 0u8;
    let mut key_idx = 0usize;
    for i in (0..data.len()).rev() {
        data[i] = data[i].wrapping_sub(sum);
        let plain = data[i].wrapping_sub(key[key_idx]);
        sum = sum.wrapping_add(plain);
        data[i] = plain;
        key_idx = if key_idx + 1 < key.len() { key_idx + 1 } else { 0 };
    }
}

/// Decode the account name from a mode-0 login record without hub help. The
/// clock-skew words are deliberately not enforced: they belong to DD's hub
/// challenge path, and a display-only key must survive an offline server.
fn decode_account_key(record: &[u8], domain_key: &[u8]) -> Option<String> {
    let mut plain = record.to_vec();
    tfm_decode(&mut plain, LOGIN_TFM_KEY);
    tfm_decode(&mut plain, domain_key);
    // DD checks `len - record[0] == 7`, where record[0] is the account string's
    // length including its terminator. The trailer is [day u16][priority u16]
    // [xor byte][add byte].
    if plain.len() < 7 {
        return None;
    }
    let name_len = usize::from(plain[0]);
    if plain.len().checked_sub(name_len) != Some(7) {
        return None;
    }
    let xor = plain[..plain.len() - 2].iter().fold(0u8, |a, &b| a ^ b);
    if xor != plain[plain.len() - 2] {
        return None;
    }
    let add = plain[..plain.len() - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    if add != plain[plain.len() - 1] {
        return None;
    }
    let name = plain.get(1..1 + name_len)?;
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    let raw = std::str::from_utf8(&name[..end]).ok()?;
    // DD splits at `|` (the gender suffix) before storing ClientLink.key.
    let key = raw.split('|').next().unwrap_or("");
    // A guest record also decrypts to a name; DD replaces it with
    // `Guest-<computer id>`, which the caller already derives from the tail.
    if key.eq_ignore_ascii_case("Guest") {
        return None;
    }
    if key.is_empty() || key.len() >= 0x1f
        || key.bytes().any(|b| matches!(b, b'<' | b'>' | b'"' | b'\\' | 0xff))
        || !key.bytes().any(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(key.to_owned())
}

/// Parse a login body the way DD's key handler does: a cstring (the connect
/// query), the key record, and a tail whose length is coded by the byte six
/// from the end (0 -> 6 bytes, 1..5 -> 12, n -> n + 6). The tail is
/// `[u8][u32 window][u8 resource flags]`, then, when it is long enough, a
/// 16-byte machine digest and the guest check word.
fn parse_login(body: &[u8], domain_key: &[u8]) -> LoginCredential {
    use super::resource::res_id;
    let len = body.len();
    let end = body.iter().position(|&b| b == 0).unwrap_or(len);
    let topic = strip_topic_lead(&String::from_utf8_lossy(&body[..end])).to_owned();
    let cursor = if end < len { end + 1 } else { len };
    let tail_len = match len.checked_sub(6).map(|at| body[at]) {
        None => 0,
        Some(0) => 6,
        Some(1..=5) => 12,
        Some(n) => usize::from(n) + 6,
    };
    let tail = (tail_len > 0 && tail_len <= len).then(|| &body[len - tail_len..]);
    let mut hex = String::new();
    if let Some(digest) = tail.filter(|t| t.len() >= 22).map(|t| &t[6..22]) {
        // Hex up to and including the digest's last nonzero byte.
        let used = digest.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        for b in &digest[..used] {
            hex.push_str(&format!("{b:02x}"));
        }
    }
    let computer_id = res_id(hex.as_bytes());
    let guest_check = tail
        .filter(|t| t.len() >= 32)
        .and_then(|t| le32(&t[22..26]))
        .is_some_and(|word| word == res_id(format!("Guest{hex}").as_bytes()));
    // Mode 0 carries a BYOND account record; 0xff is a Steam/guest record and
    // has no account name to display.
    let account_key = match body.get(cursor) {
        Some(0) if tail_len <= len => {
            let record_end = len - tail_len;
            (cursor + 1 <= record_end)
                .then(|| decode_account_key(&body[cursor + 1..record_end], domain_key))
                .flatten()
        }
        _ => None,
    };
    LoginCredential { topic, computer_id, guest_check, account_key }
}

#[derive(Clone, Debug)]
pub struct ResourceFile {
    pub id: u32,
    pub name: String,
    pub kind: u8,
    /// Shared: a run-time icon's bytes are the icon store's own.
    pub data: Arc<[u8]>,
    pub data_crc: u32,
}

impl ResourceFile {
    pub fn new(name: &str, data: impl Into<Arc<[u8]>>) -> Self {
        let data = data.into();
        let id = super::resource::res_id(&data);
        let data_crc = crc32fast::hash(&data);
        Self { id, name: name.into(), kind: 0, data, data_crc }
    }

    pub fn with_id_kind(
        id: u32,
        kind: u8,
        name: impl Into<String>,
        data: impl Into<Arc<[u8]>>,
    ) -> Self {
        let data = data.into();
        let data_crc = crc32fast::hash(&data);
        Self { id, name: name.into(), kind, data, data_crc }
    }
}

/// A decoded status-panel/command-bar verb click waiting for the VM tick.
#[derive(Clone, Debug)]
pub struct VerbInvocation {
    pub client: usize,
    /// Stable connection id, so a VM client can be found even if the connection
    /// vector has shifted since the click was decoded.
    pub connection: u64,
    /// When the frame carrying this command was read from the socket.
    pub received_at: Option<Instant>,
    pub(crate) trace: Option<crate::input_trace::CommandTrace>,
    pub id: u16,
    pub src_kind: u8,
    pub src_ref: u32,
    pub self_ref: u32,
    pub args: Vec<VerbArg>,
    /// Wire refs this client was sent, mapped back to VM object ids.
    pub refs: WireRefMap,
}

/// A decoded c2s 0x003f expansion or 0x0039 list-resolve waiting for the VM.
#[derive(Clone, Debug)]
pub struct VerbListInvocation {
    pub connection: u64,
    pub request: VerbListRequest,
    /// Wire refs this client was sent, mapped back to VM object ids.
    pub refs: WireRefMap,
}

/// A c2s 0x007c expansion, or a c2s 0x002d resolve whose text names an atom
/// rather than carrying a `.0x` ref. DD builds both from every atom in world.
#[derive(Clone, Debug)]
pub struct WorldArgInvocation {
    pub connection: u64,
    pub type_mask: u32,
    pub text: String,
    pub resolving: bool,
}

/// A decoded c2s mouse command waiting for the VM's `/client` mouse proc.
#[derive(Clone, Debug)]
pub struct MouseInvocation {
    /// Stable connection id, for the same reason as `VerbInvocation`.
    pub connection: u64,
    pub self_ref: u32,
    pub command: MouseCommand,
    /// Wire refs this client was sent, mapped back to VM object ids.
    pub refs: WireRefMap,
}

/// A decoded c2s `0x0002` subtype 7 call waiting for its `/client` proc.
#[derive(Clone, Debug)]
pub struct MouseExtInvocation {
    pub connection: u64,
    pub self_ref: u32,
    pub command: MouseExtCommand,
    /// Wire refs this client was sent, mapped back to VM object ids.
    pub refs: WireRefMap,
}

/// A decoded c2s `0x0081` topic href waiting for `/client/Topic` dispatch.
#[derive(Clone, Debug)]
pub struct TopicInvocation {
    /// Stable connection id, for the same reason as `VerbInvocation`.
    pub connection: u64,
    pub href: String,
}

/// A verb or arrow-key step a client sent, for the tick loop's command queue.
#[derive(Debug)]
pub enum ClientCommand {
    Move(MoveIntent),
    Verb(VerbInvocation),
}

/// A decoded arrow-key step. The VM performs the move through the atom's real
/// `Move()` chain; the server only serializes the resulting position.
#[derive(Clone, Debug)]
pub struct MoveIntent {
    pub connection: u64,
    pub dir: u8,
    /// When the frame carrying this step was read from the socket.
    pub received_at: Option<Instant>,
    pub(crate) trace: Option<crate::input_trace::CommandTrace>,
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
    /// `client.key`: the account key, or `Guest-<computer id>` for a guest.
    pub key: String,
    /// DreamDaemon's membership result for a hub-certified account.
    pub member_days: Option<i32>,
    pub addr: SocketAddr,
    pub build: u32,
    /// `client.computer_id`, decimal, from the login credential.
    pub computer_id: String,
    /// TopicData: the connect URL's query, one leading `#`/`?` dropped.
    pub topic: String,
}

#[derive(Clone)]
pub struct ServerConfig {
    #[cfg(test)]
    pub listen: SocketAddr,
    /// Private DreamDaemon listener serving the RustDream auth oracle.
    pub dd_auth: Option<SocketAddr>,
    pub limits: super::limits::NetLimits,
    /// Server protocol major version reported in the handshake reply.
    pub version: u32,
    /// FormatFlags word in the 0x003b config frame.
    pub world_flags: u32,
    pub skin: String,
    pub hub: String,
    /// The world's resource availability list. Ordinals are indices in this vec.
    pub resources: Vec<ResourceFile>,
    /// Full `0x003b` body for this world.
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
    /// Transformed `world.domain` bytes used as the second login-record cipher.
    pub login_domain_key: Vec<u8>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            #[cfg(test)]
            listen: "127.0.0.1:4000".parse().unwrap(),
            dd_auth: None,
            limits: Default::default(),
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
            login_domain_key: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Handshake,
    Recycled,
    ServerTopic,
    AwaitingOracleHandshake,
    AwaitingLogin,
    AwaitingCertification,
    ConfirmingCertification,
    Active,
}

enum TransferPayload {
    Owned(Arc<[u8]>),
    Bundle(BundleStream),
}

impl TransferPayload {
    fn len(&self) -> usize {
        match self {
            Self::Owned(bytes) => bytes.len(),
            Self::Bundle(bundle) => bundle.compressed_len(),
        }
    }

    fn slice(&self, start: usize, end: usize) -> Vec<u8> {
        match self {
            Self::Owned(bytes) => bytes[start..end].to_vec(),
            Self::Bundle(bundle) => bundle.read_range(start, end),
        }
    }
}

struct Transfer {
    total: u32,
    payload: TransferPayload,
    /// Bytes per data packet: `RES_CHUNK` for load_rsc bundles,
    /// `FILE_PACKET` for whole-file pushes.
    chunk: usize,
    /// Unsent bytes of pushed files (`Owned`), charged against
    /// `Client::pushed_transfer_bytes` until pulled or expired.
    held_file_bytes: usize,
    /// Output stream offset after the latest queued offer or data packet.
    write_end: u64,
    /// Payload size of the most recently queued data packet (0 for unpulled offers).
    last_packet_len: usize,
    /// Next sequential data packet index (`1..total`, matching DD's `FileSender::packet_index`).
    next_pkt: u32,
    last_activity: Instant,
}

impl Transfer {
    fn new(
        total: u32,
        payload: TransferPayload,
        chunk: usize,
        held_file_bytes: usize,
        now: Instant,
    ) -> Self {
        Self {
            total,
            payload,
            chunk,
            held_file_bytes,
            write_end: 0,
            last_packet_len: 0,
            next_pkt: 1,
            last_activity: now,
        }
    }

    fn new_bundle(total: u32, bundle: BundleStream, now: Instant) -> Self {
        Self::new(total, TransferPayload::Bundle(bundle), RES_CHUNK, 0, now)
    }

    fn new_file(total: u32, data: Arc<[u8]>, now: Instant) -> Self {
        let held = data.len();
        Self::new(total, TransferPayload::Owned(data), FILE_PACKET, held, now)
    }
}

struct Client {
    conn_id: u64,
    stream: TcpStream,
    addr: SocketAddr,
    reader: C2sFrameReader,
    read_eof: bool,
    intake: intake::Intake,
    out: Vec<u8>,
    out_written: u64,
    max_out_bytes: usize,
    output_overflow: bool,
    /// UI frames the VM emits during client login. DreamSeeker has no skin yet
    /// at that point, so winsets would produce "Element ... not found" and the
    /// browse bodies would be dropped. They are replayed once 0x00af is sent.
    pending_ui: Vec<Vec<u8>>,
    pending_ui_bytes: usize,
    skin_sent: bool,
    phase: Phase,
    key: Option<u32>,
    oracle: Option<Oracle>,
    cert_proof: Option<(u32, Instant, dd_auth::Identity)>,
    seq: u16,
    /// How many entries of the resource list (static, then dynamic, in
    /// ordinal order) this connection has been sent. A `0x000e` appends to the
    /// client's own list, so a client that missed an entry would number every
    /// later resource one short.
    res_sent: usize,
    /// The login burst's resource list has gone out, so later entries reach
    /// this connection as incremental `0x000e` frames.
    res_listed: bool,
    transfers: HashMap<u32, Transfer>,
    /// Active multi-packet transfers promoted by a client pull (`+0x540` in DD)
    /// to stream remaining packets automatically as socket buffer drains.
    stream_queue: VecDeque<u32>,
    /// File push offers waiting for an active transfer slot: `(res_id, offer, transfer)`.
    waiting_offers: VecDeque<(u32, Vec<u8>, Transfer)>,
    pushed_transfer_bytes: usize,
    sent_refresh: bool,
    /// The world's initial `0x0037` has gone out. This can precede the world
    /// burst: a sleeping `/client/New` may set `client.fps` before its mob is
    /// bound, and that write's frame must not overtake the world's timing.
    timing_sent: bool,
    vm_bound: bool,
    /// The generated `client.screen` HUD for this connection, if any.
    hud: Option<WireHud>,
    /// Whether the first HUD batch (op 2) has been sent; later ones use op 3.
    hud_sent: bool,
    /// `hud_fingerprint` of the screen the stored `hud` was built from; `None`
    /// forces the next refresh to build (also after a build that missed a
    /// run-time icon ordinal).
    hud_fingerprint: Option<u64>,
    hud_member_digests: HashMap<u32, u64>,
    hud_digest_scratch: Vec<(u32, u64)>,
    hud_pixels: HashMap<u32, [i16; 4]>,
    keepalive: u16,
    last_keepalive: Instant,
    /// Wall time of the most recent socket read for this connection.
    last_input_at: Instant,
    connected: Instant,
    player_x: u16,
    player_y: u16,
    player_z: u16,
    player_dir: u8,
    /// The view the server last serialized to this connection, so a desired
    /// view that has not actually been sent is still delivered.
    view_sent: Option<ClientView>,
    resize_grid_from: Option<ResizeView>,
    // Map snapshot resets do not erase the dimensions already announced to the peer.
    bounds_sent: Option<[u8; 24]>,
    view: Option<ClientView>,
    /// Map records this connection holds, by table and ref, with what it was
    /// last told about each. Deltas compare against this; it is also the set of
    /// atoms the client may name in input.
    held: HashMap<(Table, u32), Held>,
    held_by_object: HashMap<u32, (Table, u32)>,
    /// Atom records published because an image named them. DD's image rescan
    /// retracts these when no image names them any more, including after an
    /// image's `vis_contents` is modified rather than the image removed.
    image_children: HashMap<u32, (Table, u32)>,
    vis_required: HashSet<u32>,
    vis_remote: HashMap<u32, (u16, u16, u16)>,
    /// Footprint the last `0x0061` armed: `(origin x, origin y, z, w, h)`.
    /// Turf refreshes outside it are left to the next full map refresh.
    cache: Option<(u16, u16, u16, u16, u16)>,
    /// The eye tile the cache was last centred on. DD recentres the cache when
    /// the eye drifts more than `CACHE_SLACK` tiles from it on either axis, or
    /// changes z (byond-re 101e3f60).
    cache_centre: Option<(u16, u16, u16)>,
    /// The vision fields of `0x0007` as last sent (`VisionSent`).
    vision_sent: VisionSent,
    /// The view origin last sent in `0x0007` flags 0x08/0x10 and the
    /// `0x0008` header.
    view_origin_sent: (u16, u16),
    /// Whether this link's live `0x003b` currently carries the
    /// `EYE_PERSPECTIVE` FormatFlags bit.
    perspective_sent: bool,
    /// Whether this link has actually been sent a positioned self record in
    /// `0x0007`. A fresh link starts without one, so a mob that is already
    /// contained must not get a bare `new` retracting a record it never had.
    self_record_sent: bool,
    /// The next `0x0007` must replace the mob's positioned self record with a
    /// bare `new`: `client.mob` just moved into a container, so its map
    /// appearance disappeared. A mapped eye atom can still get a full record in
    /// the frames that follow.
    self_bare_pending: bool,
    /// Area indices this client has an appearance binding for (`0x0020`).
    areas_bound: HashSet<u32>,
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
    /// Objects this connection started showing (a new map record, its own mob, a
    /// new screen atom) whose animate() list it has not been sent yet.
    anim_pending: Vec<u32>,
    /// The VM has supplied this connection's login mob position. Production
    /// servers must not send the world burst before this happens; otherwise the
    /// desktop centres the map on the snapshot's pre-login fallback position.
    player_ready: bool,
    pending_world: bool,
    /// When the client asked for the world while its mob was not placed yet.
    world_requested: Option<Instant>,
    /// This connection's own mob (`client.mob`) and its mob-table record.
    self_mob: Option<u32>,
    self_rec: SelfRec,
    /// The login body's TopicData (connect URL query), for `client/New`.
    login_topic: String,
    /// c2s `0x0017` client rate, clamped to 1..255 as DD stores it.
    client_rate: u8,
    /// The key DS uses as the mob's display name in `0x0026`.
    display_key: String,
    member_days: Option<i32>,
    computer_id: String,
    build: u32,
    vm_client: Option<u32>,
    /// The vis_contents record this connection was last sent, per holder.
    vis_sent: HashMap<u32, super::vis::VisRecord>,
    /// Atoms whose record this connection gained, lost or re-keyed since the last
    /// `sync_vis`: holders naming them (and they as holders) are looked at again.
    vis_touched: HashSet<u32>,
    /// Look at every holder on the next `sync_vis` (new connection, records reset).
    vis_full: bool,
    /// The map cache the last `sync_vis` saw; a different one rechecks every holder.
    vis_cache_seen: Option<(u16, u16, u16, u16, u16)>,
}

/// What a connection was last told about one map record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    object: u32,
    key: u16,
    x: u16,
    y: u16,
    z: u16,
    dir: u8,
    appid: u32,
    pixel: [i16; 4],
}

struct ResizeView {
    view: ClientView,
    old_xy: (u16, u16),
    old_cache: (u16, u16, u16, u16, u16),
    growth: bool,
}

impl Held {
    fn of(o: &WireObject) -> Self {
        Self {
            object: o.object_id, key: o.key, x: o.x, y: o.y, z: o.z, dir: o.dir,
            appid: o.appid, pixel: o.pixel,
        }
    }
}

/// Frames that address named skin controls. Before 0x00af the client has no
/// interface, so these either error ("Element ... not found") or are dropped.
fn skin_dependent(typ: u16) -> bool {
    matches!(
        typ,
        S2C_OUTPUT | S2C_BROWSE | S2C_WINSET | S2C_WINGET | S2C_BROWSE_RSC
    )
}

/// Typed wire ref DD writes in an explicit eye descriptor. The eye is an
/// ordinary map atom, so its ref comes from the table its visual kind uses and
/// its tag is that atom's DM value tag (2 obj, 3 mob); without a published
/// record the caller falls back to a `0x29` VM value.
fn wire_eye_ref(world: &WireWorld, eye: u32, mob: u32) -> Option<EyeRef> {
    if eye == 0 || eye == mob {
        return None;
    }
    let table = world.objects.get(eye).map(|o| Table::for_kind(o.kind))?;
    let tag = match table {
        Table::Obj => 2,
        Table::Mob => 3,
    };
    world.refs.get(table, eye)
        .map(|(reference, _)| EyeRef { tag, reference })
}

impl Client {
    fn new(stream: TcpStream, addr: SocketAddr, conn_id: u64) -> Self {
        Self {
            conn_id,
            stream,
            addr,
            reader: C2sFrameReader::new(),
            read_eof: false,
            intake: intake::Intake::default(),
            out: Vec::new(),
            out_written: 0,
            max_out_bytes: crate::net::limits::NetLimits::default().max_out_bytes,
            output_overflow: false,
            pending_ui: Vec::new(),
            pending_ui_bytes: 0,
            skin_sent: false,
            phase: Phase::Handshake,
            key: None,
            oracle: None,
            cert_proof: None,
            seq: 1,
            res_sent: 0,
            res_listed: false,
            transfers: HashMap::new(),
            stream_queue: VecDeque::new(),
            waiting_offers: VecDeque::new(),
            pushed_transfer_bytes: 0,
            sent_refresh: false,
            timing_sent: false,
            vm_bound: false,
            hud: None,
            hud_sent: false,
            hud_fingerprint: None,
            hud_member_digests: HashMap::new(),
            hud_digest_scratch: Vec::new(),
            hud_pixels: HashMap::new(),
            keepalive: 0,
            last_keepalive: Instant::now(),
            last_input_at: Instant::now(),
            connected: Instant::now(),
            player_x: world::START_X,
            player_y: world::START_Y,
            player_z: 0,
            player_dir: world::DIR_SOUTH,
            view_sent: None,
            resize_grid_from: None,
            bounds_sent: None,
            view: None,
            held: HashMap::new(),
            held_by_object: HashMap::new(),
            image_children: HashMap::new(),
            vis_required: HashSet::new(),
            vis_remote: HashMap::new(),
            cache: None,
            cache_centre: None,
            vision_sent: VisionSent::fresh(),
            view_origin_sent: (0, 0),
            perspective_sent: false,
            self_record_sent: false,
            self_bare_pending: false,
            areas_bound: HashSet::new(),
            sent_appids: HashSet::new(),
            identity_mob: None,
            identity_appid: None,
            identity_body: None,
            anim_pending: Vec::new(),
            player_ready: false,
            pending_world: false,
            world_requested: None,
            self_mob: None,
            self_rec: SelfRec { reference: 0, key: 1 },
            login_topic: String::new(),
            client_rate: 0,
            display_key: String::new(),
            member_days: None,
            computer_id: String::new(),
            build: 0,
            vm_client: None,
            vis_sent: HashMap::new(),
            vis_touched: HashSet::new(),
            vis_full: true,
            vis_cache_seen: None,
        }
    }

    /// A client event, printed with `RUSTYOND_WIRE_LOG`.
    fn log(&self, s: impl Into<String>) {
        if wire_log_enabled() {
            eprintln!("[net] {}: {}", self.addr, s.into());
        }
    }

    /// Queue DD's `0x0000` quit message: `[reason u16]`, plus the version word
    /// for reasons 4 and 5. The caller then ends the link (DD deallocates it
    /// right after sending), so the frame is flushed and the socket closed.
    fn send_quit(&mut self, reason: QuitReason, version: u32) -> String {
        let mut body = (reason as u16).to_le_bytes().to_vec();
        if matches!(reason, QuitReason::VersionTooNew | QuitReason::VersionTooOld) {
            body.extend_from_slice(&version.to_le_bytes());
        }
        if self.key.is_some() {
            self.send(S2C_QUIT, &body);
        } else {
            // Before the 0x0001 reply there is no link key yet.
            self.send_raw_frame(S2C_QUIT, body);
        }
        format!("quit reason {}", reason as u16)
    }

    /// Queue an encrypted s2c frame. Skin-dependent UI traffic is held until
    /// the interface itself has been installed, matching DD's login ordering.
    fn send(&mut self, typ: u16, plain: &[u8]) {
        let Some(key) = self.key else { return };
        let encrypted_len = plain.len().saturating_add(1);
        let framed_len = encrypted_len.saturating_add(if encrypted_len > 65535 { 10 } else { 4 });
        if !self.output_room(framed_len) { return; }
        let body = encrypt_body(plain, key);
        if let Some(frame) = encode_frame(typ, &body) {
            if wire_log_enabled() {
                eprintln!("[net] -> {} type=0x{typ:04x} {}", self.addr, hex_dump(&frame));
            }
            if !self.skin_sent && skin_dependent(typ) {
                self.pending_ui_bytes += frame.len();
                self.pending_ui.push(frame);
            } else {
                self.queue_output(&frame);
                if typ == 0x003e && !self.output_overflow {
                    self.bounds_sent = plain.try_into().ok();
                }
            }
        }
    }

    /// The skin is on the wire now, so release any login UI the VM queued.
    fn skin_installed(&mut self) {
        if self.skin_sent {
            return;
        }
        self.skin_sent = true;
        self.pending_ui_bytes = 0;
        for frame in std::mem::take(&mut self.pending_ui) {
            self.queue_output(&frame);
        }
    }

    fn send_frames(&mut self, frames: Vec<(u16, Vec<u8>)>) {
        for (typ, body) in frames {
            self.send(typ, &body);
        }
    }

    /// Send an appearance body this connection must take (again), after each
    /// overlay and underlay member it does not have yet, as DD sends members
    /// before the appearance that names them (ServerSendAppearanceMsg).
    fn send_appearance(&mut self, world: &WireWorld, body: &[u8]) {
        let own = body.get(..4).map_or(0xffff, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        for child in referenced_appids(body) {
            if child != own {
                self.ensure_appid(world, child);
            }
        }
        self.send(S2C_APPEARANCE, body);
    }

    /// Publish `appid`'s body to this connection unless it already has it.
    fn ensure_appid(&mut self, world: &WireWorld, appid: u32) {
        if appid == 0xffff || self.sent_appids.contains(&appid) {
            return;
        }
        if let Some(body) = world.appearance_body(appid) {
            // DD sends an appearance's overlays and underlays before it.
            for child in referenced_appids(body) {
                if child != appid {
                    self.ensure_appid(world, child);
                }
            }
            self.send(S2C_APPEARANCE, body);
            self.sent_appids.insert(appid);
        }
    }

    /// The appearance id DD writes into `0x0007` for this client.
    ///
    /// With `client.eye == client.mob` it is the live own-mob identity published
    /// by `0x0026`/`0x0009`. With a different eye atom, the world-state builder
    /// takes its appearance from that atom (byond-re 101e4d00), so name the eye's
    /// published map appearance here while the object arrays keep the mob ref.
    fn self_appearance_appid(
        &mut self,
        world: Option<&WireWorld>,
        mob: u32,
        dir: u8,
    ) -> u32 {
        let fallback = self.identity_appid
            .unwrap_or_else(|| world.map_or(0xffff, |world| world.player_appid(dir)));
        let eye = self.view.as_ref().map_or(mob, |view| view.eye);
        if eye == mob {
            return fallback;
        }
        let Some(appid) = world.and_then(|world| world.objects.get(eye)).map(|o| o.appid) else {
            return fallback;
        };
        // A map appearance normally goes out with the viewport's object frames,
        // but an eye atom outside the cache still needs its body before `0x0007`.
        if let Some(world) = world {
            self.ensure_appid(world, appid);
        }
        appid
    }

    /// Note a `client.mob`/`client.eye` change before the view is updated.
    ///
    /// A mob entering a container's `.contents` loses its own map appearance:
    /// DD retracts its positioned `0x0007` record with one bare `new`, then
    /// leaves it out. This is independent of `client.eye`: with an AI eye the
    /// same frame can carry the bare record for the old mob while the eye atom
    /// keeps (or regains) a full map record.
    fn note_self_change(&mut self, mob: u32, _eye: u32, mob_mapped: bool) {
        let previous = self.view.as_ref();
        let mob_changed = previous.is_some_and(|view| view.mob != mob && view.mob != 0);
        if !mob_mapped && (self.self_record_sent || mob_changed) {
            self.self_bare_pending = true;
        }
        if mob_mapped {
            self.self_bare_pending = false;
        }
    }

    /// The record and shape for the next `0x0007` with an eye block.
    ///
    /// The mob's own record stays full while it is directly on a turf, even
    /// when the eye is elsewhere. When the mob is contained, the eye atom's own
    /// mob-table record is drawn instead of the mob's; an eye in the obj table
    /// keeps its ordinary `0x0008` record and gets no `0x0007` self record.
    fn take_self_record(
        &mut self,
        world: Option<&WireWorld>,
        mob: u32,
        eye: u32,
    ) -> (SelfRec, SelfRecordMode) {
        let mob_mapped = self.view.as_ref().map_or(true, |view| view.mob_mapped);
        let eye_mob_record = world
            .filter(|_| eye != 0 && eye != mob)
            .and_then(|w| w.objects.get(eye))
            .filter(|object| Table::for_kind(object.kind) == Table::Mob)
            .map(|object| {
                let (reference, key) = world.unwrap().refs.get(Table::Mob, eye)
                    .unwrap_or((object.reference, object.key));
                SelfRec { reference, key }
            });
        let (record, mode) = if self.self_bare_pending {
            self.self_bare_pending = false;
            (self.self_rec, SelfRecordMode::BareNew)
        } else if let Some(record) = eye_mob_record {
            (record, SelfRecordMode::Full)
        } else if mob_mapped {
            (self.self_rec, SelfRecordMode::Full)
        } else {
            (self.self_rec, SelfRecordMode::Empty)
        };
        // Only a full record leaves a positioned self on the client. The bare
        // `new` replaces it; an empty tail sends nothing and leaves the state as
        // it was (normally already retracted by that bare record).
        match mode {
            SelfRecordMode::Full => self.self_record_sent = true,
            SelfRecordMode::BareNew => self.self_record_sent = false,
            SelfRecordMode::Empty => {}
        }
        (record, mode)
    }

    /// The vision fields the next `0x0007` must carry, marked as sent.
    /// `position` is the tile pair the previous world state named: DD sets its
    /// x/y axis bits from that pair, not from the mob's `dir` (101e4d00).
    fn take_vision(&mut self, eye: &EyeState, position: Option<(u16, u16)>) -> VisionDelta {
        let delta = self.vision_sent.delta(eye);
        self.vision_sent.commit(&delta);
        VisionDelta {
            view_origin_sent: Some(self.view_origin_sent),
            position_sent: position,
            ..delta
        }
    }

    /// Before a movement `0x0007`: the `0x0008` origin header dd.exe sends
    /// when the view origin moves. The `0x0007` built with `take_vision`'s
    /// delta carries the same change in 0x08/0x10.
    fn send_view_origin(&mut self, world: &WireWorld, x: u16, y: u16, view: Viewport) {
        let Some(now) = world.view_origin_clamped(x, y, view) else { return };
        if let Some(body) = WireWorld::view_origin_body(self.view_origin_sent, now) {
            self.send(S2C_INVIEW, &body);
        }
    }

    /// Record the view origin a `0x0007` at `(x, y)` carried.
    fn note_view_origin(&mut self, world: &WireWorld, x: u16, y: u16, view: Viewport) {
        if let Some(now) = world.view_origin_clamped(x, y, view) {
            self.view_origin_sent = now;
        }
    }

    /// Send the map cache centred on `(x, y, z)` in full (`0x0061`/`0x0020`)
    /// with the appearance bodies its cells name.
    fn send_full_cache(&mut self, world: &WireWorld, x: u16, y: u16, z: u16, view: Viewport) {
        let (ox, oy, w, h) = world.cache_rect(x, y, view);
        let cells = world.cache_gain(x, y, view, (u16::MAX, u16::MAX));
        let (turfs, areas) = world.cell_appids(&cells, z);
        for id in turfs {
            self.ensure_appid(world, id);
        }
        self.send(S2C_MAPGRID, &world.map_grid_body_with(x, y, z, view));
        for id in areas {
            self.ensure_appid(world, id);
        }
        let mut bound = std::mem::take(&mut self.areas_bound);
        self.send(S2C_TURFGRID, &world.turf_grid_body_bound(x, y, z, view, &mut bound));
        self.areas_bound = bound;
        self.cache = Some((ox, oy, z, w, h));
        self.cache_centre = Some((x, y, z));
    }

    /// Keep the map cache around a moving eye, as DD's per-tick turf pass does:
    /// nothing while the eye stays within `CACHE_SLACK` tiles of the centre
    /// the cache was sent for; past that, a `0x0014` with only the cells the
    /// client lacks (a full `0x0061` on a z change).
    fn follow_eye(&mut self, world: &WireWorld, x: u16, y: u16, z: u16, view: Viewport) {
        let Some((cx, cy, cz)) = self.cache_centre else { return };
        if cz == z && x.abs_diff(cx) <= CACHE_SLACK && y.abs_diff(cy) <= CACHE_SLACK {
            return;
        }
        let old = self.cache.filter(|c| c.2 == z && cz == z);
        let Some((oox, ooy, _, _, _)) = old else {
            self.send_full_cache(world, x, y, z, view);
            return;
        };
        // DD keeps the cache, and its centre, while the recentred footprint
        // still has the same origin (the eye near a world edge).
        if world.cache_origin(x, y, view) == (oox, ooy) {
            return;
        }
        let cells = world.cache_gain(x, y, view, (oox, ooy));
        let (turfs, areas) = world.cell_appids(&cells, z);
        for id in turfs {
            self.ensure_appid(world, id);
        }
        let mut bound = std::mem::take(&mut self.areas_bound);
        let (map, area_grid) = world.cache_delta_bodies(x, y, z, view, (oox, ooy), &mut bound);
        self.areas_bound = bound;
        self.send(S2C_MAPGRID_DELTA, &map);
        for id in areas {
            self.ensure_appid(world, id);
        }
        self.send(S2C_TURFGRID, &area_grid);
        let (ox, oy, w, h) = world.cache_rect(x, y, view);
        self.cache = Some((ox, oy, z, w, h));
        self.cache_centre = Some((x, y, z));
        if crate::net::trace("map") {
            self.log(format!("cache follows eye to ({x},{y},{z}): {} new cells", cells.len()));
        }
    }

    fn viewport_in(&self, world: &WireWorld) -> Viewport {
        self.view.as_ref()
            .filter(|view| view.view_w > 0 && view.view_h > 0)
            .map(|view| view.viewport())
            .unwrap_or_else(|| world.viewport())
    }

    fn hold(&mut self, table: Table, o: &WireObject) {
        let old = self.held_by_object.insert(o.object_id, (table, o.reference));
        match old {
            Some(old) if old == (table, o.reference) => {}
            Some(old) => {
                self.held.remove(&old);
                self.anim_pending.push(o.object_id);
            }
            None => self.anim_pending.push(o.object_id),
        }
        let held = Held::of(o);
        let old_key = self.held.insert((table, o.reference), held).map(|h| h.key);
        // A new record, or one under a new key (the client tears the old atom down,
        // vis_contents included), needs its vis_contents again, and holders naming it
        // need its reference.
        if old != Some((table, o.reference)) || old_key != Some(held.key) {
            self.vis_touched.insert(o.object_id);
            self.vis_sent.remove(&o.object_id);
        }
    }

    /// Forget every record this connection holds (a world resend).
    fn reset_records(&mut self) {
        self.resize_grid_from = None;
        self.held.clear();
        self.held_by_object.clear();
        self.image_children.clear();
        self.vis_required.clear();
        self.vis_remote.clear();
        self.vis_sent.clear();
        self.vis_touched.clear();
        self.vis_full = true;
    }

    fn unhold(&mut self, object: u32) -> Option<(Table, u32, u16)> {
        let (table, reference) = self.held_by_object.remove(&object)?;
        self.image_children.remove(&object);
        self.vis_touched.insert(object);
        self.vis_sent.remove(&object);
        let held = self.held.remove(&(table, reference))?;
        Some((table, reference, held.key))
    }

    /// Bring the records this connection holds in line with the scene.
    ///
    /// `only = None` is a full pass over the client's map cache, retracting
    /// every held record outside it; `Some(ids)` checks just those atoms. New
    /// or changed records go out as table frames (objs in `0x0008`, mobs in a
    /// header-less `0x0007`) after their appearance bodies; records that left
    /// the cache get an OffView `pos`. The own mob is drawn by `0x0007` only
    /// while it still sits directly on a turf; when it enters a container its
    /// record is retracted and the next `0x0007` replaces it with one bare
    /// `new`. An eye atom keeps its ordinary map record. Nothing is sent before
    /// the world burst.
    fn sync_objects(&mut self, world: &WireWorld, only: Option<&[u32]>) {
        if !self.sent_refresh {
            return;
        }
        let view = self.viewport_in(world);
        let (ox, oy, w, h) = world.cache_rect(self.player_x, self.player_y, view);
        let z = self.player_z;
        let inside = |o: &WireObject| {
            o.z == z
                && o.x >= ox && u32::from(o.x - ox) < u32::from(w)
                && o.y >= oy && u32::from(o.y - oy) < u32::from(h)
        };
        let me = self.self_mob;
        let mut updates: Vec<WireObject> = Vec::new();
        let mut gone: Vec<(Table, u32, u16)> = Vec::new();
        let consider = |c: &mut Client, o: &WireObject, updates: &mut Vec<WireObject>| {
            let table = Table::for_kind(o.kind);
            if c.held.get(&(table, o.reference)) != Some(&Held::of(o)) {
                updates.push(o.clone());
            }
        };
        match only {
            None => {
                let visible = world.objects.in_rect(ox, oy, w, h, z);
                let mut keep: HashSet<(Table, u32)> = HashSet::with_capacity(visible.len());
                for o in visible {
                    if Some(o.object_id) == me {
                        continue;
                    }
                    keep.insert((Table::for_kind(o.kind), o.reference));
                    consider(self, o, &mut updates);
                }
                let stale: Vec<u32> = self.held.iter()
                    .filter(|(k, held)| !keep.contains(k)
                        && !self.vis_required.contains(&held.object)
                        && !self.image_children.contains_key(&held.object))
                    .map(|(_, held)| held.object)
                    .collect();
                for object in stale {
                    if let Some(g) = self.unhold(object) {
                        gone.push(g);
                    }
                }
            }
            Some(ids) => {
                for &id in ids {
                    match world.objects.get(id) {
                        Some(o) if Some(id) != me && inside(o) => {
                            // A slot that changed tables or refs is a new record.
                            if self.held_by_object.get(&id)
                                .is_some_and(|&k| k != (Table::for_kind(o.kind), o.reference))
                            {
                                if let Some(g) = self.unhold(id) {
                                    gone.push(g);
                                }
                            }
                            consider(self, o, &mut updates);
                        }
                        // An image-only child lives outside the map and the
                        // screen list, so a visual change on it must not be
                        // mistaken for a map object leaving the cache: that
                        // would drop the record and the provenance DD's image
                        // rescan needs when the image is removed.
                        _ if self.vis_required.contains(&id)
                            || self.image_children.contains_key(&id) => {}
                        _ => {
                            if let Some(g) = self.unhold(id) {
                                gone.push(g);
                            }
                        }
                    }
                }
            }
        }
        // If the mob's positioned own record was retracted while it is
        // contained, the next `0x0007` needs one bare `new` to replace it. A
        // fresh link never had that record, and a mapped eye atom keeps its own.
        let mob_mapped = self.view.as_ref().map_or(true, |view| view.mob_mapped);
        if self.self_record_sent && !mob_mapped
            && gone.iter().any(|(_, object, _)| Some(*object) == me)
        {
            self.self_bare_pending = true;
        }
        if !gone.is_empty() {
            for table in [Table::Obj, Table::Mob] {
                let records: Vec<(u32, u16)> = gone.iter()
                    .filter(|(t, _, _)| *t == table)
                    .map(|&(_, r, k)| (r, k))
                    .collect();
                if !records.is_empty() {
                    self.send_frames(WireWorld::offview_frames(table, &records));
                }
            }
        }
        if updates.is_empty() {
            return;
        }
        for o in &updates {
            self.ensure_appid(world, o.appid);
        }
        for o in &updates {
            self.hold(Table::for_kind(o.kind), o);
        }
        let refs: Vec<&WireObject> = updates.iter().collect();
        self.send_frames(WireWorld::object_frames(&refs));
    }

    fn sync_screen_pixels(&mut self, vm: &Vm<'_>, unchanged: &HashSet<u32>) {
        let Some(hud) = &self.hud else { return };
        let mut updates = Vec::new();
        let mut pixels = HashMap::new();
        for placement in &hud.placements {
            if !matches!(placement.kind, 2 | 3) {
                continue;
            }
            let id = placement.object_id;
            let old = self.hud_pixels.get(&id).copied().unwrap_or([0; 4]);
            let pixel = if unchanged.contains(&id) { old } else { super::wire::pixel_offsets(vm, id) };
            if pixel != [0; 4] {
                pixels.insert(id, pixel);
            }
            if self.sent_refresh && pixel != old {
                let table = Table::for_wire_kind(placement.kind);
                if let Some(held) = self.held.get_mut(&(table, placement.ref_id))
                    && held.object == id
                {
                    if held.pixel == pixel {
                        continue;
                    }
                    held.pixel = pixel;
                }
                updates.push((table, placement.ref_id, placement.key, pixel));
            }
        }
        self.hud_pixels = pixels;
        if !updates.is_empty() {
            self.send_frames(WireWorld::screen_pixel_frames(&updates));
        }
    }

    fn sync_grown_cache(&mut self, world: &WireWorld, resize: &ResizeView, viewport: Viewport) {
        let (x, y, z) = (self.player_x, self.player_y, self.player_z);
        let (ox, oy, w, h) = world.cache_rect(x, y, viewport);
        let (old_x, old_y, old_z, old_w, old_h) = resize.old_cache;
        let (old_width, old_height) = resize.old_xy;
        let end_x = ox.saturating_add(w).min(world.width);
        let end_y = oy.saturating_add(h).min(world.height);
        let old_end_x = old_x.saturating_add(old_w).min(old_width);
        let old_end_y = old_y.saturating_add(old_h).min(old_height);
        if (ox, oy, end_x, end_y, z) != (old_x, old_y, old_end_x, old_end_y, old_z) {
            let mut cells = Vec::new();
            let mut areas = Vec::new();
            for cy in oy..end_y {
                for cx in ox..end_x {
                    if z == old_z && (old_x..old_end_x).contains(&cx) && (old_y..old_end_y).contains(&cy) {
                        continue;
                    }
                    let cell = (u32::from(z) * u32::from(world.height) + u32::from(cy))
                        * u32::from(world.width) + u32::from(cx);
                    let appid = world.turf_appid(cx, cy, z);
                    let area = world.turf_area_index.get(cell as usize).copied().unwrap_or(0xffff);
                    self.ensure_appid(world, appid);
                    if area != 0xffff && self.areas_bound.insert(area)
                        && let Some(&(_, appid)) = world.area_appids.iter().find(|&&(id, _)| id == area)
                    {
                        self.ensure_appid(world, appid);
                        areas.push((area, appid));
                    }
                    cells.push((cell, appid, area));
                }
            }
            if !cells.is_empty() || !areas.is_empty() {
                for body in WireWorld::cell_refresh_bodies(&cells, &areas) {
                    self.send(S2C_CELL_REFRESH, &body);
                }
            }
            self.cache = Some((ox, oy, z, w, h));
            self.cache_centre = Some((x, y, z));
            self.sync_objects(world, None);
            self.vis_full = true;
        }
        // The map journal's vis pass has already drained for this resize.
        self.send(S2C_CLIENT_READY, &[]);
    }

    /// Publish a visual change on an atom that is visible only because a
    /// `client.images` image named it as a `vis_contents` child. Such an atom has
    /// no `world.objects` record, so `sync_objects` never reaches it; TG's radial
    /// slices live here, and `MouseEntered` changes their `icon_state`.
    fn sync_image_children(&mut self, world: &WireWorld, objects: &[u32]) {
        if !self.sent_refresh {
            return;
        }
        let mut updates = Vec::new();
        for &object in objects {
            let Some(&(table, reference)) = self.image_children.get(&object) else { continue };
            if self.held_by_object.get(&object) != Some(&(table, reference)) {
                continue;
            }
            let Some(old) = self.held.get(&(table, reference)).copied() else { continue };
            if old.object != object {
                continue;
            }
            let Some(&appid) = world.visual_appids.get(&object) else { continue };
            if old.appid == appid {
                continue;
            }
            let kind = if table == Table::Mob { 0x08 } else { 0x09 };
            updates.push(WireObject {
                pixel: old.pixel,
                object_id: object,
                appid,
                x: old.x,
                y: old.y,
                z: old.z,
                dir: old.dir,
                kind,
                reference,
                key: old.key,
            });
        }
        if updates.is_empty() {
            return;
        }
        // Appearance bodies precede the records that name them, as for an
        // ordinary map movable.
        for o in &updates {
            self.ensure_appid(world, o.appid);
        }
        for o in &updates {
            self.hold(Table::for_kind(o.kind), o);
        }
        let refs: Vec<&WireObject> = updates.iter().collect();
        self.send_frames(WireWorld::object_frames(&refs));
    }

    /// Publish dirty cells before their object arrays, then return the links
    /// for the caller to publish after the referenced objects are registered.
    fn prepare_vis(
        &mut self, world: &WireWorld, state: &VisState, remote: HashMap<u32, VisPosition>,
    ) -> (Vec<super::vis::VisRecord>, Vec<super::vis::VisRecord>, usize) {
        use super::vis::{VisRecord, VIS_TURF};
        let previous = std::mem::replace(&mut self.vis_remote, remote);
        let cell = |(x, y, z): VisPosition| {
            ((u32::from(z) * u32::from(world.height) + u32::from(y)) * u32::from(world.width)) + u32::from(x)
        };
        let old_cells: HashSet<_> = previous.values().copied().map(cell).collect();
        let new_cells: HashSet<_> = self.vis_remote.values().copied().map(cell).collect();
        let links_cell = |items: &[super::vis::VisItem], cells: &HashSet<u32>| {
            items.iter().any(|item| item.kind == VIS_TURF && cells.contains(&item.value))
        };
        let mut old_holders = HashSet::new();
        let mut old_atoms = HashSet::new();
        if !old_cells.is_empty() {
            for record in self.vis_sent.values() {
                match record {
                    VisRecord::Turf { x, y, z, items, .. } if links_cell(items, &old_cells) => {
                        old_holders.insert((*x, *y, *z));
                    }
                    VisRecord::Atom { kind, reference, items } if links_cell(items, &old_cells) => {
                        old_atoms.insert((*kind, *reference));
                    }
                    _ => {}
                }
            }
        }
        self.vis_full |= previous != self.vis_remote;
        let (mut records, unsent) = self.vis_records(state, &|x, y, z| world.turf_appid(x, y, z));
        let mut refresh = std::collections::BTreeSet::new();
        for (&id, &(x, y, z)) in &previous {
            if !self.vis_remote.contains_key(&id) && !self.caches_cell(x, y, z)
                && !new_cells.contains(&cell((x, y, z)))
            {
                self.vis_sent.remove(&id);
                records.push(VisRecord::Turf { x, y, z, appid: 0xffff, items: Vec::new() });
                refresh.insert((z, y, x));
            }
        }
        if !old_cells.is_empty() || !new_cells.is_empty() {
            for record in &records {
                if let VisRecord::Turf { x, y, z, items, .. } = record
                    && (old_holders.contains(&(*x, *y, *z))
                        || links_cell(items, &new_cells))
                {
                    refresh.insert((*z, *y, *x));
                }
            }
            records.sort_by_key(|record| match record {
                VisRecord::Turf { x, y, z, .. } => (1, *z, *y, *x),
                VisRecord::Atom { .. } => (0, 0, 0, 0),
            });
        }
        let mut cells = Vec::new();
        let mut bindings = Vec::new();
        for (z, y, x) in refresh {
            if x >= world.width || y >= world.height || z >= world.depth { continue; }
            let flat = cell((x, y, z));
            let appid = world.turf_appid(x, y, z);
            self.ensure_appid(world, appid);
            let area = world.turf_area_index.get(flat as usize).copied().unwrap_or(0xffff);
            if self.areas_bound.insert(area)
                && let Some(&(_, look)) = world.area_appids.iter().find(|&&(id, _)| id == area)
            {
                self.ensure_appid(world, look);
                bindings.push((area, look));
            }
            cells.push((flat, appid, area));
        }
        for body in WireWorld::cell_refresh_bodies(&cells, &bindings) {
            self.send(S2C_CELL_REFRESH, &body);
        }
        let (mapped, cells) = records.into_iter().partition(|record| match record {
            VisRecord::Atom { kind, reference, items }
                if old_atoms.contains(&(*kind, *reference)) || links_cell(items, &new_cells) =>
            {
                !self.hud.as_ref().is_some_and(|hud| hud.placements.iter().any(|p| {
                    let table = Table::for_wire_kind(p.kind);
                    (table == Table::Mob) == (*kind == super::vis::VIS_MOB) && p.ref_id == *reference
                }))
            }
            _ => false,
        });
        (mapped, cells, unsent)
    }

    fn known_vis_ref(&self, object: u32) -> Option<(Table, u32)> {
        if self.self_mob == Some(object) {
            return Some((Table::Mob, self.self_rec.reference));
        }
        if let Some(p) = self.hud.as_ref().and_then(|h| h.placements.iter().find(|p| p.object_id == object)) {
            return Some((Table::for_wire_kind(p.kind), p.ref_id));
        }
        self.held_by_object.get(&object).copied()
    }

    fn vis_root(&self, world: &WireWorld, object: u32) -> bool {
        if self.self_mob == Some(object)
            || self.hud.as_ref().is_some_and(|h| h.placements.iter().any(|p| p.object_id == object))
        {
            return true;
        }
        world.objects.get(object).is_some_and(|o| self.caches_cell(o.x, o.y, o.z))
            && self.held_by_object.contains_key(&object)
    }

    fn reachable_vis(&self, world: &WireWorld, state: &VisState) -> VisReach {
        let mut pending = Vec::new();
        self.for_each_candidate_vis_holder(state, |id| {
            if let Some(holder) = state.holders.get(&id)
                && match holder.place {
                    VisPlace::Turf(x, y, z) => self.caches_cell(x, y, z),
                    VisPlace::Movable(object) => self.vis_root(world, object),
                    VisPlace::Other => false,
                }
            {
                pending.push(id);
            }
        });
        let mut visited = HashSet::new();
        let mut required = VisReach::default();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) { continue; }
            if let Some(holder) = state.holders.get(&id) {
                for entry in &holder.items {
                    match *entry {
                        VisEntry::Movable(object) => {
                            required.movables.insert(object);
                            pending.push(object);
                        }
                        VisEntry::Turf { object, x, y, z, .. } => {
                            pending.push(object);
                            if !self.caches_cell(x, y, z) && required.turfs.insert(object, (x, y, z)).is_none() {
                                for movable in world.objects.in_rect(x, y, 1, 1, z) {
                                    if required.movables.insert(movable.object_id) {
                                        pending.push(movable.object_id);
                                    }
                                }
                            }
                        }
                        VisEntry::Other => {}
                    }
                }
            }
        }
        required
    }

    fn for_each_candidate_vis_holder(&self, state: &VisState, mut visit: impl FnMut(u32)) {
        if let Some((x, y, z, width, height)) = self.cache
            && width != 0 && height != 0
        {
            let xs = x / VIS_CHUNK..=x.saturating_add(width - 1) / VIS_CHUNK;
            let ys = y / VIS_CHUNK..=y.saturating_add(height - 1) / VIS_CHUNK;
            if xs.len() * ys.len() <= state.turfs_by_chunk.len() {
                for cy in ys {
                    for cx in xs.clone() {
                        if let Some(ids) = state.turfs_by_chunk.get(&(cx, cy, z)) {
                            ids.iter().copied().for_each(&mut visit);
                        }
                    }
                }
            } else {
                for (&(cx, cy, cz), ids) in &state.turfs_by_chunk {
                    if cz == z && xs.contains(&cx) && ys.contains(&cy) {
                        ids.iter().copied().for_each(&mut visit);
                    }
                }
            }
        }
        let hud = self.hud.as_ref().map_or(&[][..], |hud| hud.placements.as_slice());
        if state.movable_holders.len() <= self.held_by_object.len() + hud.len() + 1 {
            state.movable_holders.iter().copied().for_each(visit);
        } else {
            self.held_by_object.keys().copied()
                .chain(self.self_mob)
                .chain(hud.iter().map(|p| p.object_id))
                .filter(|id| state.movable_holders.contains(id))
                .for_each(visit);
        }
    }

    /// The `0x00d8` records this connection needs now, in holder order, and how many
    /// entries it could not be told about. Only holders that changed, whose own or
    /// whose items' records this connection gained or lost, or (after a reset or a
    /// cache move) every holder, are looked at.
    fn vis_records(
        &mut self,
        state: &VisState,
        turf_appid: &dyn Fn(u16, u16, u16) -> u32,
    ) -> (Vec<super::vis::VisRecord>, usize) {
        use std::collections::BTreeSet;
        use super::vis::{turf_record, VisItem, VisRecord, VIS_MOB, VIS_OBJ, VIS_TURF};
        let cache_moved = self.cache != self.vis_cache_seen;
        self.vis_cache_seen = self.cache;
        let full = std::mem::take(&mut self.vis_full) || cache_moved;
        let touched = std::mem::take(&mut self.vis_touched);
        let mut ids: BTreeSet<u32> = if full {
            let mut ids = BTreeSet::new();
            self.for_each_candidate_vis_holder(state, |id| { ids.insert(id); });
            ids.extend(self.vis_sent.keys().copied());
            ids
        } else {
            let mut ids: BTreeSet<u32> = if state.changed.len() <= 64 {
                state.changed.iter().copied().collect()
            } else {
                let mut selected = BTreeSet::new();
                self.for_each_candidate_vis_holder(state, |id| {
                    if state.changed.contains(&id) { selected.insert(id); }
                });
                selected.extend(self.vis_sent.keys().filter(|id| state.changed.contains(id)).copied());
                selected
            };
            for &object in &touched {
                ids.insert(object);
                if let Some(holders) = state.by_item.get(&object) {
                    ids.extend(holders.iter().copied());
                }
            }
            ids
        };
        ids.extend(self.vis_remote.keys().copied());
        let table_kind = |table: Table| if table == Table::Mob { VIS_MOB } else { VIS_OBJ };
        let mut unsent = 0;
        let mut records = Vec::new();
        for id in ids {
            let remote = self.vis_remote.get(&id).copied();
            let Some(holder) = state.holders.get(&id) else {
                if let Some((x, y, z)) = remote {
                    let record = VisRecord::Turf { x, y, z, appid: turf_appid(x, y, z), items: Vec::new() };
                    if self.vis_sent.get(&id) != Some(&record) {
                        self.vis_sent.insert(id, record.clone());
                        records.push(record);
                    }
                    continue;
                }
                // The holder emptied or was deleted: a connection that was shown its
                // contents is told they are gone, where it still has the record.
                let empty = match self.vis_sent.remove(&id) {
                    Some(VisRecord::Turf { x, y, z, items, .. }) if !items.is_empty() && self.caches_cell(x, y, z) => {
                        Some(turf_record(x, y, z, 0xffff, Vec::new()))
                    }
                    Some(VisRecord::Atom { kind, reference, items }) if !items.is_empty()
                        && self.known_vis_ref(id).is_some_and(|(t, r)| table_kind(t) == kind && r == reference) =>
                    {
                        Some(VisRecord::Atom { kind, reference, items: Vec::new() })
                    }
                    _ => None,
                };
                if let Some(record) = empty {
                    self.vis_sent.insert(id, record.clone());
                    records.push(record);
                }
                continue;
            };
            let mut items = Vec::with_capacity(holder.items.len());
            let mut skipped = 0;
            for entry in &holder.items {
                match *entry {
                    VisEntry::Turf { object, cell, x, y, z }
                        if self.caches_cell(x, y, z) || self.vis_remote.contains_key(&object) => {
                        items.push(VisItem { kind: VIS_TURF, value: cell });
                    }
                    VisEntry::Movable(object) => match self.known_vis_ref(object) {
                        Some((table, reference)) => items.push(VisItem { kind: table_kind(table), value: reference }),
                        None => skipped += 1,
                    },
                    _ => skipped += 1,
                }
            }
            let record = match holder.place {
                VisPlace::Turf(x, y, z) if remote.is_some() => {
                    Some(VisRecord::Turf { x, y, z, appid: turf_appid(x, y, z), items })
                }
                VisPlace::Turf(x, y, z) if self.caches_cell(x, y, z) => {
                    Some(turf_record(x, y, z, turf_appid(x, y, z), items))
                }
                VisPlace::Movable(object) => self.known_vis_ref(object).map(|(table, reference)| {
                    VisRecord::Atom { kind: table_kind(table), reference, items }
                }),
                _ => None,
            };
            let Some(record) = record else {
                self.vis_sent.remove(&id);
                continue;
            };
            unsent += skipped;
            if self.vis_sent.get(&id) == Some(&record) {
                continue;
            }
            // A first record that holds nothing tells the client nothing new.
            let empty = match &record {
                VisRecord::Turf { items, .. } | VisRecord::Atom { items, .. } => items.is_empty(),
            };
            if empty && remote.is_none() && !self.vis_sent.contains_key(&id) {
                continue;
            }
            self.vis_sent.insert(id, record.clone());
            records.push(record);
        }
        (records, unsent)
    }

    /// Retract records whose atoms were destroyed.
    fn forget_objects(&mut self, ids: &[u32]) {
        let mut gone = Vec::new();
        for &id in ids {
            if let Some(g) = self.unhold(id) {
                gone.push(g);
            }
        }
        for table in [Table::Obj, Table::Mob] {
            let records: Vec<(u32, u16)> = gone.iter()
                .filter(|(t, _, _)| *t == table)
                .map(|&(_, r, k)| (r, k))
                .collect();
            if !records.is_empty() {
                self.send_frames(WireWorld::delete_frames(table, &records));
            }
        }
    }

    /// The VM atom a table ref names for this connection: its own mob, a map
    /// record it holds, or one of its screen atoms. Anything else is refused,
    /// so input can only name atoms the client was actually sent.
    fn resolve_ref(&self, table: Table, reference: u32) -> Option<u32> {
        if table == Table::Mob && reference == self.self_rec.reference {
            if let Some(mob) = self.self_mob {
                return Some(mob);
            }
        }
        if let Some(held) = self.held.get(&(table, reference)) {
            return Some(held.object);
        }
        self.hud.as_ref()?.placements.iter()
            .find(|p| p.ref_id == reference && Table::for_wire_kind(p.kind) == table)
            .map(|p| p.object_id)
    }

    /// Whether flat map cell `(x, y, z)` is inside the footprint this client
    /// was last sent.
    fn caches_cell(&self, x: u16, y: u16, z: u16) -> bool {
        self.cache.is_some_and(|(ox, oy, cz, w, h)| {
            cz == z && x >= ox && u32::from(x - ox) < u32::from(w)
                && y >= oy && u32::from(y - oy) < u32::from(h)
        })
    }


    fn send_raw_frame(&mut self, typ: u16, encrypted_body: Vec<u8>) {
        if let Some(frame) = encode_frame(typ, &encrypted_body) {
            if wire_log_enabled() {
                eprintln!("[net] -> {} type=0x{typ:04x} {}", self.addr, hex_dump(&frame));
            }
            self.queue_output(&frame);
        }
    }

    fn queue_oracle_frame(&mut self, frame: &Frame) -> Result<(), &'static str> {
        let data = encode_frame(frame.typ, &frame.payload).ok_or("oversized DD auth response")?;
        if !self.queue_output(&data) { return Err("DD auth output exceeds queue limit"); }
        Ok(())
    }

    fn output_room(&mut self, additional: usize) -> bool {
        if self.output_overflow { return false; }
        let queued = self
            .out
            .len()
            .saturating_add(self.pending_ui_bytes)
            .saturating_add(self.pushed_transfer_bytes)
            .saturating_add(additional);
        if queued > self.max_out_bytes {
            self.output_overflow = true;
            eprintln!("[net] connection {} output queue limit exceeded ({queued} > {}); ending link", self.conn_id, self.max_out_bytes);
            return false;
        }
        true
    }

    fn out_queued_end(&self) -> u64 {
        self.out_written.saturating_add(self.out.len() as u64)
    }

    fn release_transfer_bytes(&mut self, bytes: usize) {
        self.pushed_transfer_bytes = self.pushed_transfer_bytes.saturating_sub(bytes);
    }

    fn insert_transfer(&mut self, rid: u32, mut transfer: Transfer) {
        transfer.write_end = self.out_queued_end();
        self.pushed_transfer_bytes = self
            .pushed_transfer_bytes
            .saturating_add(transfer.held_file_bytes);
        if let Some(old) = self.transfers.insert(rid, transfer) {
            self.release_transfer_bytes(old.held_file_bytes);
        }
    }

    fn resume_offers(&mut self, max_active: usize) {
        while self.transfers.len() < max_active {
            let Some((rid, offer, mut transfer)) = self.waiting_offers.pop_front() else {
                break;
            };
            self.release_transfer_bytes(offer.len());
            self.send(S2C_RESOURCE, &offer);
            if self.output_overflow {
                self.release_transfer_bytes(transfer.held_file_bytes);
                break;
            }
            transfer.write_end = self.out_queued_end();
            transfer.last_activity = Instant::now();
            // `transfer.held_file_bytes` was already accounted when deferred.
            if let Some(old) = self.transfers.insert(rid, transfer) {
                self.release_transfer_bytes(old.held_file_bytes);
            }
        }
    }

    fn expire_transfers(&mut self, now: Instant, timeout: Duration) -> usize {
        if self.transfers.is_empty() {
            return 0;
        }
        let mut expired = 0usize;
        let mut freed = 0usize;
        self.transfers.retain(|_, t| {
            // Give slow links a 4 KiB/s transit allowance for the last dispatched
            // packet on top of the idle timeout; unpulled offers use `timeout`.
            let transit = Duration::from_secs(t.last_packet_len.div_ceil(4096) as u64);
            if now.saturating_duration_since(t.last_activity) >= timeout.saturating_add(transit) {
                expired += 1;
                freed = freed.saturating_add(t.held_file_bytes);
                false
            } else {
                true
            }
        });
        if freed > 0 {
            self.release_transfer_bytes(freed);
        }
        if expired > 0 {
            self.stream_queue.retain(|rid| self.transfers.contains_key(rid));
        }
        expired
    }

    fn queue_output(&mut self, bytes: &[u8]) -> bool {
        if !self.output_room(bytes.len()) { return false; }
        self.out.extend_from_slice(bytes);
        true
    }

    fn finish_transfer(&mut self, rid: u32, max_active: usize) {
        if let Some(removed) = self.transfers.remove(&rid) {
            self.release_transfer_bytes(removed.held_file_bytes);
        }
        self.stream_queue.retain(|&id| id != rid);
        self.resume_offers(max_active);
    }

    fn dispatch_next_packet(
        &mut self,
        rid: u32,
        max_active: usize,
        enforce_backpressure: bool,
    ) -> bool {
        let step = {
            let Some(t) = self.transfers.get_mut(&rid) else {
                self.stream_queue.retain(|&id| id != rid);
                return false;
            };
            let pkt = t.next_pkt.max(1);
            let total = t.total;
            let payload_len = t.payload.len();
            let off = (pkt.saturating_sub(1) as usize).saturating_mul(t.chunk);
            if pkt >= total || off >= payload_len {
                None
            } else {
                let end = (off + t.chunk).min(payload_len);
                let chunk_len = end - off;
                let release_held = chunk_len.min(t.held_file_bytes);
                if enforce_backpressure {
                    let body_len = 20 + chunk_len;
                    let enc_len = body_len.saturating_add(1);
                    let framed_len = enc_len.saturating_add(if enc_len > 65535 { 10 } else { 4 });
                    let projected = self
                        .out
                        .len()
                        .saturating_add(self.pending_ui_bytes)
                        .saturating_add(self.pushed_transfer_bytes.saturating_sub(release_held))
                        .saturating_add(framed_len);
                    if projected > self.max_out_bytes {
                        return false;
                    }
                }
                let chunk = t.payload.slice(off, end);
                t.next_pkt = pkt.saturating_add(1);
                t.held_file_bytes -= release_held;
                t.last_packet_len = chunk.len();
                t.last_activity = Instant::now();
                Some((pkt, total, off, chunk, release_held))
            }
        };
        let Some((pkt, total, off, chunk, release_held)) = step else {
            self.finish_transfer(rid, max_active);
            return false;
        };
        // Release the pulled slice from the pinned-file charge before queueing
        // `body` so moving bytes into `out` never double-counts against `max_out_bytes`.
        self.release_transfer_bytes(release_held);
        let body = make_data(rid, pkt, total, off as u32, &chunk);
        self.send(S2C_RESOURCE, &body);
        let write_end = self.out_queued_end();
        let done = if let Some(t) = self.transfers.get_mut(&rid) {
            t.write_end = write_end;
            t.next_pkt >= total
        } else {
            true
        };
        if done {
            self.finish_transfer(rid, max_active);
        } else if !self.stream_queue.contains(&rid) {
            self.stream_queue.push_back(rid);
        }
        true
    }

    fn pump_one_stream_packet(&mut self, max_active: usize) -> bool {
        if self.output_overflow {
            return false;
        }
        let stream_high_water = (self.max_out_bytes / 4).max(1);
        if self.out.len() >= stream_high_water {
            return false;
        }
        while let Some(&rid) = self.stream_queue.front() {
            if self.dispatch_next_packet(rid, max_active, true) {
                return true;
            }
            if self.stream_queue.front() == Some(&rid) {
                return false;
            }
        }
        false
    }

    fn flush_and_pump_transfers(&mut self, max_active: usize, had_work: &mut bool) -> io::Result<()> {
        const MAX_STREAM_PACKETS_PER_POLL: usize = 8;
        let before = self.out_written;
        self.flush()?;
        if self.out_written > before {
            *had_work = true;
        }
        if self.stream_queue.is_empty() || self.output_overflow {
            return Ok(());
        }
        for _ in 0..MAX_STREAM_PACKETS_PER_POLL {
            if !self.pump_one_stream_packet(max_active) {
                break;
            }
            *had_work = true;
            let before_pkt = self.out_written;
            self.flush()?;
            if self.out_written == before_pkt && !self.out.is_empty() {
                break;
            }
        }
        Ok(())
    }

    /// Flush as much of the output buffer as the socket accepts.
    fn flush(&mut self) -> io::Result<()> {
        if self.output_overflow {
            return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "output queue limit exceeded"));
        }
        let before = self.out_written;
        while !self.out.is_empty() {
            match self.stream.write(&self.out) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::BrokenPipe, "connection closed")),
                Ok(n) => {
                    self.out.drain(..n);
                    self.out_written = self.out_written.saturating_add(n as u64);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        if self.out_written > before {
            let now = Instant::now();
            for t in self.transfers.values_mut().filter(|t| t.write_end > before) {
                t.last_activity = now;
            }
        }
        Ok(())
    }
}

/// How far the eye may drift from the centre the map cache was sent for before
/// DD recentres it: the cache half-size `view/2 + 5` minus the movable
/// window's half-size `(view + 2)/2`, which is 4 for any view (byond-re
/// ServerResizeClientMap 101caec0, 101e3f60).
const CACHE_SLACK: u16 = 4;

struct PendingLatency {
    received: Instant,
    kind: &'static str,
    trace: Option<crate::input_trace::CommandTrace>,
    target_written: Option<u64>,
}

pub struct Server {
    listener: WorldListener,
    config: Arc<ServerConfig>,
    admission: super::limits::Admission,
    clients: Vec<Client>,
    connection_slots: HashMap<u64, usize>,
    /// One long-lived mutable wire scene. VM journal entries patch it in place
    /// instead of replacing it with a fresh full snapshot after every tick.
    world: Option<WireWorld>,
    verbs: Vec<VerbInvocation>,
    /// Decoded verb-argument expansions (c2s 0x003f) and resolutions (c2s
    /// 0x0039), both of which need a VM call before a reply can be sent.
    verb_expands: Vec<VerbListInvocation>,
    verb_resolves: Vec<VerbListInvocation>,
    /// `in world` expansions (c2s 0x007c) and plain-name resolves (c2s
    /// 0x002d), in arrival order, both built from the VM's world atoms on a tick.
    world_args: Vec<WorldArgInvocation>,
    /// Decoded arrow-key steps waiting for the VM's real `Move()` chain.
    moves: Vec<MoveIntent>,
    /// Arrival order of `moves` and `verbs` (true: the next verb), so the
    /// tick loop can run each client's commands in the order it sent them.
    command_order: Vec<bool>,
    /// Decoded mouse commands waiting for the VM's `/client` mouse procs.
    mouse: Vec<MouseInvocation>,
    /// Decoded c2s 0x0002 subtype 7 calls (MouseDrag/MouseDrop/MouseWheel).
    mouse_ext: Vec<MouseExtInvocation>,
    /// Decoded topic hrefs waiting for the VM's `/client/Topic`.
    topics: Vec<TopicInvocation>,
    /// Completed logins waiting for the VM to start their `/client/New`.
    logins: Vec<ClientLogin>,
    next_conn_id: u64,
    /// c2s 0x00a9 winget answers: (req id, decoded value), oldest first.
    winget_replies: Vec<(u32, String)>,
    /// c2s 0x006b stat tab selections: (VM client, index, token, name).
    stat_tabs: Vec<(u32, u16, u8, Option<String>)>,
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
    /// Content id -> first ordinal across `config.resources` and
    /// `dynamic_resources` (`resource_ordinal`).
    resource_ordinals: HashMap<u32, u32>,
    /// Movables whose wire state changed since the last `flush_object_deltas`.
    changed_objects: Vec<u32>,
    /// Image-only children whose appearance changed. They have no map record of
    /// their own, so `sync_objects` cannot publish their refresh.
    changed_image_children: Vec<u32>,
    /// Movables destroyed since the last `flush_object_deltas`.
    deleted_objects: Vec<u32>,
    /// Mobs whose step was already serialized by `apply_moved_mob`. The journal
    /// also records the VM loc change; without this marker it would send the
    /// teleport form a second time and cancel the movement frames.
    key_moved_mobs: HashSet<u32>,
    /// VM `/client` ids whose wire connection closed, waiting for the VM to run
    /// their `/client/Del` and destroy the object.
    closed_clients: Vec<u32>,
    /// Connection ids that disconnected since the previous poll (including links
    /// without a bound VM client), so command queues and hover state never leak.
    closed_connections: Vec<u64>,
    /// Login gate, input ticks and world Topic queue (`server_lifecycle.rs`).
    lifecycle: lifecycle::LinkGate,
    /// The animate() step lists clients were last sent, with their appearance ids.
    animations: super::animate::AnimCache,
    /// `client.images` ids, appearances and what each connection holds.
    images: super::images::ImageCache,
    /// Image frames recorded before the animation pass and sent at their VM order.
    pending_image_frames: Vec<PendingImageFrame>,
    /// Every vis_contents holder the VM has, as the wire sees it (`flush_vis_contents`).
    vis: VisState,
    vis_scanned: bool,
    vis_objects: HashMap<u32, WireObject>,
    vis_dirty: HashSet<u32>,
    /// Dispatched commands whose response flush has not happened yet.
    pending_latency: HashMap<u64, Vec<PendingLatency>>,
}

/// Connections survive reload; all world-scoped wire state is discarded.
pub(crate) struct RecycledLinks {
    clients: Vec<Client>,
    next_conn_id: u64,
}

/// Where a vis_contents holder is, for the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VisPlace {
    /// A turf at a 0-based cell.
    Turf(u16, u16, u16),
    /// A movable: sent only to connections that hold its record.
    Movable(u32),
    /// An image or anything else: not sent yet.
    Other,
}

/// One vis_contents entry, for the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VisEntry {
    /// A turf: its flat cell index, and its 0-based cell.
    Turf { object: u32, cell: u32, x: u16, y: u16, z: u16 },
    /// An obj or mob: its record, when the connection holds one.
    Movable(u32),
    /// An image, or an atom off the map grid.
    Other,
}

type VisPosition = (u16, u16, u16);

#[derive(Default)]
struct VisReach {
    movables: HashSet<u32>,
    turfs: HashMap<u32, VisPosition>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VisHolder {
    place: VisPlace,
    items: Vec<VisEntry>,
}

/// The wire's view of every non-empty vis_contents.
#[derive(Default)]
struct VisState {
    /// Holders with something in their vis_contents, in id order.
    holders: std::collections::BTreeMap<u32, VisHolder>,
    /// Movable item -> the holders that name it.
    by_item: HashMap<u32, Vec<u32>>,
    turfs_by_chunk: HashMap<(u16, u16, u16), Vec<u32>>,
    /// Holders that changed (emptied and deleted ones included) in this flush.
    changed: HashSet<u32>,
    movable_holders: HashSet<u32>,
}

const VIS_CHUNK: u16 = 16;

impl VisState {
    /// Record `holder`'s new contents; `None` (or an empty list) drops it.
    fn set(&mut self, id: u32, holder: Option<VisHolder>) {
        let holder = holder.filter(|h| !h.items.is_empty());
        if let Some(old) = self.holders.remove(&id) {
            self.movable_holders.remove(&id);
            if let VisPlace::Turf(x, y, z) = old.place {
                let chunk = (x / VIS_CHUNK, y / VIS_CHUNK, z);
                if let Some(ids) = self.turfs_by_chunk.get_mut(&chunk) {
                    ids.retain(|&member| member != id);
                    if ids.is_empty() {
                        self.turfs_by_chunk.remove(&chunk);
                    }
                }
            }
            for entry in old.items {
                if let VisEntry::Movable(item) = entry
                    && let Some(list) = self.by_item.get_mut(&item)
                {
                    list.retain(|&h| h != id);
                    if list.is_empty() {
                        self.by_item.remove(&item);
                    }
                }
            }
        }
        if let Some(holder) = holder {
            if let VisPlace::Turf(x, y, z) = holder.place {
                self.turfs_by_chunk.entry((x / VIS_CHUNK, y / VIS_CHUNK, z)).or_default().push(id);
            } else if matches!(holder.place, VisPlace::Movable(_)) {
                self.movable_holders.insert(id);
            }
            for entry in &holder.items {
                if let VisEntry::Movable(item) = *entry {
                    let list = self.by_item.entry(item).or_default();
                    if !list.contains(&id) {
                        list.push(id);
                    }
                }
            }
            self.holders.insert(id, holder);
        }
        self.changed.insert(id);
    }
}

fn image_vis_table(kind: u8) -> Option<Table> {
    match kind {
        2 => Some(Table::Obj),
        3 => Some(Table::Mob),
        _ => None,
    }
}

/// Every movable atom DD's image rescan reaches from `images`, in the order the
/// image frames name them. It follows `vis_contents` through each child too
/// (`FUN_101cd8e0`), not just the refs named in the image frame.
fn image_child_entries(
    vm: &Vm<'_>,
    world: &WireWorld,
    images: &[WireImage],
) -> Vec<(u32, Table, u32)> {
    let mut pending = std::collections::VecDeque::new();
    for image in images {
        for &(kind, reference) in &image.vis {
            if let Some(table) = image_vis_table(kind) {
                pending.push_back((table, reference));
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    while let Some((table, reference)) = pending.pop_front() {
        let Some(object) = world.refs.owner(table, reference) else { continue };
        if !seen.insert((table, object)) {
            continue;
        }
        let Some(kind @ (0x08 | 0x09)) = live_object_kind(vm, object) else { continue };
        if Table::for_kind(kind) != table {
            continue;
        }
        let Some((current, _)) = world.refs.get(table, object) else { continue };
        if current != reference {
            continue;
        }
        out.push((object, table, reference));
        for child in vm.vis_contents_of(object) {
            let Some(child_kind @ (0x08 | 0x09)) = live_object_kind(vm, child) else { continue };
            let child_table = Table::for_kind(child_kind);
            if let Some((child_ref, _)) = world.refs.get(child_table, child) {
                pending.push_back((child_table, child_ref));
            }
        }
    }
    out
}

/// The same children keyed by VM object, for comparing an image list before
/// and after a batch of image events.
fn image_child_records(
    vm: &Vm<'_>,
    world: &WireWorld,
    images: &[WireImage],
) -> HashMap<u32, (Table, u32)> {
    image_child_entries(vm, world, images).into_iter()
        .map(|(object, table, reference)| (object, (table, reference)))
        .collect()
}

/// The atom records for those children, sent just after the image frame that
/// names them. The holder itself is not an atom record, so these are not
/// reachable through the ordinary vis pass.
fn image_vis_records(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    children: &HashMap<u32, (Table, u32)>,
    recycled: &mut Vec<u32>,
) -> Vec<WireObject> {
    let mut out = Vec::new();
    for (&object, &(table, _reference)) in children {
        let Some(kind @ (0x08 | 0x09)) = live_object_kind(vm, object) else { continue };
        if Table::for_kind(kind) != table {
            continue;
        }
        let Some(body) = map_body(vm, resources, world, object, 0, recycled) else { continue };
        let (appid, _, reused) = world.intern_appearance(body);
        if reused {
            recycled.push(appid);
        }
        // Keep one global user for the child's current look, and let a later
        // visual mutation find the id it replaces. Interning acquires a user on
        // every publish, including when the body is unchanged, so release the
        // previous one here.
        if let Some(old) = world.visual_appids.insert(object, appid) {
            world.release_appearance(old);
        }
        let (reference, key) = world.refs.ensure(table, object);
        let (x, y, z) = vm_movable_wire_coords(vm, object).unwrap_or((0xffff, 0xffff, 0xffff));
        out.push(WireObject {
            object_id: object, appid, reference, key, kind, x, y, z,
            dir: vm_dir(vm, object).unwrap_or(2), pixel: super::wire::pixel_offsets(vm, object),
        });
    }
    out
}

/// The children each connection's images name after this pass. DD recomputes
/// this from the live image list whenever an image create, modify or delete
/// marks the link dirty; rustyond does the same before retracting, so a child
/// dropped by a `0x0035` or by a rapid hide/show is not left behind.
fn desired_image_children(
    vm: &Vm<'_>,
    world: &WireWorld,
    held: &HashMap<u64, super::images::Held>,
) -> HashMap<u64, HashMap<u32, (Table, u32)>> {
    held.iter().map(|(&conn, h)| (conn, image_child_records(vm, world, &h.images))).collect()
}

/// Image children that no image in the final state names, emitted when a
/// `0x0034` announces a removal instead of waiting for the state-based pass.
/// DD's rescan retracts them in the same pump, and a radial menu must stop
/// being clickable on that frame, not a later tick. The connection's published
/// provenance is the source of truth here, not the removed image's current DM
/// values: those children can have moved or changed since they were sent.
fn image_retractions_for_removed(
    world: &WireWorld,
    client: &Client,
    removed: &[WireImage],
    desired: Option<&HashMap<u32, (Table, u32)>>,
    seen: &mut HashSet<u32>,
) -> Vec<ImageRetraction> {
    // DD's rescan after a `0x0034` works from the client's published records,
    // not by re-resolving the deleted image's DM values in the current VM. A
    // radial menu's slice objects can have changed since the image was sent, so
    // reading their refs back out of the VM here misses the very children the
    // client still has on screen. Use the provenance recorded when they were
    // published instead, and retract every image child the final state no
    // longer names, exactly as the later state-based pass would.
    if removed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (&object, &(table, reference)) in &client.image_children {
        if desired.is_some_and(|w| w.get(&object) == Some(&(table, reference))) {
            continue;
        }
        if !seen.insert(object) {
            continue;
        }
        // An ordinary vis holder or a live map record can still make the atom
        // visible; this only ends its image provenance.
        if client.vis_required.contains(&object)
            || client.vis_root(world, object)
            || world.objects.get(object)
                .is_some_and(|o| client.caches_cell(o.x, o.y, o.z))
        {
            continue;
        }
        if client.held_by_object.get(&object) != Some(&(table, reference)) {
            continue;
        }
        let Some(record) = client.held.get(&(table, reference)) else { continue };
        out.push(ImageRetraction { object, table, reference, key: record.key });
    }
    out
}

fn vis_holder(vm: &Vm<'_>, world: &WireWorld, holder: u32) -> VisHolder {
    let place = match live_object_kind(vm, holder) {
        Some(0x0a) => vm_turf_wire_coords(vm, holder)
            .map_or(VisPlace::Other, |(x, y, z)| VisPlace::Turf(x, y, z)),
        Some(0x08 | 0x09) => VisPlace::Movable(holder),
        _ => VisPlace::Other,
    };
    let items = vm.vis_contents_of(holder).into_iter().map(|item| match live_object_kind(vm, item) {
        Some(0x0a) => match (vm_turf_cell(vm, world, item), vm_turf_wire_coords(vm, item)) {
            (Some(cell), Some((x, y, z))) => VisEntry::Turf { object: item, cell: cell as u32, x, y, z },
            _ => VisEntry::Other,
        },
        Some(0x08 | 0x09) => VisEntry::Movable(item),
        _ => VisEntry::Other,
    }).collect();
    VisHolder { place, items }
}

/// Printed once: vis_contents entries the wire cannot name yet.
fn note_unsent_vis(count: usize) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static NOTED: AtomicBool = AtomicBool::new(false);
    if count > 0 && !NOTED.swap(true, Ordering::Relaxed) {
        eprintln!(
            "[rustyond] vis_contents: {count} entries not sent (images, atoms in nullspace or out of the \
             client's view can lack usable records; docs/NETWORK-TODO.md)"
        );
    }
}

/// Wire (zero-based) coordinates of a VM turf, from the VM's own turf index.
/// Every map cell holds its own turf object, so this is one lookup instead of
/// a scan of the grid.
fn vm_turf_wire_coords(vm: &Vm<'_>, turf: u32) -> Option<(u16, u16, u16)> {
    let (x, y, z) = vm.world.grid.borrow().positions.get(&turf).copied()?;
    if x < 1 || y < 1 || z < 1 {
        return None;
    }
    Some(((x - 1) as u16, (y - 1) as u16, (z - 1) as u16))
}

/// Flat wire cell of a VM turf.
pub(super) fn vm_turf_cell(vm: &Vm<'_>, world: &WireWorld, turf: u32) -> Option<usize> {
    let (x, y, z) = vm_turf_wire_coords(vm, turf)?;
    if x >= world.width || y >= world.height || z >= world.depth {
        return None;
    }
    Some((z as usize * world.height as usize + y as usize) * world.width as usize + x as usize)
}

/// BYOND direction between two adjacent wire cells, or `None` when the step
/// spans more than one tile, changes z, or cannot be resolved. The journal can
/// coalesce several moves before the net layer drains it, so a non-adjacent
/// pair must stay on the teleport path.
fn adjacent_step_dir(from: (u16, u16, u16), to: (u16, u16, u16)) -> Option<u8> {
    let (fx, fy, fz) = from;
    let (tx, ty, tz) = to;
    if fz != tz {
        return None;
    }
    match (i32::from(tx) - i32::from(fx), i32::from(ty) - i32::from(fy)) {
        (0, 1) => Some(1),    // North
        (0, -1) => Some(2),   // South
        (1, 0) => Some(4),    // East
        (-1, 0) => Some(8),   // West
        (1, 1) => Some(5),    // Northeast
        (-1, 1) => Some(9),   // Northwest
        (1, -1) => Some(6),   // Southeast
        (-1, -1) => Some(10), // Southwest
        _ => None,
    }
}

/// Whether a step makes `Atom_SetDir` create a new appearance (101f9510): only
/// a nonzero direction that differs from the atom's current direction.
fn step_changes_appearance(current_dir: u8, dir: u8) -> bool {
    dir != 0 && current_dir != dir
}

/// Direction of a journaled one-tile turf-to-turf move.
fn moved_step_dir(vm: &Vm<'_>, from: Option<u32>, to: Option<u32>) -> Option<u8> {
    adjacent_step_dir(vm_turf_wire_coords(vm, from?)?, vm_turf_wire_coords(vm, to?)?)
}

/// Where a movable stands on the map, if it is directly on a turf.
fn vm_movable_wire_coords(vm: &Vm<'_>, object: u32) -> Option<(u16, u16, u16)> {
    let (x, y, z) = vm.object_coords(object)?;
    if x < 1 || y < 1 || z < 1 {
        return None;
    }
    Some(((x - 1) as u16, (y - 1) as u16, (z - 1) as u16))
}

/// A movable's live `dir`.
fn vm_dir(vm: &Vm<'_>, object: u32) -> Option<u8> {
    vm.field_by_name(Val::object(object), "dir")
        .filter(|v| v.tag == 0x2a)
        .map(|v| v.as_f32() as u8)
}

/// The facing a movement frame publishes.
///
/// TG's `atom/movable/Move()` reduces a diagonal request to cardinal `step()`
/// calls, and a failed second half calls `setDir()` with the cardinal first
/// step. The VM result is what DD serializes; the input or coordinate-derived
/// direction would make DreamSeeker turn diagonally, then the tick's view sync
/// would turn it back with a second, same-tile `0x0007`.
pub(crate) fn published_move_dir(vm: &Vm<'_>, object: u32, fallback: u8) -> u8 {
    choose_published_dir(vm_dir(vm, object), fallback)
}

fn choose_published_dir(vm_dir: Option<u8>, fallback: u8) -> u8 {
    vm_dir.filter(|dir| *dir != 0).unwrap_or(fallback)
}

/// Whether the only visible difference from the last sent view is `dir`.
///
/// TG's diagonal move can split into two cardinal steps, then call `setDir()`
/// when the second step fails. That turn changes the mob's facing without a new
/// turf, so `resync_view` must send a compact `0x0007` self record instead of
/// treating it as a reason to rebuild the viewport and map cache.
fn only_dir_changed(sent: &ClientView, view: &ClientView) -> bool {
    sent.dir != view.dir && ClientView { dir: sent.dir, ..view.clone() } == *sent
}

/// One stat-panel value in DD's `0x006a` value grammar: `[06][text\0]`,
/// `[2a][f32]`, `[01][turf][appid]`, `[02|03][ref][key u16][appid]`,
/// `[0f][u16 n][values]`, else `[00]`. An atom's appearance is sent first.
fn put_stat_value(c: &mut Client, world: Option<&WireWorld>, w: &mut Writer, v: &crate::runtime::statpanel::StatValue) {
    use crate::runtime::statpanel::StatValue;
    match v {
        StatValue::Null => {
            w.u8(0);
        }
        StatValue::Text(text) => {
            // DD's stat writer sends this with sGetProtoStr + NetMsg::PutStr.
            w.u8(0x06).cstr_wire(text);
        }
        StatValue::Num(n) => {
            w.u8(0x2a).f32le(*n);
        }
        StatValue::Turf { cell } => {
            let appid = world.and_then(|w| w.turf_appids.get(*cell as usize).copied()).unwrap_or(0);
            if let Some(world) = world {
                c.ensure_appid(world, appid);
            }
            w.u8(0x01).u32le(*cell).u32le(appid);
        }
        StatValue::Movable { object, kind } => {
            let mapped = if c.self_mob == Some(*object) {
                let appid = c.identity_appid
                    .or_else(|| world.map(|w| w.player_appid(c.player_dir)))
                    .unwrap_or(0xffff);
                Some((3u8, c.self_rec.reference, c.self_rec.key, appid))
            } else if let Some(&(table, reference)) = c.held_by_object.get(object) {
                c.held.get(&(table, reference)).map(|h| {
                    (if table == Table::Mob { 3 } else { 2 }, reference, h.key, h.appid)
                })
            } else {
                c.hud.as_ref()
                    .and_then(|hud| hud.placements.iter().find(|p| p.object_id == *object))
                    .map(|p| (*kind, p.ref_id, p.ver, p.appid))
            };
            match mapped {
                Some((kind, reference, key, appid)) => {
                    if let Some(world) = world {
                        c.ensure_appid(world, appid);
                    }
                    w.u8(kind).u32le(reference).u16le(key).u32le(appid);
                }
                None => {
                    // DD adds the atom to the link's object bag so its record
                    // goes out (FUN_101d8480); rustyond has no record path for an
                    // atom off this connection's map, so the row is null.
                    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                    if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        eprintln!("[rustyond] stat value object={object} is not on this client's map; sent as null (DD sends its record)");
                    }
                    w.u8(0);
                }
            }
        }
        StatValue::List(items) => {
            // DD back-patches the item count as a u16 after writing every item,
            // so a list past 65535 items wraps the count (FUN_101d8480).
            w.u8(0x0f).u16le(items.len() as u16);
            for item in items {
                put_stat_value(c, world, w, item);
            }
        }
    }
}

/// The `0x006a` body of a finished stat cycle.
fn stat_frame_body(c: &mut Client, world: Option<&WireWorld>, frame: &crate::runtime::statpanel::StatFrame) -> Vec<u8> {
    let mut w = Writer::with_capacity(64);
    w.u8(frame.flags).u8(frame.token);
    if let Some(statobj) = &frame.statobj {
        put_stat_value(c, world, &mut w, statobj);
    }
    if let Some(tabs) = &frame.tabs {
        w.u16le(tabs.len() as u16);
        for tab in tabs {
            w.cstr_wire(tab);
        }
    }
    if let Some(selected) = frame.selected {
        w.u16le(selected);
    }
    if let Some(loc) = &frame.loc {
        put_stat_value(c, world, &mut w, loc);
    }
    w.u16le(frame.rows.len() as u16);
    for (name, value, ordinal) in &frame.rows {
        w.cstr_wire(name);
        put_stat_value(c, world, &mut w, value);
        w.u16le(*ordinal);
    }
    w.u16le(if frame.clears_uncounted { 0 } else { frame.clears.len() as u16 });
    for ordinal in &frame.clears {
        w.u16le(*ordinal);
    }
    w.into_vec()
}

/// Sort and dedup the closed-connection list so removal in descending order
/// never shifts an index that is still to be removed.
/// A map atom's live `0x0026`, with the bodies of overlay and underlay appearance
/// values not yet on the scene interned into `world` first (once per value). Ids
/// that interning recycled from another body are pushed to `recycled`, so the
/// caller can make clients take them again.
///
/// The scene keeps a map record until the atom changes again. Run-time icons
/// are declared at the start of each network pass, so a record can name one
/// without an ordinal only when this build converted the icon itself; such a
/// record is journaled again and rebuilt after the next declaration
/// (`flush_map_mutations`). `snapshot` builds (animation steps, built from
/// recorded fields) are not.
fn map_body(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    object: u32,
    appid: u32,
    recycled: &mut Vec<u32>,
) -> Option<Vec<u8>> {
    let missed = vm.icon_store.missed_ordinals();
    let body = map_body_snapshot(vm, resources, world, object, appid, recycled);
    if vm.icon_store.missed_ordinals() != missed {
        vm.world.note_mutation(MapMutation::Visual(object));
    }
    body
}

/// Create the binding when an area first acquires a published turf. An area can
/// be allocated and edited long before it has any cells in a client's map.
fn ensure_live_area(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    area: u32,
    recycled: &mut Vec<u32>,
) -> Option<u32> {
    let index = world.area_index.get(&area).copied();
    if let Some(index) = index
        && world.area_appids.iter().any(|&(bound, _)| bound == index)
    {
        return Some(index);
    }
    let body = map_body(vm, resources, world, area, 0, recycled)?;
    let (appid, _, fresh) = world.intern_appearance(body);
    if let Some(old) = world.visual_appid(area) {
        world.release_appearance(old);
    }
    let index = index.unwrap_or_else(|| {
        world.area_index.values().copied().max().unwrap_or(0).saturating_add(1)
    });
    world.area_index.insert(area, index);
    world.area_appids.push((index, appid));
    world.set_visual_appid(area, appid);
    if fresh {
        recycled.push(appid);
    }
    Some(index)
}

fn map_body_snapshot(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    object: u32,
    appid: u32,
    recycled: &mut Vec<u32>,
) -> Option<Vec<u8>> {
    let mut sink = LiveOverlays::new(world);
    let body = map_appearance_body(vm, resources, object, appid, &mut sink);
    recycled.append(&mut sink.recycled);
    body
}

/// One animation-step endpoint's `0x0026`, with overlay members interned as for
/// `map_body_snapshot` but with the movable's pixel offsets kept in the body.
fn animation_body_snapshot(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    object: u32,
    recycled: &mut Vec<u32>,
) -> Option<Vec<u8>> {
    let mut sink = LiveOverlays::new(world);
    let body = animation_appearance_body(vm, resources, object, 0, &mut sink);
    recycled.append(&mut sink.recycled);
    body
}

/// One animation-step endpoint's `0x0026` for an `/image`. It uses the same
/// builder as a `client.images` record, so the from/to appids DD interns for an
/// image animation name the same look the client was given at `0x0033`.
fn image_animation_body_snapshot(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    object: u32,
    recycled: &mut Vec<u32>,
) -> Option<Vec<u8>> {
    let mut sink = LiveOverlays::new(world);
    let body = image_appearance_body(vm, resources, object, 0, &mut sink);
    recycled.append(&mut sink.recycled);
    body
}

/// A screen atom's `0x0026` (id 0), with its overlay members interned into
/// `world` first, as `map_body` does for map atoms.
fn screen_body(
    vm: &Vm<'_>,
    resources: &[ResourceFile],
    world: &mut WireWorld,
    object: u32,
    recycled: &mut Vec<u32>,
) -> Option<Vec<u8>> {
    let mut sink = LiveOverlays::new(world);
    let body = screen_appearance_body(vm, resources, object, &mut sink);
    recycled.append(&mut sink.recycled);
    body
}

/// `RUSTYOND_WIRE_LOG=hud`: every 500 per-client HUD refreshes, the mean time
/// spent on the screen fingerprint and on rebuilds, and how many were skipped.
fn hud_timing(fingerprint: Duration, build: Option<Duration>) {
    use std::cell::Cell;
    thread_local! {
        static SUMS: Cell<(u32, u32, Duration, Duration)> = const { Cell::new((0, 0, Duration::ZERO, Duration::ZERO)) };
    }
    SUMS.with(|sums| {
        let (mut n, mut builds, mut fp, mut b) = sums.get();
        n += 1;
        fp += fingerprint;
        if let Some(build) = build {
            builds += 1;
            b += build;
        }
        if n == 500 {
            eprintln!(
                "[hud] {n} refreshes: fingerprint {:.1} us each; {builds} rebuilds, {:.1} us each; {} skipped",
                fp.as_secs_f64() * 1e6 / f64::from(n),
                if builds == 0 { 0.0 } else { b.as_secs_f64() * 1e6 / f64::from(builds) },
                n - builds,
            );
            (n, builds, fp, b) = (0, 0, Duration::ZERO, Duration::ZERO);
        }
        sums.set((n, builds, fp, b));
    });
}

/// `RUSTYOND_WIRE_LOG=hud_detail`: one line per rebuilt HUD snapshot, with the
/// raw `client.screen` list (including duplicates and deleted IDs) beside the
/// placements the wire snapshot actually carries. This is diagnostic only;
/// it changes no state and no frames.
fn hud_detail_trace(vm: &Vm<'_>, connection: u64, client_id: u32, hud: &WireHud) {
    if !crate::net::trace("hud_detail") {
        return;
    }
    let Some(screen) = vm.field_by_name(Val::object(client_id), "screen")
        .filter(|v| v.tag == 0x28)
    else {
        eprintln!("[hud_detail] conn={connection} client={client_id} no screen list");
        return;
    };
    let items = vm.dmlists.borrow().get(screen.data as usize).cloned().unwrap_or_default();
    let objects = vm.objects.borrow();
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        if item.tag != 0x29 {
            continue;
        }
        let (state, path) = match objects.allocated_class(item.data) {
            None => ("MISSING", "?".to_string()),
            Some(class_id) if class_id == crate::runtime::DELETED_CLASS => {
                ("DELETED", String::new())
            }
            Some(class_id) => (
                "alive",
                vm.class_paths.get(class_id as usize)
                    .cloned()
                    .unwrap_or_else(|| "?".to_string()),
            ),
        };
        let short = path.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(&path);
        parts.push(format!("{}:{state}:{short}", item.data));
    }
    drop(objects);
    let placements: Vec<u32> = hud.placements.iter().map(|p| p.object_id).collect();
    eprintln!(
        "[hud_detail] conn={connection} client={client_id} screen=[{}] placements={placements:?}",
        parts.join(",")
    );
}

fn removal_order(mut closed: Vec<usize>) -> Vec<usize> {
    closed.sort_unstable();
    closed.dedup();
    closed.reverse();
    closed
}

impl Server {
    #[cfg(test)]
    pub fn bind(config: ServerConfig) -> io::Result<Self> {
        let listener = WorldListener::bind(config.listen)?;
        Self::with_listener(config, listener)
    }

    pub(crate) fn with_listener(config: ServerConfig, listener: WorldListener) -> io::Result<Self> {
        if config.dd_auth.is_some_and(|addr| !addr.is_ipv4() || !addr.ip().is_loopback() || addr.port() == 0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "DD auth must use a private IPv4 loopback endpoint"));
        }
        let mut resource_ordinals = HashMap::new();
        for (i, r) in config.resources.iter().enumerate() {
            resource_ordinals.entry(r.id).or_insert(i as u32);
        }
        let admission = super::limits::Admission::new(config.limits.clone());
        Ok(Self {
            admission,
            resource_ordinals,
            listener, config: Arc::new(config), clients: Vec::new(), connection_slots: HashMap::new(), world: None,
            verbs: Vec::new(), verb_expands: Vec::new(), verb_resolves: Vec::new(),
            world_args: Vec::new(),
            moves: Vec::new(), command_order: Vec::new(), mouse: Vec::new(), mouse_ext: Vec::new(), topics: Vec::new(), logins: Vec::new(), next_conn_id: 1,
            winget_replies: Vec::new(), winget_sent: Vec::new(), stat_tabs: Vec::new(),
            prompt_replies: Vec::new(), prompts: HashMap::new(), dynamic_resources: Vec::new(),
            changed_objects: Vec::new(),
            changed_image_children: Vec::new(),
            images: Default::default(),
            pending_image_frames: Vec::new(),
            deleted_objects: Vec::new(),
            key_moved_mobs: HashSet::new(),
            closed_clients: Vec::new(),
            closed_connections: Vec::new(),
            lifecycle: lifecycle::LinkGate::default(),
            vis: VisState::default(),
            vis_scanned: false,
            vis_objects: HashMap::new(),
            vis_dirty: HashSet::new(),
            animations: Default::default(),
            pending_latency: HashMap::new(),
        })
    }

    fn push_client(&mut self, client: Client) {
        self.connection_slots.insert(client.conn_id, self.clients.len());
        self.clients.push(client);
    }

    fn reindex_connections(&mut self) {
        self.connection_slots.clear();
        self.connection_slots.extend(self.clients.iter().enumerate().map(|(slot, c)| (c.conn_id, slot)));
    }

    fn connection_slot(&self, connection: u64) -> Option<usize> {
        self.connection_slots.get(&connection).copied()
            .filter(|&slot| self.clients.get(slot).is_some_and(|c| c.conn_id == connection))
    }

    pub(crate) fn notify_reboot(&mut self) {
        for client in &mut self.clients {
            client.send(0x001e, &[]);
            client.transfers.clear();
            client.stream_queue.clear();
            client.waiting_offers.clear();
            client.pushed_transfer_bytes = 0;
        }
    }

    pub(crate) fn into_recycled(mut self) -> RecycledLinks {
        let clients = std::mem::take(&mut self.clients).into_iter().map(|mut old| {
            let _ = old.flush();
            let mut client = Client::new(old.stream, old.addr, old.conn_id);
            client.phase = Phase::Recycled;
            client.key = old.key;
            client.seq = old.seq;
            client.reader = old.reader;
            client.read_eof = old.read_eof;
            client.out = old.out;
            client.out_written = old.out_written;
            client.max_out_bytes = old.max_out_bytes;
            client.output_overflow = old.output_overflow;
            client.display_key = old.display_key;
            client.computer_id = old.computer_id;
            client.member_days = old.member_days;
            client.build = old.build;
            client.login_topic = old.login_topic;
            client
        }).collect();
        RecycledLinks { clients, next_conn_id: self.next_conn_id }
    }

    pub(crate) fn restore_recycled(&mut self, links: RecycledLinks) {
        self.clients = links.clients;
        self.reindex_connections();
        for client in &mut self.clients {
            client.max_out_bytes = self.config.limits.max_out_bytes;
            client.output_room(0);
        }
        self.next_conn_id = links.next_conn_id;
    }

    /// Bring every connection's view of vis_contents in line with the VM: the holders
    /// that changed, and holders that came into a connection's view or records, go out
    /// as `0x00d8` (`super::vis`). Call after `flush_object_deltas`, so the item records
    /// are already on the wire.
    pub fn flush_vis_contents(&mut self, vm: &Vm<'_>) {
        let Some(world) = self.world.as_ref() else { return };
        let mut changed = vm.take_vis_dirty();
        if !self.vis_scanned {
            self.vis_scanned = true;
            // A resized stride can change flat turf references in any holder,
            // even when the DM vis_contents list itself has not changed.
            changed.extend(self.vis.holders.keys().copied());
            changed.extend(vm.vis_holders());
            changed.sort_unstable();
            changed.dedup();
        }
        self.vis.changed.clear();
        for holder in changed {
            self.vis.set(holder, Some(vis_holder(vm, world, holder)));
        }
        let requirements: Vec<_> = self.clients.iter().map(|c| {
            if c.sent_refresh { c.reachable_vis(world, &self.vis) } else { VisReach::default() }
        }).collect();
        let needed: std::collections::BTreeSet<u32> = requirements.iter()
            .flat_map(|required| required.movables.iter().copied()).collect();
        let dirty = std::mem::take(&mut self.vis_dirty);
        let resources = &self.config.resources;
        let world = self.world.as_mut().unwrap();
        let stale: Vec<_> = self.vis_objects.keys().copied()
            .filter(|id| !needed.contains(id) || world.objects.get(*id).is_some()).collect();
        for id in stale {
            if let Some(old) = self.vis_objects.remove(&id) {
                world.release_appearance(old.appid);
            }
        }
        let mut records = HashMap::new();
        let mut recycled = Vec::new();
        for id in needed {
            if let Some(record) = world.objects.get(id) {
                records.insert(id, record.clone());
                continue;
            }
            let Some(kind @ (0x08 | 0x09)) = live_object_kind(vm, id) else { continue };
            if !self.vis_objects.contains_key(&id) || dirty.contains(&id) {
                let Some(body) = map_body(vm, resources, world, id, 0, &mut recycled) else { continue };
                let (appid, _, reused) = world.intern_appearance(body);
                if reused { recycled.push(appid); }
                if let Some(old) = self.vis_objects.get(&id) {
                    world.release_appearance(old.appid);
                }
                let (reference, key) = world.refs.ensure(Table::for_kind(kind), id);
                let (x, y, z) = vm_movable_wire_coords(vm, id).unwrap_or((0xffff, 0xffff, 0xffff));
                self.vis_objects.insert(id, WireObject {
                    object_id: id, appid, reference, key, kind, x, y, z,
                    dir: vm_dir(vm, id).unwrap_or(2), pixel: super::wire::pixel_offsets(vm, id),
                });
            }
            if let Some(record) = self.vis_objects.get(&id) {
                records.insert(id, record.clone());
            }
        }
        let mut unsent = 0;
        for (c, required) in self.clients.iter_mut().zip(requirements) {
            if !c.sent_refresh { continue; }
            for id in &recycled { c.sent_appids.remove(id); }
            let old = std::mem::replace(&mut c.vis_required, required.movables);
            c.vis_full |= old != c.vis_required;
            let mut updates = Vec::new();
            let ordered: std::collections::BTreeSet<_> = c.vis_required.iter().copied().collect();
            for id in ordered {
                if c.self_mob == Some(id) || c.hud.as_ref()
                    .is_some_and(|h| h.placements.iter().any(|p| p.object_id == id))
                {
                    continue;
                }
                if let Some(record) = records.get(&id) {
                    let table = Table::for_kind(record.kind);
                    if c.held.get(&(table, record.reference)) != Some(&Held::of(record)) {
                        updates.push(record);
                        c.hold(table, record);
                    }
                }
            }
            let mut projected = Vec::new();
            if !c.vis_remote.is_empty() {
                let old_positions: HashSet<_> = c.vis_remote.values().copied().collect();
                for &id in old.difference(&c.vis_required) {
                    if !c.vis_root(world, id)
                        && c.held_by_object.get(&id).and_then(|r| c.held.get(r))
                            .is_some_and(|h| old_positions.contains(&(h.x, h.y, h.z)))
                    {
                        projected.push(id);
                    }
                }
            }
            projected.sort_unstable();
            let (mapped, cells, skipped) = c.prepare_vis(world, &self.vis, required.turfs);
            unsent += skipped;
            for record in &updates { c.ensure_appid(world, record.appid); }
            c.send_frames(WireWorld::object_frames(&updates));
            let retired: Vec<_> = projected.into_iter().filter_map(|id| c.unhold(id)).collect();
            for table in [Table::Obj, Table::Mob] {
                let refs: Vec<_> = retired.iter().filter(|(t, _, _)| *t == table)
                    .map(|&(_, reference, key)| (reference, key)).collect();
                c.send_frames(WireWorld::delete_frames(table, &refs));
            }
            for record in mapped {
                let super::vis::VisRecord::Atom { kind, reference, items } = record else { unreachable!() };
                let table = if kind == super::vis::VIS_MOB { Table::Mob } else { Table::Obj };
                let key = if table == Table::Mob && reference == c.self_rec.reference {
                    Some(c.self_rec.key)
                } else {
                    c.held.get(&(table, reference)).map(|held| held.key)
                };
                if let Some(key) = key {
                    let (opcode, body) = WireWorld::object_vis_frame(table, reference, key, &items);
                    c.send(opcode, &body);
                }
            }
            for record in &cells {
                if let super::vis::VisRecord::Turf { appid, .. } = *record {
                    c.ensure_appid(world, appid);
                }
            }
            for body in super::vis::cell_refresh_bodies(&cells) {
                c.send(S2C_VIS_REFRESH, &body);
            }
            // Remove only this connection's visual ownership; another holder may
            // still use the same child, and the VM atom remains alive.
            let mut gone = Vec::new();
            for id in old.difference(&c.vis_required).copied().collect::<Vec<_>>() {
                if !c.vis_root(world, id) && let Some(record) = c.unhold(id) { gone.push(record); }
            }
            for table in [Table::Obj, Table::Mob] {
                let refs: Vec<_> = gone.iter().filter(|(t, _, _)| *t == table)
                    .map(|&(_, reference, key)| (reference, key)).collect();
                c.send_frames(WireWorld::offview_frames(table, &refs));
            }
        }
        self.vis.changed.clear();
        note_unsent_vis(unsent);
    }

    /// Install the initial VM-derived wire scene. Live updates patch this scene
    /// in place; a full snapshot should only be installed once at boot.
    pub fn set_world(&mut self, world: WireWorld) {
        // Cached animation ids belong to the old scene's allocator.
        self.animations = Default::default();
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
                client.reset_records();
                client.cache = None;
                client.cache_centre = None;
                client.areas_bound.clear();
            }
            // The replacement snapshot owns a different player appid and name.
            // Refpublish the live identity on the next sync instead of leaving
            // the client bound to the old snapshot's boot mob.
            client.identity_mob = None;
            client.identity_appid = None;
            client.identity_body = None;
            client.hud_fingerprint = None;
            client.hud_member_digests.clear();
        }
        self.world = Some(world);
    }

    /// Republish `world.name` after boot. DD's `BroadcastWorldName` sends a fresh
    /// 0x72 whenever DM assigns the var; our login scene is captured before TG's
    /// MC initialization, so the station name arrives later. Return whether the
    /// name changed; new logins also take it from the updated snapshot.
    pub fn update_world_name(&mut self, name: &str) -> bool {
        let Some(world) = self.world.as_mut() else {
            return false;
        };
        if world.world_name == name {
            return false;
        }
        world.world_name = name.to_owned();
        let body = world_info(name);
        self.send_to_clients(&[], 0x0072, &body);
        true
    }

    /// A client appearance (`0x0026` for a `/client` with this verb list) and
    /// its id. Identical lists share one id; new ones come from the world's
    /// single allocator, so they can never collide with HUD or map ids.
    pub fn client_appearance(&mut self, verbs: &[u16]) -> Option<(u32, Vec<u8>)> {
        let world = self.world.as_mut()?;
        let probe = world.client_appearance_with_verbs(verbs, 0)?;
        if let Some(id) = world.appids.lookup(&probe[4..]) {
            return world.client_appearance_with_verbs(verbs, id).map(|body| (id, body));
        }
        let id = world.alloc_appid();
        world.appids.remember(id, probe[4..].to_vec());
        let body = world.client_appearance_with_verbs(verbs, id)?;
        world.set_appearance_body(id, body.clone());
        Some((id, body))
    }

    /// Bound address, useful when `config.listen` uses port 0.
    #[cfg(test)]
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.listener.local_addr()
    }

    /// Remember a dispatched command until the next response flush, so the
    /// end-to-end input latency can be recorded there.
    pub fn note_command_dispatched(
        &mut self,
        connection: u64,
        received: Instant,
        kind: &'static str,
        trace: Option<crate::input_trace::CommandTrace>,
    ) {
        self.pending_latency.entry(connection).or_default().push(PendingLatency {
            received,
            kind,
            trace,
            target_written: None,
        });
    }

    fn anchor_pending_latency(&mut self) {
        if self.pending_latency.is_empty() {
            return;
        }
        for client in &self.clients {
            if let Some(entries) = self.pending_latency.get_mut(&client.conn_id) {
                let end = client.out_queued_end();
                for entry in entries {
                    entry.target_written.get_or_insert(end);
                }
            }
        }
    }

    fn complete_pending_latency(&mut self) {
        if self.pending_latency.is_empty() {
            return;
        }
        let written_by_conn: HashMap<u64, u64> = self
            .clients
            .iter()
            .map(|c| (c.conn_id, c.out_written))
            .collect();
        self.pending_latency.retain(|conn_id, entries| {
            let Some(&written) = written_by_conn.get(conn_id) else {
                return false;
            };
            let mut remaining = Vec::new();
            for entry in entries.drain(..) {
                if entry.target_written.is_some_and(|target| written >= target) {
                    crate::latency::record(entry.kind, entry.received.elapsed());
                    if let Some(trace) = entry.trace {
                        trace.record("flush_boundary", None, 0, None, None);
                    }
                } else {
                    remaining.push(entry);
                }
            }
            *entries = remaining;
            !entries.is_empty()
        });
    }

    /// Verbs and arrow-key steps decoded since the previous poll, in the
    /// order they arrived.
    pub fn take_commands(&mut self) -> Vec<ClientCommand> {
        let mut verbs = std::mem::take(&mut self.verbs).into_iter();
        let mut moves = std::mem::take(&mut self.moves).into_iter();
        let mut out: Vec<ClientCommand> = std::mem::take(&mut self.command_order)
            .into_iter()
            .filter_map(|verb| if verb {
                verbs.next().map(ClientCommand::Verb)
            } else {
                moves.next().map(ClientCommand::Move)
            })
            .collect();
        // Anything queued without an order entry keeps verbs-then-moves order.
        out.extend(verbs.map(ClientCommand::Verb));
        out.extend(moves.map(ClientCommand::Move));
        out
    }

    /// Verb-argument expansion requests (c2s 0x003f) since the previous poll.
    pub fn take_verb_expands(&mut self) -> Vec<VerbListInvocation> {
        std::mem::take(&mut self.verb_expands)
    }

    /// Verb-argument resolution requests (c2s 0x0039) since the previous poll.
    pub fn take_verb_resolves(&mut self) -> Vec<VerbListInvocation> {
        std::mem::take(&mut self.verb_resolves)
    }

    /// `in world` expansion (c2s 0x007c) and plain-name resolve (c2s 0x002d)
    /// requests since the previous poll, in arrival order.
    pub fn take_world_args(&mut self) -> Vec<WorldArgInvocation> {
        std::mem::take(&mut self.world_args)
    }

    /// Disconnected connection ids since the previous poll.
    pub fn take_closed_connections(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.closed_connections)
    }

    /// Check whether any map/HUD/turf/area atom currently visible to `connection`
    /// satisfies `check` (used to validate `in world` verb ownership).
    pub(crate) fn any_map_verb_source(
        &self,
        connection: u64,
        vm: &Vm<'_>,
        mut check: impl FnMut(u32) -> bool,
    ) -> bool {
        let Some(c) = self.clients.iter().find(|c| c.conn_id == connection) else {
            return false;
        };
        if c.held_by_object
            .keys()
            .copied()
            .chain(c.hud.as_ref().into_iter().flat_map(|h| h.placements.iter().map(|p| p.object_id)))
            .any(&mut check)
        {
            return true;
        }
        let Some((ox, oy, z, w, h)) = c.cache else {
            return false;
        };
        let mut areas = HashSet::new();
        for y in i32::from(oy)..i32::from(oy) + i32::from(h) {
            for x in i32::from(ox)..i32::from(ox) + i32::from(w) {
                if let Some(turf) = vm.turf_at(x + 1, y + 1, i32::from(z) + 1) {
                    if check(turf) {
                        return true;
                    }
                    if let Some(area) = vm.field_by_name(Val::object(turf), "loc").filter(|v| v.tag == 0x29)
                        && areas.insert(area.data)
                        && check(area.data)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Mouse commands decoded since the previous poll, for the main thread.
    pub fn take_mouse(&mut self) -> Vec<MouseInvocation> {
        std::mem::take(&mut self.mouse)
    }

    /// Subtype 7 mouse calls decoded since the previous poll.
    pub fn take_mouse_ext(&mut self) -> Vec<MouseExtInvocation> {
        std::mem::take(&mut self.mouse_ext)
    }

    /// Topic hrefs decoded since the previous poll, for `/client/Topic`.
    pub fn take_topics(&mut self) -> Vec<TopicInvocation> {
        std::mem::take(&mut self.topics)
    }

    /// Winget answers decoded since the previous poll: (req id, value).
    pub fn take_winget_replies(&mut self) -> Vec<(u32, String)> {
        std::mem::take(&mut self.winget_replies)
    }

    pub fn has_stat_tabs(&self) -> bool {
        !self.stat_tabs.is_empty()
    }

    /// Stat tab selections since the previous poll: (VM client, index, token, name).
    pub fn take_stat_tabs(&mut self) -> Vec<(u32, u16, u8, Option<String>)> {
        std::mem::take(&mut self.stat_tabs)
    }

    /// Send the `0x006a` frame of a finished stat cycle to that client. False
    /// when no connection can take it, so the VM sends its contents again.
    pub fn send_stat_frame(&mut self, client: u32, frame: &crate::runtime::statpanel::StatFrame) -> bool {
        let world = self.world.as_ref();
        let Some(c) = self.clients.iter_mut().find(|c| c.vm_client == Some(client)) else { return false };
        if !c.sent_refresh {
            return false;
        }
        let body = stat_frame_body(c, world, frame);
        c.send(S2C_STAT_PANEL, &body);
        true
    }

    /// The VM clients whose connections have had the world burst and so can
    /// take stat frames (DD's logged-in link state).
    pub fn stat_ready_clients(&self) -> Vec<u32> {
        self.clients.iter().filter(|c| c.sent_refresh).filter_map(|c| c.vm_client).collect()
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

    /// A client's own mob's `0x0026` at `appid` (`live_mob_appearance`), with its
    /// overlay and underlay members interned into the scene first. Build at id 0
    /// for callers that will intern the result and pick the appid themselves.
    pub fn own_mob_body(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        mob: u32,
        appid: u32,
        dir: u8,
        moved: bool,
    ) -> Option<Vec<u8>> {
        let world = self.world.as_mut()?;
        let mut sink = LiveOverlays::new(world);
        let body = super::wire::live_mob_appearance(vm, resources, mob, appid, dir, moved, &mut sink);
        for id in sink.recycled {
            self.invalidate_appid(id);
        }
        body
    }

    /// The live identity this connection already holds for `mob`: its appid,
    /// the dir recorded in that body, and whether it carries `Atom_SetDir`'s
    /// `0x200` flag. The sync path must build on top of this instead of falling
    /// back to the boot appid on every tick, which would undo a movement frame.
    pub fn client_identity_for(&self, connection: u64, mob: u32) -> Option<(u32, u8, bool)> {
        let c = self.clients.iter().find(|c| c.conn_id == connection)?;
        if c.identity_mob != Some(mob) {
            return None;
        }
        let appid = c.identity_appid?;
        let (dir, moved) = c.identity_body.as_deref()
            .and_then(|body| AppearanceRecord::decode(body, wide_verb_ids()))
            .map_or((0, false), |record| (record.dir, record.word & 0x200 != 0));
        Some((appid, dir, moved))
    }

    /// Refresh the desktop's self/player record after `client.mob` changes.
    ///
    /// `appid` is the appearance this connection will bind with `0x0009`. Before
    /// the world burst, stage the new identity only: the burst publishes the body
    /// and binding after `0x0071` establishes the self ref. Sending them earlier
    /// would give one appid two different bodies when the burst renames it.
    pub fn set_player_identity(
        &mut self,
        connection: u64,
        mob: u32,
        appid: u32,
        body: &[u8],
    ) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        self.bind_self_mob(idx, mob);
        let c = &mut self.clients[idx];
        if c.identity_mob == Some(mob)
            && c.identity_appid == Some(appid)
            && c.identity_body.as_deref() == Some(body)
        {
            return false;
        }
        if c.sent_refresh {
            if let Some(world) = self.world.as_ref() {
                c.send_appearance(world, body);
            } else {
                c.send(S2C_APPEARANCE, body);
            }
            c.send(S2C_REFBIND, &WireWorld::refbind_body(c.self_rec.reference, appid));
            c.sent_appids.insert(appid);
        }
        c.identity_mob = Some(mob);
        c.identity_appid = Some(appid);
        c.identity_body = Some(body.to_vec());
        true
    }

    /// Intern `probe` (built with id 0) as this connection's next identity body.
    ///
    /// Shared by the tick refresh and the movement path: both keep the id
    /// already bound when the look is unchanged, and otherwise intern a body,
    /// release the old user count and invalidate recycled ids on every link.
    fn intern_identity_body(&mut self, idx: usize, probe: Vec<u8>) -> Option<(u32, Vec<u8>)> {
        if probe.len() < 4 {
            return None;
        }
        let previous = self.clients.get(idx)?.identity_appid;
        let previous_body = self.clients.get(idx)?.identity_body.clone();
        // DD's appearance tree interns by body, not by mob or direction.
        let unchanged = previous.filter(|_| {
            previous_body.as_deref().is_some_and(|body| body.len() >= 4 && body[4..] == probe[4..])
        });
        let (appid, body, recycled) = if let Some(old) = unchanged {
            let mut body = probe;
            body[..4].copy_from_slice(&old.to_le_bytes());
            (old, body, false)
        } else {
            self.world.as_mut()?.intern_appearance(probe)
        };
        let released = previous.filter(|old| *old != appid);
        if let Some(old) = released {
            if let Some(world) = self.world.as_mut() {
                world.release_appearance(old);
            }
            // Other links may still hold this id legitimately. Only the link
            // changing identity must forget it; a recycled id is handled below.
            if let Some(c) = self.clients.get_mut(idx) {
                c.sent_appids.remove(&old);
            }
        }
        if recycled {
            // The id may still carry its former body on other links.
            for c in &mut self.clients {
                c.sent_appids.remove(&appid);
            }
        }
        Some((appid, body))
    }

    /// Intern a live own-mob appearance and publish it as this client's identity.
    ///
    /// The boot snapshot's player appid is a permanent id whose body is already
    /// in every client's appearance tree. A live `client.mob` whose overlays,
    /// icon or name differ is a different appearance: DD interns a new id rather
    /// than rewriting the boot id, because a link sends each appid only once and
    /// DreamSeeker keeps the body it first bound to. Reusing the boot id left
    /// clothes and hair hidden until a direction change happened to intern a
    /// fresh look.
    pub fn set_live_player_identity(
        &mut self,
        connection: u64,
        mob: u32,
        body: Vec<u8>,
    ) -> Option<u32> {
        let idx = self.connection_slot(connection)?;
        let (appid, body) = self.intern_identity_body(idx, body)?;
        self.set_player_identity(connection, mob, appid, &body);
        Some(appid)
    }

    /// The mob-table record a connection uses for its own mob. The boot
    /// preview mob keeps ref 0; any other mob gets its own ref, so two
    /// clients never share a self record.
    fn self_rec_for(world: &mut WireWorld, mob: u32) -> SelfRec {
        if mob != 0 && mob == world.player.object_id {
            return world.preview_self();
        }
        let (reference, key) = world.refs.ensure(Table::Mob, mob);
        SelfRec { reference, key }
    }

    /// Make `mob` this connection's own mob. After the world burst a change
    /// re-announces the self ref (`0x0071`) and retracts the old self record;
    /// the next object sync shows the old mob again as an ordinary mob if it is
    /// still in view.
    fn bind_self_mob(&mut self, idx: usize, mob: u32) {
        let Some(world) = self.world.as_mut() else { return };
        let c = &mut self.clients[idx];
        if c.self_mob == Some(mob) {
            return;
        }
        let me = Self::self_rec_for(world, mob);
        let old = c.self_rec;
        let had_old = c.self_mob.is_some();
        c.self_mob = Some(mob);
        c.self_rec = me;
        c.anim_pending.push(mob);
        // The new self may have been held as another client's mob.
        c.unhold(mob);
        if c.sent_refresh {
            if had_old && old != me {
                c.send_frames(WireWorld::offview_frames(Table::Mob, &[(old.reference, old.key)]));
            }
            c.send(S2C_SELFREF, &WireWorld::self_ref_body(me.reference));
            c.view_sent = None;
        }
    }

    fn reserve_hud_appids(&mut self, hud: &WireHud) {
        let ids: Vec<u32> = hud.appearances.iter()
            .map(|(id, _)| *id)
            .chain(hud.placements.iter().map(|p| p.appid))
            .collect();
        // The HUD builder took a contiguous run from the allocator's unused
        // range; claim it so map and client appearances continue after it.
        if let Some(world) = self.world.as_mut() {
            world.reserve_appids(ids);
        }
    }

    /// Regenerate one connection's `client.screen` snapshot from the VM and
    /// install it (before the burst) or send only what changed (after).
    pub fn refresh_client_hud(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        connection: u64,
        client_id: u32,
    ) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        let Some(world) = self.world.as_mut() else { return false };
        // Rebuilding walks every screen atom and its overlays; skip it while
        // nothing the snapshot is built from changed.
        let timing = crate::net::trace("hud").then(Instant::now);
        let fingerprint = super::wire::hud_fingerprint(vm, client_id, &mut self.clients[idx].hud_digest_scratch);
        let fingerprinted = timing.map(|t| t.elapsed());
        if self.clients[idx].hud.is_some() && fingerprint.is_some()
            && self.clients[idx].hud_fingerprint == fingerprint
        {
            if let Some(spent) = fingerprinted {
                hud_timing(spent, None);
            }
            return true;
        }
        let hud_start = vm.world.dm_profile.map_timer();
        let previous = self.clients[idx].hud.as_ref();
        let unchanged: HashSet<_> = self.clients[idx].hud_digest_scratch.iter()
            .filter(|(object, digest)| self.clients[idx].hud_member_digests.get(object) == Some(digest))
            .map(|&(object, _)| object).collect();
        let missed = vm.icon_store.missed_ordinals();
        let built = Instant::now();
        let (hud, recycled) = world.hud_from_vm(vm, resources, client_id, previous, &unchanged);
        self.clients[idx].vis_full = true;
        if let Some(spent) = fingerprinted {
            hud_timing(spent, Some(built.elapsed()));
        }
        hud_detail_trace(vm, connection, client_id, &hud);
        for id in recycled {
            self.invalidate_appid(id);
        }
        let updated = if self.clients[idx].hud.is_none() {
            self.set_client_hud(connection, hud)
        } else {
            self.update_client_hud(connection, hud)
        };
        let client = &mut self.clients[idx];
        client.sync_screen_pixels(vm, &unchanged);
        client.hud_fingerprint = fingerprint.filter(|_| updated && vm.icon_store.missed_ordinals() == missed);
        client.hud_member_digests.clear();
        if client.hud_fingerprint.is_some() {
            client.hud_member_digests.extend(client.hud_digest_scratch.iter().copied());
        }
        if let Some(start) = hud_start {
            vm.world.dm_profile.record_hud(start.elapsed());
        }
        updated
    }

    /// Replay the VM's `client.images` changes since the last call as
    /// `0x0033`/`0x0034`/`0x0035` frames, in the order dd.exe sends them
    /// (`src/net/images.rs`). A connection that just became ready gets every
    /// image already in its list.
    pub fn refresh_client_images(&mut self, vm: &Vm<'_>, resources: &[ResourceFile]) {
        self.refresh_client_images_events(vm, resources, vm.take_plain_image_events());
    }

    fn refresh_client_images_events(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        vm_events: Vec<crate::runtime::ImageEvent>,
    ) {
        use super::images::{client_image_objects, replay, Event, Held, Out, Record};
        let ready: Vec<(usize, u64, u32)> = self.clients.iter().enumerate()
            .filter(|(_, c)| c.phase == Phase::Active && c.sent_refresh)
            .filter_map(|(i, c)| c.vm_client.map(|id| (i, c.conn_id, id)))
            .collect();
        let live: HashSet<u64> = ready.iter().map(|&(_, conn, _)| conn).collect();
        let client_index: HashMap<u64, usize> = ready.iter()
            .map(|&(idx, conn, _)| (conn, idx)).collect();
        let before = self.images.held.len();
        self.images.held.retain(|conn, _| live.contains(conn));
        let purged = self.images.held.len() != before;
        if let Some(world) = self.world.as_mut() {
            self.images.release_stale_add_appearances(world);
        }
        let fresh: Vec<(u64, u32)> = ready.iter()
            .filter(|(_, conn, _)| !self.images.held.contains_key(conn))
            .map(|&(_, conn, client)| (conn, client))
            .collect();
        if vm_events.is_empty() && fresh.is_empty() && !purged {
            return;
        }
        let conn_of: HashMap<u32, u64> = ready.iter().map(|&(_, conn, client)| (client, conn)).collect();
        let fresh_conns: HashSet<u64> = fresh.iter().map(|&(conn, _)| conn).collect();
        let mut events: Vec<Event> = Vec::new();
        for &(conn, client) in &fresh {
            self.images.held.insert(conn, Held::default());
            events.extend(client_image_objects(vm, client).into_iter()
                .map(|object| Event::add(vm, conn, object, 0)));
        }
        let mut touched: HashSet<u64> = HashSet::new();
        for event in vm_events {
            use crate::runtime::ImageEvent;
            let mapped = match event {
                ImageEvent::Add { client, image, fields, order } => conn_of.get(&client)
                    .map(|&conn| Event::Add { conn, object: image, fields, order }),
                ImageEvent::Remove { client, image, order } => conn_of.get(&client)
                    .map(|&conn| Event::Remove { conn, object: image, order }),
                ImageEvent::Update { image, fields, order, .. } => {
                    Some(Event::Update { object: image, fields, order })
                }
            };
            match mapped {
                // A fresh connection's list already includes its own changes.
                Some(Event::Add { conn, .. } | Event::Remove { conn, .. }) if fresh_conns.contains(&conn) => {}
                Some(event) => {
                    if let Event::Add { conn, .. } | Event::Remove { conn, .. } = &event {
                        touched.insert(*conn);
                    }
                    events.push(event);
                }
                None => {}
            }
        }
        let order: Vec<u64> = ready.iter().map(|&(_, conn, _)| conn).collect();
        let clients = &self.clients;
        let Some(world) = self.world.as_mut() else { return };
        let mut recycled = Vec::new();
        let mut held = std::mem::take(&mut self.images.held);
        let mut records: HashMap<(u32, usize), Option<super::images::WireImage>> = HashMap::new();
        let cache = &mut self.images;
        let frames = replay(&mut held, &order, &events, |object, look| {
            let key = match look {
                Record::Add(fields) | Record::Update(fields) =>
                    (object, std::rc::Rc::as_ptr(fields) as usize),
            };
            records.entry(key)
                .or_insert_with(|| match look {
                    Record::Add(fields) =>
                        cache.record_add(vm, resources, world, object, fields, &mut recycled),
                    Record::Update(fields) =>
                        cache.record_update(vm, resources, world, object, fields, &mut recycled),
                })
                .clone()
        });
        // Stock DD publishes an image's `vis_contents` children after the image
        // frame, not before it: the `0x0033`/`0x0035` names the refs, then the
        // image rescan marks the shared obj/mob caches whose records arrive
        // next. Retractions from removed images ride with their `0x0034`; the
        // state-based pass after the flush still catches a `0x0035` dropping a
        // child without deleting its image.
        let desired = desired_image_children(vm, world, &held);
        let mut retracted_seen: HashMap<u64, HashSet<u32>> = HashMap::new();
        let pending_frames: Vec<_> = frames.into_iter().map(|(order, conn, frame)| {
            let children = match &frame {
                Out::Create { image, .. } | Out::Modify(image) => {
                    let records = image_child_records(vm, world, std::slice::from_ref(image));
                    image_vis_records(vm, resources, world, &records, &mut recycled)
                }
                Out::Delete(_) => Vec::new(),
            };
            let removed: &[WireImage] = match &frame {
                Out::Create { flush, .. } | Out::Delete(flush) => flush,
                Out::Modify(_) => &[],
            };
            let retracted = if removed.is_empty() {
                Vec::new()
            } else if let Some(&idx) = client_index.get(&conn) {
                let seen = retracted_seen.entry(conn).or_default();
                image_retractions_for_removed(
                    world, &clients[idx], removed, desired.get(&conn), seen,
                )
            } else {
                Vec::new()
            };
            PendingImageFrame { order, conn, frame, children, retracted }
        }).collect();
        self.images.held = held;
        self.images.release_unheld(world, |object| vm.is_image_object(object));
        for &(_, conn, client) in &ready {
            if touched.contains(&conn) {
                self.images.check_in_step(conn, &client_image_objects(vm, client));
            }
        }
        for appid in recycled {
            self.invalidate_appid(appid);
        }
        // Hold the frames until the animation flush reaches their VM order. The
        // held state above is already updated, so a later animate() call can name
        // the right image id and appid even though the client has not seen it yet.
        self.pending_image_frames.extend(pending_frames);
    }

    /// Send buffered image frames up through `order`. A frame with the same
    /// order as an animate() call goes first: DM changed the look before it
    /// recorded that call's step.
    fn flush_image_frames_through(&mut self, order: u64) {
        let mut pending = std::mem::take(&mut self.pending_image_frames);
        let mut due = Vec::new();
        let mut later = Vec::new();
        for frame in pending.drain(..) {
            if frame.order <= order { due.push(frame) } else { later.push(frame) }
        }
        self.pending_image_frames = later;
        due.sort_by_key(|frame| frame.order);
        for frame in due {
            self.send_image_frame(frame);
        }
    }

    /// Send every image frame still buffered, after the ordered animation frames.
    fn flush_image_frames(&mut self) {
        let mut pending = std::mem::take(&mut self.pending_image_frames);
        pending.sort_by_key(|frame| frame.order);
        for frame in pending {
            self.send_image_frame(frame);
        }
    }

    /// Retract the atom records an image removal took out of view. DD's map
    /// rescan names them in the bare `new` array, obj table before mob table.
    fn send_image_retractions(client: &mut Client, retracted: &[ImageRetraction]) {
        for table in [Table::Obj, Table::Mob] {
            let records: Vec<(u32, u16)> = retracted.iter()
                .filter(|r| r.table == table)
                .map(|r| (r.reference, r.key))
                .collect();
            if !records.is_empty() {
                client.send_frames(WireWorld::delete_frames(table, &records));
            }
        }
        // Keep rustyond's view in step with the retraction so a later re-add
        // publishes the child record again instead of treating it as unchanged.
        for r in retracted {
            if client.held.get(&(r.table, r.reference)).is_some_and(|h| h.key == r.key) {
                client.unhold(r.object);
            }
        }
    }

    /// Retract image-only child records no image names after this pass, then
    /// forget their provenance. DD does this in its map-table writer after the
    /// image frames; doing it here also catches a `0x0035` that drops a child
    /// without deleting the image, and a hide/show in the same batch.
    fn reconcile_image_children(
        &mut self,
        desired: &HashMap<u64, HashMap<u32, (Table, u32)>>,
    ) {
        let Some(world) = self.world.as_ref() else { return };
        for idx in 0..self.clients.len() {
            let conn = self.clients[idx].conn_id;
            let wanted = desired.get(&conn);
            let mut stale: Vec<(u32, Table, u32)> = self.clients[idx].image_children.iter()
                .filter(|(object, record)| wanted.map_or(true, |w| w.get(object) != Some(record)))
                .map(|(&object, &(table, reference))| (object, table, reference))
                .collect();
            if stale.is_empty() {
                continue;
            }
            stale.sort_by_key(|&(object, _, _)| object);
            let mut retracted = Vec::new();
            let client = &mut self.clients[idx];
            for (object, table, reference) in stale {
                client.image_children.remove(&object);
                // Another image, an ordinary vis holder or a live map record can
                // still make this atom visible; only its image provenance ends.
                if client.vis_required.contains(&object)
                    || client.vis_root(world, object)
                    || world.objects.get(object)
                        .is_some_and(|o| client.caches_cell(o.x, o.y, o.z))
                {
                    continue;
                }
                if client.held_by_object.get(&object) != Some(&(table, reference)) {
                    continue;
                }
                let Some(record) = client.held.get(&(table, reference)) else { continue };
                retracted.push(ImageRetraction { object, table, reference, key: record.key });
            }
            Self::send_image_retractions(client, &retracted);
        }
    }

    fn send_image_frame(&mut self, pending: PendingImageFrame) {
        use super::images::{delete_body, Out, S2C_IMAGE_CREATE, S2C_IMAGE_DELETE, S2C_IMAGE_MODIFY};
        let Some(world) = self.world.as_ref() else { return };
        let Some(idx) = self.connection_slot(pending.conn) else { return };
        let client = &mut self.clients[idx];
        match pending.frame {
            Out::Create { image, flush } => {
                client.ensure_appid(world, image.appid);
                if !flush.is_empty() {
                    let ids: Vec<u32> = flush.iter().map(|gone| gone.image_id).collect();
                    client.send(S2C_IMAGE_DELETE, &delete_body(&ids));
                }
                client.send(S2C_IMAGE_CREATE, &image.body());
                // DD sends an image's current animate() list right after the
                // 0x0033 that introduces it (101ce100 / 101daaa0).
                client.anim_pending.push(image.object);
            }
            Out::Modify(image) => {
                client.ensure_appid(world, image.appid);
                client.send(S2C_IMAGE_MODIFY, &image.body());
            }
            Out::Delete(images) => {
                let ids: Vec<u32> = images.iter().map(|gone| gone.image_id).collect();
                client.send(S2C_IMAGE_DELETE, &delete_body(&ids));
            }
        }
        // The removed image's children go out with the `0x0034`, as in DD's
        // immediate rescan. Waiting for the end-of-tick state pass leaves the
        // old radial slices clickable for another network pass.
        Self::send_image_retractions(client, &pending.retracted);
        // The image frame named child refs; only now do those children get their
        // appearance and atom records. Sending them earlier makes stock
        // DreamSeeker ignore the blank holder's slices instead of drawing them.
        for record in &pending.children {
            let table = Table::for_kind(record.kind);
            if client.held.get(&(table, record.reference)) != Some(&Held::of(record)) {
                client.ensure_appid(world, record.appid);
                client.send_frames(WireWorld::object_frames(std::slice::from_ref(&record)));
                client.hold(table, record);
            }
            // Several images can name the same child. Remember provenance on
            // every publish, not just when this frame created the record, so
            // removing the last image that names it still retracts it.
            client.image_children.insert(record.object_id, (table, record.reference));
            // TG animates the slice in SetElement() before show_to() publishes
            // it as the holder image's vis_contents child. DD's image sender
            // sends the child's cached list once the record lands, so queue the
            // newly named child for the animation replay at the end of the pass.
            client.anim_pending.push(record.object_id);
        }
    }

    /// Record pending `client.images` changes and animation steps, then send
    /// their frames in the VM's order. A prompt answer can resume TG's runechat
    /// callback here: its old-message fades must go out before its new image
    /// create, even though those frames come from different queues.
    pub fn flush_images_then_animations(&mut self, vm: &Vm<'_>) {
        self.flush_images_and_selected_animations(vm, false);
    }

    pub fn flush_between_tick_image_animations(&mut self, vm: &Vm<'_>) {
        if vm.has_dirty_image_animations() {
            self.declare_vm_resources(vm);
            self.flush_images_and_selected_animations(vm, true);
        }
    }

    fn flush_images_and_selected_animations(&mut self, vm: &Vm<'_>, images_only: bool) {
        let config = Arc::clone(&self.config);
        let plain = vm.take_plain_image_events();
        let animate_images = vm.take_animate_image_events();
        let dirty = self.image_dirty_connections(&plain, &animate_images);
        self.refresh_client_images_events(vm, &config.resources, plain);
        let update_frames = self.record_animate_image_updates(vm, &config.resources, animate_images);
        let animations = if images_only { vm.take_image_animations() } else { vm.take_animations() };
        self.send_animations(vm, animations, &update_frames);
        self.flush_image_frames();
        let desired = self.world.as_ref()
            .map(|world| desired_image_children(vm, world, &self.images.held))
            .unwrap_or_default();
        self.reconcile_image_children(&desired);
        // Image frames have now named their children, so a stale overlay that
        // was republished earlier in this pass can finally carry its new look.
        self.flush_image_child_deltas();
        self.send_map_table_refresh(dirty);
    }

    /// The links whose `client.images` appearances changed in this pass. DD's
    /// image and animation writers mark the link's map tables dirty, so its next
    /// map pass emits the empty obj/mob pair even when no record moved
    /// (byond-re 10218870, 101d6d30, 101e3f60).
    fn image_dirty_connections(
        &self,
        plain: &[crate::runtime::ImageEvent],
        animate: &[crate::runtime::ImageEvent],
    ) -> HashSet<u64> {
        use crate::runtime::ImageEvent;
        let conn_of: HashMap<u32, u64> = self.clients.iter()
            .filter_map(|c| c.vm_client.map(|client| (client, c.conn_id)))
            .collect();
        let mut dirty = HashSet::new();
        let mut updated = Vec::new();
        for event in plain.iter().chain(animate.iter()) {
            match event {
                ImageEvent::Add { client, .. } | ImageEvent::Remove { client, .. } => {
                    if let Some(conn) = conn_of.get(client) {
                        dirty.insert(*conn);
                    }
                }
                ImageEvent::Update { image, .. } => {
                    updated.push(*image);
                }
            }
        }
        // This runs before plain image events are replayed. Do not use the
        // post-replay slot index, which might see different memberships.
        if updated.len() >= INDEX_IMAGE_UPDATES_AT {
            let updated: HashSet<_> = updated.into_iter().collect();
            for (&conn, held) in &self.images.held {
                if !dirty.contains(&conn) && held.images.iter().any(|wire| updated.contains(&wire.object)) {
                    dirty.insert(conn);
                }
            }
        } else {
            for image in updated {
                for (&conn, held) in &self.images.held {
                    if held.images.iter().any(|wire| wire.object == image) {
                        dirty.insert(conn);
                    }
                }
            }
        }
        dirty
    }

    /// Send DD's empty obj/mob table refresh to the links named by an image or
    /// animation change. It follows the `0x0033`/`0x0035` and `0x00f0` frames,
    /// exactly as DD's end-of-tick map pass follows its immediate animate send.
    fn send_map_table_refresh(&mut self, conns: HashSet<u64>) {
        for conn in conns {
            let Some(idx) = self.connection_slot(conn) else { continue };
            let client = &mut self.clients[idx];
            if client.phase != Phase::Active || !client.sent_refresh {
                continue;
            }
            client.send(S2C_INVIEW, &EMPTY_TABLE_BODY);
            client.send(S2C_WORLDSTATE, &EMPTY_TABLE_BODY);
        }
    }

    /// Intern the looks published by animate()'s image writes and group them by
    /// the call id that made them. Each client holding the image is told its new
    /// appid here; the frame itself is sent by the animation flush at that call.
    fn record_animate_image_updates(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        events: Vec<crate::runtime::ImageEvent>,
    ) -> ImageUpdateFrames {
        use crate::runtime::ImageEvent;
        let mut frames = HashMap::new();
        let Some(world) = self.world.as_mut() else { return frames };
        let slots = (events.len() >= INDEX_IMAGE_UPDATES_AT).then(|| animate_image_slots(
            &self.images.held,
            events.iter().filter_map(|event| match event {
                ImageEvent::Update { image, .. } => Some(*image),
                _ => None,
            }),
        ));
        let mut recycled = Vec::new();
        for event in events {
            let ImageEvent::Update { image, fields, call_id, .. } = event else { continue };
            let Some(record) = self.images.record_update(
                vm, resources, world, image, &fields, &mut recycled,
            ) else { continue };
            apply_animate_image_update(&mut self.images.held, slots.as_ref(), call_id, record, &mut frames);
        }
        for appid in recycled {
            self.invalidate_appid(appid);
        }
        frames
    }

    /// Install a fresh generated `client.screen` snapshot for one connection.
    /// Call this before releasing the world burst.
    pub fn set_client_hud(&mut self, connection: u64, hud: WireHud) -> bool {
        self.reserve_hud_appids(&hud);
        let Some(client) = self.clients.iter_mut().find(|c| c.conn_id == connection) else {
            return false;
        };
        client.anim_pending.extend(hud.placements.iter().map(|p| p.object_id));
        client.hud_fingerprint = None;
        client.hud_member_digests.clear();
        client.hud = Some(hud);
        client.vis_full = true;
        true
    }

    /// Resolve the table refs one input command names, against what this
    /// connection holds or what an atom-table poll just re-bound. Unknown refs
    /// are simply absent from the map.
    fn client_ref_map(&self, idx: usize, wanted: &[(u8, u32)]) -> WireRefMap {
        let mut map = WireRefMap::new();
        let Some(c) = self.clients.get(idx) else { return map };
        let world = self.world.as_ref();
        for &(kind, reference) in wanted {
            let Some(table) = Table::for_input_kind(kind) else { continue };
            let mut object = c.resolve_ref(table, reference);
            if object.is_none() {
                // `answer_poll` sends a 0x0009/0x0024 bind for any ref the world
                // still owns, even when this connection no longer holds the map
                // record. A right-click verb on such a cached atom names that
                // ref, so it must resolve here instead of arriving as null.
                if let Some(world) = world {
                    object = world.refs.owner(table, reference);
                    if object.is_none()
                        && table == Table::Mob
                        && world.refs.is_reserved(Table::Mob, reference)
                    {
                        object = c.self_mob;
                    }
                }
            }
            if let Some(object) = object {
                map.insert((table, reference), object);
            }
        }
        map
    }

    /// Send only what changed between the stored and new `client.screen`
    /// snapshot: updated appearances, then `0x0076` removals and adds.
    pub fn update_client_hud(&mut self, connection: u64, hud: WireHud) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        self.clients[idx].hud_fingerprint = None;
        self.clients[idx].hud_member_digests.clear();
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
        if crate::net::trace("hud_detail") {
            let old_ids: Vec<u32> = old.as_ref()
                .map(|h| h.placements.iter().map(|p| p.object_id).collect())
                .unwrap_or_default();
            let new_ids: Vec<u32> = hud.placements.iter().map(|p| p.object_id).collect();
            eprintln!(
                "[hud_detail] conn={connection} hud old={old_ids:?} new={new_ids:?} equal={}",
                old.as_ref() == Some(&hud)
            );
        }
        if old.as_ref() == Some(&hud) {
            return true;
        }
        // Stock DD emits one `0x0076` frame: old-list updates/removals first,
        // then new-list additions. Appearance bodies go out in that same order
        // before the frame that references them.
        let diff = WireHudDiff::between(old.as_ref(), &hud);
        if crate::net::trace("hud_detail") {
            eprintln!(
                "[hud_detail] conn={connection} diff removals={} adds={} updates={}",
                diff.removals, diff.adds, diff.updates
            );
        }
        // Only nodes DD emits as op 2 get a fresh animate() list. A replaced
        // UI block also re-adds the trailing item atoms, not just the new UI.
        self.clients[idx].anim_pending.extend(diff.added_ids.iter().copied());
        let mut appearances = 0usize;
        for appid in &diff.appids {
            let new_body = hud.appearances.iter()
                .find(|(id, _)| id == appid)
                .map(|(_, body)| body);
            let old_body = old.as_ref().and_then(|o| o.appearances.iter()
                .find(|(id, _)| id == appid)
                .map(|(_, body)| body));
            if let Some(body) = new_body.filter(|body| Some(*body) != old_body) {
                match self.world.as_ref() {
                    Some(world) => self.clients[idx].send_appearance(world, body),
                    None => self.clients[idx].send(S2C_APPEARANCE, body),
                }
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
    pub fn resync_view(&mut self, vm: &Vm<'_>, connection: u64, target: ViewTarget) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        self.sync_perspective(idx, target.eye_perspective);
        self.bind_self_mob(idx, target.mob);
        self.clients[idx].note_self_change(target.mob, target.eye, target.mob_mapped);
        // An eye in nullspace keeps the last view; there is no turf to centre on.
        let Some((x, y, z)) = target.pos else {
            self.clients[idx].resize_grid_from = None;
            return false;
        };
        let viewport = self.viewport_for(idx, self.world.as_ref(), target.view);
        let Some(world) = self.world.as_ref() else { return false };
        let c = &mut self.clients[idx];
        let resize = c.resize_grid_from.take().filter(|pending| {
            let sent = &pending.view;
            (sent.x, sent.y, sent.z) == (x, y, z)
                && sent.mob == target.mob && sent.eye == target.eye
                && sent.viewport() == viewport
        });
        let dir = target.dir;
        let prev_position = (c.player_x, c.player_y);
        c.player_x = x;
        c.player_y = y;
        c.player_z = z;
        c.player_dir = dir;
        let view = c.view.get_or_insert_with(|| ClientView::from_viewport(target.mob, x, y, z, dir, viewport));
        view.mob = target.mob;
        view.eye = target.eye;
        view.mob_mapped = target.mob_mapped;
        if let Some(mut eye) = eye_state_for_vm(vm, target.mob, world.view_mode) {
            if let Some(client) = c.vm_client {
                eye.pixel = super::wire::pixel_offsets(vm, client);
            }
            eye.eye_ref = wire_eye_ref(world, target.eye, target.mob);
            view.eye_state = eye;
        }
        view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
        view.dir = dir;
        view.set_viewport(viewport);
        let bounds_changed = c.bounds_sent != Some(WireWorld::bounds_bytes((world.width, world.height), true, viewport));
        if !c.sent_refresh {
            return true;
        }
        if let Some(resize) = &resize
            && resize.growth && resize.view == *view && !bounds_changed
        {
            let sent = view.clone();
            c.sync_grown_cache(world, resize, viewport);
            c.view_sent = Some(sent);
            return true;
        }
        let resize_in_place = resize.is_some_and(|pending| !pending.growth);
        // A turn in place is not a viewport change. Matching DD, the new
        // facing goes out as a small `0x0007` self record; the map cache and
        // grids a real recentre needs would only add a visible refresh pause.
        let dir_only = c.view_sent.as_ref().is_some_and(|sent| only_dir_changed(sent, view));
        if dir_only && !bounds_changed {
            let eye = view.eye_state;
            let eye_mob = view.mob;
            let eye_atom = view.eye;
            let sent = view.clone();
            let delta = c.take_vision(&eye, Some(prev_position));
            let self_appid = c.self_appearance_appid(Some(world), eye_mob, dir);
            c.ensure_appid(world, self_appid);
            let (record, mode) = c.take_self_record(Some(world), eye_mob, eye_atom);
            c.send(
                S2C_WORLDSTATE,
                &world.worldstate_for_live_eye_mode(
                    x, y, z, dir, false, viewport, &eye, record, &delta, self_appid,
                    mode, eye_mob, eye_atom,
                ),
            );
            c.view_sent = Some(sent);
            if wire_log_enabled() {
                c.log(format!("direction-only update mob={eye_mob} dir={dir} at ({x},{y},{z})"));
            }
            return true;
        }
        // DD diffs the vision fields every map tick: a change with the eye
        // still in place goes out alone, in a `0x0007` without an eye block.
        let only_vision = c.view_sent.as_ref().is_some_and(|sent| {
            ClientView { eye_state: view.eye_state, ..sent.clone() } == *view
        });
        if only_vision && !bounds_changed {
            let eye = view.eye_state;
            let eye_mob = view.mob;
            let eye_atom = view.eye;
            let sent = view.clone();
            // Of the eye block's values only the glide size is compared with
            // what was sent; eye_flags and view_mode ride on the next frame
            // that carries the eye block (byond-re 101e4d00).
            let glided = c.view_sent.as_ref()
                .is_some_and(|old| old.eye_state.glide_size.to_bits() != eye.glide_size.to_bits());
            let delta = c.take_vision(&eye, Some(prev_position));
            if glided {
                let (record, mode) = c.take_self_record(Some(world), eye_mob, eye_atom);
                c.send(
                    S2C_WORLDSTATE,
                    &world.glide_body(x, y, viewport, &eye, &delta, record, mode, eye_mob, eye_atom),
                );
            } else if !delta.is_empty() {
                c.send(S2C_WORLDSTATE, &WireWorld::vision_body(&delta));
                if wire_log_enabled() {
                    c.log(format!("vision update {delta:?}"));
                }
            }
            c.view_sent = Some(sent);
            return true;
        }
        let sent = view.clone();
        let eye = sent.eye_state;
        // The snapshot caches appearance bodies around one estimated player,
        // which is not necessarily where this client's eye is. Publish any body
        // this viewport references before the grids that name its appid.
        let mut needed: Vec<u32> = world.view_appids_with(x, y, z, viewport).into_iter().collect();
        needed.push(world.player.appid);
        needed.push(world.client_appid);
        needed.sort_unstable();
        needed.dedup();
        for id in needed {
            c.ensure_appid(world, id);
        }
        // The client is already in the world; send the new viewport rather than
        // waiting for it to move again. A direction-only change still needs the
        // world state so the sprite turns.
        if bounds_changed {
            c.send(0x003e, &world.bounds_body_with(true, viewport));
        }
        let grid = if resize_in_place { S2C_MAPGRID_RESIZE } else { S2C_MAPGRID };
        c.send(grid, &world.map_grid_body_with(x, y, z, viewport));
        let mut bound = std::mem::take(&mut c.areas_bound);
        c.send(S2C_TURFGRID, &world.turf_grid_body_bound(x, y, z, viewport, &mut bound));
        c.areas_bound = bound;
        let (ox, oy, w, h) = world.cache_rect(x, y, viewport);
        c.cache = Some((ox, oy, z, w, h));
        c.cache_centre = Some((x, y, z));
        let before_objects = c.out.len();
        c.sync_objects(world, None);
        if resize_in_place && before_objects == c.out.len() {
            c.send(S2C_INVIEW, &EMPTY_TABLE_BODY);
        }
        c.send_view_origin(world, x, y, viewport);
        let delta = c.take_vision(&eye, Some(prev_position));
        let self_appid = c.self_appearance_appid(self.world.as_ref(), target.mob, dir);
        let (record, mode) = c.take_self_record(Some(world), target.mob, target.eye);
        c.send(
            S2C_WORLDSTATE,
            &world.worldstate_for_live_eye_mode(
                x, y, z, dir, false, viewport, &eye, record, &delta, self_appid,
                mode, target.mob, target.eye,
            ),
        );
        c.note_view_origin(world, x, y, viewport);
        c.view_sent = Some(sent);
        if wire_log_enabled() {
            c.log(format!(
                "resync view mob={} eye={} to ({x},{y},{z}) viewport={}x{}",
                target.mob, target.eye, viewport.view_w, viewport.view_h
            ));
        }
        true
    }

    /// Bind a client to the mob its `/client/New` created or reused, so map
    /// refreshes and movement follow the real player instead of the lobby
    /// fixture's stand-in mob.
    ///
    /// This also releases a world burst that was deferred because the VM had
    /// not yet said where the client's mob is: stock DD centres the viewport on
    /// the client's own mob, so sending the burst earlier parks the map at the
    /// snapshot's pre-login fallback position. A mob in nullspace still gets
    /// its burst (skin, UI, HUD and the map at the fallback position) rather
    /// than waiting forever.
    pub fn bind_vm_mob(&mut self, vm: &Vm<'_>, connection: u64, target: ViewTarget) -> bool {
        let client = self.vm_client_for(connection);
        let eye = self.world.as_ref()
            .and_then(|world| eye_state_for_vm(vm, target.mob, world.view_mode))
            .map(|mut eye| {
                if let Some(client) = client {
                    eye.pixel = super::wire::pixel_offsets(vm, client);
                }
                eye
            });
        self.bind_target(connection, target, eye)
    }

    /// `bind_vm_mob` with the eye/vision values already read from the VM.
    fn bind_target(&mut self, connection: u64, target: ViewTarget, eye: Option<EyeState>) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        self.sync_perspective(idx, target.eye_perspective);
        self.bind_self_mob(idx, target.mob);
        self.clients[idx].note_self_change(target.mob, target.eye, target.mob_mapped);
        let viewport = self.viewport_for(idx, self.world.as_ref(), target.view);
        let fallback = self.world.as_ref()
            .map(|world| (world.player.x, world.player.y, world.player.z));
        let eye = eye.map(|mut eye| {
            if let Some(world) = self.world.as_ref() {
                eye.eye_ref = wire_eye_ref(world, target.eye, target.mob);
            }
            eye
        });
        {
            let client = &mut self.clients[idx];
            let (x, y, z) = target.pos
                .or(fallback)
                .unwrap_or((client.player_x, client.player_y, client.player_z));
            let dir = target.dir;
            client.player_x = x;
            client.player_y = y;
            client.player_z = z;
            client.player_dir = dir;
            client.player_ready = true;
            let view = client.view.get_or_insert_with(|| {
                ClientView::from_viewport(target.mob, x, y, z, dir, viewport)
            });
            view.mob = target.mob;
            view.eye = target.eye;
            view.mob_mapped = target.mob_mapped;
            if let Some(eye) = eye {
                view.eye_state = eye;
            }
            view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
            view.dir = dir;
            // Established links keep their announced footprint until resync_view
            // can publish the new bounds before any grid using them.
            if !client.sent_refresh { view.set_viewport(viewport); }
            // Binding usually follows the lobby snapshot, which was sent for a
            // different position. Invalidate the "what the client received" record
            // so the next sync actually refreshes the map.
            client.view_sent = None;
            if target.pos.is_none() {
                client.log("bound mob is in nullspace; using the fallback view");
            }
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

    /// Every atom-table ref this connection still holds. A list expansion can
    /// name any of them, not just the src and already-supplied args in the
    /// request, so a resolve reply has to translate through this whole map.
    pub(crate) fn client_held_refs(&self, connection: u64) -> WireRefMap {
        let Some(client) = self.clients.iter().find(|c| c.conn_id == connection) else {
            return WireRefMap::new();
        };
        let mut refs: WireRefMap = client.held.iter()
            .map(|(&(table, reference), held)| ((table, reference), held.object))
            .collect();
        // `bind_self_mob` unholds the mob and gives it a self record instead,
        // but DS can still pick it by that mob-table ref. Mirror `resolve_ref`.
        if let Some(mob) = client.self_mob {
            refs.insert((Table::Mob, client.self_rec.reference), mob);
        }
        refs
    }

    /// The TopicData a connection logged in with (the connect URL's query, one
    /// leading `#`/`?` dropped). DD passes it to `client/New(TopicData)`,
    /// whose default calls `client/Topic` with it when it is set.
    #[allow(dead_code)] // The VM side (`client/New(TopicData)`) is not wired yet.
    pub fn login_topic(&self, connection: u64) -> Option<&str> {
        self.clients.iter().find(|c| c.conn_id == connection).map(|c| c.login_topic.as_str())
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
        // DD's `del client` deallocates the link and shuts the socket down: the
        // client sees EOF, no message. (s2c 0x001e is the world-reboot frame,
        // which makes DreamSeeker reconnect.)
        let mut client = self.clients.remove(i);
        self.reindex_connections();
        // A live identity owns one user count on its interned appid. Mirror the
        // socket-disconnect path so a DM kick does not pin the body forever.
        if let Some(world) = self.world.as_mut() {
            if let Some(appid) = client.identity_appid {
                world.release_appearance(appid);
            }
        }
        let _ = client.flush();
        let _ = client.stream.shutdown(std::net::Shutdown::Both);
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

    /// Reply to one c2s request by its stable connection id. Unlike a VM
    /// outbound this is tied to the socket that asked, even if another client
    /// was created or removed while the VM evaluated the verb argument.
    pub fn send_to_connection(&mut self, connection: u64, typ: u16, body: &[u8]) -> bool {
        let Some(client) = self.clients.iter_mut().find(|c| c.conn_id == connection) else {
            return false;
        };
        client.send(typ, body);
        true
    }

    /// Drop markers whose move produced no journal record, so a later teleport
    /// of the same mob is not mistaken for a duplicate.
    pub fn clear_key_moves(&mut self) {
        self.key_moved_mobs.clear();
    }

    /// An appid is about to carry a different body: every connection must
    /// receive it again before a frame names it.
    fn invalidate_appid(&mut self, appid: u32) {
        for c in &mut self.clients {
            c.sent_appids.remove(&appid);
        }
    }

    /// Apply one VM journal entry to the long-lived wire scene. Movable changes
    /// are collected and sent by `flush_object_deltas`, so call that after a
    /// batch of mutations.
    ///
    /// Positions are read from the live VM rather than from the entry, so a
    /// journal that keeps only one entry per atom (or repeats one) still ends
    /// in the right place.
    pub fn apply_map_mutation(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        mutation: MapMutation,
    ) {
        match &mutation {
            MapMutation::Visual(id) | MapMutation::Created(id) | MapMutation::Deleted(id)
                | MapMutation::Moved { id, .. } => { self.vis_dirty.insert(*id); }
            _ => {}
        }
        match mutation {
            MapMutation::Visual(object) => self.apply_visual_mutation(vm, object),
            MapMutation::Created(object) => self.place_movable(vm, object),
            MapMutation::Deleted(object) => self.apply_deleted_mutation(object),
            MapMutation::Moved { id, from, to } => {
                self.apply_moved_mutation(vm, resources, id, from, to)
            }
            MapMutation::WorldResized => self.apply_world_resize(vm),
        }
    }

    /// Send the movable changes collected since the last flush to every
    /// connection that holds or can now see them. Connections that have not had
    /// their world burst get nothing: the burst reads the scene as it is then.
    pub fn flush_object_deltas(&mut self) {
        let mut changed = std::mem::take(&mut self.changed_objects);
        let mut deleted = std::mem::take(&mut self.deleted_objects);
        if changed.is_empty() && deleted.is_empty() {
            return;
        }
        changed.sort_unstable();
        changed.dedup();
        deleted.sort_unstable();
        deleted.dedup();
        let Some(world) = self.world.as_ref() else { return };
        for c in &mut self.clients {
            if !c.sent_refresh {
                continue;
            }
            if !deleted.is_empty() {
                c.forget_objects(&deleted);
            }
            if !changed.is_empty() {
                c.sync_objects(world, Some(&changed));
            }
        }
    }

    /// Send the image-only child records whose look changed. This runs after
    /// image frames have been flushed: a fresh image names its children in
    /// `0x0033` before their obj/mob records go out, and a republished overlay
    /// has no client provenance until that frame arrives.
    pub fn flush_image_child_deltas(&mut self) {
        if self.changed_image_children.is_empty() {
            return;
        }
        self.changed_image_children.sort_unstable();
        self.changed_image_children.dedup();
        let Some(world) = self.world.as_ref() else {
            self.changed_image_children.clear();
            return;
        };
        // Take the list so the client loop can borrow `self` mutably. A visual
        // mutation arriving during this send is queued for the next pass.
        let objects = std::mem::take(&mut self.changed_image_children);
        for c in &mut self.clients {
            if !c.sent_refresh {
                continue;
            }
            c.sync_image_children(world, &objects);
        }
    }

    pub(crate) fn announce_client_bounds(&mut self, target: u32, view: (u16, u16), dimensions: (u16, u16)) {
        let Some(world) = self.world.as_ref() else { return };
        let Some(c) = self.clients.iter_mut().find(|c| c.vm_client == Some(target) && c.sent_refresh) else { return };
        let viewport = if view.0 > 0 && view.1 > 0 {
            Viewport::from_view(view.0, view.1)
        } else {
            c.viewport_in(world)
        };
        if let Some(view) = &mut c.view {
            view.set_viewport(viewport);
        }
        c.view_sent = None;
        c.resize_grid_from = None;
        c.send(0x003e, &WireWorld::bounds_bytes(dimensions, true, viewport));
    }

    pub(crate) fn announce_world_bounds(&mut self, dimensions: (u16, u16)) {
        let Some(world) = self.world.as_ref() else { return };
        for c in &mut self.clients {
            if c.sent_refresh {
                let viewport = c.viewport_in(world);
                c.send(0x003e, &WireWorld::bounds_bytes(dimensions, true, viewport));
            }
        }
    }

    fn apply_world_resize(&mut self, vm: &Vm<'_>) {
        let Some(world) = self.world.as_mut() else { return };
        let previous = (world.width, world.height, world.depth);
        if !world.resize_from_vm(vm) {
            return;
        }
        let growth = world.width >= previous.0 && world.height >= previous.1 && world.depth >= previous.2;
        self.vis_scanned = false;
        for client in &mut self.clients {
            if !client.sent_refresh {
                continue;
            }
            // Keep the runtime-negotiated viewport: a full snapshot resize must
            // not put the DMB's compile-time view dimensions back on the wire.
            let viewport = client.viewport_in(world);
            let bounds = WireWorld::bounds_bytes((world.width, world.height), true, viewport);
            if client.bounds_sent != Some(bounds) {
                client.send(0x003e, &bounds);
            }
            // The map cache origin depends on world dimensions, so an already
            // connected client cannot reuse its last viewport refresh.
            client.resize_grid_from = client.view_sent.take().zip(client.cache).map(|(view, old_cache)| {
                ResizeView { view, old_xy: (previous.0, previous.1), old_cache, growth }
            });
            client.vis_full = true;
        }
        if crate::net::trace("map") {
            eprintln!("[map] world resized");
        }
    }

    fn apply_visual_mutation(&mut self, vm: &Vm<'_>, object: u32) {
        let trace = crate::net::trace("map");
        let Some(kind) = live_object_kind(vm, object) else {
            if trace { eprintln!("[map] visual={object} no kind"); }
            return;
        };
        match kind {
            0x08 | 0x09 => return self.refresh_movable(vm, object),
            0x0a | 0x0b => {}
            _ => {
                if trace { eprintln!("[map] visual={object} ignored kind={kind:#x}"); }
                return;
            }
        }
        let config = Arc::clone(&self.config);
        let Some(world) = self.world.as_mut() else { return };
        let cell = vm_turf_cell(vm, world, object);
        let old_appid = world.visual_appid(object)
            .or_else(|| cell.and_then(|cell| world.turf_appids.get(cell).copied()));
        if trace {
            eprintln!("[map] visual={object} kind={kind:#x} old={old_appid:?} cell={cell:?}");
        }
        // Stock republishes an area's appearance silently in a world with no
        // visible area cells; there is no post-login frame for the minimal area
        // probe, so keep its id stable and only refresh the cached body.
        if kind == 0x0b {
            // Weather and other plane overlays live on the area appearance
            // (`area.overlays`). Keeping the old id and silently replacing its
            // cached body leaves every connected client with the old area, so
            // publish a fresh area body in the map's 0x00f1 binding section.
            let Some(index) = world.area_index.get(&object).copied() else {
                return;
            };
            let Some(&(_, old_area_appid)) = world.area_appids.iter().find(|&&(area, _)| area == index) else {
                return;
            };
            let mut fresh = Vec::new();
            let Some(body) = map_body(vm, &config.resources, world, object, 0, &mut fresh) else { return };
            let (appid, _, recycled) = world.intern_appearance(body);
            world.release_appearance(old_area_appid);
            for binding in &mut world.area_appids {
                if binding.0 == index {
                    binding.1 = appid;
                }
            }
            world.set_visual_appid(object, appid);
            for id in fresh {
                self.invalidate_appid(id);
            }
            if recycled {
                self.invalidate_appid(appid);
            }
            let refresh = WireWorld::cell_refresh_bodies(&[], &[(index, appid)]);
            let Some(world) = self.world.as_ref() else { return };
            for c in &mut self.clients {
                if !c.sent_refresh || !c.areas_bound.contains(&index) { continue; }
                c.ensure_appid(world, appid);
                for body in &refresh {
                    c.send(S2C_CELL_REFRESH, body);
                }
            }
            return;
        }
        let Some(cell) = cell else { return };
        let Some(old_appid) = old_appid else { return };
        let area_object = vm.objects.borrow().get(object as usize)
            .and_then(|slot| slot.fields.get(&vm.loc_id_spatial).copied())
            .filter(|loc| loc.tag == 0x29 && live_object_kind(vm, loc.data) == Some(0x0b))
            .map(|loc| loc.data);
        let mut fresh = Vec::new();
        let area = match area_object {
            Some(area) => {
                let Some(index) = ensure_live_area(vm, &config.resources, world, area, &mut fresh) else { return };
                index
            }
            None => 0xffff,
        };
        let previous_area = world.turf_area_index.get(cell).copied().unwrap_or(0xffff);
        let area_appid = world.area_appids.iter().find(|&&(index, _)| index == area).map(|&(_, appid)| appid);
        let Some(probe) = map_body(vm, &config.resources, world, object, 0, &mut fresh) else { return };
        let (appid, _, recycled) = world.intern_appearance(probe);
        if !fresh.is_empty() {
            for id in fresh {
                self.invalidate_appid(id);
            }
        }
        let Some(world) = self.world.as_mut() else { return };
        // A turf replaced in place (ChangeTurf) is a new object in the same cell.
        if let Some(id) = world.turf_ids.get_mut(cell) {
            *id = object;
        }
        let previous = world.turf_appids.get(cell).copied().unwrap_or(old_appid);
        if appid == previous {
            // Interning acquired a second use of the id this cell already has.
            world.release_appearance(appid);
        } else {
            world.release_appearance(previous);
            world.set_turf_appid(cell, appid);
        }
        world.set_visual_appid(object, appid);
        if let Some(index) = world.turf_area_index.get_mut(cell) {
            *index = area;
        }
        if appid == previous && area == previous_area {
            return;
        }
        let Some((x, y, z)) = world.cell_wire_coords(cell) else { return };
        if recycled {
            self.invalidate_appid(appid);
        }
        let Some(world) = self.world.as_ref() else { return };
        for c in &mut self.clients {
            // A client whose cache does not cover the cell picks the new appid
            // up from the live grid on its next map refresh.
            if !c.sent_refresh || !(c.caches_cell(x, y, z) || c.vis_remote.contains_key(&object)) {
                continue;
            }
            c.ensure_appid(world, appid);
            let binding = area_appid.filter(|_| c.areas_bound.insert(area))
                .map(|area_appid| {
                    c.ensure_appid(world, area_appid);
                    (area, area_appid)
                });
            let refresh = WireWorld::cell_refresh_bodies(
                &[(cell as u32, appid, area)], binding.as_slice(),
            );
            for body in &refresh {
                c.send(S2C_CELL_REFRESH, body);
            }
        }
        if trace {
            eprintln!("[map] turf={object} appid={appid} cell={cell}");
        }
    }

    /// A visual var changed on a movable: rebuild its appearance and queue the
    /// record for the connections that see it.
    fn refresh_movable(&mut self, vm: &Vm<'_>, object: u32) {
        let config = Arc::clone(&self.config);
        let Some(world) = self.world.as_mut() else { return };
        let Some(current) = world.objects.get(object).cloned() else {
            return self.refresh_image_child(vm, object);
        };
        let mut fresh = Vec::new();
        let Some(probe) = map_body(vm, &config.resources, world, object, 0, &mut fresh) else { return };
        let dir = vm_dir(vm, object).unwrap_or(current.dir);
        let pixel = super::wire::pixel_offsets(vm, object);
        let (appid, _, recycled) = world.intern_appearance(probe);
        for id in fresh {
            self.invalidate_appid(id);
        }
        let Some(world) = self.world.as_mut() else { return };
        if appid == current.appid {
            world.release_appearance(appid);
            if dir == current.dir && pixel == current.pixel {
                return;
            }
        } else {
            world.release_appearance(current.appid);
        }
        world.objects.update(object, |o| {
            o.appid = appid;
            o.dir = dir;
            o.pixel = pixel;
        });
        if recycled {
            self.invalidate_appid(appid);
        }
        self.changed_objects.push(object);
    }

    /// A visual var changed on an atom that has no map record because it is
    /// published only as a `client.images` child. Rebuild its look under a new
    /// appid and queue the per-client record update; `sync_image_children` sends
    /// it to the links that still hold the child. This is the TG radial hover
    /// path: `MouseEntered` sets `radial_slice_focus` on such a child.
    fn refresh_image_child(&mut self, vm: &Vm<'_>, object: u32) {
        let Some(kind @ (0x08 | 0x09)) = live_object_kind(vm, object) else { return };
        let is_image_child = self.clients.iter()
            .any(|c| c.image_children.contains_key(&object));
        let was_image_child = self.world.as_ref()
            .is_some_and(|world| world.visual_appids.contains_key(&object));
        if !is_image_child && !was_image_child {
            return;
        }
        let config = Arc::clone(&self.config);
        let Some(world) = self.world.as_mut() else { return };
        let mut fresh = Vec::new();
        let Some(probe) = map_body(vm, &config.resources, world, object, 0, &mut fresh) else { return };
        let (appid, _, recycled) = world.intern_appearance(probe);
        for id in fresh {
            self.invalidate_appid(id);
        }
        let Some(world) = self.world.as_mut() else { return };
        let previous = world.visual_appids.insert(object, appid);
        if let Some(old) = previous {
            // Balance the user interning just acquired, then stop if the body
            // resolved to the id the child already had.
            world.release_appearance(old);
            if old == appid {
                return;
            }
        }
        if recycled {
            self.invalidate_appid(appid);
        }
        self.changed_image_children.push(object);
        if crate::net::trace("map") {
            eprintln!("[map] image child visual={object} kind={kind:#x} appid={appid}");
        }
    }

    /// Put a movable where the VM says it is: on a turf it is (or becomes) a
    /// map record; inside a container or in nullspace it leaves the map.
    fn place_movable(&mut self, vm: &Vm<'_>, object: u32) {
        let Some(kind) = live_object_kind(vm, object) else { return };
        if kind != 0x08 && kind != 0x09 {
            return;
        }
        let config = Arc::clone(&self.config);
        let Some(world) = self.world.as_mut() else { return };
        let coords = vm_movable_wire_coords(vm, object);
        if object == world.player.object_id {
            // The boot preview mob only exists as a self record.
            if let Some((x, y, z)) = coords {
                world.player.x = x;
                world.player.y = y;
                world.player.z = z;
            }
            return;
        }
        let Some((x, y, z)) = coords else {
            if let Some(old) = world.objects.remove(object) {
                world.release_appearance(old.appid);
                self.changed_objects.push(object);
            }
            return;
        };
        let dir = vm_dir(vm, object).unwrap_or(2);
        let pixel = super::wire::pixel_offsets(vm, object);
        if let Some(current) = world.objects.get(object) {
            if (current.x, current.y, current.z, current.dir, current.pixel) != (x, y, z, dir, pixel) {
                world.objects.update(object, |o| {
                    o.x = x;
                    o.y = y;
                    o.z = z;
                    o.dir = dir;
                    o.pixel = pixel;
                });
                self.changed_objects.push(object);
            }
            return;
        }
        let mut fresh = Vec::new();
        let Some(probe) = map_body(vm, &config.resources, world, object, 0, &mut fresh) else { return };
        let (appid, _, recycled) = world.intern_appearance(probe);
        for id in fresh {
            self.invalidate_appid(id);
        }
        let Some(world) = self.world.as_mut() else { return };
        let (reference, key) = world.refs.ensure(Table::for_kind(kind), object);
        world.objects.insert(WireObject { pixel, object_id: object, appid, x, y, z, dir, kind, reference, key });
        if recycled {
            self.invalidate_appid(appid);
        }
        self.changed_objects.push(object);
        if crate::net::trace("map") {
            eprintln!("[map] placed object={object} appid={appid} ref={reference} key={key}");
        }
    }

    fn apply_deleted_mutation(&mut self, object: u32) {
        let Some(world) = self.world.as_mut() else { return };
        if let Some(old) = world.objects.remove(object) {
            world.release_appearance(old.appid);
        }
        world.refs.release(object);
        world.visual_appids.remove(&object);
        self.deleted_objects.push(object);
    }

    fn apply_moved_mutation(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        id: u32,
        from: Option<u32>,
        to: Option<u32>,
    ) {
        self.place_movable(vm, id);
        // The input path already sent this connection the movement frames.
        if self.key_moved_mobs.remove(&id) {
            return;
        }
        // A one-tile move of a client's own mob is player movement, even when it
        // came from a VM verb (TG's keyDown/keyUp -> keyLoop -> `mob.Move()`)
        // rather than the built-in arrow keys. It needs the animated movement
        // frames; only jumps and coalesced multi-tile moves are teleports.
        let (Some(to), Some(step_dir)) = (to, moved_step_dir(vm, from, to)) else {
            self.apply_teleport_mutation(vm, id);
            return;
        };
        // TG's verb-driven Move() can end on a cardinal facing after a diagonal
        // journal entry. Publish the VM result so the tick's resync has no
        // direction left to correct with a second same-tile worldstate.
        let dir = published_move_dir(vm, id, step_dir);
        let connections: Vec<u64> = self.clients.iter()
            .filter(|c| c.sent_refresh && c.self_mob == Some(id))
            .map(|c| c.conn_id)
            .collect();
        if connections.is_empty() {
            return;
        }
        for connection in connections {
            self.prepare_moved_mob(vm, resources, connection, id, dir);
            self.apply_moved_mob(vm, connection, id, to, dir);
        }
        // `apply_moved_mob` marks the move for the duplicate-suppression set;
        // this journal entry is that move, so the marker has served its purpose.
        self.key_moved_mobs.remove(&id);
    }

    /// A connection's own mob moved without an arrow key: send the compact
    /// teleport frames to that connection only. Everyone else sees the mob
    /// through `flush_object_deltas`.
    fn apply_teleport_mutation(&mut self, vm: &Vm<'_>, id: u32) {
        // Inside a container the view sync follows the outermost turf instead.
        let Some(pos) = vm_movable_wire_coords(vm, id) else { return };
        let mob_mapped = crate::net::wire::mob_has_map_appearance(vm, id);
        self.teleport_own_mob(id, pos, mob_mapped);
    }

    /// The teleport frames for every connection whose own mob is `id`, now at
    /// `(x, y, z)`. The `0x0008` header and the `0x0007` carry the clamped
    /// view origin against what this connection was last sent, and the
    /// record is what they carried.
    fn teleport_own_mob(&mut self, id: u32, (x, y, z): (u16, u16, u16), mob_mapped: bool) {
        let Some(world) = self.world.as_ref() else { return };
        for c in &mut self.clients {
            if !c.sent_refresh || c.self_mob != Some(id) {
                continue;
            }
            let mut eye = c.view.as_ref().map(|view| view.eye_state)
                .unwrap_or_else(|| world.eye_state());
            let eye_atom = c.view.as_ref().map_or(id, |view| view.eye);
            eye.eye_ref = wire_eye_ref(world, eye_atom, id);
            // A teleport can be the first notification that the mob entered a
            // container, so arm its one bare record here too.
            c.note_self_change(id, eye_atom, mob_mapped);
            let view = c.viewport_in(world);
            let prev = (c.player_x, c.player_y);
            c.player_x = x;
            c.player_y = y;
            c.player_z = z;
            if let Some(view) = c.view.as_mut() {
                view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
                view.mob_mapped = mob_mapped;
            }
            c.follow_eye(world, x, y, z, view);
            c.send_view_origin(world, x, y, view);
            c.sync_objects(world, None);
            let delta = c.take_vision(&eye, Some(prev));
            let (record, mode) = c.take_self_record(Some(world), id, eye_atom);
            let worldstate = world.teleport_worldstate_body_with_eye(
                (x, y, z), prev, view, record, &eye, &delta, mode, id, eye_atom,
            );
            c.send(S2C_WORLDSTATE, &worldstate);
            c.note_view_origin(world, x, y, view);
            if c.cache.is_some() && let Some(view) = c.view.clone() {
                // Compact movement cannot satisfy an outstanding snapshot refresh.
                c.view_sent = Some(view);
            }
            if crate::net::trace("map") {
                eprintln!("[map] teleport mob={id} to ({x},{y},{z})");
            }
        }
    }

    /// Send the `0x00c7`/`0x006c` frame pair for a VM `flick()`. Screen atoms
    /// resolve through this client's live HUD snapshot; map atoms through the
    /// records this client holds. Both frames must name the same record
    /// ref/key and appearance id, or DreamSeeker ignores the flick.
    pub fn send_flick(&mut self, targets: &[u32], object: u32, kind: u8, state: &str) {
        let world = self.world.as_ref();
        for c in &mut self.clients {
            if !c.sent_refresh {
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
                if let Some(w) = world {
                    // The `aux` word is the record's generation key, as the
                    // HUD path's `ver` is.
                    let mapped = if c.self_mob == Some(object) {
                        let appid = c.identity_appid.unwrap_or_else(|| w.player_appid(c.player_dir));
                        Some((c.self_rec.reference, c.self_rec.key, appid))
                    } else {
                        c.held_by_object.get(&object)
                            .and_then(|k| c.held.get(k).map(|h| (k.1, h.key, h.appid)))
                    };
                    if let Some((mapped_ref, key, mapped_appid)) = mapped {
                        ref_id = mapped_ref;
                        aux = key;
                        appid = mapped_appid;
                        icon = w.appearance_body(appid)
                            .map(appearance_icon)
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

    /// Send `0x00f0` for every object whose animate() step list changed, and the
    /// current list to every client that started holding an animated object since
    /// the last call. Each new step's before and after appearances are built from the
    /// VM fields recorded at that step: with the HUD builder for a client's screen
    /// atom, the image builder for an `/image`, and the animation-step builder
    /// otherwise. Unlike a normal map record, the latter keeps a movable's pixel
    /// offsets in the appearance, as DD's effective appearance does. Turfs, areas,
    /// `client.color` and filters are not covered.
    pub fn send_animations(
        &mut self,
        vm: &Vm<'_>,
        updates: Vec<crate::runtime::animate::AnimUpdate>,
        image_updates: &HashMap<u64, Vec<(u64, super::images::WireImage)>>,
    ) {
        use super::animate::{AnimInput, AnimStepInput, WireAnimStep};
        // DD subtracts its saved tick clock, which is also world.time. During
        // the main tick a zero-delay step starts at this same clock value.
        let now = vm.world.time.get();
        let send_time = now;
        let config = Arc::clone(&self.config);
        let mut inputs = Vec::with_capacity(updates.len());
        // Overlay ids interning recycled while step bodies were built.
        let mut fresh = Vec::new();
        for update in updates {
            let Some(world) = self.world.as_mut() else { return };
            let object = update.object;
            let on_hud = self.clients.iter().any(|c| c.hud.as_ref()
                .is_some_and(|hud| hud.placements.iter().any(|p| p.object_id == object)));
            let movable = matches!(live_object_kind(vm, object), Some(0x08 | 0x09));
            let image = vm.is_image_object(object);
            let animatable = movable || image;
            if !animatable && !update.steps.is_empty() {
                super::animate::note_unsent("turf, area, client and filter targets");
            }
            // The step's recorded fields stand in for the live ones while its body is built.
            // A filter-target step also has to swap the filter objects' fields, because
            // the filter write changed those objects rather than the owner's own fields.
            let mut build = |fields: Option<&std::rc::Rc<crate::runtime::animate::StepFields>>,
                             filters: Option<&std::rc::Rc<crate::runtime::animate::FilterSnapshot>>|
             -> Option<Vec<u8>> {
                let fields = fields?;
                let saved = vm.objects.borrow_mut().swap_temp_fields(object, (**fields).clone())?;
                let mut saved_filters = Vec::new();
                if let Some(filters) = filters {
                    let mut objects = vm.objects.borrow_mut();
                    for (filter, filter_fields) in filters.iter() {
                        if let Some(prev) = objects.swap_temp_fields(*filter, filter_fields.clone()) {
                            saved_filters.push((*filter, prev));
                        }
                    }
                }
                let body = if on_hud {
                    screen_body(vm, &config.resources, world, object, &mut fresh)
                } else if image {
                    image_animation_body_snapshot(vm, &config.resources, world, object, &mut fresh)
                } else {
                    animation_body_snapshot(vm, &config.resources, world, object, &mut fresh)
                };
                vm.objects.borrow_mut().restore_temp_fields(object, saved);
                if !saved_filters.is_empty() {
                    let mut objects = vm.objects.borrow_mut();
                    for (filter, filter_fields) in saved_filters {
                        objects.restore_temp_fields(filter, filter_fields);
                    }
                }
                body
            };
            let steps = if animatable {
                update.steps.iter().map(|step| AnimStepInput {
                    uid: step.uid,
                    call_id: step.call_id,
                    continued: step.continued,
                    from: build(step.from.as_ref(), step.from_filters.as_ref()),
                    to: build(step.to.as_ref(), step.to_filters.as_ref()),
                    step: WireAnimStep {
                        from: 0xffff,
                        to: 0xffff,
                        time: step.time,
                        loops: step.loops,
                        easing: step.easing,
                        flags: step.flags,
                        start: step.start,
                        seq: step.seq,
                        tag: step.tag,
                        command: step.command.clone(),
                        slice: 0.0,
                    },
                    retain_until: step.end,
                }).collect()
            } else {
                Vec::new()
            };
            inputs.push(AnimInput { object, steps, send: update.by_call && animatable, immediate: image });
        }
        for id in fresh {
            self.invalidate_appid(id);
        }
        self.send_animation_frames_with(inputs, send_time, now, image_updates);
    }

    /// The VM-free half of `send_animations`, without image writes to interleave.
    #[cfg(test)]
    pub(crate) fn send_animation_frames(&mut self, inputs: Vec<super::animate::AnimInput>, send_time: f64) {
        self.send_animation_frames_with(inputs, send_time, send_time, &HashMap::new());
    }

    /// Intern the new steps' bodies and publish atom lists once per pass, or image
    /// steps once per call. A step already sent keeps its ids (by
    /// `uid`); a step retired by a new sequence keeps its ids until its animation
    /// would have finished, so an old look is not rebound while a client is still
    /// fading it. Image modifies queued for a call are sent just before that
    /// call's frame, not before the whole object's batch.
    pub(crate) fn send_animation_frames_with(
        &mut self,
        inputs: Vec<super::animate::AnimInput>,
        send_time: f64,
        now: f64,
        image_updates: &HashMap<u64, Vec<(u64, super::images::WireImage)>>,
    ) {
        use super::animate::CachedAnimStep;
        // A frame may be built before a client can name its target: TG calls
        // animate() in SetElement() before show_to() publishes the holder's
        // vis_contents children. Track delivery per client, so the later replay
        // still reaches that client without duplicating a frame for clients that
        // did receive the original.
        let mut delivered = HashSet::new();
        let mut updated_calls = HashSet::new();
        // Frames from different objects are built in object order, but DD sent
        // them in the order their animate() calls ran.
        let mut outgoing: Vec<(u64, u32, AnimFrame)> = Vec::new();
        if let Some(world) = self.world.as_mut() {
            self.animations.prune(world, now);
        }
        for input in inputs {
            let Some(world) = self.world.as_mut() else { return };
            let object = input.object;
            let mut old: HashMap<u64, CachedAnimStep> = self.animations.take(object).into_iter()
                .map(|s| (s.uid, s)).collect();
            let mut steps: Vec<CachedAnimStep> = Vec::with_capacity(input.steps.len());
            let mut added: Vec<CachedAnimStep> = Vec::new();
            let mut recycled = Vec::new();
            for s in input.steps {
                let mut step = s.step;
                let fresh = if let Some(kept) = old.remove(&s.uid) {
                    step.from = kept.step.from;
                    step.to = kept.step.to;
                    false
                } else {
                    let from = s.from.map(|body| world.intern_appearance(body));
                    let to = s.to.map(|body| world.intern_appearance(body));
                    match (from, to) {
                        (Some((from, _, from_new)), Some((to, _, to_new))) => {
                            if from_new {
                                recycled.push(from);
                            }
                            if to_new {
                                recycled.push(to);
                            }
                            step.from = from;
                            step.to = to;
                        }
                        (Some((id, ..)), None) | (None, Some((id, ..))) => {
                            world.release_appearance(id);
                            continue;
                        }
                        (None, None) => continue,
                    }
                    true
                };
                let cached = CachedAnimStep {
                    uid: s.uid,
                    call_id: s.call_id,
                    continued: s.continued,
                    step,
                    retain_until: s.retain_until,
                };
                steps.push(cached.clone());
                if fresh {
                    added.push(cached);
                }
            }
            self.animations.retire(old.into_values(), now);
            for id in recycled {
                self.invalidate_appid(id);
            }
            if input.send {
                let frames = if steps.is_empty() {
                    vec![AnimFrame { call_id: 0, continued: false, steps: Vec::new() }]
                } else if !input.immediate || added.is_empty() {
                    // Map/screen atoms are queued once and send the complete current
                    // chain. Images retain their per-call publication below.
                    vec![AnimFrame {
                        call_id: added.first().unwrap_or(&steps[0]).call_id,
                        continued: false,
                        steps: steps.iter().map(|s| s.step.clone()).collect(),
                    }]
                } else {
                    let mut frames: Vec<AnimFrame> = Vec::new();
                    for cached in added {
                        match frames.last_mut() {
                            Some(frame) if frame.call_id == cached.call_id => frame.steps.push(cached.step.clone()),
                            _ => frames.push(AnimFrame {
                                call_id: cached.call_id,
                                continued: cached.continued,
                                steps: vec![cached.step.clone()],
                            }),
                        }
                    }
                    frames
                };
                for frame in frames {
                    outgoing.push((frame.call_id, object, frame));
                }
            }
            self.animations.put(object, steps);
        }
        outgoing.sort_by_key(|&(order, _, _)| order);
        for (order, object, frame) in outgoing {
            // DD interleaves each call's look change with that call's frame:
            // the alpha 0 reset for a fade-out follows the stay step, not
            // every modify ahead of every frame. Sending whole batches by type
            // makes the client apply alpha 0 before the fade-in step it was
            // meant to start from.
            self.flush_image_frames_through(order);
            self.send_image_modifies_for_calls(
                std::slice::from_ref(&frame), image_updates, &mut updated_calls,
            );
            for idx in self.send_animation_to_clients(
                object, std::slice::from_ref(&frame), send_time, None,
            ) {
                delivered.insert((idx, object));
            }
        }
        // New holders need their image creates before the cached list replay;
        // sends the remaining image frames at the end of this VM pass.
        self.flush_image_frames();
        // Objects a client started holding since the last call get their current list.
        for idx in 0..self.clients.len() {
            let pending = std::mem::take(&mut self.clients[idx].anim_pending);
            for object in pending {
                if delivered.contains(&(idx, object)) {
                    continue;
                }
                let Some(steps) = self.animations.steps(object) else { continue };
                // DD's animation sender walks the whole cached chain into one
                // 0x00f0 (101dffe0). A client entering view must receive a
                // looping step and its continuation together: splitting them
                // into fresh frames would make the continuation a new sequence
                // and break TG's status-display marquee.
                let frame = AnimFrame {
                    call_id: steps[0].call_id,
                    continued: false,
                    steps: steps.iter().map(|cached| cached.step.clone()).collect(),
                };
                for delivered_idx in self.send_animation_to_clients(
                    object, &[frame], send_time, Some(idx),
                ) {
                    delivered.insert((delivered_idx, object));
                }
            }
        }
    }

    /// Send the image modify frames recorded for these animation calls, just
    /// before each call's `0x00f0`. Each call is sent once even when it produced
    /// frames for more than one object.
    fn send_image_modifies_for_calls(
        &mut self,
        frames: &[AnimFrame],
        updates: &HashMap<u64, Vec<(u64, super::images::WireImage)>>,
        sent: &mut HashSet<u64>,
    ) {
        use super::images::S2C_IMAGE_MODIFY;
        let Some(world) = self.world.as_ref() else { return };
        for call_id in frames.iter().map(|frame| frame.call_id) {
            if !sent.insert(call_id) {
                continue;
            }
            let Some(frames) = updates.get(&call_id) else { continue };
            for &(conn, ref image) in frames {
                let Some(client) = self.clients.iter_mut().find(|c| c.conn_id == conn) else { continue };
                client.ensure_appid(world, image.appid);
                client.send(S2C_IMAGE_MODIFY, &image.body());
            }
        }
    }

    /// Send one object's list to every connection that shows it (or only `only`):
    /// its screen atom, its own mob, a map record it holds, or an image in its
    /// `client.images`. Images are named by kind `0x0d`, the image id from that
    /// client's `0x0033`, and a zero version (byond-re `ServerSendAnimateMsg`).
    fn send_animation_to_clients(
        &mut self,
        object: u32,
        frames: &[AnimFrame],
        send_time: f64,
        only: Option<usize>,
    ) -> Vec<usize> {
        use super::animate::{animate_body, S2C_ANIMATE};
        let Some(world) = self.world.as_ref() else { return Vec::new() };
        let mut delivered = Vec::new();
        let image_targets: HashMap<u64, u32> = self.images.held.iter()
            .filter_map(|(&conn, held)| held.images.iter()
                .find(|image| image.object == object)
                .map(|image| (conn, image.image_id)))
            .collect();
        for (idx, c) in self.clients.iter_mut().enumerate() {
            if !c.sent_refresh || only.is_some_and(|o| o != idx) {
                continue;
            }
            let hud = c.hud.as_ref()
                .and_then(|hud| hud.placements.iter().find(|p| p.object_id == object))
                .map(|p| (p.kind, p.ref_id, p.ver));
            let target = hud.or_else(|| (c.self_mob == Some(object))
                .then_some((3u8, c.self_rec.reference, c.self_rec.key)))
                .or_else(|| {
                    let &(table, reference) = c.held_by_object.get(&object)?;
                    let key = c.held.get(&(table, reference))?.key;
                    Some((if table == Table::Mob { 3 } else { 2 }, reference, key))
                })
                .or_else(|| image_targets.get(&c.conn_id).map(|&id| (0x0d, id, 0)));
            let Some((kind, reference, ver)) = target else { continue };
            // Every appearance named by any frame must reach the client before the
            // first frame, just as DD sends them as it builds the message.
            for step in frames.iter().flat_map(|frame| frame.steps.iter()) {
                c.ensure_appid(world, step.from);
                c.ensure_appid(world, step.to);
            }
            for frame in frames {
                c.send(S2C_ANIMATE, &animate_body(
                    kind, reference, ver, frame.continued, &frame.steps, send_time,
                ));
            }
            delivered.push(idx);
        }
        delivered
    }

    /// s2c 0x006d to each target. A sound that follows an atom names it by
    /// this client's own ref; a client that holds no record of the atom gets
    /// the play without the 0x400 atom block (DD writes its own id for every
    /// link).
    pub fn send_sound(&mut self, targets: &[u32], sound: &SoundFields) {
        self.catch_up_resource_lists(targets);
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if !targets.is_empty() && !c.vm_client.is_some_and(|id| targets.contains(&id)) {
                continue;
            }
            let atom = sound.atom.and_then(|(object, kind)| {
                if c.self_mob == Some(object) {
                    return Some(SoundAtomRef { kind, ref_id: c.self_rec.reference, key: c.self_rec.key });
                }
                if let Some(p) = c.hud.as_ref().and_then(|h| h.placements.iter().find(|p| p.object_id == object)) {
                    return Some(SoundAtomRef { kind: p.kind, ref_id: p.ref_id, key: p.ver });
                }
                c.held_by_object.get(&object)
                    .and_then(|k| c.held.get(k).map(|h| SoundAtomRef { kind, ref_id: k.1, key: h.key }))
            });
            if sound.atom.is_some() && atom.is_none() && wire_log_enabled() {
                c.log("[rustyond] sound atom unknown to this client; 0x400 block omitted".to_string());
            }
            c.send(S2C_SOUND, &sound_play(sound, atom));
        }
    }

    /// A whole-file push (`ftp`, `run`, `<< file`): the 0x009f offer now, the
    /// data packets as the client pulls them, like DD's FileSender.
    pub fn send_file(&mut self, targets: &[u32], res_id: u32, file_type: u8, name: &str, params: &str, data: Vec<u8>) {
        let offer = file_offer(res_id, data.len(), file_type, name, params);
        let offer_framed = offer.len().saturating_add(if offer.len() + 1 > 65535 { 11 } else { 5 });
        let total = file_packet_count(data.len());
        let data: Arc<[u8]> = data.into();
        let max_active = self.config.limits.max_active_transfers;
        let now = Instant::now();
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if !targets.is_empty() && !c.vm_client.is_some_and(|id| targets.contains(&id)) {
                continue;
            }
            let held_bytes = if total > 1 { data.len() } else { 0 };
            if !c.output_room(offer_framed.saturating_add(held_bytes)) {
                continue;
            }
            if total <= 1 {
                c.send(S2C_RESOURCE, &offer);
                continue;
            }
            let transfer = Transfer::new_file(total, Arc::clone(&data), now);
            if c.transfers.len() < max_active || c.transfers.contains_key(&res_id) {
                c.send(S2C_RESOURCE, &offer);
                if !c.output_overflow {
                    c.insert_transfer(res_id, transfer);
                }
            } else {
                c.pushed_transfer_bytes = c
                    .pushed_transfer_bytes
                    .saturating_add(held_bytes)
                    .saturating_add(offer.len());
                c.waiting_offers.push_back((res_id, offer.clone(), transfer));
            }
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
        self.resource_ordinals.entry(file.id).or_insert(ordinal);
        ordinal
    }


    /// The absolute ordinal of a resource by content id, across the static and
    /// dynamic manifests. `None` when the bytes were never stamped.
    pub fn resource_ordinal(&self, id: u32) -> Option<u32> {
        self.resource_ordinals.get(&id).copied()
    }

    /// 0x00fe browse_rsc record: [ordinal u32][cache name cstring]. The client
    /// caches the file under `name` and pulls the bytes by ordinal. `targets`
    /// names the VM `/client` objects; empty means every active connection.
    ///
    /// A target first gets an incremental `0x000e` with every resource-list
    /// entry it has not seen, as stock DD appends a new resource right before
    /// naming it. Without it DreamSeeker has no such ordinal to declare back
    /// in `0x003c` and never pulls the file. Catching up per connection also
    /// covers resources first sent to another client or before this one
    /// connected (tgui's bundle for every client after the first).
    pub fn send_browse_rsc(&mut self, targets: &[u32], ordinal: u32, name: &str) {
        let body = browse_rsc(&[(ordinal, name)]);
        self.catch_up_resource_lists(targets);
        for c in &mut self.clients {
            if c.phase != Phase::Active {
                continue;
            }
            if targets.is_empty() || c.vm_client.is_some_and(|client| targets.contains(&client)) {
                c.send(S2C_BROWSE_RSC, &body);
            }
        }
    }

    /// Send each listed connection (`targets` names VM `/client`s; empty means
    /// all) the resource-list entries it has not seen, as incremental `0x000e`
    /// frames. A connection still in its login sequence gets them too once its
    /// burst's list went out, so its first map can name a resource made while
    /// `Login()` ran.
    fn catch_up_resource_lists(&mut self, targets: &[u32]) {
        let statics = &self.config.resources;
        let dynamics = &self.dynamic_resources;
        let total = statics.len() + dynamics.len();
        for c in &mut self.clients {
            let listed = c.phase == Phase::Active || (c.phase == Phase::AwaitingLogin && c.res_listed);
            if !listed || c.res_sent >= total {
                continue;
            }
            if targets.is_empty() || c.vm_client.is_some_and(|client| targets.contains(&client)) {
                let missing: Vec<(u32, u8)> = statics.iter().chain(dynamics)
                    .skip(c.res_sent)
                    .map(|r| (r.id, r.kind))
                    .collect();
                for chunk in missing.chunks(1000) {
                    c.send(S2C_RESLIST, &res_list(chunk));
                }
                c.res_sent = total;
            }
        }
    }

    /// Give every run-time icon the VM's appearances started using an ordinal
    /// in the resource list, and send the new entries to the clients before any
    /// appearance that names one goes out. The bytes are the icon's rendered
    /// DMI (kind 3); the engine sends a short DDMI operation string instead when
    /// it can (IconMath::SaveIcon), which rustyond does not build yet.
    pub fn declare_vm_resources(&mut self, vm: &Vm<'_>) {
        // A body built before one of these icons had an ordinal names no icon,
        // so its value was left in `layered_missed` for a later rebuild. Find
        // every published atom whose current body still names one of those
        // stale overlay ids while the old list is available: the ordinals set
        // below make the rebuild succeed, and the journal entries queued here
        // republish the affected records in this pass. TG's radial children are
        // exactly such atoms: they exist only as `client.images` children, so
        // no VM visual mutation names them on their own.
        let stale: HashSet<u32> = self.world.as_ref()
            .map(|world| world.layered_missed.values().copied().collect())
            .unwrap_or_default();
        let mut republish = Vec::new();
        if !stale.is_empty() {
            if let Some(world) = self.world.as_ref() {
                for (&object, &appid) in &world.visual_appids {
                    let Some(body) = world.appearance_body(appid) else { continue };
                    if referenced_appids(body).iter().any(|id| stale.contains(id)) {
                        republish.push(object);
                    }
                }
            }
        }
        let pending = vm.icon_store.take_client_pending();
        if pending.is_empty() {
            return;
        }
        for (id, data) in pending {
            // The bytes stay shared with the icon store's cache entry.
            let mut file = ResourceFile::new("", data);
            file.kind = 3;
            let ordinal = self.resource_ordinal(file.id)
                .unwrap_or_else(|| self.add_dynamic_resource(&file));
            vm.icon_store.set_client_ordinal(id, ordinal);
        }
        for object in republish {
            vm.world.note_mutation(MapMutation::Visual(object));
        }
        self.catch_up_resource_lists(&[]);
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

    /// s2c 0x00fc `client.MeasureText()` query. Only the connection that owns
    /// the parked `/client` sees the question. Its answer resumes the VM task
    /// through the ordinary prompt queue. A client that is gone before the
    /// query goes out gets DD's old-client result, the empty string, so the
    /// parked proc cannot wait forever.
    pub fn send_measure_text_query(&mut self, client: u32, text: &str, style: &str, width: u16, req: u32) {
        self.prompts.insert(req, PromptRegistration {
            client,
            choices: Vec::new(),
        });
        let body = measure_text_query(text, style, width, req);
        let mut delivered = false;
        for c in &mut self.clients {
            if c.phase == Phase::Active && c.vm_client == Some(client) {
                c.send(S2C_MEASURE_TEXT, &body);
                delivered = true;
            }
        }
        if !delivered {
            self.prompts.remove(&req);
            self.prompt_replies.push(PromptReply {
                id: req,
                answer: PromptAnswer::Text(String::new()),
            });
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

    /// One pass: accept new clients, read and handle frames, send keepalives, flush.
    pub fn poll(&mut self, timeout: Duration) -> io::Result<()> {
        let mut had_work = false;
        let limits = &self.config.limits;
        for _ in 0..limits.accepts_per_poll {
            match self.listener.accept() {
                Ok(Some((s, addr))) => {
                    let ip = super::limits::normalize_ip(addr.ip());
                    let mut pre = 0;
                    let mut same_ip = 0;
                    for client in &self.clients {
                        if client.phase != Phase::Active {
                            pre += 1;
                            same_ip += usize::from(super::limits::normalize_ip(client.addr.ip()) == ip);
                        }
                    }
                    let now = Instant::now();
                    if let Err(reason) = self.admission.check(ip, self.clients.len(), pre, same_ip, now) {
                        if let Some(suppressed) = self.admission.log_due(now) {
                            eprintln!("[net] admission rejected: {reason} ({suppressed} similar messages suppressed)");
                        }
                        continue;
                    }
                    if let Err(error) = s.set_nonblocking(true) {
                        if let Some(suppressed) = self.admission.log_due(now) {
                            eprintln!("[net] accepted socket setup failed: {error} ({suppressed} similar messages suppressed)");
                        }
                        continue;
                    }
                    let _ = s.set_nodelay(true);
                    let conn_id = self.next_conn_id;
                    self.next_conn_id = self.next_conn_id.wrapping_add(1);
                    let mut c = Client::new(s, addr, conn_id);
                    c.max_out_bytes = self.config.limits.max_out_bytes;
                    eprintln!("[net] connect {} id={conn_id}", c.addr);
                    self.push_client(c);
                    self.note_connect(conn_id);
                    had_work = true;
                }
                Ok(None) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    if let Some(suppressed) = self.admission.log_due(Instant::now()) {
                        eprintln!("[net] accept failed; retrying next poll: {error} ({suppressed} similar messages suppressed)");
                    }
                    break;
                }
            }
        }

        let mut closed = Vec::new();
        let buffered = self.clients.iter().fold(0usize, |n, c| n.saturating_add(c.reader.inner.buffered()));
        let mut global_room = self.config.limits.total_buffer_bytes.saturating_sub(buffered);
        if global_room == 0 {
            let incomplete = |client: &Client| {
                let bytes = &client.reader.inner.buf[client.reader.inner.pos..];
                let prefix = if client.reader.mode == C2sMode::Sequenced { 2 } else { 0 };
                match bytes.get(prefix..).map(super::frame::peek_frame_header) {
                    None | Some(Ok(None)) => true,
                    Some(Ok(Some((_, header, payload)))) => bytes.len() < prefix + header + payload,
                    Some(Err(_)) => false,
                }
            };
            // Complete or invalid frames can release capacity through ordinary
            // dispatch/teardown. Only evict when no buffered holder can progress.
            if self.clients.iter().filter(|c| c.reader.inner.buffered() != 0).all(incomplete) {
                let victim = self.clients.iter().enumerate()
                    .filter(|(_, c)| c.reader.inner.buffered() != 0)
                    .max_by_key(|(_, c)| (c.phase != Phase::Active, c.reader.inner.buffered(), std::cmp::Reverse(c.conn_id)))
                    .map(|(i, _)| i);
                if let Some(i) = victim {
                    let client = &mut self.clients[i];
                    global_room = client.reader.inner.buffered();
                    client.reader = C2sFrameReader::new();
                    let _ = client.stream.shutdown(std::net::Shutdown::Both);
                    closed.push(i);
                    if let Some(suppressed) = self.admission.log_due(Instant::now()) {
                        eprintln!("[net] ending connection {} to recover receive capacity from incomplete frames ({suppressed} similar messages suppressed)", client.conn_id);
                    }
                }
            }
        }
        for i in 0..self.clients.len() {
            if closed.contains(&i) { continue; }
            self.clients[i].intake.begin_poll();
            if self.clients[i].intake.blocked() {
                if let Err(error) = self.service_pending(i) {
                    self.clients[i].log(format!("!! handle error: {error}"));
                    closed.push(i);
                    continue;
                }
                if !self.clients[i].intake.blocked() {
                    had_work = true;
                }
            }
            let limits = &self.config.limits;
            let client = &mut self.clients[i];
            let mut budget = limits.read_bytes_per_poll;
            let mut buf = [0u8; 65536];
            while !client.read_eof && !client.intake.blocked() && budget > 0 {
                let buffer_limit = if client.phase == Phase::Active || client.phase == Phase::ServerTopic {
                    limits.buffer_bytes
                } else {
                    limits.buffer_bytes.min(limits.preadmit_frame_bytes.saturating_add(12))
                };
                let room = buffer_limit.saturating_sub(client.reader.inner.buffered());
                let take = buf.len().min(budget).min(room).min(global_room);
                if take == 0 { break; }
                match client.stream.read(&mut buf[..take]) {
                    Ok(0) => { client.read_eof = true; break; }
                    Ok(n) => {
                        let received_at = Instant::now();
                        client.last_input_at = received_at;
                        if wire_log_enabled() && client.phase == Phase::Active {
                            eprintln!("[net] <- {} {}", client.addr, hex_dump(&buf[..n]));
                        }
                        client.reader.feed_at(&buf[..n], received_at);
                        budget -= n;
                        global_room -= n;
                        had_work = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        client.log(format!("!! read error: {e}"));
                        closed.push(i);
                        break;
                    }
                }
            }

            // Dispatch before parsing the next frame: the handshake can change
            // both the stream prefix and the applicable pre-admission bound.
            for _ in 0..self.config.limits.frames_per_poll {
                if self.clients[i].intake.blocked() {
                    break;
                }
                let client = &mut self.clients[i];
                let max_payload = if client.phase == Phase::Active || client.phase == Phase::ServerTopic {
                    Some(self.config.limits.buffer_bytes.min(self.config.limits.total_buffer_bytes).saturating_sub(12))
                } else { Some(self.config.limits.preadmit_frame_bytes.min(self.config.limits.buffer_bytes.min(self.config.limits.total_buffer_bytes).saturating_sub(12))) };
                client.reader.set_max_payload(max_payload);
                let before = client.reader.inner.buffered();
                let item = client.reader.next_with_time();
                global_room = global_room.saturating_add(before - client.reader.inner.buffered());
                match item {
                    Ok(Some((seq, frame, arrived_at))) => {
                        had_work = true;
                        self.clients[i].last_input_at = arrived_at;
                        if self.clients[i].output_overflow { closed.push(i); break; }
                        if let Err(error) = self.handle_frame(i, seq, frame) {
                            self.clients[i].log(format!("!! handle error: {error}"));
                            if matches!(self.clients[i].phase, Phase::AwaitingOracleHandshake | Phase::AwaitingCertification | Phase::ConfirmingCertification) {
                                eprintln!("[net] DD auth client exchange failed for connection {} ({error})", self.clients[i].conn_id);
                            }
                            closed.push(i);
                            break;
                        }
                    }
                    Ok(None) => {
                        if self.clients[i].read_eof && !self.clients[i].intake.blocked() {
                            closed.push(i);
                        }
                        break;
                    }
                    Err(error) => {
                        self.clients[i].log(format!("!! framing error: {error}"));
                        closed.push(i);
                        break;
                    }
                }
            }
            if self.clients[i].read_eof
                && self.clients[i].reader.inner.buffered() == 0
                && !self.clients[i].intake.blocked()
            {
                closed.push(i);
            }
        }

        for i in 0..self.clients.len() {
            if self.clients[i].cert_proof.as_ref().is_some_and(|(_, sent, _)| sent.elapsed() >= Duration::from_secs(8)) {
                eprintln!("[net] DD auth client confirmation timed out for connection {}", self.clients[i].conn_id);
                closed.push(i);
            }
            if !closed.contains(&i) && self.clients[i].oracle.is_some() {
                match self.poll_oracle(i) {
                    Ok(progress) => had_work |= progress,
                    Err(error) => {
                        eprintln!("[net] DD auth failed for connection {} ({error})", self.clients[i].conn_id);
                        closed.push(i);
                    }
                }
            }
        }

        // 2b. Stock DS holds a skin-dependent winget for three seconds and then
        //     answers it with an empty string. Do the same for queries it never
        //     answers so a DM proc parked on winget/winexists cannot stall the
        //     login UI indefinitely.
        let now = Instant::now();
        self.expire_world_imports(now);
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

        // 2c. A client that asked for the world while its mob had no turf gets
        //     the burst after `BURST_WAIT` anyway (fallback view), so login
        //     never hangs on a mob in nullspace or one the VM never places.
        let overdue: Vec<usize> = self.clients.iter().enumerate()
            .filter(|(_, c)| c.pending_world && !c.sent_refresh
                && c.world_requested.is_some_and(|t| t.elapsed() >= BURST_WAIT))
            .map(|(i, _)| i)
            .collect();
        for i in overdue {
            eprintln!("[net] {} mob not placed after {BURST_WAIT:?}; sending the world anyway", self.clients[i].addr);
            self.clients[i].player_ready = true;
            if let Some(world) = self.world.as_ref() {
                let (x, y, z) = (world.player.x, world.player.y, world.player.z);
                let c = &mut self.clients[i];
                c.player_x = x;
                c.player_y = y;
                c.player_z = z;
            }
            self.send_world_burst(i);
        }

        // 2d. Sweep idle resource transfers and promote deferred file offers so
        //     any new offer flushes immediately below.
        let max_active_transfers = self.config.limits.max_active_transfers;
        let transfer_timeout = self.config.limits.transfer_timeout;
        let mut expired_transfers = 0usize;
        for (i, client) in self.clients.iter_mut().enumerate() {
            if closed.contains(&i) {
                continue;
            }
            let expired = client.expire_transfers(now, transfer_timeout);
            if expired > 0 {
                expired_transfers += expired;
                client.resume_offers(max_active_transfers);
            }
        }
        if expired_transfers > 0 {
            if let Some(suppressed) = self.admission.log_due(now) {
                eprintln!(
                    "[net] expired {expired_transfers} idle transfer(s) after {transfer_timeout:?} ({suppressed} similar messages suppressed)"
                );
            }
        }

        self.anchor_pending_latency();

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
            if let Err(e) = client.flush_and_pump_transfers(max_active_transfers, &mut had_work) {
                client.log(format!("!! write error: {e}"));
                if !closed.contains(&i) {
                    closed.push(i);
                }
            }
        }

        let changed = !closed.is_empty();
        for i in removal_order(closed) {
            let c = self.clients.remove(i);
            if let Some(world) = self.world.as_mut() {
                // A live identity owns one user count on its interned id. Other
                // clients may still use the same look, so release rather than
                // removing the body directly.
                if let Some(appid) = c.identity_appid {
                    world.release_appearance(appid);
                }
            }
            if let Some(object) = c.vm_client {
                self.closed_clients.push(object);
            }
            self.closed_connections.push(c.conn_id);
            self.lifecycle.last_input.remove(&c.conn_id);
            self.lifecycle.held.remove(&c.conn_id);
            self.pending_latency.remove(&c.conn_id);
            self.fail_world_import(c.conn_id);
            eprintln!("[net] disconnect {} ({:?})", c.addr, c.connected.elapsed());
        }
        if changed {
            self.reindex_connections();
        }

        self.complete_pending_latency();
        crate::latency::maybe_report();

        if !had_work {
            std::thread::sleep(timeout.min(Duration::from_millis(20)));
        }
        Ok(())
    }

    fn handle_frame(&mut self, idx: usize, seq: u16, f: Frame) -> Result<(), String> {
        let typ = f.typ;

        // The first handshake is unsequenced and unencrypted. C2sFrameReader
        // strips the 2-byte sequence from every later frame.
        if self.clients[idx].phase == Phase::Handshake {
            if typ == C2S_CONNECTION_TEST {
                return Err(self.answer_connection_test(idx));
            }
            if typ == lifecycle::WORLD_TOPIC {
                return self.on_world_topic(idx, &f.payload);
            }
            if typ == SERVER_HELLO {
                let (reply, key) = answer_hello(&f.payload).ok_or("malformed server hello")?;
                let client = &mut self.clients[idx];
                client.send_raw_frame(SERVER_HELLO, reply);
                client.key = Some(key.ok_or("incompatible server version")?);
                client.phase = Phase::ServerTopic;
                return Ok(());
            }
            if typ != C2S_HANDSHAKE {
                return Err(format!("expected handshake, got 0x{typ:04x}"));
            }
            self.on_handshake(idx, seq, &f.payload)?;
            return Ok(());
        }

        // All other bodies are encrypted with the current transport key.
        let key = self.clients[idx].key.ok_or("no session key")?;
        let plain = decrypt_body(&f.payload, key).map_err(|_| "bad body checksum".to_string())?;
        if self.clients[idx].phase == Phase::ServerTopic {
            return match typ {
                WORLD_TOPIC => self.on_world_topic(idx, &plain),
                SERVER_FILE => self.receive_world_import(idx, &plain),
                _ => Err(format!("unexpected server message 0x{typ:04x}")),
            };
        }
        if typ == C2S_CONNECTION_TEST {
            return Err(self.answer_connection_test(idx));
        }
        if typ == C2S_HANDSHAKE {
            if self.clients[idx].phase != Phase::Recycled {
                return Err(self.clients[idx].send_quit(QuitReason::Unexpected, 0));
            }
            let hello = super::handshake::fresh_reboot_hello(&plain, dd_auth::next_sequence(seq))
                .ok_or("malformed recycled handshake")?;
            return self.on_handshake(idx, 0, &hello);
        }
        if self.clients[idx].phase == Phase::AwaitingLogin {
            if typ != C2S_LOGIN {
                return Err(format!("expected 0x1a login, got 0x{typ:04x}"));
            }
            return self.on_login(idx, seq, f, &plain);
        }
        if self.clients[idx].phase == Phase::AwaitingCertification {
            let oracle = self.clients[idx].oracle.as_mut().ok_or("missing DD auth connection")?;
            if typ == C2S_KEEPALIVE {
                return Ok(());
            }
            if !matches!(oracle.stage, Stage::Answer) || typ != C2S_CERT_ANSWER
                || plain.len() != 5 || plain[0] != 0
            {
                return Err("expected fresh hub certificate answer".into());
            }
            oracle.send(Some(seq), f)?;
            oracle.stage = Stage::Ack { next_seq: dd_auth::next_sequence(seq) };
            return Ok(());
        }
        if self.clients[idx].phase == Phase::ConfirmingCertification {
            let c = &mut self.clients[idx];
            if typ == C2S_KEEPALIVE {
                return Ok(());
            }
            let (nonce, _, identity) = c.cert_proof.take().ok_or("missing DD auth client confirmation")?;
            if typ != C2S_MEASURE_TEXT || plain.len() != 8 || le32(&plain[4..]) != Some(nonce) {
                return Err("invalid DD auth client confirmation".into());
            }
            self.finish_login(idx, identity.key, identity.computer_id, Some(identity.member_days));
            return Ok(());
        }

        self.receive_command(idx, typ, plain)
    }

    /// c2s `0x00bf`, a hub/host connection test, valid on a link in any
    /// state: DD answers `0x00bf [1]` and ends the link.
    fn answer_connection_test(&mut self, idx: usize) -> String {
        let c = &mut self.clients[idx];
        if c.key.is_some() {
            c.send(S2C_CONNECTION_TEST, &[1]);
        } else {
            c.send_raw_frame(S2C_CONNECTION_TEST, vec![1]);
        }
        "connection test answered".to_owned()
    }

    fn on_handshake(&mut self, idx: usize, seq: u16, body: &[u8]) -> Result<(), String> {
        let hs = Handshake::decode(body).ok_or("malformed handshake body")?;
        // DD's version gate: a client below protocol 490 is told the version
        // it needs; one whose second word is 0x205 or more is told it is too
        // new. Both end the link.
        if hs.proto < MIN_CLIENT_VERSION {
            return Err(self.clients[idx].send_quit(QuitReason::VersionTooOld, MIN_CLIENT_VERSION));
        }
        if hs.field2 >= 0x205 {
            return Err(self.clients[idx].send_quit(QuitReason::VersionTooNew, hs.field2));
        }
        let base = session_key(&hs);
        let seq = if seq != 0 { seq } else { hs.first_seq().max(1) };
        if let Some(addr) = self.config.dd_auth {
            let mut oracle = Oracle::connect(addr, base).map_err(|_| "DD auth backend unavailable")?;
            oracle.send(None, Frame::new(C2S_HANDSHAKE, body.to_owned()))?;
            let c = &mut self.clients[idx];
            c.phase = Phase::AwaitingOracleHandshake;
            c.reader.set_mode(C2sMode::Sequenced);
            c.build = hs.build();
            c.seq = seq;
            c.oracle = Some(oracle);
            return Ok(());
        }
        self.establish_key(idx, &hs, seq);
        self.clients[idx].log(format!(
            "handshake proto={} build={} seq={}", hs.proto, hs.build(), seq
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
        // Stock-style reply: field2=490 and three flag bytes. The third is 1, or
        // 3 when the world uses wide (4-byte) proc ids (DD's handshake writer;
        // stock 516.1667 sends [1, 1, 3] for TG and [1, 1, 1] for tests/live):
        // the client then reads verb ids in 0x0011, 0x0026 and writes them in
        // c2s 0x0002 at that width.
        let ids_flag = if super::appearance::wide_verb_ids() { 3 } else { 1 };
        let reply = make_reply_plain(self.config.version, 490, [1, 1, ids_flag], &nonce);
        let c = &mut self.clients[idx];
        c.send_raw_frame(S2C_HANDSHAKE, encrypt_body(&reply, base));
        c.reader.set_mode(C2sMode::Sequenced);
        c.key = Some(key);
        c.seq = seq;
        c.phase = Phase::AwaitingLogin;
    }

    fn on_login(&mut self, idx: usize, seq: u16, frame: Frame, body: &[u8]) -> Result<(), String> {
        let login = parse_login(body, &self.config.login_domain_key);
        let c = &mut self.clients[idx];
        c.login_topic = login.topic;
        if let Some(oracle) = c.oracle.as_mut()
            && login.account_key.is_some()
        {
            oracle.send(Some(seq), frame)?;
            oracle.stage = Stage::Challenge;
            c.phase = Phase::AwaitingCertification;
            return Ok(());
        }
        if !login.guest_check && login.account_key.is_none() {
            c.log("guest login credential has no valid guest check");
        }
        c.oracle = None;
        let computer_id = login.computer_id.to_string();
        let key = format!("Guest-{computer_id}");
        self.finish_login(idx, key, computer_id, None);
        Ok(())
    }

    fn poll_oracle(&mut self, idx: usize) -> Result<bool, String> {
        let mut oracle = self.clients[idx].oracle.take().ok_or("missing DD auth connection")?;
        let mut processed = false;
        while let Some(frame) = oracle.poll()? {
            processed = true;
            let c = &mut self.clients[idx];
            match oracle.stage {
                Stage::Handshake { base } if frame.typ == S2C_HANDSHAKE => {
                    let mut reply = decrypt_body(&frame.payload, base).map_err(|_| "invalid DD auth handshake")?;
                    let nonce = reply.get(11..).filter(|nonce| !nonce.is_empty() && nonce.len() % 4 == 0)
                        .ok_or("invalid DD auth handshake nonce")?;
                    c.key = Some(login_key(base, nonce));
                    reply[10] = if wide_verb_ids() { 3 } else { 1 };
                    c.send_raw_frame(S2C_HANDSHAKE, encrypt_body(&reply, base));
                    c.phase = Phase::AwaitingLogin;
                    oracle.stage = Stage::Login;
                }
                Stage::Challenge if frame.typ == dd_auth::CERT_CHALLENGE => {
                    let key = c.key.ok_or("missing DD auth transport key")?;
                    let body = decrypt_body(&frame.payload, key).map_err(|_| "invalid DD auth challenge")?;
                    if body != [0] {
                        return Err("DD auth requires live hub verification".into());
                    }
                    c.queue_oracle_frame(&frame)?;
                    oracle.stage = Stage::Answer;
                }
                Stage::Ack { next_seq } if frame.typ == dd_auth::CERT_ACK => {
                    let key = c.key.ok_or("missing DD auth transport key")?;
                    if !frame.payload.is_empty() && decrypt_body(&frame.payload, key) != Ok(Vec::new()) {
                        return Err("invalid DD auth acknowledgement".into());
                    }
                    c.log("DD auth fresh hub acknowledgement received");
                    // Hold the original acknowledgement until the replacement
                    // server has the key required for all following frames.
                    oracle.stage = Stage::Config { ack: frame, next_seq };
                }
                Stage::Config { ref ack, next_seq } if frame.typ == S2C_CONFIG => {
                    let key = dd_auth::config_key(&frame).ok_or("DD auth world config is incompatible")?;
                    let ack = ack.clone();
                    oracle.send(Some(next_seq), Frame::new(C2S_PRODUCED, encrypt_body(&[], key)))?;
                    oracle.stage = Stage::Marker { ack, key };
                }
                Stage::Marker { ref ack, key } => {
                    if let Some(identity) = dd_auth::identity(&frame, key) {
                        let (nonce, query) = dd_auth::proof_query()?;
                        c.queue_oracle_frame(ack)?;
                        c.key = Some(key);
                        c.send(S2C_MEASURE_TEXT, &query);
                        c.cert_proof = Some((nonce, Instant::now(), identity));
                        c.phase = Phase::ConfirmingCertification;
                        return Ok(true);
                    }
                }
                _ => return Err(format!("unexpected DD auth frame 0x{:04x}", frame.typ)),
            }
        }
        self.clients[idx].oracle = Some(oracle);
        Ok(processed)
    }

    fn finish_login(&mut self, idx: usize, key: String, computer_id: String, member_days: Option<i32>) {
        {
            let c = &mut self.clients[idx];
            c.phase = Phase::Active;
            c.computer_id = computer_id;
            c.display_key = key;
            c.member_days = member_days;
            c.log(if member_days.is_some() { "login certified by DreamDaemon" } else { "unverified guest login" });
        }
        let c = &self.clients[idx];
        self.logins.push(ClientLogin {
            connection: c.conn_id,
            key: c.display_key.clone(),
            member_days,
            addr: c.addr,
            build: c.build,
            computer_id: c.computer_id.clone(),
            topic: c.login_topic.clone(),
        });
        if !self.hold_login(idx) {
            self.send_init_burst(idx);
        }
    }

    /// First half of the stock login sequence: config, skin-by-resource,
    /// resource list, then the empty 0x00cd "continue" frame. Stock DreamDaemon
    /// sends these before it expects the client's 0x003c resource declaration.
    fn send_init_burst(&mut self, idx: usize) {
        {
            let c = &mut self.clients[idx];
            // The skin resource id is handshake metadata: the desktop client
            // needs it before it will declare resources and send 0x00b7.
            // DD's local/listed byte: a loopback peer is the host's own
            // machine. (Config-listed addresses are not modelled.)
            let mut config_body = self.config.config_body.clone();
            set_link_local(&mut config_body, c.addr.ip().is_loopback());
            c.perspective_sent = config_body.get(12..16)
                .and_then(le32)
                .is_some_and(|flags| flags & 0x0800_0000 != 0);
            c.send(S2C_CONFIG, &config_body);
            let hub_flags = skin_hub_flags(&self.config.hub);
            c.send(S2C_SKIN_RES, &skin_resource(self.config.skin_id, &self.config.hub, hub_flags));
        }
        let res_entries: Vec<(u32, u8)> = self.config.resources.iter().chain(&self.dynamic_resources)
            .map(|r| (r.id, r.kind)).collect();
        let verb_frames = self.config.verb_frames.clone();
        // A reboot re-handshake starts the client's list over, so reset even
        // when there is no static list.
        self.clients[idx].res_sent = res_entries.len();
        self.clients[idx].res_listed = true;
        if !res_entries.is_empty() {
            let c = &mut self.clients[idx];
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

    /// Keep the link's `0x003b` FormatFlags in step with `client.perspective`.
    ///
    /// BYOND writes the `EYE_PERSPECTIVE` bit on the link and resends the
    /// client flags as soon as it changes (101cb540/101e1840), so a live VM
    /// write must reach DreamSeeker without waiting for the next map refresh.
    fn sync_perspective(&mut self, idx: usize, eye_perspective: bool) {
        if self.clients[idx].perspective_sent == eye_perspective {
            return;
        }
        let addr = self.clients[idx].addr;
        let mut body = self.config.config_body.clone();
        set_link_local(&mut body, addr.ip().is_loopback());
        set_eye_perspective(&mut body, eye_perspective);
        self.clients[idx].send(S2C_CONFIG, &body);
        self.clients[idx].perspective_sent = eye_perspective;
        if wire_log_enabled() {
            self.clients[idx].log(format!(
                "perspective {} -> 0x003b",
                if eye_perspective { "eye" } else { "mob" }
            ));
        }
    }

    /// Send the world's initial timing frame when a login is admitted.
    ///
    /// DD puts `[tick][tick]` at the head of the login data. Waiting for the
    /// mob-bound world burst to release it let a `client.fps` write from a
    /// sleeping TG `/client/New` overtake it, which left the client applying a
    /// 10 ms repaint interval before it knew the world's 50 ms tick.
    pub fn send_initial_timing(&mut self, connection: u64) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        if self.clients[idx].timing_sent {
            return true;
        }
        let Some(tick_ms) = self.world.as_ref().map(|world| world.tick_ms) else {
            return false;
        };
        let c = &mut self.clients[idx];
        c.send(0x0037, &init_timing(tick_ms));
        c.timing_sent = true;
        true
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
            let c = &mut self.clients[idx];
            c.pending_world = true;
            c.world_requested.get_or_insert_with(Instant::now);
            return;
        }
        if self.world.is_none() {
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
        }

        let (x, y, z, dir) = {
            let c = &self.clients[idx];
            (c.player_x, c.player_y, c.player_z, c.player_dir)
        };
        let viewport = self.viewport_for(idx, self.world.as_ref(), (0, 0));
        let config = Arc::clone(&self.config);
        let Some(snapshot) = self.world.as_ref() else { return };
        let c = &mut self.clients[idx];
        let player_appid = snapshot.player.appid;
        let client_appid = snapshot.client_appid;
        let (turf_ids, area_ids, obj_ids) = snapshot.view_appid_groups(x, y, z, viewport);
        let special = |id: &u32| *id != player_appid && *id != client_appid;
        // Stock publishes the screen atoms with the rest of the boot burst:
        // their appearances and 0x0076 records come before the map grids, and
        // their sentinel-position inview records share the first 0x0008 frame.
        let hud_objects: Vec<WireObject> = c.hud.as_ref()
            .map(|hud| hud.placements.iter().map(|p| WireObject {
                pixel: c.hud_pixels.get(&p.object_id).copied().unwrap_or([0; 4]),
                object_id: p.object_id,
                reference: p.ref_id,
                key: p.key,
                appid: p.appid,
                x: u16::MAX,
                y: u16::MAX,
                z: u16::MAX,
                dir: 2,
                kind: if p.kind == 3 { 0x08 } else { 0x09 },
            }).collect())
            .unwrap_or_default();
        let me = c.self_mob;
        let map_items: Vec<&WireObject> = snapshot.visible_objects_with(x, y, z, viewport)
            .into_iter()
            .filter(|o| Some(o.object_id) != me)
            .collect();
        let mut inview_items = map_items.clone();
        inview_items.extend(hud_objects.iter());
        let display_key = c.display_key.clone();
        // A live identity has its own interned appid and body. The boot player's
        // id is only a placeholder for connections whose VM mob is not bound.
        let identity_appid = c.identity_appid.unwrap_or(player_appid);
        let identity_body = c.identity_body.clone();

        c.sent_refresh = true;
        c.pending_world = false;
        c.world_requested = None;
        c.vm_bound = true;
        c.player_x = x;
        c.player_y = y;
        c.player_z = z;
        c.player_dir = dir;
        let me = c.self_rec;
        // Timing went out at login admission; tile size must still precede the
        // viewport grids or DreamSeeker never starts its repaint timer.
        c.send(0x00c8, &tile_size(snapshot.tile_w, snapshot.tile_h, snapshot.map_format));
        c.send(0x003e, &snapshot.bounds_body_with(false, viewport));
        if config.client_script.is_empty() {
            c.send(0x008d, world::INIT_EMPTY_8D);
        } else {
            c.send(0x008d, &config.client_script);
        }
        // Stock always declares the skin before world info. An empty body tells
        // DreamSeeker to load its default interface; without it the client
        // creates its windows hidden and never shows the map.
        if !config.skin.is_empty() {
            c.send(S2C_SKIN_TEXT, &skin_text(&config.skin, &config.hub, Some(skin_hub_flags(&config.hub))));
        } else {
            c.send(S2C_SKIN_TEXT, world::INIT_SKIN_TEXT);
        }
        // No-skin fixtures never name controls, but still release any queued UI
        // so the connection cannot hang with a full pending buffer.
        c.skin_installed();
        c.send(0x0072, &world_info(&snapshot.world_name));
        c.send(S2C_SELFREF, &WireWorld::self_ref_body(me.reference));
        let named_boot_body = if identity_body.is_none() {
            snapshot.appearance_body(player_appid)
                .map(|body| WireWorld::appearance_with_name(body, &display_key))
        } else {
            None
        };
        let player_body = identity_body.as_deref().or(named_boot_body.as_deref());
        if let Some(body) = player_body {
            c.send_appearance(snapshot, body);
            c.sent_appids.insert(identity_appid);
        }
        c.send(S2C_REFBIND, &WireWorld::refbind_body(me.reference, identity_appid));
        if let Some(body) = snapshot.appearance_body(client_appid) {
            c.send(S2C_APPEARANCE, body);
            c.sent_appids.insert(client_appid);
        }
        c.send(S2C_CLIENTBIND, &snapshot.clientbind_body());
        if let Some(hud) = c.hud.clone() {
            for (id, body) in &hud.appearances {
                c.send_appearance(snapshot, body);
                c.sent_appids.insert(*id);
            }
            let body = hud.placement_body(2);
            if !body.is_empty() {
                c.send(S2C_HUD, &body);
                c.hud_sent = true;
            }
        }
        c.send(0x003e, &snapshot.bounds_body_with(true, viewport));
        // Stock publishes appearances at the point the matching grid is built:
        // turfs before 0x0061, areas before 0x0020, and loose movables after it.
        for id in turf_ids.iter().filter(|id| special(id) && !area_ids.contains(id)) {
            c.ensure_appid(snapshot, *id);
        }
        c.send(S2C_MAPGRID, &snapshot.map_grid_body_with(x, y, z, viewport));
        for id in area_ids.iter().filter(|id| special(id)) {
            c.ensure_appid(snapshot, *id);
        }
        c.areas_bound.clear();
        let mut bound = std::mem::take(&mut c.areas_bound);
        c.send(S2C_TURFGRID, &snapshot.turf_grid_body_bound(x, y, z, viewport, &mut bound));
        c.areas_bound = bound;
        let (ox, oy, w, h) = snapshot.cache_rect(x, y, viewport);
        c.cache = Some((ox, oy, z, w, h));
        c.cache_centre = Some((x, y, z));
        for id in obj_ids.iter().filter(|id| special(id)) {
            c.ensure_appid(snapshot, *id);
        }
        let frames = snapshot.initial_inview_frames(x, y, &inview_items, viewport);
        let (mob_frames, obj_frames): (Vec<_>, Vec<_>) =
            frames.into_iter().partition(|(typ, _)| *typ == S2C_WORLDSTATE);
        c.send_frames(obj_frames);
        let (mob, eye_atom) = c.view.as_ref().map_or((0, 0), |view| (view.mob, view.eye));
        let mut eye = c.view.as_ref().map(|view| view.eye_state)
            .unwrap_or_else(|| snapshot.eye_state());
        eye.eye_ref = wire_eye_ref(snapshot, eye_atom, mob);
        // A world burst is a fresh link's first frame: every vision field
        // goes out, with the pixel offset and the eye bounds.
        c.vision_sent = VisionSent::fresh();
        let delta = VisionDelta { bounds: true, ..c.take_vision(&eye, None) };
        let (record, mode) = c.take_self_record(Some(snapshot), mob, eye_atom);
        c.send(
            S2C_WORLDSTATE,
            &snapshot.worldstate_for_live_eye_mode(
                x, y, z, dir, true, viewport, &eye, record, &delta, identity_appid,
                mode, mob, eye_atom,
            ),
        );
        // The boot `0x0008` header and this frame both carry the origin.
        c.view_origin_sent = (0, 0);
        c.note_view_origin(snapshot, x, y, viewport);
        // Other mobs live in the mob table, which only `0x0007` addresses; send
        // them once the client's own eye frame has gone out.
        c.send_frames(mob_frames);
        c.send(S2C_STAT_PANEL, &WireWorld::stat_panel_body(me, identity_appid, snapshot.turf_stat_ref(x, y, z)));
        // One line per connection: the point from which the client has the map,
        // which tests wait for before sending input (tests/live).
        eprintln!("[net] world burst sent to {}", c.addr);
        c.last_keepalive = Instant::now();
        c.reset_records();
        for o in &map_items {
            c.hold(super::ids::Table::for_kind(o.kind), o);
        }
        let sent = c.view.get_or_insert_with(|| ClientView::from_viewport(0, x, y, z, dir, viewport));
        if sent.mob == 0 {
            sent.focus_mob(c.self_mob.unwrap_or(snapshot.player.object_id));
        }
        sent.set_viewport(viewport);
        c.view_sent = Some(sent.clone());
        if wire_log_enabled() {
            c.log(format!(
                "world burst: {}x{} spawn=({x},{y}) self ref={} {} objects, {} verbs",
                snapshot.width,
                snapshot.height,
                me.reference,
                map_items.len(),
                config.verb_frames.len()
            ));
        }
    }

    /// Queue one arrow-key step for the VM. The server no longer invents a
    /// position: `Vm::walk_client_mob` runs the real `Move()` chain and
    /// `apply_moved_mob` serializes whatever the DM world actually did.
    fn move_player(&mut self, idx: usize, dir: u8) {
        let connection = self.clients[idx].conn_id;
        self.moves.push(MoveIntent {
            connection,
            dir,
            received_at: Some(self.clients[idx].last_input_at),
            trace: crate::input_trace::received(connection, "move", u16::from(dir), self.clients[idx].last_input_at),
        });
        self.command_order.push(false);
    }

    /// Serialize a VM-confirmed mob move to the owning connection. `turf` is the
    /// mob's new turf; wire coordinates are zero-based while the VM's are
    /// 1-based. Other connections see the move through the journal.
    pub fn apply_moved_mob(&mut self, vm: &Vm<'_>, connection: u64, mob: u32, turf: u32, dir: u8) -> bool {
        let Some((x, y, z)) = vm_turf_wire_coords(vm, turf) else {
            if let Some(c) = self.clients.iter_mut().find(|c| c.conn_id == connection) {
                c.log(format!("move mob={mob} to unknown turf={turf}"));
            }
            return false;
        };
        self.apply_moved_to(connection, mob, (x, y, z), dir)
    }

    /// Refresh the wire state a successful step is about to serialize.
    ///
    /// TG recomputes `glide_size` inside `/client/Move()`, after the VM's
    /// movement call starts and before it returns. The view resync at the end
    /// of the tick is too late for the movement frame, so publish the live eye
    /// state and own-mob appearance here. `apply_moved_mob` then sends the step
    /// with the value that actually drove it, as dd.exe does.
    ///
    /// `Atom_SetDir` (101f9510) only interns a new appearance for a nonzero dir
    /// that differs from the atom's current dir. This client's last own-mob
    /// body tells us the current dir: only a turn to a different nonzero dir
    /// gets the raw dir byte and `0x200`. Repeated steps in the same direction,
    /// including the first step in the boot direction, reuse the earlier look.
    ///
    /// Eye values come from `client.eye` when the client is looking through a
    /// different atom (FUN_101e4d00); only the pixel offsets come from the
    /// client itself (Client_WriteVar 10174a70).
    pub fn prepare_moved_mob(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        connection: u64,
        mob: u32,
        dir: u8,
    ) {
        let Some(idx) = self.connection_slot(connection) else {
            return;
        };
        let client_id = self.clients[idx].vm_client;
        let identity_appid = self.clients[idx].identity_appid;
        let (view_mode, current_dir) = {
            let Some(world) = self.world.as_ref() else { return };
            // Start from this client's own last appearance, not the shared boot
            // map: the latter would forget a turn back to the boot direction.
            let appid = identity_appid.unwrap_or_else(|| world.player_appid(dir));
            let current_dir = world.appearance_body(appid)
                .and_then(|body| AppearanceRecord::decode(body, wide_verb_ids()))
                .map_or(0, |record| record.dir);
            (world.view_mode, current_dir)
        };
        let moved = step_changes_appearance(current_dir, dir);
        let mob_mapped = crate::net::wire::mob_has_map_appearance(vm, mob);
        let eye_atom = client_id
            .and_then(|client| vm.field_by_name(Val::object(client), "eye"))
            .filter(|value| value.tag == 0x29)
            .map_or(mob, |value| value.data);
        let eye = eye_state_for_vm(vm, eye_atom, view_mode).map(|mut eye| {
            if let Some(client) = client_id {
                eye.pixel = super::wire::pixel_offsets(vm, client);
            }
            if let Some(world) = self.world.as_ref() {
                eye.eye_ref = wire_eye_ref(world, eye_atom, mob);
            }
            eye
        });
        {
            let c = &mut self.clients[idx];
            // Containment is read from the VM independently of whether an eye
            // state could be built, so a bare record must not wait on `eye`.
            c.note_self_change(mob, eye_atom, mob_mapped);
            if let Some(view) = c.view.as_mut() {
                view.eye = eye_atom;
                view.mob_mapped = mob_mapped;
                view.dir = dir;
                if let Some(eye) = eye {
                    view.eye_state = eye;
                }
            }
        }
        let Some(probe) = self.own_mob_body(vm, resources, mob, 0, dir, moved) else {
            return;
        };
        // `Atom_SetDir` does not intern when the appearance is unchanged (the
        // first step in the boot direction). `intern_identity_body` keeps that
        // appid rather than allocating a second, identical look under a new id,
        // and drops the replaced body's user count on a real turn.
        let Some((appid, body)) = self.intern_identity_body(idx, probe) else {
            return;
        };
        let c = &mut self.clients[idx];
        c.identity_mob = Some(mob);
        c.identity_appid = Some(appid);
        c.identity_body = Some(body);
    }

    /// As `apply_moved_mob`, with wire coordinates already resolved.
    pub fn apply_moved_to(&mut self, connection: u64, mob: u32, (x, y, z): (u16, u16, u16), dir: u8) -> bool {
        let Some(idx) = self.connection_slot(connection) else {
            return false;
        };
        // A move must not silently turn an eye on another atom back into the mob.
        // Capture it before `focus_mob` and use both ids in the world state.
        let eye_atom = self.clients[idx].view.as_ref().map_or(mob, |view| view.eye);
        let self_appid = self.clients[idx].self_appearance_appid(self.world.as_ref(), mob, dir);
        let prev_position = (self.clients[idx].player_x, self.clients[idx].player_y);
        let c = &mut self.clients[idx];
        c.player_x = x;
        c.player_y = y;
        c.player_z = z;
        c.player_dir = dir;
        let view = c.view.get_or_insert_with(|| {
            self.world.as_ref().map_or_else(
                || ClientView {
                    mob, eye: mob, mob_mapped: true, x, y, z, dir,
                    eye_state: EyeState::default(),
                    view_w: 0, view_h: 0, win_w: 0, win_h: 0,
                },
                |world| ClientView::new(world),
            )
        });
        view.focus_mob(mob);
        view.eye = eye_atom;
        view.focus_turf(i32::from(x) + 1, i32::from(y) + 1, i32::from(z) + 1);
        view.dir = dir;
        let Some(snapshot) = self.world.as_ref() else {
            c.send(S2C_APPEARANCE, world::appearance_for_dir(dir));
            c.send(S2C_WORLDSTATE, &world::worldstate_for_move(dir, x, y));
            c.send(S2C_STAT_PANEL, world::stat_for_dir(dir));
            return true;
        };
        if !c.sent_refresh {
            // The world burst reads the position when it goes out.
            return true;
        }
        let me = c.self_rec;
        // The stepped appid belongs to this connection, not to the shared boot
        // map. Fall back to the snapshot only before the client has a live
        // identity body.
        let appid = c.identity_appid.unwrap_or_else(|| snapshot.player_appid(dir));
        // The lobby fixture binds the client to the captured player. Rebind to
        // the real VM mob the first time the desktop player moves.
        if !c.vm_bound {
            c.send(S2C_REFBIND, &WireWorld::refbind_body(me.reference, appid));
            c.vm_bound = true;
        }
        // `ServerSendAppearanceMsg` (101e05e0) publishes a body only when this
        // link has not already been sent that appid. The live identity body is
        // this client's own look; the snapshot body is only the boot preview's.
        if !c.sent_appids.contains(&appid) {
            if c.identity_appid == Some(appid) {
                if let Some(body) = c.identity_body.clone() {
                    c.send_appearance(snapshot, &body);
                    c.sent_appids.insert(appid);
                }
            } else if let Some(body) = snapshot.appearance_body(appid) {
                c.send_appearance(snapshot, body);
                c.sent_appids.insert(appid);
            }
        }
        let viewport = c.viewport_in(snapshot);
        let mut eye = c.view.as_ref().map(|view| view.eye_state)
            .unwrap_or_else(|| snapshot.eye_state());
        eye.eye_ref = wire_eye_ref(snapshot, eye_atom, mob);
        c.follow_eye(snapshot, x, y, z, viewport);
        c.send_view_origin(snapshot, x, y, viewport);
        // Send any refreshed eye map record before the `0x0007` that may have
        // to replace the mob's self record because of it.
        c.sync_objects(snapshot, None);
        let delta = c.take_vision(&eye, Some(prev_position));
        let (record, mode) = c.take_self_record(Some(snapshot), mob, eye_atom);
        c.send(
            S2C_WORLDSTATE,
            &snapshot.worldstate_for_live_eye_mode(
                x, y, z, dir, false, viewport, &eye, record, &delta, self_appid,
                mode, mob, eye_atom,
            ),
        );
        c.note_view_origin(snapshot, x, y, viewport);
        // The stat panel learns the new loc from the next stat cycle's frame
        // (section 8): DD sends `0x006a` only at the end of a cycle.
        if c.cache.is_some() && let Some(view) = c.view.clone() {
            c.view_sent = Some(view);
        }
        if wire_log_enabled() {
            c.log(format!("move mob={mob} dir={dir} to ({x},{y},{z})"));
        }
        // The VM journal also records the loc change. Keep a marker so the map
        // delta flush does not send this movement as a teleport too.
        self.key_moved_mobs.insert(mob);
        true
    }

    /// Answer the client's atom-table poll (c2s `0x000b` for mob ids, `0x003d`
    /// for obj ids; Fugue `model/resync.h`): each id still in the scene gets
    /// its binding (`0x0009` / `0x0024`), the rest one "gone" frame
    /// (`0x006e` / `0x006f`) so the client frees them.
    fn bounded_id_bytes<'a>(&mut self, idx: usize, what: &'static str, body: &'a [u8]) -> &'a [u8] {
        let max_ids = self.config.limits.max_ids_per_message;
        let count = body.len() / 4;
        if count > max_ids {
            if let Some(suppressed) = self.admission.log_due(Instant::now()) {
                let addr = self.clients[idx].addr;
                eprintln!(
                    "[net] {addr} {what} carried {count} ids (limit {max_ids}); truncating ({suppressed} similar messages suppressed)"
                );
            }
            &body[..max_ids.saturating_mul(4).min(body.len())]
        } else {
            body
        }
    }

    fn answer_poll(&mut self, idx: usize, table: Table, body: &[u8]) {
        let body = self.bounded_id_bytes(idx, "ref poll", body);
        let Some(world) = self.world.as_ref() else { return };
        let c = &mut self.clients[idx];
        let mut gone = Vec::new();
        for id in body.chunks_exact(4).filter_map(le32) {
            let appid = if table == Table::Mob && id == c.self_rec.reference && c.self_mob.is_some() {
                Some(c.identity_appid.unwrap_or(world.player.appid))
            } else if let Some(held) = c.held.get(&(table, id)) {
                Some(held.appid)
            } else if let Some(p) = c.hud.as_ref().and_then(|hud| hud.placements.iter()
                .find(|p| p.ref_id == id && Table::for_wire_kind(p.kind) == table))
            {
                Some(p.appid)
            } else if let Some(object) = world.refs.owner(table, id) {
                world.objects.get(object).map(|o| o.appid)
            } else if table == Table::Mob && world.refs.is_reserved(Table::Mob, id) {
                Some(world.player.appid)
            } else {
                None
            };
            match appid {
                Some(appid) => {
                    c.ensure_appid(world, appid);
                    let typ = if table == Table::Mob { S2C_REFBIND } else { S2C_OBJBIND };
                    c.send(typ, &WireWorld::refbind_body(id, appid));
                }
                None => gone.extend_from_slice(&id.to_le_bytes()),
            }
        }
        if !gone.is_empty() {
            let typ = if table == Table::Mob { S2C_MOB_GONE } else { S2C_OBJ_GONE };
            c.send(typ, &gone);
        }
    }

    /// Answer c2s `0x0085`: bare u32 area ids. A known area gets its
    /// appearance (when not yet sent) and `0x0086 [area][appid]`; an unknown
    /// one `0x0087 [area]`.
    fn answer_area_query(&mut self, idx: usize, body: &[u8]) {
        let body = self.bounded_id_bytes(idx, "area query", body);
        let world = self.world.as_ref();
        let c = &mut self.clients[idx];
        for id in body.chunks_exact(4).filter_map(le32) {
            let appid = world.and_then(|w| w.area_appids.iter().find(|&&(area, _)| area == id).map(|&(_, a)| a));
            match (world, appid) {
                (Some(world), Some(appid)) => {
                    c.ensure_appid(world, appid);
                    let mut reply = id.to_le_bytes().to_vec();
                    reply.extend_from_slice(&appid.to_le_bytes());
                    c.send(S2C_AREA_APPEARANCE, &reply);
                }
                _ => c.send(S2C_AREA_GONE, &id.to_le_bytes()),
            }
        }
    }

    /// c2s `0x000c` / `0x0023`: the client lacks these appearances; DD resends
    /// each one even if it was sent before.
    fn resend_appearances(&mut self, idx: usize, body: &[u8]) {
        let body = self.bounded_id_bytes(idx, "appearance request", body);
        let Some(world) = self.world.as_ref() else { return };
        let c = &mut self.clients[idx];
        for appid in body.chunks_exact(4).filter_map(le32) {
            if c.identity_appid == Some(appid) {
                if let Some(identity) = c.identity_body.clone() {
                    c.send_appearance(world, &identity);
                    continue;
                }
            }
            c.sent_appids.remove(&appid);
            c.ensure_appid(world, appid);
        }
    }

    fn on_command(&mut self, idx: usize, typ: u16, body: &[u8]) -> Result<(), String> {
        self.note_input(self.clients[idx].conn_id, typ);
        match typ {
            C2S_RESDECLARE => {
                if body.len() / 4 > self.clients[idx].res_sent {
                    return Err("resource declaration exceeds announced manifest".into());
                }
                let ords = parse_res_declare_bounded(body, self.clients[idx].res_sent);
                self.answer_declaration(idx, &ords);
            }
            C2S_RESOURCE => {
                if let Some(pull) = parse_resource_pull(body) {
                    self.answer_pull(idx, &pull);
                }
            }
            C2S_VERB_REQUEST => {
                let body = self.bounded_id_bytes(idx, "verb request", body);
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
            // DD echoes an empty 0x0016, which clears the client's
            // ping-outstanding flag.
            C2S_KEEPALIVE => self.clients[idx].send(S2C_KEEPALIVE, &[]),
            // The prompt sync marker: DD sends the body back unchanged as 0x0090.
            C2S_SYNC_MARKER => self.clients[idx].send(S2C_SYNC_MARKER, body),
            C2S_IDLE_REPLY => { /* 0x90 answers our 0x8f */ }
            C2S_APPEARANCE_REQUEST | C2S_APPEARANCE_REQUEST_ONE => {
                let ids = if typ == C2S_APPEARANCE_REQUEST_ONE { body.get(..4).unwrap_or(&[]) } else { body };
                self.resend_appearances(idx, ids);
            }
            C2S_APPEARANCE_DROPPED => {
                // The client freed these; resend each the next time it is named.
                let body = self.bounded_id_bytes(idx, "appearance drop", body);
                let c = &mut self.clients[idx];
                for appid in body.chunks_exact(4).filter_map(le32) {
                    c.sent_appids.remove(&appid);
                }
            }
            C2S_RESYNC_MOB => self.answer_poll(idx, Table::Mob, body.get(..4).unwrap_or(&[])),
            C2S_RESYNC_OBJ => self.answer_poll(idx, Table::Obj, body.get(..4).unwrap_or(&[])),
            C2S_GROUP_REQUEST => {
                // DD answers with one u32 per member of the client mob's group
                // list. rustyond does not model `mob.group` on the wire yet, so
                // the list is always empty. DD sends nothing without a mob.
                let has_world = self.world.is_some();
                let c = &mut self.clients[idx];
                if c.self_mob.is_some() || !has_world {
                    c.send(S2C_GROUP, &[]);
                }
            }
            C2S_CLIENT_RATE => {
                let rate = body.get(..2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
                let c = &mut self.clients[idx];
                c.client_rate = rate.clamp(1, 255) as u8;
                c.log(format!("client rate {}", c.client_rate));
            }
            C2S_AREA_QUERY => self.answer_area_query(idx, body),
            C2S_PRODUCED => {
                // Stock DD waits for this before continuing world init.
                self.send_world_burst(idx);
            }
            0x000d => {
                // DD stores this u16 on the link and sends nothing. (The 0x0009
                // and 0x0018 that follow it in captures answer the client's
                // 0x000b poll and 0x0019 group request.)
                if wire_log_enabled() {
                    let value = body.get(..2).map(|b| u16::from_le_bytes([b[0], b[1]]));
                    self.clients[idx].log(format!("0x000d value={value:?}"));
                }
            }
            C2S_TOPIC => {
                let href = topic_href(body);
                let connection = self.clients[idx].conn_id;
                self.topics.push(TopicInvocation { connection, href: href.clone() });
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
                if let Some((req_id, value)) = parse_winget_reply(body) {
                    if wire_log_enabled() {
                        eprintln!("[net] winget answer req={req_id} value={value:?}");
                    }
                    self.winget_sent.retain(|&(id, _)| id != req_id);
                    self.winget_replies.push((req_id, value));
                } else if wire_log_enabled() && body.contains(&0) {
                    eprintln!("[net] winget answer with unreadable req id");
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
            C2S_ATOM_ARG_RESOLVE => {
                // A right-click verb's `in world` atom argument: DS cannot
                // encode a turf's ref directly, so it sends the name and DM
                // ref from the popup row and waits for a ResolveReply before
                // it sends the verb frame. dd.exe's reply is [kind][cell][0].
                if let Some((mask, text)) = parse_atom_arg_resolve(body) {
                    if let Some((kind, value)) = atom_arg_ref_from_text(&text) {
                        let reply = input_resolved(kind, value);
                        self.clients[idx].log(format!("atom arg resolve {text:?} -> {kind}:{value}"));
                        self.clients[idx].send(S2C_INPUT_RESOLVED, &reply);
                    } else {
                        // The world-atom popup DD builds for 0x007c sends a
                        // plain name, without a `.0x` suffix. Find that atom
                        // among the world atoms on the next VM tick.
                        self.world_args.push(WorldArgInvocation {
                            connection: self.clients[idx].conn_id,
                            type_mask: mask,
                            text,
                            resolving: true,
                        });
                    }
                }
            }
            C2S_WORLD_ARG_EXPAND => {
                // DD builds the `in world` popup from every atom in world,
                // filtered by this mask and the typed text.
                if let Some((type_mask, text)) = parse_world_arg_expand(body) {
                    self.clients[idx].log(format!(
                        "world arg expand mask={type_mask:#x} text={text:?}"
                    ));
                    self.world_args.push(WorldArgInvocation {
                        connection: self.clients[idx].conn_id,
                        type_mask,
                        text,
                        resolving: false,
                    });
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
            C2S_MEASURE_TEXT => {
                // [w u16][h u16][id u32]. DD resumes the parked proc with
                // "<w>x<h>", or null for ffff/ffff, and ends the link for an id
                // it never asked about.
                if let Some(reply) = parse_measure_reply(body) {
                    let owner = self.clients[idx].vm_client;
                    if self.prompts.get(&reply.id)
                        .is_some_and(|p| owner.is_some_and(|client| client == p.client))
                    {
                        self.clients[idx].log(format!("measure answer id={} {:?}", reply.id, reply.answer));
                        self.prompts.remove(&reply.id);
                        self.prompt_replies.push(reply);
                    } else {
                        return Err(self.clients[idx].send_quit(QuitReason::Unexpected, 0));
                    }
                }
            }
            C2S_POLL_MOBS => self.answer_poll(idx, Table::Mob, body),
            C2S_POLL_OBJS => self.answer_poll(idx, Table::Obj, body),
            C2S_INPUT => {
                if let Some(cmd) = parse_input(body, super::appearance::wide_verb_ids()) {
                    self.clients[idx].log(format!("input {cmd:?}"));
                    let mut wanted: Vec<(u8, u32)> = Vec::new();
                    match &cmd {
                        InputCommand::Mouse(command) => {
                            for value in [&command.over, &command.location] {
                                if let MouseValue::Atom { kind, ref_id, .. } = value {
                                    wanted.push((*kind, *ref_id));
                                }
                            }
                        }
                        InputCommand::MouseExt(command) => {
                            for value in &command.args {
                                if let MouseValue::Atom { kind, ref_id, .. } = value {
                                    wanted.push((*kind, *ref_id));
                                }
                            }
                        }
                        InputCommand::Verb { src_kind, src_ref, args, .. } => {
                            wanted.push((*src_kind, *src_ref));
                            for arg in args {
                                if let VerbArg::Atom { kind, ref_id, .. } = arg {
                                    wanted.push((*kind, *ref_id));
                                }
                            }
                        }
                        _ => {}
                    }
                    let refs = self.client_ref_map(idx, &wanted);
                    match cmd {
                        InputCommand::Move { dir } => self.move_player(idx, dir),
                        InputCommand::Mouse(command) => {
                            self.mouse.push(MouseInvocation {
                                connection: self.clients[idx].conn_id,
                                self_ref: self.clients[idx].self_rec.reference,
                                command,
                                refs,
                            });
                        }
                        InputCommand::MouseExt(command) => {
                            self.mouse_ext.push(MouseExtInvocation {
                                connection: self.clients[idx].conn_id,
                                self_ref: self.clients[idx].self_rec.reference,
                                command,
                                refs,
                            });
                        }
                        InputCommand::Verb { id, src_kind, src_ref, args } => {
                            let self_ref = self.clients[idx].self_rec.reference;
                            self.clients[idx].log(format!(
                                "verb id={id} src_kind={src_kind} src_ref={src_ref} self={}",
                                src_ref == self_ref
                            ));
                            self.verbs.push(VerbInvocation {
                                client: idx,
                                connection: self.clients[idx].conn_id,
                                received_at: Some(self.clients[idx].last_input_at),
                                trace: crate::input_trace::received(self.clients[idx].conn_id, "verb", id, self.clients[idx].last_input_at),
                                id,
                                src_kind,
                                src_ref,
                                self_ref,
                                args,
                                refs,
                            });
                            self.command_order.push(true);
                        }
                        _ => {}
                    }
                }
            }
            C2S_VERB_EXPAND | C2S_LIST_RESOLVE => {
                if let Some(request) = parse_verb_list_request(body) {
                    let mut wanted: Vec<(u8, u32)> = Vec::new();
                    if Table::for_input_kind(request.src_kind).is_some() {
                        wanted.push((request.src_kind, request.src_ref));
                    }
                    for arg in &request.args {
                        if let VerbArg::Atom { kind, ref_id, .. } = arg
                            && Table::for_input_kind(*kind).is_some()
                        {
                            wanted.push((*kind, *ref_id));
                        }
                    }
                    let refs = self.client_ref_map(idx, &wanted);
                    if wire_log_enabled() {
                        self.clients[idx].log(format!(
                            "verb list type=0x{typ:04x} filter={} mask={:#x} src_kind={:#x} src_ref={:#x} text={:?}",
                            request.filter, request.type_mask, request.src_kind, request.src_ref, request.text
                        ));
                    }
                    let invocation = VerbListInvocation {
                        connection: self.clients[idx].conn_id,
                        request,
                        refs,
                    };
                    if typ == C2S_VERB_EXPAND {
                        self.verb_expands.push(invocation);
                    } else {
                        self.verb_resolves.push(invocation);
                    }
                }
            }
            C2S_CERT_ANSWER => { /* only the pending certification exchange accepts a certificate */ }
            C2S_STAT_TAB => {
                // [u16 index][u8 token][name\0]: the player picked a stat tab.
                if let (Some(client), Some((index, token, name))) =
                    (self.clients[idx].vm_client, parse_stat_tab(body))
                {
                    if wire_log_enabled() {
                        self.clients[idx].log(format!("stat tab index={index} token={token} name={name:?}"));
                    }
                    self.stat_tabs.push((client, index, token, name));
                }
            }
            _ if dd_handles_c2s(typ) => {
                // DD has a handler for this id that rustyond does not implement
                // yet; keep the link.
                if wire_log_enabled() {
                    self.clients[idx].log(format!("unhandled c2s type=0x{typ:04x} len={}", body.len()));
                }
            }
            _ => {
                // DD's in-game dispatcher logs "Unexpected message", sends
                // reason 2 and drops the link for any other id.
                eprintln!("[net] {} unexpected c2s type=0x{typ:04x}; ending the link", self.clients[idx].addr);
                return Err(self.clients[idx].send_quit(QuitReason::Unexpected, 0));
            }
        }
        Ok(())
    }

    fn answer_declaration(&mut self, idx: usize, ords: &[u32]) {
        if ords.is_empty() {
            return;
        }
        let max_active = self.config.limits.max_active_transfers;
        if self.clients[idx].transfers.len() >= max_active {
            if let Some(suppressed) = self.admission.log_due(Instant::now()) {
                let addr = self.clients[idx].addr;
                eprintln!(
                    "[net] {addr} active transfer limit ({max_active}) reached; ignoring resource declaration ({suppressed} similar messages suppressed)"
                );
            }
            return;
        }
        let static_count = self.config.resources.len();
        let files: Vec<SharedBundleFile> = ords
            .iter()
            .filter_map(|&ord| {
                self.config.resources.get(ord as usize)
                    .or_else(|| self.dynamic_resources.get(ord as usize - static_count))
            })
            .map(|r| SharedBundleFile {
                id: r.id,
                kind: r.kind,
                name: r.name.clone(),
                data: Arc::clone(&r.data),
                data_crc: r.data_crc,
            })
            .collect();
        if files.is_empty() {
            return;
        }
        let rid = files[0].id;
        let bundle = BundleStream::new(files);
        let plain_len = bundle.plain_len();
        let compressed_len = bundle.compressed_len();
        let total = 1 + compressed_len.div_ceil(RES_CHUNK) as u32;
        let now = Instant::now();
        let c = &mut self.clients[idx];
        c.send(
            S2C_RESOURCE,
            &make_bundle_offer(rid, total, plain_len as u32, compressed_len as u32),
        );
        if !c.output_overflow {
            c.insert_transfer(rid, Transfer::new_bundle(total, bundle, now));
        }
    }

    fn answer_pull(&mut self, idx: usize, pull: &ResourcePull) {
        let max_active = self.config.limits.max_active_transfers;
        let c = &mut self.clients[idx];
        if pull.op == 1 || pull.op == 2 {
            c.finish_transfer(pull.rid, max_active);
            return;
        }
        if pull.next_pkt == 0 {
            return;
        }
        let Some(t) = c.transfers.get(&pull.rid) else { return };
        // Match DreamDaemon (`ClientSocket::SendNextPacket`): `next_pkt` is an
        // ack/promotion watermark, not a random-seek index. Ignoring pulls below
        // `t.next_pkt` drops duplicates while sending sequentially from `t.next_pkt`
        // prevents skipping intermediate packets on out-of-order requests.
        if t.next_pkt > pull.next_pkt {
            return;
        }
        c.dispatch_next_packet(pull.rid, max_active, false);
    }

    // ---- broadcast helpers -------------------------------------------------

}

#[cfg(test)]
#[path = "server/view_bounds_tests.rs"]
mod view_bounds_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::cipher::decrypt_body;
    use super::super::frame::{encode_c2s, encode_frame, FrameReader};
    use super::super::view::ViewTarget;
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

    fn recv_handshake(server: &mut Server, stream: &mut TcpStream, reader: &mut FrameReader) -> Frame {
        stream.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(frame) = reader.next().unwrap() {
                stream.set_nonblocking(false).unwrap();
                return frame;
            }
            assert!(Instant::now() < deadline, "handshake reply deadline expired");
            server.poll(Duration::from_millis(1)).unwrap();
            let mut buf = [0u8; 4096];
            match stream.read(&mut buf) {
                Ok(0) => panic!("server closed during handshake"),
                Ok(n) => reader.feed(&buf[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                Err(e) => panic!("handshake read failed: {e}"),
            }
        }
    }

    #[test]
    fn indexed_animate_image_updates_match_the_direct_scan() {
        fn image(object: u32, appid: u32) -> WireImage {
            WireImage {
                object, image_id: object + 100, appid, loc_kind: 1, loc_id: 2,
                vis: vec![(3, appid)],
            }
        }
        let originals = [
            (17, vec![image(8, 1), image(5, 2), image(5, 3)]),
            (42, vec![image(5, 4), image(12, 5)]),
            (80, vec![image(11, 6)]),
        ];
        let writes = [(3, 5, 51), (3, 8, 52), (4, 5, 53), (4, 99, 54), (5, 12, 55)];
        let mut held = HashMap::new();
        for (conn, images) in &originals {
            held.entry(*conn).or_insert_with(super::super::images::Held::default).images = images.clone();
        }
        let mut direct = HashMap::new();
        for (call, object, appid) in writes {
            apply_animate_image_update(&mut held, None, call, image(object, appid), &mut direct);
        }
        let expected: HashMap<_, _> = held.iter()
            .map(|(&conn, state)| (conn, state.images.clone())).collect();
        for (conn, images) in originals {
            held.get_mut(&conn).unwrap().images = images;
        }

        let slots = animate_image_slots(&held, writes.iter().map(|&(_, object, _)| object));
        let mut indexed = HashMap::new();
        for (call, object, appid) in writes {
            apply_animate_image_update(&mut held, Some(&slots), call, image(object, appid), &mut indexed);
        }
        assert_eq!(indexed, direct);
        assert_eq!(indexed[&3].len(), 3); // Two holders of image 5, one of image 8.
        assert_eq!(indexed[&4].len(), 2); // Image 99 is never sent.
        assert_eq!(indexed[&3][0].1.appid, 51); // The earlier look survives in its own frame.
        assert_eq!(held[&17].images[2].appid, 3); // The duplicate slot is untouched.
        for (conn, images) in expected {
            assert_eq!(held[&conn].images, images);
        }
    }

    #[test]
    fn published_dir_prefers_the_vm_result_over_a_step_fallback() {
        // TG's diagonal Move() splits into cardinal steps; the journal's
        // diagonal delta must not become the sprite facing in a worldstate.
        assert_eq!(choose_published_dir(Some(8), 10), 8);
        assert_eq!(choose_published_dir(Some(4), 6), 4);
        // Worlds that leave `dir` unset still get the coordinate-derived step.
        assert_eq!(choose_published_dir(None, 10), 10);
        assert_eq!(choose_published_dir(Some(0), 10), 10);
    }

    #[test]
    fn only_dir_changed_requires_everything_else_to_match() {
        let viewport = Viewport::from_view(15, 15);
        let sent = ClientView::from_viewport(900, 5, 6, 0, 1, viewport);
        assert!(!only_dir_changed(&sent, &sent), "an unchanged view is not a turn");

        let mut turned = sent.clone();
        turned.dir = 4;
        assert!(only_dir_changed(&sent, &turned));

        let mut moved = turned.clone();
        moved.x = 6;
        assert!(!only_dir_changed(&sent, &moved));

        let mut rebind = turned.clone();
        rebind.mob = 901;
        assert!(!only_dir_changed(&sent, &rebind));

        let mut vision = turned.clone();
        vision.eye_state.glide_size = 2.0;
        assert!(!only_dir_changed(&sent, &vision));

        let mut zoomed = turned;
        zoomed.set_viewport(Viewport::from_view(11, 11));
        assert!(!only_dir_changed(&sent, &zoomed));
    }

    #[test]
    fn adjacent_step_dir_covers_every_byond_direction() {
        let origin = (5, 5, 2);
        for (to, dir) in [
            ((5, 6, 2), 1),
            ((5, 4, 2), 2),
            ((6, 5, 2), 4),
            ((4, 5, 2), 8),
            ((6, 6, 2), 5),
            ((4, 6, 2), 9),
            ((6, 4, 2), 6),
            ((4, 4, 2), 10),
        ] {
            assert_eq!(adjacent_step_dir(origin, to), Some(dir), "{to:?}");
        }
        assert_eq!(adjacent_step_dir(origin, (5, 7, 2)), None);
        assert_eq!(adjacent_step_dir(origin, (5, 5, 3)), None);
        assert_eq!(adjacent_step_dir(origin, origin), None);
    }

    #[test]
    fn only_a_changed_nonzero_dir_creates_a_stepped_appearance() {
        assert!(step_changes_appearance(2, 4));
        assert!(step_changes_appearance(4, 2));
        assert!(!step_changes_appearance(4, 4));
        assert!(!step_changes_appearance(2, 0));
    }

    #[test]
    fn live_identity_keeps_the_stepped_appid_and_flag() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let _a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let mut record = AppearanceRecord::template(world::APP_MOB).unwrap();
        record.id = 123;
        record.dir = 4;
        record.word = 0x286;
        let body = record.encode([32, 32]);
        let c = &mut server.clients[0];
        c.identity_mob = Some(77);
        c.identity_appid = Some(123);
        c.identity_body = Some(body);
        assert_eq!(server.client_identity_for(conn, 77), Some((123, 4, true)));
        assert_eq!(server.client_identity_for(conn, 78), None);
    }

    #[test]
    fn live_identity_is_interned_and_bound() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        let boot_appid = world.player.appid;
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;

        // MockClient may release its burst during login or defer it until a mob
        // is bound. Either way the live identity must be published under a new
        // appid and every self binding must name that id.
        let need_burst = !server.clients[0].sent_refresh;
        if !need_burst {
            let _ = a.read_until(S2C_STAT_PANEL);
        }
        let body = layered_body(0, "live character", vec![], vec![]);
        let appid = server.set_live_player_identity(conn, 900, body).unwrap();
        assert_ne!(appid, boot_appid, "a live look must not overwrite the boot id");
        if need_burst {
            assert!(server.bind_target(conn,
                ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true },
                None));
        }
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_REFBIND);
        let ids: Vec<u32> = appearances(&frames).into_iter().map(|(id, _)| id).collect();
        assert!(ids.contains(&appid));
        assert!(!ids.contains(&boot_appid), "the boot body must not be republished as the player");
        let binds: Vec<u32> = frames.iter()
            .filter(|(t, _)| *t == S2C_REFBIND)
            .map(|(_, b)| le32(&b[4..]).unwrap())
            .collect();
        assert!(!binds.is_empty());
        assert!(binds.iter().all(|id| *id == appid), "every self binding must use the live id");
        assert_eq!(server.clients[0].identity_appid, Some(appid));
    }

    #[test]
    fn live_identity_change_releases_old_appid_and_rebinds() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);

        let first = server.set_live_player_identity(conn, 900,
            layered_body(0, "first look", vec![], vec![])).unwrap();
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_REFBIND);
        assert!(appearances(&frames).iter().any(|(id, _)| *id == first));
        assert!(frames.iter()
            .filter(|(t, _)| *t == S2C_REFBIND)
            .all(|(_, b)| le32(&b[4..]) == Some(first)));
        assert!(server.clients[0].sent_appids.contains(&first));

        let second = server.set_live_player_identity(conn, 900,
            layered_body(0, "second look", vec![], vec![])).unwrap();
        assert_ne!(second, first);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_REFBIND);
        assert!(appearances(&frames).iter().any(|(id, _)| *id == second));
        assert!(frames.iter()
            .filter(|(t, _)| *t == S2C_REFBIND)
            .all(|(_, b)| le32(&b[4..]) == Some(second)));
        assert!(!server.clients[0].sent_appids.contains(&first));
        assert!(server.clients[0].sent_appids.contains(&second));
        assert!(server.world.as_ref().unwrap().appearance_body(first).is_none());
    }

    #[test]
    fn worldstate_appid_follows_the_eye_when_it_leaves_the_mob() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        server.set_world(crate::net::wire::capture_world_for_tests());
        let addr = server.local_addr().unwrap();
        let _a = MockClient::login(&mut server, addr);
        let viewport = server.world.as_ref().unwrap().viewport();
        let view = ClientView::from_viewport(900, 5, 5, 0, 2, viewport);
        {
            let c = &mut server.clients[0];
            c.view = Some(view);
            c.identity_mob = Some(900);
            c.identity_appid = Some(4242);
        }
        let own = server.clients[0].self_appearance_appid(server.world.as_ref(), 900, 2);
        assert_eq!(own, 4242, "mob perspective keeps the live own-mob appid");

        // The capture scene has obj 1 at appid 3: a transit pod the client eye
        // can rent while the mob stays nested inside it.
        server.clients[0].view.as_mut().unwrap().eye = 1;
        let eye = server.clients[0].self_appearance_appid(server.world.as_ref(), 900, 2);
        assert_eq!(eye, 3, "eye perspective names the eye atom's appearance");
    }

    #[test]
    fn wire_eye_ref_tags_the_eye_atoms_table() {
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 7, 1);
        world.objects.insert(WireObject {
            pixel: [0; 4], object_id: 2, reference: 0, key: 2, appid: 3,
            x: 5, y: 5, z: 0, dir: 2, kind: 0x08,
        });
        world.refs.assign(Table::Mob, 2, 8, 2);
        assert_eq!(wire_eye_ref(&world, 1, 900), Some(EyeRef { tag: 2, reference: 7 }));
        assert_eq!(wire_eye_ref(&world, 2, 900), Some(EyeRef { tag: 3, reference: 8 }));
        assert_eq!(wire_eye_ref(&world, 900, 900), None, "the mob is not an explicit eye");
        assert_eq!(wire_eye_ref(&world, 999, 900), None, "an unpublished eye has no ref");
    }

    #[test]
    fn vm_kick_releases_the_live_identity() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let _a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        assert!(server.bind_vm_client(conn, 77));
        let appid = server.set_live_player_identity(conn, 900,
            layered_body(0, "kicked look", vec![], vec![])).unwrap();
        assert!(server.world.as_ref().unwrap().appearance_body(appid).is_some());
        assert!(server.disconnect_vm_client(77));
        assert!(server.world.as_ref().unwrap().appearance_body(appid).is_none());
    }

    #[test]
    fn disconnect_removal_is_descending_and_unique() {
        // Phase 1 can close 3, phase 2 can add 1 and repeat 3: removing in the
        // pushed order would shift indices and remove the wrong client.
        assert_eq!(removal_order(vec![3, 1, 3, 0]), vec![3, 1, 0]);
        let mut clients = vec!['a', 'b', 'c', 'd', 'e'];
        for i in removal_order(vec![4, 1, 4, 2]) {
            clients.remove(i);
        }
        assert_eq!(clients, vec!['a', 'd']);
    }

    #[test]
    fn guest_credential_carries_the_computer_id() {
        use crate::net::resource::res_id;
        // Fugue's 47-byte guest body: [query\0][mode][13-byte record], then a
        // 32-byte tail coded by 0x1a six bytes from the end: [u8][window u32]
        // [0x7f][digest 16][check u32][0x1a][5 x 00].
        let digest: [u8; 16] = *b"\x12\x34\x56\x78\x9a\xbc\xde\xf0\x01\x23\x45\x67\x89\xab\xcd\xef";
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        let cid = res_id(hex.as_bytes());
        // Fugue mints the check word as computer_id ^ 0x3C201960; with a full
        // 32-character hex that equals DD's CRC("Guest" + hex).
        assert_eq!(res_id(format!("Guest{hex}").as_bytes()), cid ^ 0x3C20_1960);
        let mut body = vec![0u8; 47];
        body[20] = 0x7f;
        body[21..37].copy_from_slice(&digest);
        body[37..41].copy_from_slice(&(cid ^ 0x3C20_1960).to_le_bytes());
        body[41] = 0x1a;
        let login = parse_login(&body, &[]);
        assert_eq!(login, LoginCredential {
            topic: String::new(), computer_id: cid, guest_check: true, account_key: None,
        });

        // The leading cstring is TopicData with one `?`/`#` dropped, never a key.
        let mut with_topic = b"?SomeAdmin\0".to_vec();
        with_topic.extend_from_slice(&body[1..]);
        let login = parse_login(&with_topic, &[]);
        assert_eq!(login.topic, "SomeAdmin");
        assert_eq!(login.computer_id, cid);

        // The hex stops at the digest's last nonzero byte.
        let mut short = body.clone();
        short[29..37].fill(0);
        let trimmed: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
        let login = parse_login(&short, &[]);
        assert_eq!(login.computer_id, res_id(trimmed.as_bytes()));
        assert!(!login.guest_check);

        // No digest: the CRC of an empty hex, and no guest check.
        let login = parse_login(b"guest", &[]);
        assert_eq!(login.computer_id, res_id(b""));
        assert!(!login.guest_check);
    }

    #[test]
    fn member_credential_decodes_the_account_key() {
        // Decrypted 0x001a body from the recorded signed-in client login
        // (logs/tg-movement.cap.txt, decrypted under K_login 0x1A7318CD).
        let body = b"\x00\x00\x4d\xa1\xf9\xda\x3b\x1f\x73\x19\x57\x53\x70\x5e\xce\xaa\
                    \x09\xbc\x09\x6d\x40\x46\x1b\x64\x5c\x00\x66\x79\x7b\x7e\x7f\xbb\
                    \x8c\x71\xba\x1d\x07\xf9\xd4\xf0\xb1\x10\x0b\x96\x7e\x8a\x40\x16\
                    \x00\x00\x00\x00\x00";
        let login = parse_login(body, &[]);
        assert_eq!(login.account_key.as_deref(), Some("Astelyth"));
        let mut broken = *body;
        broken[2] ^= 1;
        assert_eq!(parse_login(&broken, &[]).account_key, None);
    }

    fn account_credential(name: &[u8], domain: &[u8]) -> Vec<u8> {
        // Inverse of tfm_decode, for building a client-side record in the test.
        fn tfm_encode(data: &mut [u8], key: &[u8]) {
            if key.is_empty() {
                return;
            }
            let mut sum = 0u8;
            let mut key_idx = 0usize;
            for i in (0..data.len()).rev() {
                let plain = data[i];
                let next_sum = sum.wrapping_add(plain);
                data[i] = plain.wrapping_add(key[key_idx]).wrapping_add(sum);
                sum = next_sum;
                key_idx = if key_idx + 1 < key.len() { key_idx + 1 } else { 0 };
            }
        }
        let mut record = vec![0u8; name.len() + 1 + 7];
        record[0] = (name.len() + 1) as u8;
        record[1..1 + name.len()].copy_from_slice(name);
        let n = record.len();
        record[n - 2] = record[..n - 2].iter().fold(0u8, |a, &b| a ^ b);
        record[n - 1] = record[..n - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        tfm_encode(&mut record, &login_domain_key(domain));
        tfm_encode(&mut record, LOGIN_TFM_KEY);
        let mut body = vec![0, 0]; // empty TopicData, mode 0
        body.extend_from_slice(&record);
        body.extend_from_slice(&[0; 6]); // six-byte tail with discriminator 0
        body
    }

    #[test]
    fn member_credential_uses_the_world_domain_cipher() {
        assert_eq!(login_domain_key(b"abc"), b"ace");
        let body = account_credential(b"Bob", b"tg.example");

        let key = login_domain_key(b"tg.example");
        assert_eq!(parse_login(&body, &key).account_key.as_deref(), Some("Bob"));
        assert_eq!(parse_login(&body, b"wrong").account_key, None);
        assert_eq!(parse_login(&body, &[]).account_key, None);
    }

    #[test]
    fn unsigned_account_claim_gets_guest_identity() {
        let mut server = Server::bind(ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            ..ServerConfig::default()
        }).unwrap();
        let (client, _peer) = loopback_client();
        server.push_client(client);
        let body = account_credential(b"ClaimedAccount", &[]);
        let frame = Frame::new(C2S_LOGIN, Vec::new());
        server.on_login(0, 7, frame, &body).unwrap();
        let login = server.take_logins().pop().unwrap();
        assert_eq!(login.key, format!("Guest-{}", login.computer_id));
        assert_eq!(login.member_days, None);
    }

    #[test]
    fn oracle_certification_stays_on_its_own_link_and_hands_off_rekey() {
        let oracle = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut server = Server::bind(ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            dd_auth: Some(oracle.local_addr().unwrap()),
            ..ServerConfig::default()
        }).unwrap();
        let server_addr = server.local_addr().unwrap();
        let hs = Handshake { proto: 516, field2: 276, field3: 33344, extra1: (1667 << 16) | 7 };
        let base = session_key(&hs);
        let first_key = 0xff22_afab;
        let rekey = 0x7744_7ffe;
        let mut first = TcpStream::connect(server_addr).unwrap();
        let first_addr = first.local_addr().unwrap();
        let mut second = TcpStream::connect(server_addr).unwrap();
        for public in [&mut first, &mut second] {
            public.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            public.write_all(&encode_frame(C2S_HANDSHAKE, &hs.encode()).unwrap()).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.clients.iter().filter(|c| c.oracle.is_some()).count() < 2 {
            assert!(Instant::now() < deadline);
            server.poll(Duration::from_millis(1)).unwrap();
        }
        let mut backends = Vec::new();
        for _ in 0..2 {
            let (mut socket, _) = oracle.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut reader = FrameReader::new();
            assert_eq!(recv_frame(&mut socket, &mut reader).payload, hs.encode());
            let reply = make_reply_plain(516, 490, [1, 1, 1], &nonce_for_key(base, first_key));
            socket.write_all(&encode_frame(S2C_HANDSHAKE, &encrypt_body(&reply, base)).unwrap()).unwrap();
            backends.push(socket);
        }

        let mut first_reader = FrameReader::new();
        let mut second_reader = FrameReader::new();
        for (public, reader) in [(&mut first, &mut first_reader), (&mut second, &mut second_reader)] {
            assert_eq!(recv_handshake(&mut server, public, reader).typ, S2C_HANDSHAKE);
            let login = account_credential(b"UnprovenClaim", &[]);
            public.write_all(&encode_c2s(7, C2S_LOGIN, &login, first_key).unwrap()).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.clients.iter().filter(|c| c.phase == Phase::AwaitingCertification).count() < 2 {
            assert!(Instant::now() < deadline);
            server.poll(Duration::from_millis(1)).unwrap();
        }
        assert!(server.take_logins().is_empty());
        // The first verifier asks for a real hub answer. The other offers the
        // DD offline shortcut, which must close only its own Rust connection.
        for (socket, flag) in backends.iter_mut().zip([0, 1]) {
            let challenge = encrypt_body(&[flag], first_key);
            socket.write_all(&encode_frame(dd_auth::CERT_CHALLENGE, &challenge).unwrap()).unwrap();
        }
        assert_eq!(recv_handshake(&mut server, &mut first, &mut first_reader).typ, dd_auth::CERT_CHALLENGE);
        first.write_all(&encode_c2s(8, C2S_CERT_ANSWER, &[0, 19, 42, 3, 83], first_key).unwrap()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !server.clients.iter().any(|c| c.oracle.as_ref().is_some_and(|o| matches!(o.stage, Stage::Ack { .. }))) {
            assert!(Instant::now() < deadline);
            server.poll(Duration::from_millis(1)).unwrap();
        }
        let first_backend = &mut backends[0];
        first_backend.write_all(&encode_frame(dd_auth::CERT_ACK, &[0]).unwrap()).unwrap();
        assert!(server.take_logins().is_empty());
        let config = world_config(0x2100, 0, 1667, Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
        let config = encrypt_body(&config, rekey);
        first_backend.write_all(&encode_frame(S2C_CONFIG, &config).unwrap()).unwrap();
        let marker = encrypt_body(
            b"RustDream auth 519 14 CertifiedAccount\n\0",
            rekey,
        );
        first_backend.write_all(&encode_frame(S2C_TEXT_OUTPUT, &marker).unwrap()).unwrap();
        let ack = recv_handshake(&mut server, &mut first, &mut first_reader);
        assert_eq!(ack.typ, dd_auth::CERT_ACK);
        assert!(server.take_logins().is_empty());
        let query = recv_frame(&mut first, &mut first_reader);
        assert_eq!(query.typ, S2C_MEASURE_TEXT);
        let plaintext = decrypt_body(&query.payload, rekey).unwrap();
        let mut reply = [0xff; 8];
        reply[4..].copy_from_slice(&plaintext[plaintext.len() - 4..]);
        first.write_all(&encode_c2s(9, C2S_MEASURE_TEXT, &reply, rekey).unwrap()).unwrap();
        server.poll(Duration::from_millis(1)).unwrap();
        let config = recv_frame(&mut first, &mut first_reader);
        assert_eq!(config.typ, S2C_CONFIG);
        assert!(decrypt_body(&config.payload, rekey).is_ok());
        let logins = server.take_logins();
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].addr, first_addr);
        assert_eq!(logins[0].key, "CertifiedAccount");
        assert_eq!(logins[0].computer_id, "519");
        assert_eq!(logins[0].member_days, Some(14));
    }

    #[test]
    fn topic_href_drops_one_leading_marker() {
        assert_eq!(topic_href(b"?src=1;a=b\0"), "src=1;a=b");
        assert_eq!(topic_href(b"#x\0"), "x");
        assert_eq!(topic_href(b"??x\0"), "?x");
        assert_eq!(topic_href(b"x=1\0"), "x=1");
    }

    pub(super) fn loopback_client() -> (Client, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, addr) = listener.accept().unwrap();
        (Client::new(stream, addr, 1), peer)
    }

    #[test]
    fn dynamic_sound_declares_resource_before_play_and_reuses_it() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let (mut client, _peer) = loopback_client();
        client.stream.set_nonblocking(true).unwrap();
        client.phase = Phase::Active;
        client.key = Some(123);
        server.push_client(client);
        let mut file = ResourceFile::new("tone.wav", vec![1, 2, 3]);
        file.kind = 2;
        let ordinal = server.add_dynamic_resource(&file);
        let sound = SoundFields::plain(ordinal);
        server.send_sound(&[], &sound);
        let mut reader = FrameReader::new();
        reader.feed(&server.clients[0].out);
        let declaration = reader.next().unwrap().unwrap();
        assert_eq!(declaration.typ, S2C_RESLIST);
        assert_eq!(decrypt_body(&declaration.payload, 123).unwrap(), res_list(&[(file.id, 2)]));
        let play = reader.next().unwrap().unwrap();
        assert_eq!(play.typ, S2C_SOUND);
        assert_eq!(decrypt_body(&play.payload, 123).unwrap(), sound_play(&sound, None));
        assert!(reader.next().unwrap().is_none());
        server.clients[0].out.clear();
        server.send_sound(&[], &sound);
        let mut reader = FrameReader::new();
        reader.feed(&server.clients[0].out);
        assert_eq!(reader.next().unwrap().unwrap().typ, S2C_SOUND);
        assert!(reader.next().unwrap().is_none());
    }

    #[test]
    fn screen_visual_graph_uses_self_identity_and_retains_shared_children() {
        let (mut c, _peer) = loopback_client();
        let world = crate::net::wire::capture_world_for_tests();
        c.self_mob = Some(900);
        c.self_rec = SelfRec { reference: 80, key: 7 };
        c.hud = Some(WireHud {
            appearances: Vec::new(),
            placements: vec![
                super::super::wire::WireHudPlacement { object_id: 777, ref_id: 40, key: 1, ver: 1, appid: 3, kind: 2, icon: 0xffff },
                super::super::wire::WireHudPlacement { object_id: 778, ref_id: 41, key: 1, ver: 1, appid: 3, kind: 2, icon: 0xffff },
            ],
            ..Default::default()
        });
        let mut state = VisState::default();
        state.set(777, Some(vis_movable_holder(777, &[900, 42])));
        state.set(778, Some(vis_movable_holder(778, &[42])));
        state.set(42, Some(vis_movable_holder(42, &[43])));
        assert_eq!(c.known_vis_ref(777), Some((Table::Obj, 40)));
        assert_eq!(c.known_vis_ref(900), Some((Table::Mob, 80)));
        assert_eq!(c.reachable_vis(&world, &state).movables, HashSet::from([900, 42, 43]));
        state.set(777, None);
        assert_eq!(c.reachable_vis(&world, &state).movables, HashSet::from([42, 43]));
        c.hold(Table::Obj, &vis_obj(42, 42, 1));
        state.set(778, None);
        assert!(c.reachable_vis(&world, &state).movables.is_empty());
    }

    #[test]
    fn map_sync_keeps_a_visual_child_until_visual_ownership_ends() {
        let (mut c, _peer) = loopback_client();
        c.sent_refresh = true;
        let world = crate::net::wire::capture_world_for_tests();
        c.cache = Some((0, 0, 0, 10, 10));
        c.hold(Table::Obj, &vis_obj(42, 42, 1));
        c.vis_required.insert(42);
        c.sync_objects(&world, Some(&[42]));
        assert!(c.held_by_object.contains_key(&42));
        c.vis_required.clear();
        c.sync_objects(&world, Some(&[42]));
        assert!(!c.held_by_object.contains_key(&42));
    }

    /// The obj-table `pos` records a client was told to place or take OffView.
    fn inview_positions(client: &Client) -> (Vec<u32>, Vec<u32>) {
        let key = client.key.unwrap();
        let mut reader = FrameReader::new();
        reader.feed(&client.out);
        let mut placed = Vec::new();
        let mut offview = Vec::new();
        while let Some(frame) = reader.next().unwrap() {
            if frame.typ != S2C_INVIEW {
                continue;
            }
            let body = decrypt_body(&frame.payload, key).unwrap();
            if body.len() < 3 || body[0] != 1 || body[1] != 0 {
                continue;
            }
            for i in 0..body[2] as usize {
                let at = 3 + i * 10;
                let reference = u32::from_le_bytes(body[at..at + 4].try_into().unwrap());
                let x = u16::from_le_bytes(body[at + 6..at + 8].try_into().unwrap());
                if x == u16::MAX {
                    offview.push(reference);
                } else {
                    placed.push(reference);
                }
            }
        }
        (placed, offview)
    }

    #[test]
    fn fresh_contained_link_has_no_positioned_self_to_retract() {
        let (mut c, _peer) = loopback_client();
        c.view = Some(ClientView::from_viewport(
            900, 5, 5, 0, 2, Viewport::from_view(15, 15),
        ));
        c.view.as_mut().unwrap().mob_mapped = false;

        // A fresh link that is already inside a container must not get the bare
        // `new` used to retract a record it was never sent.
        c.note_self_change(900, 900, false);
        assert!(!c.self_bare_pending);
        assert_eq!(c.take_self_record(None, 900, 900).1, SelfRecordMode::Empty);
        assert!(!c.self_record_sent);

        // A mob that was mapped, then enters the container, still gets exactly
        // one bare record before the empty tails.
        c.note_self_change(900, 900, true);
        c.view.as_mut().unwrap().mob_mapped = true;
        assert_eq!(c.take_self_record(None, 900, 900).1, SelfRecordMode::Full);
        assert!(c.self_record_sent);
        c.note_self_change(900, 900, false);
        c.view.as_mut().unwrap().mob_mapped = false;
        assert!(c.self_bare_pending);
        assert_eq!(c.take_self_record(None, 900, 900).1, SelfRecordMode::BareNew);
        assert!(!c.self_record_sent);
        assert_eq!(c.take_self_record(None, 900, 900).1, SelfRecordMode::Empty);
    }

    #[test]
    fn contained_mob_replaces_self_once_and_keeps_the_eye_record() {
        let (mut c, _peer) = loopback_client();
        c.key = Some(123);
        c.sent_refresh = true;
        let world = crate::net::wire::capture_world_for_tests();
        c.player_x = world.player.x;
        c.player_y = world.player.y;
        c.player_z = world.player.z;
        c.view = Some(ClientView::from_viewport(
            900, c.player_x, c.player_y, c.player_z, 2, world.viewport(),
        ));
        c.self_mob = Some(900);

        c.sync_objects(&world, None);
        assert!(c.held_by_object.contains_key(&1));
        let (placed, offview) = inview_positions(&c);
        assert!(placed.contains(&0), "the pod starts as an ordinary map record");
        assert!(offview.is_empty());
        c.out.clear();
        // The burst already gave this link a positioned mob record.
        assert_eq!(c.take_self_record(Some(&world), 900, 900).1, SelfRecordMode::Full);

        // TG moves the mob into the pod's `.contents` and points the eye at the
        // pod. BYOND keeps the pod's map record; only the mob's positioned self
        // record is replaced once by a bare `new`.
        c.note_self_change(900, 1, false);
        c.view.as_mut().unwrap().eye = 1;
        c.view.as_mut().unwrap().mob_mapped = false;
        c.sync_objects(&world, None);
        assert!(c.held_by_object.contains_key(&1), "the eye is still a map record");
        let (placed, offview) = inview_positions(&c);
        assert!(placed.is_empty(), "an unchanged pod is not resent: {placed:?}");
        assert!(offview.is_empty(), "the pod is not taken OffView: {offview:?}");
        let (record, mode) = c.take_self_record(Some(&world), 900, 1);
        assert_eq!(record, c.self_rec);
        assert_eq!(mode, SelfRecordMode::BareNew);
        assert_eq!(c.take_self_record(Some(&world), 900, 1).1, SelfRecordMode::Empty);
        c.out.clear();

        // A refreshed obj eye does not re-arm the mob's bare record: the obj's
        // own update carries its appearance in `0x0008`.
        assert!(c.unhold(1).is_some());
        c.sync_objects(&world, Some(&[1]));
        let (placed, offview) = inview_positions(&c);
        assert!(placed.contains(&0), "the refreshed eye record is sent: {placed:?}");
        assert!(offview.is_empty());
        assert_eq!(c.take_self_record(Some(&world), 900, 1).1, SelfRecordMode::Empty);
    }

    #[test]
    fn mapped_eye_mob_is_drawn_after_the_contained_mobs_bare_record() {
        let (mut c, _peer) = loopback_client();
        c.key = Some(123);
        c.sent_refresh = true;
        let mut world = crate::net::wire::capture_world_for_tests();
        world.objects.insert(WireObject {
            pixel: [0; 4], object_id: 6, reference: 6, key: 0x55, appid: 9,
            x: world.player.x, y: world.player.y, z: 0, dir: 2, kind: 0x08,
        });
        world.refs.assign(Table::Mob, 6, 6, 0x55);
        c.view = Some(ClientView::from_viewport(
            900, world.player.x, world.player.y, world.player.z, 2, world.viewport(),
        ));
        c.self_mob = Some(900);
        assert_eq!(c.take_self_record(Some(&world), 900, 900).1, SelfRecordMode::Full);

        // Entering the locker sets the eye to the AI's eye mob. DD first retracts
        // the old mob with a bare record; the eye mob then keeps a full record.
        c.note_self_change(900, 6, false);
        c.view.as_mut().unwrap().eye = 6;
        c.view.as_mut().unwrap().mob_mapped = false;
        let (record, mode) = c.take_self_record(Some(&world), 900, 6);
        assert_eq!(record, c.self_rec);
        assert_eq!(mode, SelfRecordMode::BareNew);
        let (record, mode) = c.take_self_record(Some(&world), 900, 6);
        assert_eq!(record, SelfRec { reference: 6, key: 0x55 });
        assert_eq!(mode, SelfRecordMode::Full);
        assert_eq!(c.take_self_record(Some(&world), 900, 6).1, SelfRecordMode::Full);

        // A mob still on a turf keeps its own record even with an obj eye.
        c.note_self_change(900, 1, true);
        c.view.as_mut().unwrap().mob_mapped = true;
        let (record, mode) = c.take_self_record(Some(&world), 900, 1);
        assert_eq!(record, c.self_rec);
        assert_eq!(mode, SelfRecordMode::Full);
    }

    fn vis_obj(object_id: u32, reference: u32, key: u16) -> WireObject {
        WireObject { pixel: [0; 4], object_id, appid: 3, x: 1, y: 1, z: 0, dir: 2, kind: 0x09, reference, key }
    }

    fn vis_movable_holder(holder: u32, items: &[u32]) -> VisHolder {
        VisHolder { place: VisPlace::Movable(holder), items: items.iter().map(|&i| VisEntry::Movable(i)).collect() }
    }

    fn vis_items_of(record: &super::super::vis::VisRecord) -> Vec<u32> {
        use super::super::vis::VisRecord;
        match record {
            VisRecord::Turf { items, .. } | VisRecord::Atom { items, .. } => items.iter().map(|i| i.value).collect(),
        }
    }

    /// Drives `Client::vis_records` the way `flush_vis_contents` does, without a VM.
    #[test]
    fn vis_records_follow_holders_and_records() {
        use super::super::vis::{VisRecord, VIS_OBJ};
        let (mut c, _peer) = loopback_client();
        c.cache = Some((0, 0, 0, 10, 10));
        // Holder obj 100 (record 1) shows objs 101 and 102 (records 2 and 3).
        c.hold(Table::Obj, &vis_obj(100, 1, 1));
        c.hold(Table::Obj, &vis_obj(101, 2, 1));
        c.hold(Table::Obj, &vis_obj(102, 3, 1));
        let appid = |_: u16, _: u16, _: u16| 7u32;
        let mut state = VisState::default();
        let flush = |c: &mut Client, state: &mut VisState, set: Vec<(u32, Option<VisHolder>)>| {
            state.changed.clear();
            for (id, holder) in set {
                state.set(id, holder);
            }
            let out = c.vis_records(state, &appid).0;
            state.changed.clear();
            out
        };

        let out = flush(&mut c, &mut state, vec![(100, Some(vis_movable_holder(100, &[101, 102])))]);
        assert_eq!(out, vec![VisRecord::Atom { kind: VIS_OBJ, reference: 1, items: vec![
            super::super::vis::VisItem { kind: VIS_OBJ, value: 2 },
            super::super::vis::VisItem { kind: VIS_OBJ, value: 3 },
        ] }]);
        // Nothing changed: nothing is sent, and no holder is even looked at.
        assert!(flush(&mut c, &mut state, Vec::new()).is_empty());
        // A Swap changes the order on the wire.
        let out = flush(&mut c, &mut state, vec![(100, Some(vis_movable_holder(100, &[102, 101])))]);
        assert_eq!(out.iter().map(vis_items_of).collect::<Vec<_>>(), vec![vec![3, 2]]);
        // An item's record resent under the same key (it moved) changes nothing.
        let mut moved = vis_obj(101, 2, 1);
        moved.x = 4;
        c.hold(Table::Obj, &moved);
        assert!(flush(&mut c, &mut state, Vec::new()).is_empty());
        // The holder's record under a new key: the client tore the atom down, so its
        // vis_contents goes out again.
        c.hold(Table::Obj, &vis_obj(100, 1, 2));
        assert_eq!(flush(&mut c, &mut state, Vec::new()).iter().map(vis_items_of).collect::<Vec<_>>(), vec![vec![3, 2]]);
        // An item leaves the client's records: the holder is resent without it.
        c.unhold(102);
        assert_eq!(flush(&mut c, &mut state, Vec::new()).iter().map(vis_items_of).collect::<Vec<_>>(), vec![vec![2]]);
        // ... and comes back.
        c.hold(Table::Obj, &vis_obj(102, 3, 1));
        assert_eq!(flush(&mut c, &mut state, Vec::new()).iter().map(vis_items_of).collect::<Vec<_>>(), vec![vec![3, 2]]);
        // A world resend forgets every record; once they are back, so is the list.
        c.reset_records();
        for o in [vis_obj(100, 1, 2), vis_obj(101, 2, 1), vis_obj(102, 3, 1)] {
            c.hold(Table::Obj, &o);
        }
        assert_eq!(flush(&mut c, &mut state, Vec::new()).iter().map(vis_items_of).collect::<Vec<_>>(), vec![vec![3, 2]]);
        // Emptied: the client is told, and the holder leaves the state.
        let out = flush(&mut c, &mut state, vec![(100, Some(vis_movable_holder(100, &[])))]);
        assert_eq!(out, vec![VisRecord::Atom { kind: VIS_OBJ, reference: 1, items: Vec::new() }]);
        assert!(state.holders.is_empty() && state.by_item.is_empty());
        // Deleted while showing something: its record is deleted on the client, which
        // drops the vis_contents with it, so nothing more is sent, and nothing is kept.
        flush(&mut c, &mut state, vec![(100, Some(vis_movable_holder(100, &[101])))]);
        c.unhold(100);
        assert!(flush(&mut c, &mut state, vec![(100, None)]).is_empty());
        assert!(state.holders.is_empty() && state.by_item.is_empty() && c.vis_sent.is_empty());
    }

    #[test]
    fn vis_records_for_turfs_stay_inside_the_cache() {
        use super::super::vis::{VisItem, VisRecord, VIS_OBJ, VIS_TURF};
        let (mut c, _peer) = loopback_client();
        c.cache = Some((0, 0, 0, 5, 5));
        c.hold(Table::Obj, &vis_obj(101, 2, 1));
        let appid = |_: u16, _: u16, _: u16| 7u32;
        let mut state = VisState::default();
        state.set(50, Some(VisHolder { place: VisPlace::Turf(1, 1, 0), items: vec![
            VisEntry::Movable(101),
            VisEntry::Turf { object: 2, cell: 2, x: 2, y: 0, z: 0 },
            // A remote turf this client has never been sent.
            VisEntry::Turf { object: 99, cell: 99, x: 9, y: 9, z: 0 },
        ] }));
        state.set(51, Some(VisHolder { place: VisPlace::Turf(8, 8, 0), items: vec![VisEntry::Movable(101)] }));
        let (out, unsent) = c.vis_records(&state, &appid);
        assert_eq!(out, vec![VisRecord::Turf { x: 1, y: 1, z: 0, appid: 7, items: vec![
            VisItem { kind: VIS_OBJ, value: 2 },
            VisItem { kind: VIS_TURF, value: 2 },
        ] }]);
        assert_eq!(unsent, 1);
        // The cache moves over the second turf: it is sent then.
        c.cache = Some((5, 5, 0, 5, 5));
        state.changed.clear();
        let (out, _) = c.vis_records(&state, &appid);
        assert_eq!(out, vec![VisRecord::Turf { x: 8, y: 8, z: 0, appid: 7, items: vec![VisItem { kind: VIS_OBJ, value: 2 }] }]);
        // Emptying a cached turf holder sends the empty record (appid 0xffff).
        state.set(51, None);
        let (out, _) = c.vis_records(&state, &appid);
        assert_eq!(out, vec![VisRecord::Turf { x: 8, y: 8, z: 0, appid: 0xffff, items: Vec::new() }]);
    }

    #[test]
    fn visibility_work_is_scoped_to_each_client_footprint() {
        let mut state = VisState::default();
        let child = 50_000;
        for z in 0..8 {
            for x in 0..128 {
                for y in 0..16 {
                    let id = u32::from(z) * 2048 + u32::from(x) * 16 + u32::from(y);
                    state.set(id, Some(VisHolder {
                        place: VisPlace::Turf(x, y, z),
                        items: vec![VisEntry::Movable(child)],
                    }));
                }
            }
        }
        state.set(child, Some(vis_movable_holder(child, &[child + 1])));
        let (mut client, _peer) = loopback_client();
        client.hold(Table::Obj, &vis_obj(child, 2, 1));
        client.hold(Table::Obj, &vis_obj(child + 1, 3, 1));
        let world = crate::net::wire::capture_world_for_tests();
        let mut checked = 0;
        for view in 0..60 {
            client.cache = Some(((view % 8) * 16, 0, view / 8, 8, 8));
            client.for_each_candidate_vis_holder(&state, |_| checked += 1);
            assert_eq!(client.reachable_vis(&world, &state).movables, HashSet::from([child, child + 1]));
            let (records, _) = client.vis_records(&state, &|_, _, _| 7);
            let turfs = records.iter().filter(|record| matches!(record, super::super::vis::VisRecord::Turf { .. }));
            assert_eq!(turfs.count(), 64);
        }
        assert_eq!(checked, 60 * (16 * 16 + 1));
        assert_eq!(state.holders.len(), 16_385);
    }

    #[test]
    fn stat_frame_follows_the_stock_grammar() {
        use crate::runtime::statpanel::{StatFrame, StatValue};
        let (mut c, _peer) = loopback_client();
        c.self_mob = Some(900);
        c.self_rec = SelfRec { reference: 4, key: 7 };
        c.identity_appid = Some(0x20);
        let obj = WireObject { pixel: [0; 4], object_id: 501, appid: 0xffff, x: 1, y: 1, z: 0, dir: 2, kind: 0x09, reference: 9, key: 1 };
        c.hold(Table::Obj, &obj);
        let frame = StatFrame {
            flags: 2 | 4 | 8,
            token: 3,
            statobj: None,
            tabs: Some(vec!["Status".into(), "Inventory".into()]),
            selected: Some(1),
            loc: Some(StatValue::Turf { cell: 0x188 }),
            rows: vec![
                ("Health".into(), StatValue::Num(1.0), 0),
                ("".into(), StatValue::Movable { object: 501, kind: 2 }, 1),
                ("Me".into(), StatValue::Movable { object: 900, kind: 3 }, 2),
                ("Unheld".into(), StatValue::Movable { object: 777, kind: 2 }, 3),
                ("L".into(), StatValue::List(vec![StatValue::Text("a".into())]), 4),
            ],
            clears: vec![6, 5],
            clears_uncounted: false,
        };
        let body = stat_frame_body(&mut c, None, &frame);
        let mut want = vec![0x0e, 3, 2, 0];
        want.extend_from_slice(b"Status\0Inventory\0");
        // Selected index, then the section-8 loc (a turf; appid 0 with no world),
        // laid out like the frame stock sends after a teleport.
        want.extend_from_slice(&[1, 0]);
        want.extend_from_slice(&[1, 0x88, 1, 0, 0, 0, 0, 0, 0]);
        want.extend_from_slice(&[5, 0]);
        want.extend_from_slice(b"Health\0");
        want.extend_from_slice(&[0x2a, 0, 0, 0x80, 0x3f, 0, 0]);
        want.extend_from_slice(b"\0");
        want.extend_from_slice(&[2, 9, 0, 0, 0, 1, 0, 0xff, 0xff, 0, 0, 1, 0]);
        want.extend_from_slice(b"Me\0");
        want.extend_from_slice(&[3, 4, 0, 0, 0, 7, 0, 0x20, 0, 0, 0, 2, 0]);
        want.extend_from_slice(b"Unheld\0");
        want.extend_from_slice(&[0, 3, 0]);
        want.extend_from_slice(b"L\0");
        want.extend_from_slice(&[0x0f, 1, 0, 6, b'a', 0, 4, 0]);
        want.extend_from_slice(&[2, 0, 6, 0, 5, 0]);
        assert_eq!(body, want);
        assert_eq!(parse_stat_tab(&[1, 0, 7, b'v', b'e', b'r', b'b', b's', 0]), Some((1, 7, Some("verbs".into()))));
        assert_eq!(parse_stat_tab(&[2, 0]), Some((2, 0, None)));
        assert_eq!(parse_stat_tab(&[2]), None);
    }

    #[test]
    fn stat_frame_keeps_text_macro_bytes() {
        use crate::runtime::statpanel::{StatFrame, StatValue};
        let (mut c, _peer) = loopback_client();
        let frame = StatFrame {
            flags: 0,
            token: 1,
            statobj: Some(StatValue::Text("\u{fffd}\u{16}Status".into())),
            tabs: Some(vec!["\u{fffd}\u{15}Tab".into()]),
            selected: None,
            loc: None,
            rows: vec![(
                "\u{fffd}\u{16}Area".into(),
                StatValue::Text("\u{fffd}\u{15}Value".into()),
                0,
            )],
            clears: Vec::new(),
            clears_uncounted: true,
        };
        let body = stat_frame_body(&mut c, None, &frame);
        const NEEDLES: [&[u8]; 4] = [
            b"\xff\x16Status\0",
            b"\xff\x15Tab\0",
            b"\xff\x16Area\0",
            b"\xff\x15Value\0",
        ];
        for needle in NEEDLES {
            assert!(body.windows(needle.len()).any(|w| w == needle),
                "missing raw marker bytes {needle:?}");
        }
    }

    #[test]
    fn connection_lookup_tracks_slot_changes_on_kick_and_reboot() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config.clone()).unwrap();
        let (mut first, _first_peer) = loopback_client();
        let (mut second, _second_peer) = loopback_client();
        first.conn_id = 1;
        first.vm_client = Some(42);
        second.conn_id = 2;
        server.push_client(first);
        server.push_client(second);
        assert_eq!(server.connection_slot(2), Some(1));
        assert!(server.disconnect_vm_client(42));
        assert_eq!(server.connection_slot(1), None);
        assert_eq!(server.connection_slot(2), Some(0));
        let links = server.into_recycled();
        let mut replacement = Server::bind(config).unwrap();
        replacement.restore_recycled(links);
        assert_eq!(replacement.connection_slot(2), Some(0));
    }

    #[test]
    fn input_refs_resolve_only_what_the_client_holds() {
        let (mut c, _peer) = loopback_client();
        c.self_mob = Some(900);
        c.self_rec = SelfRec { reference: 4, key: 7 };
        let obj = WireObject { pixel: [0; 4], object_id: 501, appid: 3, x: 1, y: 1, z: 0, dir: 2, kind: 0x09, reference: 4, key: 1 };
        let mob = WireObject { pixel: [0; 4], object_id: 502, appid: 3, x: 1, y: 1, z: 0, dir: 2, kind: 0x08, reference: 2, key: 2 };
        c.hold(Table::Obj, &obj);
        c.hold(Table::Mob, &mob);
        // Obj ref 4 and the self mob ref 4 are different atoms: lookups carry
        // the table.
        assert_eq!(c.resolve_ref(Table::Obj, 4), Some(501));
        assert_eq!(c.resolve_ref(Table::Mob, 4), Some(900));
        assert_eq!(c.resolve_ref(Table::Mob, 2), Some(502));
        // Neither a ref it was never sent nor a raw VM object id resolves.
        assert_eq!(c.resolve_ref(Table::Obj, 2), None);
        assert_eq!(c.resolve_ref(Table::Obj, 501), None);
        // A retracted record can no longer be named.
        assert_eq!(c.unhold(501), Some((Table::Obj, 4, 1)));
        assert_eq!(c.resolve_ref(Table::Obj, 4), None);
    }

    #[test]
    fn poll_bound_refs_resolve_for_verbs() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        let (reference, _) = world.refs.ensure(Table::Obj, 903);
        server.set_world(world);
        let (c, _peer) = loopback_client();
        server.push_client(c);

        // The client does not hold a map record for 903, but an atom-table poll
        // re-bound its ref. A verb that names it still needs the VM object.
        let map = server.client_ref_map(0, &[(1, reference)]);
        assert_eq!(map.get(&(Table::Obj, reference)), Some(&903));
        assert!(server.client_ref_map(0, &[(1, reference.wrapping_add(1000))]).is_empty());
    }

    #[test]
    fn verb_held_refs_include_the_clients_own_mob() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let (c, _peer) = loopback_client();
        let connection = c.conn_id;
        server.push_client(c);
        server.clients[0].self_mob = Some(900);
        server.clients[0].self_rec = SelfRec { reference: 4, key: 7 };

        let refs = server.client_held_refs(connection);
        assert_eq!(refs.get(&(Table::Mob, 4)), Some(&900));
    }

    pub(super) struct MockClient {
        pub(super) stream: TcpStream,
        reader: FrameReader,
        key: u32,
        seq: u16,
    }

    impl MockClient {
        pub(super) fn login(server: &mut Server, addr: SocketAddr) -> Self {
            let mut stream = TcpStream::connect(addr).unwrap();
            // Tests poll immediately after small writes; don't let Nagle defer them.
            stream.set_nodelay(true).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let hs = Handshake {
                proto: 516,
                field2: 276,
                field3: 0x1122_3344,
                extra1: (0x0694 << 16) | 7,
            };
            let base = session_key(&hs);
            stream.write_all(&encode_frame(C2S_HANDSHAKE, &hs.encode()).unwrap()).unwrap();
            server.poll(Duration::ZERO).unwrap();
            let mut reader = FrameReader::new();
            let reply = recv_handshake(server, &mut stream, &mut reader);
            let plain = decrypt_body(&reply.payload, base).unwrap();
            let key = login_key(base, &plain[11..]);
            let mut client = Self { stream, reader, key, seq: 7 };
            client.send(server, C2S_LOGIN, b"guest");
            client
        }

        pub(super) fn send_raw(&mut self, typ: u16, body: &[u8]) {
            self.stream.write_all(&encode_c2s(self.seq, typ, body, self.key).unwrap()).unwrap();
            self.seq += 1;
        }

        pub(super) fn send(&mut self, server: &mut Server, typ: u16, body: &[u8]) {
            self.send_raw(typ, body);
            server.poll(Duration::ZERO).unwrap();
        }

        pub(super) fn read_until(&mut self, last: u16) -> Vec<(u16, Vec<u8>)> {
            let mut out = Vec::new();
            loop {
                let f = recv_frame(&mut self.stream, &mut self.reader);
                let body = decrypt_body(&f.payload, self.key).unwrap();
                let done = f.typ == last;
                out.push((f.typ, body));
                if done {
                    return out;
                }
            }
        }

        fn nothing_pending(&mut self) -> bool {
            if self.reader.next().unwrap().is_some() {
                return false;
            }
            self.stream.set_read_timeout(Some(Duration::from_millis(150))).unwrap();
            let mut buf = [0u8; 64];
            let quiet = self.stream.read(&mut buf).is_err();
            self.stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            quiet
        }
    }

    #[test]
    fn reboot_releases_active_and_queued_resource_payloads() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let listener = WorldListener::bind(config.listen).unwrap();
        let mut server = Server::with_listener(config, listener).unwrap();
        let (mut client, _peer) = loopback_client();
        let bytes: Arc<[u8]> = vec![42; 256].into();
        let file = || Transfer::new_file(256, bytes.clone(), Instant::now());
        client.insert_transfer(1, file());
        client.waiting_offers.push_back((2, vec![], file()));
        assert_eq!(Arc::strong_count(&bytes), 3);
        server.push_client(client);
        server.notify_reboot();
        assert_eq!(Arc::strong_count(&bytes), 1);
        assert_eq!(server.clients[0].pushed_transfer_bytes, 0);
        let links = server.into_recycled();
        assert!(links.clients[0].transfers.is_empty());
        assert!(links.clients[0].waiting_offers.is_empty());
    }

    #[test]
    fn reboot_preserves_partial_frames_and_the_read_cursor() {
        let packet = encode_c2s(7, C2S_KEEPALIVE, &[], 123).unwrap();
        for split in 1..packet.len() {
            let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
            let listener = WorldListener::bind(config.listen).unwrap();
            let mut server = Server::with_listener(config.clone(), listener.clone()).unwrap();
            let (mut client, mut peer) = loopback_client();
            client.stream.set_nonblocking(true).unwrap();
            peer.set_nodelay(true).unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            client.phase = Phase::Active;
            client.key = Some(123);
            client.reader.set_mode(C2sMode::Sequenced);
            // Keep both a consumed frame and a partial next frame in the buffer.
            client.reader.feed(&packet);
            client.reader.feed(&packet[..split]);
            assert!(client.reader.next().unwrap().is_some());
            assert_eq!(client.reader.inner.buffered(), split);
            server.push_client(client);
            server.notify_reboot();
            let links = server.into_recycled();
            let mut server = Server::with_listener(config, listener).unwrap();
            server.restore_recycled(links);
            assert_eq!(server.clients[0].reader.inner.pos, packet.len());
            assert_eq!(server.clients[0].reader.inner.buffered(), split);

            peer.write_all(&packet[split..]).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                server.poll(Duration::from_millis(1)).unwrap();
                if server.clients.is_empty() || server.clients[0].reader.inner.buffered() == 0
                    || Instant::now() >= deadline
                {
                    break;
                }
            }
            assert_eq!(server.clients.len(), 1, "split at byte {split}");
            assert_eq!(server.clients[0].reader.inner.buffered(), 0, "split at byte {split}");
            let mut received = FrameReader::new();
            let reboot = recv_frame(&mut peer, &mut received);
            assert_eq!(reboot.typ, 0x001e);
            let keepalive = recv_frame(&mut peer, &mut received);
            assert_eq!(keepalive.typ, S2C_KEEPALIVE, "split at byte {split}");
            assert_eq!(decrypt_body(&keepalive.payload, 123).unwrap(), Vec::<u8>::new());
        }
    }

    #[test]
    fn existing_client_keeps_its_connection_when_the_listener_changes() {
        let listener = WorldListener::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let mut server = Server::with_listener(ServerConfig::default(), listener.clone()).unwrap();
        let old_address = listener.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, old_address);

        let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = occupied.local_addr().unwrap();
        assert!(listener.change_port(Some(u32::from(address.port()))).is_err());
        assert_eq!(server.local_addr(), None);
        assert!(TcpStream::connect(old_address).is_err());
        client.send(&mut server, C2S_KEEPALIVE, &[]);
        client.read_until(S2C_KEEPALIVE);

        drop(occupied);
        assert_eq!(listener.change_port(Some(u32::from(address.port()))).unwrap(), address.port());
        assert_eq!(server.local_addr(), Some(address));
        let _new_client = TcpStream::connect(address).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.clients.len() < 2 && Instant::now() < deadline {
            server.poll(Duration::from_millis(1)).unwrap();
        }
        assert_eq!(server.clients.len(), 2);
        client.send(&mut server, C2S_KEEPALIVE, &[]);
        client.read_until(S2C_KEEPALIVE);
    }

    #[test]
    fn two_clients_get_their_own_self_records_and_see_each_other() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        // As `from_vm` registers them: the boot obj and the preview's mob slot.
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let mut b = MockClient::login(&mut server, addr);
        // Without resources the client asks for the world straight away; the
        // burst waits until the VM has placed each client's mob.
        assert!(server.clients.iter().all(|c| c.pending_world && !c.sent_refresh));
        let (conn_a, conn_b) = (server.clients[0].conn_id, server.clients[1].conn_id);
        let target = |mob: u32, x: u16| ViewTarget { mob, eye: mob, pos: Some((x, 5, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn_a, target(900, 4), None));
        assert!(server.bind_target(conn_b, target(901, 6), None));
        server.poll(Duration::ZERO).unwrap();
        let burst_a = a.read_until(S2C_STAT_PANEL);
        let burst_b = b.read_until(S2C_STAT_PANEL);
        let self_ref = |frames: &[(u16, Vec<u8>)]| {
            frames.iter().find(|(t, _)| *t == S2C_SELFREF).and_then(|(_, b)| le32(b)).unwrap()
        };
        let (ref_a, ref_b) = (self_ref(&burst_a), self_ref(&burst_b));
        assert_ne!(ref_a, ref_b, "every client needs its own self record");
        assert_ne!(ref_a, 0, "mob ref 0 belongs to the boot preview");
        // Each client's 0x0009 binds its own ref, not ref 0.
        let bind = |frames: &[(u16, Vec<u8>)]| {
            frames.iter().find(|(t, _)| *t == S2C_REFBIND).and_then(|(_, b)| le32(b)).unwrap()
        };
        assert_eq!(bind(&burst_a), ref_a);
        assert_eq!(bind(&burst_b), ref_b);

        // A's mob walks onto the map next to B: B gets a mob-table record for
        // it (a header-less 0x0007), A gets nothing for its own mob.
        let (reference, key) = server.world.as_mut().unwrap().refs.ensure(Table::Mob, 900);
        assert_eq!(reference, ref_a);
        server.world.as_mut().unwrap().objects.insert(WireObject { pixel: [0; 4],
            object_id: 900, appid: 3, x: 5, y: 5, z: 0, dir: 2, kind: 0x08, reference, key,
        });
        server.changed_objects.push(900);
        server.flush_object_deltas();
        server.poll(Duration::ZERO).unwrap();
        let seen = b.read_until(S2C_WORLDSTATE);
        let (_, body) = seen.last().unwrap();
        assert_eq!(body[0], 1, "a mob update carries no eye prologue (flags 1, as dd.exe sends)");
        // [flags 1][new 0][pos 1][ref u32][key u16][x y z]
        assert_eq!(&body[1..3], &[0, 1]);
        assert_eq!(&body[3..7], &ref_a.to_le_bytes());
        assert_eq!(&body[7..9], &key.to_le_bytes());
        assert!(a.nothing_pending(), "a client's own mob is not sent back as another mob");
        // B may now name A's mob; A cannot name B's, which it was never sent.
        assert_eq!(server.clients[1].resolve_ref(Table::Mob, ref_a), Some(900));
        assert_eq!(server.clients[0].resolve_ref(Table::Mob, ref_b), None);

        // A's mob leaves B's cache: B gets an OffView record with the same key.
        server.world.as_mut().unwrap().objects.update(900, |o| o.x = 200);
        server.changed_objects.push(900);
        server.flush_object_deltas();
        server.poll(Duration::ZERO).unwrap();
        let gone = b.read_until(S2C_WORLDSTATE);
        let (_, body) = gone.last().unwrap();
        assert_eq!(&body[3..7], &ref_a.to_le_bytes());
        assert_eq!(&body[7..9], &key.to_le_bytes());
        assert_eq!(&body[9..13], &[0xff; 4]);
        assert_eq!(server.clients[1].resolve_ref(Table::Mob, ref_a), None);
    }

    #[test]
    fn walking_recentres_the_map_cache_and_carries_vision_changes() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.width = 60;
        world.height = 60;
        world.turf_ids = vec![1; 3600];
        world.turf_appids = vec![2; 3600];
        world.turf_area_index = vec![0; 3600];
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((20, 20, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let types = |frames: &[(u16, Vec<u8>)]| frames.iter().map(|(t, _)| *t).collect::<Vec<_>>();
        // Four tiles east is inside DD's slack: no turf message.
        for x in 21..=24 {
            assert!(server.apply_moved_to(conn, 900, (x, 20, 0), 4));
            server.poll(Duration::ZERO).unwrap();
            let frames = a.read_until(S2C_WORLDSTATE);
            assert!(!types(&frames).contains(&S2C_MAPGRID_DELTA), "step to {x}");
        }
        // The fifth recentres it: an incremental 0x0014 and its 0x0020, ahead
        // of the world state. The mob's see_invisible changed meanwhile, so
        // the movement frame carries it in the vision sub-block.
        server.clients[0].view.as_mut().unwrap().eye_state.see_invisible = 25;
        assert!(server.apply_moved_to(conn, 900, (25, 20, 0), 4));
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_WORLDSTATE);
        let t = types(&frames);
        let at = |typ| t.iter().position(|&x| x == typ).unwrap();
        assert!(at(S2C_MAPGRID_DELTA) < at(S2C_TURFGRID) && at(S2C_TURFGRID) < at(S2C_WORLDSTATE));
        let (_, state) = frames.last().unwrap();
        // 0x03 x axis, 0x08 the view origin moved, 0x80 the vision sub-block;
        // the origin also went out in a 0x0008 header just before.
        assert_eq!(state[0], 0x8b);
        let (typ, origin) = &frames[frames.len() - 2];
        assert_eq!((*typ, origin[0]), (S2C_INVIEW, 0x03));
        assert!(state.windows(2).any(|w| w == [0x02, 25]));
        let (_, map) = &frames[at(S2C_MAPGRID_DELTA)];
        let world = server.world.as_ref().unwrap();
        let (ox, oy, _, _) = world.cache_rect(25, 20, world.viewport());
        assert_eq!(&map[..6], &[ox as u8, 0, oy as u8, 0, 0, 0]);
        assert_eq!(server.clients[0].cache_centre, Some((25, 20, 0)));
        // The next step is back inside the slack around the new centre.
        assert!(server.apply_moved_to(conn, 900, (26, 20, 0), 4));
        server.poll(Duration::ZERO).unwrap();
        assert!(!types(&a.read_until(S2C_WORLDSTATE)).contains(&S2C_MAPGRID_DELTA));
    }

    /// The 0x08/0x10 origin words of a `0x0007` carrying the eye block.
    fn worldstate_origin(body: &[u8]) -> (Option<u16>, Option<u16>) {
        let flags = body[0];
        let mut at = 1 + if flags & 0x02 != 0 { 4 } else { 0 } + if flags & 0x04 != 0 { 4 } else { 0 } + 22;
        let mut word = |bit: u8| {
            (flags & bit != 0).then(|| {
                let v = u16::from_le_bytes([body[at], body[at + 1]]);
                at += 2;
                v
            })
        };
        let x = word(0x08);
        (x, word(0x10))
    }

    #[test]
    fn teleports_send_and_record_the_clamped_view_origin() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.width = 60;
        world.height = 60;
        world.turf_ids = vec![1; 3600];
        world.turf_appids = vec![2; 3600];
        world.turf_area_index = vec![0; 3600];
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((20, 20, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let clamped = |server: &Server, x, y| {
            let world = server.world.as_ref().unwrap();
            world.view_origin_clamped(x, y, server.clients[0].viewport_in(world)).unwrap()
        };
        let last_two = |frames: &[(u16, Vec<u8>)]| {
            let n = frames.len();
            assert_eq!(frames[n - 1].0, S2C_WORLDSTATE);
            (frames[n - 2].clone(), frames[n - 1].1.clone())
        };

        // A y-only teleport: the y axis and the y origin, in both frames.
        server.teleport_own_mob(900, (20, 40, 0), true);
        server.poll(Duration::ZERO).unwrap();
        let ((typ, header), state) = last_two(&a.read_until(S2C_WORLDSTATE));
        let (_, oy) = clamped(&server, 20, 40);
        assert_eq!((typ, header[0]), (S2C_INVIEW, 0x05));
        assert_eq!(&header[1..3], &oy.to_le_bytes());
        assert_eq!(state[0] & 0x1e, 0x14, "y axis and y origin only");
        assert_eq!(worldstate_origin(&state), (None, Some(oy)));
        assert_eq!(server.clients[0].view_origin_sent, clamped(&server, 20, 40));

        // East steps then move only the x origin: y is already current.
        assert!(server.apply_moved_to(conn, 900, (21, 40, 0), 4));
        server.poll(Duration::ZERO).unwrap();
        let ((typ, header), state) = last_two(&a.read_until(S2C_WORLDSTATE));
        let (ox, _) = clamped(&server, 21, 40);
        assert_eq!((typ, header[0]), (S2C_INVIEW, 0x03));
        assert_eq!(state[0] & 0x1e, 0x0a);
        assert_eq!(worldstate_origin(&state), (Some(ox), None));

        // Near the right edge the origin both frames carry is the clamped one.
        server.teleport_own_mob(900, (58, 40, 0), true);
        server.poll(Duration::ZERO).unwrap();
        let ((typ, header), state) = last_two(&a.read_until(S2C_WORLDSTATE));
        let (ox, _) = clamped(&server, 58, 40);
        assert!(ox < 58 - 7, "clamped to the world edge");
        assert_eq!((typ, header[0]), (S2C_INVIEW, 0x03));
        assert_eq!(&header[1..3], &ox.to_le_bytes());
        assert_eq!(worldstate_origin(&state), (Some(ox), None));
        assert_eq!(server.clients[0].view_origin_sent, clamped(&server, 58, 40));

        // A west step that keeps the clamped origin sends no origin at all.
        assert!(server.apply_moved_to(conn, 900, (57, 40, 0), 8));
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_WORLDSTATE);
        assert!(!frames.iter().any(|(t, _)| *t == S2C_INVIEW));
        assert_eq!(frames.last().unwrap().1[0] & 0x18, 0);
    }

    #[test]
    fn perspective_config_tracks_vm_changes() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let login = a.read_until(S2C_CLIENT_READY);
        let cfg = login.iter().find(|(t, _)| *t == S2C_CONFIG).unwrap().1.clone();
        let flags = |b: &[u8]| u32::from_le_bytes(b[12..16].try_into().unwrap());
        assert_eq!(flags(&cfg) & 0x0800_0000, 0);
        assert!(!server.clients[0].perspective_sent);

        server.sync_perspective(0, true);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_CONFIG);
        let eye_cfg = &frames.last().unwrap().1;
        assert_eq!(flags(eye_cfg), flags(&cfg) | 0x0800_0000);
        assert_eq!(eye_cfg[20], cfg[20], "the link-local byte survives the patch");
        assert!(server.clients[0].perspective_sent);

        server.sync_perspective(0, false);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_CONFIG);
        let mob_cfg = &frames.last().unwrap().1;
        assert_eq!(flags(mob_cfg), flags(&cfg));
        assert!(!server.clients[0].perspective_sent);

        server.sync_perspective(0, false);
        server.poll(Duration::ZERO).unwrap();
        assert!(a.nothing_pending());
    }

    #[test]
    fn south_facing_east_step_sends_the_x_axis() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        server.set_world(crate::net::wire::capture_world_for_tests());
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget {
            mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true,
        };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);

        assert!(server.apply_moved_to(conn, 900, (6, 5, 0), 2));
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_WORLDSTATE);
        let state = &frames.last().unwrap().1;
        assert_eq!(state[0] & 0x06, 0x02, "x movement uses x even while facing south");
        assert_eq!(state[0] & 0x01, 0x01);
    }

    fn anim_input(object: u32, steps: &[(u64, &[u8], &[u8])]) -> super::super::animate::AnimInput {
        let calls: Vec<_> = steps.iter().map(|&(uid, from, to)| (uid, uid, false, from, to)).collect();
        anim_input_calls(object, &calls)
    }

    fn anim_input_calls(object: u32, steps: &[(u64, u64, bool, &[u8], &[u8])])
        -> super::super::animate::AnimInput
    {
        use super::super::animate::{AnimInput, AnimStepInput};
        let body = |tail: &[u8]| {
            let mut b = vec![0u8; 4];
            b.extend_from_slice(tail);
            b
        };
        AnimInput {
            object,
            steps: steps.iter().map(|&(uid, call_id, continued, from, to)| AnimStepInput {
                uid,
                call_id,
                continued,
                from: Some(body(from)),
                to: Some(body(to)),
                step: WireAnimStep {
                    from: 0xffff, to: 0xffff, time: 5.0, loops: 1, easing: 0, flags: 0,
                    start: 10.0, seq: uid as u16, tag: 0, command: None, slice: 0.0,
                },
                // These synthetic steps are already over, so their looks may
                // be recycled as the animation tests expect.
                retain_until: 0.0,
            }).collect(),
            send: true,
            immediate: false,
        }
    }

    fn image_anim_input_calls(object: u32, steps: &[(u64, u64, bool, &[u8], &[u8])])
        -> super::super::animate::AnimInput
    {
        let mut input = anim_input_calls(object, steps);
        input.immediate = true;
        input
    }

    fn appearances(frames: &[(u16, Vec<u8>)]) -> Vec<(u32, Vec<u8>)> {
        frames.iter()
            .filter(|(t, _)| *t == S2C_APPEARANCE)
            .map(|(_, b)| (le32(b).unwrap(), b[4..].to_vec()))
            .collect()
    }

    /// A record naming overlay/underlay members: id `id`, `icon_state` `state`.
    fn layered_body(id: u32, state: &str, overlays: Vec<u32>, underlays: Vec<u32>) -> Vec<u8> {
        let mut record = super::super::appearance::AppearanceRecord::template(world::APP_OBSTACLE).unwrap();
        record.id = id;
        record.icon_state = state.to_string();
        record.overlays = overlays;
        record.underlays = underlays;
        record.encode([32, 32])
    }

    #[test]
    fn own_mob_and_screen_records_go_out_after_their_overlay_members() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        // Members are interned into the scene, as `LiveOverlays` does; one has
        // its own overlay, which must go out before it.
        let world = server.world.as_mut().unwrap();
        // As `from_vm` reserves them (the capture fixture does not).
        let boot: Vec<u32> = world.appearances.keys().copied().chain([world.player.appid]).collect();
        world.appids.reserve_boot(boot);
        let (inner, _, _) = world.intern_appearance(layered_body(0, "inner", vec![], vec![]));
        let (over, _, _) = world.intern_appearance(layered_body(0, "over", vec![inner], vec![]));
        let (under, _, _) = world.intern_appearance(layered_body(0, "under", vec![], vec![]));
        let player = world.player.appid;
        let mob = layered_body(player, "body", vec![over, 0xffff], vec![under]);
        assert!(server.set_player_identity(conn, 900, player, &mob));
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_REFBIND);
        let ids: Vec<u32> = appearances(&frames).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec![inner, over, under, player]);
        // The same members are not sent twice; a new screen object naming one
        // of them and a new member sends only the new member, then the object.
        let world = server.world.as_mut().unwrap();
        let (badge, _, _) = world.intern_appearance(layered_body(0, "badge", vec![], vec![]));
        let hud_id = world.alloc_appid();
        let hud = WireHud {
            appearances: vec![(hud_id, layered_body(hud_id, "screen", vec![badge, over], vec![]))],
            placements: vec![crate::net::wire::WireHudPlacement { object_id: 777, ref_id: 40, key: 1, ver: 1, appid: hud_id, kind: 2, icon: 0xffff }],
        };
        assert!(server.update_client_hud(conn, hud));
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_HUD);
        let ids: Vec<u32> = appearances(&frames).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec![badge, hud_id]);
    }

    #[test]
    fn animate_frames_resend_recycled_appearances_and_follow_new_records() {
        use super::super::animate::S2C_ANIMATE;
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        // An obj next to the client's mob, which the client then holds as a record.
        let place = |server: &mut Server, object: u32, x: u16| {
            let world = server.world.as_mut().unwrap();
            let (reference, key) = world.refs.ensure(Table::Obj, object);
            world.objects.insert(WireObject { pixel: [0; 4],
                object_id: object, appid: 3, x, y: 5, z: 0, dir: 2, kind: 0x09, reference, key,
            });
            server.changed_objects.push(object);
            server.flush_object_deltas();
            (reference, key)
        };
        let (reference, key) = place(&mut server, 950, 6);
        server.send_animation_frames(Vec::new(), 10.0);
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_INVIEW);
        assert!(a.nothing_pending(), "an object with no animation gets no frame");

        // Frame 1: X -> Y. Both bodies go out before the frame, which names the record.
        server.send_animation_frames(vec![anim_input(950, &[(1, b"X", b"Y")])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_ANIMATE);
        let first = appearances(&frames);
        assert_eq!(first.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(), vec![b"X".to_vec(), b"Y".to_vec()]);
        let anim = &frames.last().unwrap().1;
        assert_eq!(anim[0], 2);
        assert_eq!(&anim[1..5], &reference.to_le_bytes());
        assert_eq!(&anim[5..7], &key.to_le_bytes());
        let old_ids: Vec<u32> = first.iter().map(|(id, _)| *id).collect();

        // Frame 2 replaces the step: P and Q get new ids, X and Y's are released.
        server.send_animation_frames(vec![anim_input(950, &[(2, b"P", b"Q")])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        let second = appearances(&a.read_until(S2C_ANIMATE));
        assert_eq!(second.len(), 2);
        assert!(second.iter().all(|(id, _)| !old_ids.contains(id)));

        // Frame 3 interns a new body into a recycled id: the client already has
        // that id with X or Y, so the new body must be sent again.
        server.send_animation_frames(vec![anim_input(950, &[(3, b"R", b"R")])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        let third = appearances(&a.read_until(S2C_ANIMATE));
        assert_eq!(third.len(), 1);
        assert!(old_ids.contains(&third[0].0), "the id is recycled");
        assert_eq!(third[0].1, b"R".to_vec());

        // A kept step (same uid) reuses its ids: no appearance is sent again.
        server.send_animation_frames(vec![anim_input(950, &[(3, b"", b"")])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        let again = a.read_until(S2C_ANIMATE);
        assert!(appearances(&again).is_empty());

        // An empty list stops the animation: a 14-byte frame with no steps.
        server.send_animation_frames(vec![anim_input(950, &[])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        let stop = a.read_until(S2C_ANIMATE);
        let body = &stop.last().unwrap().1;
        assert_eq!(body.len(), 14);
        assert_eq!(&body[12..14], &[0, 0]);

        // An object animated out of view is sent its list when it comes into view,
        // with the delay measured from the send time.
        let world = server.world.as_mut().unwrap();
        let (far_ref, _) = world.refs.ensure(Table::Obj, 951);
        world.objects.insert(WireObject { pixel: [0; 4],
            object_id: 951, appid: 3, x: 200, y: 5, z: 0, dir: 2, kind: 0x09, reference: far_ref, key: 1,
        });
        // The step was made by a continued call, but a replay after entering view
        // sends the whole list as a fresh frame.
        server.send_animation_frames(vec![anim_input_calls(951, &[(4, 4, true, b"S", b"T")])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        assert!(a.nothing_pending(), "nobody holds the object yet");
        server.world.as_mut().unwrap().objects.update(951, |o| o.x = 7);
        server.changed_objects.push(951);
        server.flush_object_deltas();
        server.send_animation_frames(Vec::new(), 12.0);
        server.poll(Duration::ZERO).unwrap();
        let late = a.read_until(S2C_ANIMATE);
        assert_eq!(appearances(&late).iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(), vec![b"S".to_vec(), b"T".to_vec()]);
        let body = &late.last().unwrap().1;
        assert_eq!(&body[1..5], &far_ref.to_le_bytes());
        assert_eq!(body[11], 1, "a replay is fresh");
        assert_eq!(f32::from_le_bytes(body[7..11].try_into().unwrap()), -2.0);
    }

    #[test]
    fn animate_image_modify_is_sent_before_its_calls_frame() {
        use super::super::animate::S2C_ANIMATE;
        use super::super::images::{WireImage, S2C_IMAGE_MODIFY};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let world = server.world.as_mut().unwrap();
        let (reference, key) = world.refs.ensure(Table::Obj, 954);
        world.objects.insert(WireObject { pixel: [0; 4], object_id: 954, appid: 3,
            x: 6, y: 5, z: 0, dir: 2, kind: 0x09, reference, key });
        server.changed_objects.push(954);
        server.flush_object_deltas();
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_INVIEW);
        let (appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x55]);
        let mut updates = HashMap::new();
        updates.insert(77u64, vec![(conn, WireImage {
            object: 954, image_id: 12, appid, loc_kind: 7, loc_id: 0, vis: Vec::new(),
        })]);
        let calls = [(1, 77, false, b"F".as_slice(), b"G".as_slice())];
        server.send_animation_frames_with(
            vec![image_anim_input_calls(954, &calls)], 9.5, 10.0, &updates,
        );
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_ANIMATE);
        let types: Vec<u16> = frames.iter().map(|(typ, _)| *typ).collect();
        let modify = types.iter().position(|&typ| typ == S2C_IMAGE_MODIFY).unwrap();
        let animate = types.iter().position(|&typ| typ == S2C_ANIMATE).unwrap();
        assert!(modify < animate, "the look must change before the fade starts: {types:?}");
    }

    #[test]
    fn animate_image_modifies_are_interleaved_per_call() {
        use super::super::animate::S2C_ANIMATE;
        use super::super::images::{WireImage, S2C_IMAGE_MODIFY};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let world = server.world.as_mut().unwrap();
        let (reference, key) = world.refs.ensure(Table::Obj, 954);
        world.objects.insert(WireObject { pixel: [0; 4], object_id: 954, appid: 3,
            x: 6, y: 5, z: 0, dir: 2, kind: 0x09, reference, key });
        server.changed_objects.push(954);
        server.flush_object_deltas();
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_INVIEW);
        let (app1, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x55]);
        let (app2, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x66]);
        let mut updates = HashMap::new();
        updates.insert(77u64, vec![(conn, WireImage {
            object: 954, image_id: 12, appid: app1, loc_kind: 7, loc_id: 0, vis: Vec::new(),
        })]);
        updates.insert(78u64, vec![(conn, WireImage {
            object: 954, image_id: 12, appid: app2, loc_kind: 7, loc_id: 0, vis: Vec::new(),
        })]);
        let calls = [
            (1, 77, false, b"F".as_slice(), b"G".as_slice()),
            (2, 78, false, b"G".as_slice(), b"H".as_slice()),
        ];
        server.send_animation_frames_with(
            vec![image_anim_input_calls(954, &calls)], 9.5, 10.0, &updates,
        );
        server.poll(Duration::ZERO).unwrap();
        let first = a.read_until(S2C_ANIMATE);
        let second = a.read_until(S2C_ANIMATE);
        let types: Vec<u16> = first.into_iter().chain(second).map(|(typ, _)| typ)
            .filter(|typ| *typ == S2C_IMAGE_MODIFY || *typ == S2C_ANIMATE)
            .collect();
        assert_eq!(types, vec![
            S2C_IMAGE_MODIFY, S2C_ANIMATE, S2C_IMAGE_MODIFY, S2C_ANIMATE,
        ], "each look change must precede its own call's frame: {types:?}");
    }

    #[test]
    fn image_change_refreshes_empty_obj_and_mob_tables() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);

        server.send_map_table_refresh(HashSet::from([conn]));
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_WORLDSTATE);
        let n = frames.len();
        assert!(n >= 2, "expected the refresh pair: {frames:?}");
        assert_eq!(frames[n - 2].0, S2C_INVIEW);
        assert_eq!(frames[n - 2].1.as_slice(), &super::EMPTY_TABLE_BODY);
        assert_eq!(frames[n - 1].0, S2C_WORLDSTATE);
        assert_eq!(frames[n - 1].1.as_slice(), &super::EMPTY_TABLE_BODY);
    }

    #[test]
    fn newer_image_create_waits_for_older_animation_frame() {
        use super::super::animate::S2C_ANIMATE;
        use super::super::images::{Out, WireImage, S2C_IMAGE_CREATE};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let world = server.world.as_mut().unwrap();
        let (reference, key) = world.refs.ensure(Table::Obj, 954);
        world.objects.insert(WireObject { pixel: [0; 4], object_id: 954, appid: 3,
            x: 6, y: 5, z: 0, dir: 2, kind: 0x09, reference, key });
        server.changed_objects.push(954);
        server.flush_object_deltas();
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_INVIEW);
        let (appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x77]);
        server.pending_image_frames.push(super::PendingImageFrame {
            order: 20,
            conn,
            frame: Out::Create { image: WireImage {
                object: 955, image_id: 13, appid, loc_kind: 7, loc_id: 0, vis: Vec::new(),
            }, flush: Vec::new() },
            children: Vec::new(),
            retracted: Vec::new(),
        });
        let calls = [(1, 10, false, b"F".as_slice(), b"G".as_slice())];
        server.send_animation_frames_with(
            vec![anim_input_calls(954, &calls)], 9.5, 10.0, &HashMap::new(),
        );
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_IMAGE_CREATE);
        let types: Vec<u16> = frames.iter().map(|(typ, _)| *typ)
            .filter(|typ| *typ == S2C_ANIMATE || *typ == S2C_IMAGE_CREATE)
            .collect();
        assert_eq!(types, vec![S2C_ANIMATE, S2C_IMAGE_CREATE],
            "an older fade must reach the client before a newer image: {types:?}");
    }

    #[test]
    fn image_vis_children_follow_their_image_frame() {
        use super::super::images::{Out, WireImage, S2C_IMAGE_CREATE};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let (appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x77]);
        let (child_appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x88]);
        let (reference, key) = server.world.as_mut().unwrap().refs.ensure(Table::Obj, 954);
        server.pending_image_frames.push(super::PendingImageFrame {
            order: 20,
            conn,
            frame: Out::Create { image: WireImage {
                object: 955, image_id: 13, appid, loc_kind: 7, loc_id: 0, vis: vec![(2, reference)],
            }, flush: Vec::new() },
            children: vec![WireObject { pixel: [0; 4], object_id: 954, appid: child_appid,
                x: 0xffff, y: 0xffff, z: 0xffff, dir: 2, kind: 0x09, reference, key }],
            retracted: Vec::new(),
        });
        server.flush_image_frames();
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_INVIEW);
        let types: Vec<u16> = frames.iter().map(|(typ, _)| *typ).collect();
        let image = types.iter().position(|&t| t == S2C_IMAGE_CREATE).unwrap();
        // The first appearance is the image's own; the child's follows the frame.
        let appearance = types.iter().enumerate()
            .find(|&(i, t)| i > image && *t == S2C_APPEARANCE)
            .map(|(i, _)| i).expect("child appearance after image frame");
        let record = types.iter().position(|&t| t == S2C_INVIEW).unwrap();
        assert!(image < appearance && appearance < record,
            "the image must name its child before the child's record: {types:?}");
    }

    #[test]
    fn animation_before_image_child_publication_replays_to_the_new_holder() {
        use super::super::animate::S2C_ANIMATE;
        use super::super::images::{Out, WireImage, S2C_IMAGE_CREATE};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let (appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x77]);
        let (child_appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x88]);
        let (reference, key) = server.world.as_mut().unwrap().refs.ensure(Table::Obj, 954);
        // TG calls animate() in SetElement(), before show_to() publishes the
        // holder image and its vis_contents children. The child cannot be named
        // by the first frame, so it needs the cached list when its record lands.
        server.pending_image_frames.push(super::PendingImageFrame {
            order: 20,
            conn,
            frame: Out::Create { image: WireImage {
                object: 955, image_id: 13, appid, loc_kind: 7, loc_id: 0, vis: vec![(2, reference)],
            }, flush: Vec::new() },
            children: vec![WireObject { pixel: [0; 4], object_id: 954, appid: child_appid,
                x: 0xffff, y: 0xffff, z: 0xffff, dir: 2, kind: 0x09, reference, key }],
            retracted: Vec::new(),
        });
        server.send_animation_frames_with(
            vec![anim_input(954, &[(1, b"F", b"G")])], 9.5, 10.0, &HashMap::new(),
        );
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_ANIMATE);
        let types: Vec<u16> = frames.iter().map(|(typ, _)| *typ).collect();
        let image = types.iter().position(|&t| t == S2C_IMAGE_CREATE).unwrap();
        let record = types.iter().position(|&t| t == S2C_INVIEW).unwrap();
        assert!(image < record,
            "the image must name its child before the child's record: {types:?}");
        let animate = types.iter().rposition(|&t| t == S2C_ANIMATE)
            .expect("the new holder must get the cached animation list");
        assert!(record < animate,
            "the child record must be published before its animation: {types:?}");
    }

    #[test]
    fn image_delete_retracts_orphaned_vis_children() {
        use super::super::images::{Out, WireImage, S2C_IMAGE_DELETE};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let (child_appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x88]);
        let (reference, key) = server.world.as_mut().unwrap().refs.ensure(Table::Obj, 954);
        let child = WireObject { pixel: [0; 4], object_id: 954, appid: child_appid,
            x: 0xffff, y: 0xffff, z: 0xffff, dir: 2, kind: 0x09, reference, key };
        server.clients[0].hold(Table::Obj, &child);
        server.clients[0].image_children.insert(954, (Table::Obj, reference));
        server.pending_image_frames.push(super::PendingImageFrame {
            order: 20,
            conn,
            frame: Out::Delete(vec![WireImage {
                object: 955, image_id: 13, appid: 7, loc_kind: 7, loc_id: 0,
                vis: vec![(2, reference)],
            }]),
            children: Vec::new(),
            retracted: vec![super::ImageRetraction {
                object: 954, table: Table::Obj, reference, key,
            }],
        });
        server.flush_image_frames();
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_INVIEW);
        let delete = frames.iter().position(|(typ, _)| *typ == S2C_IMAGE_DELETE).unwrap();
        let record = frames.iter().position(|(typ, _)| *typ == S2C_INVIEW).unwrap();
        assert!(delete < record, "the retraction must follow the 0x0034: {frames:?}");
        assert_eq!(frames[delete].1, [13, 0, 0, 0]);
        assert_eq!(frames[record].1,
            WireWorld::delete_frames(Table::Obj, &[(reference, key)]).remove(0).1);
        assert!(!server.clients[0].held_by_object.contains_key(&954));
    }

    #[test]
    fn image_child_stays_when_a_later_image_still_names_it() {
        use super::super::images::{Out, WireImage, S2C_IMAGE_DELETE};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let (child_appid, _, _) = server.world.as_mut().unwrap().intern_appearance(vec![0, 0, 0, 0, 0x88]);
        let (reference, key) = server.world.as_mut().unwrap().refs.ensure(Table::Obj, 954);
        let child = WireObject { pixel: [0; 4], object_id: 954, appid: child_appid,
            x: 0xffff, y: 0xffff, z: 0xffff, dir: 2, kind: 0x09, reference, key };
        server.clients[0].hold(Table::Obj, &child);
        server.clients[0].image_children.insert(954, (Table::Obj, reference));
        server.pending_image_frames.push(super::PendingImageFrame {
            order: 20,
            conn,
            frame: Out::Delete(vec![WireImage {
                object: 955, image_id: 13, appid: 7, loc_kind: 7, loc_id: 0,
                vis: vec![(2, reference)],
            }]),
            children: Vec::new(),
            retracted: Vec::new(),
        });
        server.flush_image_frames();
        let desired = HashMap::from([(conn, HashMap::from([(954, (Table::Obj, reference))]))]);
        server.reconcile_image_children(&desired);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_IMAGE_DELETE);
        assert_eq!(frames.len(), 1);
        assert!(a.nothing_pending(), "a child still named by an image must not be retracted");
        assert!(server.clients[0].held_by_object.contains_key(&954));
    }

    #[test]
    fn atom_animation_flushes_the_complete_chain_and_tick_delay() {
        use super::super::animate::S2C_ANIMATE;
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let mut world = crate::net::wire::capture_world_for_tests();
        world.refs.assign(Table::Obj, 1, 0, 1);
        world.refs.reserve(Table::Mob, 0, 2);
        server.set_world(world);
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2,
            view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);
        let (reference, _) = {
            let world = server.world.as_mut().unwrap();
            let (reference, key) = world.refs.ensure(Table::Obj, 952);
            world.objects.insert(WireObject { pixel: [0; 4], object_id: 952, appid: 3,
                x: 6, y: 5, z: 0, dir: 2, kind: 0x09, reference, key });
            (reference, key)
        };
        server.changed_objects.push(952);
        server.flush_object_deltas();
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_INVIEW);

        // Three calls on an atom coalesce into one fresh complete chain.
        let calls = [(1, 10, false, b"A".as_slice(), b"B".as_slice()),
                     (2, 11, true, b"B".as_slice(), b"C".as_slice()),
                     (3, 12, true, b"C".as_slice(), b"D".as_slice())];
        server.send_animation_frames(vec![anim_input_calls(952, &calls)], 9.5);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_ANIMATE);
        let anims: Vec<_> = frames.iter().filter(|(typ, _)| *typ == S2C_ANIMATE).collect();
        assert_eq!(anims.len(), 1);
        let body = &anims[0].1;
        assert_eq!(&body[1..5], &reference.to_le_bytes());
        assert_eq!(body[11], 1, "the complete chain replaces the cached list");
        assert_eq!(u16::from_le_bytes([body[12], body[13]]), 3, "all steps in one frame");
        assert_eq!(f32::from_le_bytes(body[7..11].try_into().unwrap()), 0.5);
        assert!(a.nothing_pending());

        // A client that starts holding an already-animated object gets the whole
        // cached list in one fresh frame, as DD's animation sender does. TG's
        // status-display marquee needs its looping step and zero-time
        // continuation to arrive in the same frame.
        let world = server.world.as_mut().unwrap();
        let (late_ref, _) = world.refs.ensure(Table::Obj, 953);
        world.objects.insert(WireObject { pixel: [0; 4], object_id: 953, appid: 3,
            x: 200, y: 5, z: 0, dir: 2, kind: 0x09, reference: late_ref, key: 1 });
        let late_calls = [(20, 30, false, b"U".as_slice(), b"V".as_slice()),
                          (21, 31, true, b"V".as_slice(), b"W".as_slice())];
        server.send_animation_frames(vec![anim_input_calls(953, &late_calls)], 9.5);
        server.poll(Duration::ZERO).unwrap();
        assert!(a.nothing_pending(), "nobody holds the replayed object yet");
        server.world.as_mut().unwrap().objects.update(953, |o| o.x = 7);
        server.changed_objects.push(953);
        server.flush_object_deltas();
        server.send_animation_frames(Vec::new(), 12.0);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_ANIMATE);
        let body = &frames.iter().rev()
            .find(|(typ, _)| *typ == S2C_ANIMATE)
            .expect("a replay frame")
            .1;
        assert_eq!(&body[1..5], &late_ref.to_le_bytes());
        assert_eq!(body[11], 1, "the cached list is replayed fresh");
        assert_eq!(u16::from_le_bytes([body[12], body[13]]), 2,
            "all cached steps are in one frame");
        assert!(a.nothing_pending());
    }

    #[test]
    fn image_animation_uses_the_client_image_id() {
        use super::super::animate::S2C_ANIMATE;
        use super::super::images::{Held, WireImage};
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        server.set_world(crate::net::wire::capture_world_for_tests());
        let addr = server.local_addr().unwrap();
        let mut a = MockClient::login(&mut server, addr);
        let conn = server.clients[0].conn_id;
        let target = ViewTarget { mob: 900, eye: 900, pos: Some((5, 5, 0)), dir: 2, view: (0, 0), eye_perspective: false, mob_mapped: true };
        assert!(server.bind_target(conn, target, None));
        server.poll(Duration::ZERO).unwrap();
        a.read_until(S2C_STAT_PANEL);

        // The client was sent this image in a 0x0033; animate() must use that
        // per-client id, not the VM object id, and DD writes a zero version.
        let mut held = Held::default();
        held.images.push(WireImage {
            object: 700, image_id: 23, appid: 3,
            loc_kind: 0, loc_id: 0xffff, vis: Vec::new(),
        });
        server.images.held.insert(conn, held);
        server.send_animation_frames(vec![anim_input(700, &[(1, b"X", b"Y")])], 10.0);
        server.poll(Duration::ZERO).unwrap();
        let frames = a.read_until(S2C_ANIMATE);
        assert_eq!(appearances(&frames).iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
            vec![b"X".to_vec(), b"Y".to_vec()]);
        let body = &frames.last().unwrap().1;
        assert_eq!(body[0], 0x0d, "an image is named by ref type 0x0d");
        assert_eq!(&body[1..5], &23u32.to_le_bytes());
        assert_eq!(&body[5..7], &0u16.to_le_bytes());
    }

    #[test]
    fn verb_expansion_and_resolve_frames_reach_the_vm_queues() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        let connection = server.clients[0].conn_id;

        // The real 0x0a40 shape for TG's Jump To Area: filter 0x000a, area
        // mask 0x100, own-mob src, no prior args, typed/picked text.
        let mut body = 0x0au16.to_le_bytes().to_vec();
        body.extend_from_slice(&0x100u32.to_le_bytes());
        body.push(0x02);
        body.extend_from_slice(&0x29u32.to_le_bytes());
        body.push(0);
        body.extend_from_slice(b"AI-Upload-Area\0");

        client.send(&mut server, C2S_VERB_EXPAND, &body);
        let expands = server.take_verb_expands();
        assert_eq!(expands.len(), 1);
        assert_eq!(expands[0].connection, connection);
        assert_eq!(expands[0].request.filter, 0x0a);
        assert_eq!(expands[0].request.type_mask, 0x100);
        assert_eq!((expands[0].request.src_kind, expands[0].request.src_ref), (2, 0x29));
        assert_eq!(expands[0].request.text, "AI-Upload-Area");
        assert!(server.take_verb_resolves().is_empty());

        client.send(&mut server, C2S_LIST_RESOLVE, &body);
        let resolves = server.take_verb_resolves();
        assert_eq!(resolves.len(), 1);
        assert_eq!(resolves[0].connection, connection);
        assert_eq!(resolves[0].request.text, "AI-Upload-Area");
        assert!(server.take_verb_expands().is_empty());

        // The VM-side answer must go back to the connection that asked, by
        // stable connection id rather than the VM client currently bound to it.
        let choices = vec!["AI-Upload-Area".to_owned()];
        let expected = input_choices(&choices);
        assert!(server.send_to_connection(connection, S2C_INPUT_CHOICES, &expected));
        server.poll(Duration::ZERO).unwrap();
        let frames = client.read_until(S2C_INPUT_CHOICES);
        assert_eq!(frames.last().unwrap(), &(S2C_INPUT_CHOICES, expected));

        let expected = input_resolved(0x04, 0x2a);
        assert!(server.send_to_connection(connection, S2C_INPUT_RESOLVED, &expected));
        server.poll(Duration::ZERO).unwrap();
        let frames = client.read_until(S2C_INPUT_RESOLVED);
        assert_eq!(frames.last().unwrap(), &(S2C_INPUT_RESOLVED, expected));
        assert!(!server.send_to_connection(connection + 1, S2C_INPUT_RESOLVED, &[]));

        // A truncated request is ignored instead of reaching the VM.
        client.send(&mut server, C2S_VERB_EXPAND, b"short");
        assert!(server.take_verb_expands().is_empty());
    }

    #[test]
    fn world_arg_expansion_and_plain_name_resolve_reach_the_vm_queues() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        let connection = server.clients[0].conn_id;

        // Jump To Mob's `in world` mask, with a plain name as DD's 0x007c
        // popup sends it. The trailing NUL is optional in the stock frame.
        let mut body = 0x0001u32.to_le_bytes().to_vec();
        body.extend_from_slice(b"Assistant");
        client.send(&mut server, C2S_WORLD_ARG_EXPAND, &body);
        server.poll(Duration::from_millis(50)).unwrap();
        let expands = server.take_world_args();
        assert_eq!(expands.len(), 1);
        assert_eq!(expands[0].connection, connection);
        assert_eq!(expands[0].type_mask, 1);
        assert_eq!(expands[0].text, "Assistant");
        assert!(!expands[0].resolving);

        // A second world-arg request in the same tick waits until the next tick.
        body.push(0);
        client.send(&mut server, C2S_ATOM_ARG_RESOLVE, &body);
        server.poll(Duration::from_millis(50)).unwrap();
        assert!(server.take_world_args().is_empty());
        server.new_tick();
        server.poll(Duration::from_millis(50)).unwrap();
        let resolves = server.take_world_args();
        assert_eq!(resolves.len(), 1);
        assert_eq!(resolves[0].connection, connection);
        assert_eq!(resolves[0].type_mask, 1);
        assert_eq!(resolves[0].text, "Assistant");
        assert!(resolves[0].resolving);

        // A `.0x` ref uses the list budget and still takes DD's immediate reply path.
        let mut ref_body = 0x0001u32.to_le_bytes().to_vec();
        ref_body.extend_from_slice(b"Assistant.0x3000123\0");
        client.send(&mut server, C2S_ATOM_ARG_RESOLVE, &ref_body);
        assert!(server.take_world_args().is_empty());
        server.poll(Duration::from_millis(50)).unwrap();
        let frames = client.read_until(S2C_INPUT_RESOLVED);
        assert_eq!(frames.last().unwrap().1, input_resolved(2, 0x123));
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
            extra1: (0x0694 << 16) | 7,
        };
        let base = session_key(&hs);
        stream.write_all(&encode_frame(C2S_HANDSHAKE, &hs.encode()).unwrap()).unwrap();
        server.poll(Duration::ZERO).unwrap();

        let reply = recv_handshake(&mut server, &mut stream, &mut reader);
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
            kind: res.kind,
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
                kind: file.kind,
                name: file.name.clone(),
                data: dynamic_data,
            }])
        );

        // A resource first sent to another client (or before this one
        // connected) never reached this connection's list. The next browse_rsc
        // that names a later ordinal must append both entries, in order, so the
        // client's numbering matches the server's.
        let other = ResourceFile::new("other.png", vec![0x11; 64]);
        server.add_dynamic_resource(&other);
        server.send_browse_rsc(&[0xdead_beef], ordinal + 1, &other.name);
        let later = ResourceFile::new("later.css", vec![0x22; 64]);
        let later_ordinal = server.add_dynamic_resource(&later);
        assert_eq!(later_ordinal, ordinal + 2);
        server.send_browse_rsc(&[], later_ordinal, &later.name);
        server.poll(Duration::ZERO).unwrap();
        let catch_up = recv_frame(&mut stream, &mut reader);
        assert_eq!(catch_up.typ, S2C_RESLIST);
        assert_eq!(
            decrypt_body(&catch_up.payload, key).unwrap(),
            res_list(&[(other.id, other.kind), (later.id, later.kind)])
        );
        let named = recv_frame(&mut stream, &mut reader);
        assert_eq!(named.typ, S2C_BROWSE_RSC);
        assert_eq!(le32(&decrypt_body(&named.payload, key).unwrap()[..4]), Some(later_ordinal));
    }

    #[test]
    fn bundle_stream_preserves_kind_and_shares_resource_backing() {
        let data = vec![0x5au8; 4096];
        let res = ResourceFile::with_id_kind(0x1122_3344, 3, "sprites.dmi", data.clone());
        let expected_ptr = res.data.as_ptr();
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            resources: vec![res.clone()],
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        client.read_until(S2C_CLIENT_READY);

        client.send(&mut server, C2S_RESDECLARE, &0u32.to_le_bytes());
        let transfer = server.clients[0].transfers.get(&res.id).expect("active bundle transfer");
        match &transfer.payload {
            TransferPayload::Bundle(stream) => assert_eq!(stream.file_ptrs(), vec![expected_ptr]),
            TransferPayload::Owned(_) => panic!("expected BundleStream transfer"),
        }

        let offer = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(offer.typ, S2C_RESOURCE);
        let offer_body = decrypt_body(&offer.payload, client.key).unwrap();
        let total = le32(&offer_body[12..16]).unwrap();
        assert!(total > 1);
        let mut reassembled = Vec::new();
        for pkt in 1..total {
            client.send(&mut server, C2S_RESOURCE, &make_pull(res.id, pkt));
            let frame = recv_frame(&mut client.stream, &mut client.reader);
            let body = decrypt_body(&frame.payload, client.key).unwrap();
            reassembled.extend_from_slice(&body[20..]);
        }
        let expected = build_bundle(&[BundleFile {
            id: res.id,
            kind: 3,
            name: res.name,
            data,
        }]);
        assert_eq!(reassembled, expected);
    }

    #[test]
    fn duplicate_packet_pull_is_ignored_and_completion_promotes_waiting_offer() {
        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_active_transfers = 1;
        let manifest = ResourceFile::new("manifest.txt", vec![0x33u8; 128]);
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            resources: vec![manifest],
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        client.read_until(S2C_CLIENT_READY);

        let rid_a = 0xaaaa_0001u32;
        let rid_b = 0xbbbb_0002u32;
        let data_a = vec![0x11u8; FILE_PACKET + 64];
        let data_b = vec![0x22u8; 100];
        let offer_b_len = file_offer(rid_b, data_b.len(), 0, "b.bin", "").len();
        server.send_file(&[], rid_a, 0, "a.bin", "", data_a.clone());
        server.send_file(&[], rid_b, 0, "b.bin", "", data_b.clone());
        assert_eq!(server.clients[0].transfers.len(), 1);
        assert_eq!(server.clients[0].waiting_offers.len(), 1);
        assert_eq!(server.clients[0].pushed_transfer_bytes, data_a.len() + data_b.len() + offer_b_len);

        server.poll(Duration::ZERO).unwrap();
        let offer_a = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(offer_a.typ, S2C_RESOURCE);
        assert_eq!(le32(&decrypt_body(&offer_a.payload, client.key).unwrap()[..4]), Some(rid_a));

        // A bundle declaration while the single transfer slot is full is refused.
        client.send(&mut server, C2S_RESDECLARE, &0u32.to_le_bytes());
        assert_eq!(server.clients[0].transfers.len(), 1);
        assert!(client.nothing_pending());

        // Pull packet 1 of A: DD-parity streaming sends pkt1 + pkt2, completes A,
        // and promotes waiting offer B immediately.
        client.send(&mut server, C2S_RESOURCE, &make_pull(rid_a, 1));
        let pkt1 = recv_frame(&mut client.stream, &mut client.reader);
        let body1 = decrypt_body(&pkt1.payload, client.key).unwrap();
        assert_eq!(&body1[20..], &data_a[..FILE_PACKET]);
        let pkt2 = recv_frame(&mut client.stream, &mut client.reader);
        let body2 = decrypt_body(&pkt2.payload, client.key).unwrap();
        assert_eq!(&body2[20..], &data_a[FILE_PACKET..]);
        let offer_b = recv_frame(&mut client.stream, &mut client.reader);
        let offer_b_body = decrypt_body(&offer_b.payload, client.key).unwrap();
        assert_eq!(le32(&offer_b_body[..4]), Some(rid_b));
        assert!(server.clients[0].waiting_offers.is_empty());
        assert_eq!(server.clients[0].pushed_transfer_bytes, data_b.len());

        // Duplicate pull for A is ignored cleanly.
        client.send(&mut server, C2S_RESOURCE, &make_pull(rid_a, 1));
        assert!(client.nothing_pending());

        client.send(&mut server, C2S_RESOURCE, &make_pull(rid_b, 1));
        let pkt_b = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(&decrypt_body(&pkt_b.payload, client.key).unwrap()[20..], &data_b[..]);
        assert!(server.clients[0].transfers.is_empty());
        assert!(server.clients[0].stream_queue.is_empty());
        assert_eq!(server.clients[0].pushed_transfer_bytes, 0);
    }

    #[test]
    fn multi_packet_bundle_streams_after_single_pull_with_backpressure() {
        // Incompressible pseudo-random payload so gzip bundle spans >= 4 RES_CHUNK packets.
        let mut x = 0x1234_5678_9abc_def0u64;
        let data: Vec<u8> = (0..(RES_CHUNK * 3 + 1234))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let res = ResourceFile::with_id_kind(0x5566_7788, 3, "big_bundle.dmi", data.clone());
        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_out_bytes = RES_CHUNK * 2;
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            resources: vec![res.clone()],
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        client.read_until(S2C_CLIENT_READY);

        client.send(&mut server, C2S_RESDECLARE, &0u32.to_le_bytes());
        let offer = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(offer.typ, S2C_RESOURCE);
        let offer_body = decrypt_body(&offer.payload, client.key).unwrap();
        let rid = le32(&offer_body[..4]).unwrap();
        let total = le32(&offer_body[12..16]).unwrap();
        assert!(total >= 4, "expected >= 4 packets, got {total}");

        // Send ONLY ONE pull (like Fugue) and drain until all packets arrive.
        client.send(&mut server, C2S_RESOURCE, &make_pull(rid, 1));
        let mut reassembled = Vec::new();
        let mut got_pkts = Vec::new();
        client.stream.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while got_pkts.len() < (total - 1) as usize {
            assert!(Instant::now() < deadline, "timed out waiting for streamed packets: got {got_pkts:?} of {total}");
            if let Some(frame) = client.reader.next().unwrap() {
                assert_eq!(frame.typ, S2C_RESOURCE);
                let body = decrypt_body(&frame.payload, client.key).unwrap();
                let pkt = le32(&body[8..12]).unwrap();
                got_pkts.push(pkt);
                reassembled.extend_from_slice(&body[20..]);
                continue;
            }
            let mut buf = [0u8; 65536];
            match client.stream.read(&mut buf) {
                Ok(0) => panic!("server closed connection during streamed transfer"),
                Ok(n) => {
                    client.reader.feed(&buf[..n]);
                    continue;
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                Err(e) => panic!("read failed: {e}"),
            }
            server.poll(Duration::from_millis(1)).unwrap();
        }
        client.stream.set_nonblocking(false).unwrap();
        assert_eq!(got_pkts, (1..total).collect::<Vec<_>>());
        assert_eq!(
            reassembled,
            build_bundle(&[BundleFile {
                id: res.id,
                kind: res.kind,
                name: res.name,
                data,
            }])
        );
        assert!(server.clients[0].transfers.is_empty());
        assert!(server.clients[0].stream_queue.is_empty());
    }

    #[test]
    fn cancel_resource_transfer_releases_bytes_and_promotes_waiting_offer() {
        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_active_transfers = 1;
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        client.read_until(S2C_STAT_PANEL);

        let rid_a = 0x1111_0001u32;
        let rid_b = 0x2222_0002u32;
        let rid_c = 0x3333_0003u32;
        server.send_file(&[], rid_a, 0, "a.bin", "", vec![0x11u8; FILE_PACKET + 32]);
        server.send_file(&[], rid_b, 0, "b.bin", "", vec![0x22u8; FILE_PACKET + 32]);
        server.send_file(&[], rid_c, 0, "c.bin", "", vec![0x33u8; 64]);
        server.poll(Duration::ZERO).unwrap();

        let offer_a = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(le32(&decrypt_body(&offer_a.payload, client.key).unwrap()[..4]), Some(rid_a));

        // 9-byte cancel (op = 1) frees A and promotes B.
        let mut cancel = Vec::new();
        cancel.extend_from_slice(&rid_a.to_le_bytes());
        cancel.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        cancel.push(1);
        client.send(&mut server, C2S_RESOURCE, &cancel);
        let offer_b = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(le32(&decrypt_body(&offer_b.payload, client.key).unwrap()[..4]), Some(rid_b));
        assert!(!server.clients[0].transfers.contains_key(&rid_a));
        assert!(server.clients[0].transfers.contains_key(&rid_b));

        // 9-byte remove/already-have (op = 2) frees B and promotes C.
        let mut remove = Vec::new();
        remove.extend_from_slice(&rid_b.to_le_bytes());
        remove.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        remove.push(2);
        client.send(&mut server, C2S_RESOURCE, &remove);
        let offer_c = recv_frame(&mut client.stream, &mut client.reader);
        assert_eq!(le32(&decrypt_body(&offer_c.payload, client.key).unwrap()[..4]), Some(rid_c));
        assert!(server.clients[0].transfers.contains_key(&rid_c));
        assert_eq!(server.clients[0].pushed_transfer_bytes, 64);
    }

    fn incompressible_test_bytes(len: usize) -> Vec<u8> {
        let mut x = 0x1234_5678_9abc_def0u64;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    }

    fn make_res_control(rid: u32, op: u8) -> Vec<u8> {
        let mut msg = Vec::with_capacity(9);
        msg.extend_from_slice(&rid.to_le_bytes());
        msg.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        msg.push(op);
        msg
    }

    fn next_frame_nonblocking(
        server: &mut Server,
        client: &mut MockClient,
        deadline: Instant,
    ) -> Frame {
        client.stream.set_nonblocking(true).unwrap();
        loop {
            assert!(Instant::now() < deadline, "timed out waiting for server frame");
            if let Some(frame) = client.reader.next().unwrap() {
                client.stream.set_nonblocking(false).unwrap();
                return frame;
            }
            let mut buf = [0u8; 65536];
            match client.stream.read(&mut buf) {
                Ok(0) => panic!("server closed connection while draining frames"),
                Ok(n) => {
                    client.reader.feed(&buf[..n]);
                    continue;
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                Err(e) => panic!("read failed: {e}"),
            }
            server.poll(Duration::from_millis(1)).unwrap();
        }
    }

    fn drain_resource_packets(
        server: &mut Server,
        client: &mut MockClient,
        expected_packets: usize,
    ) -> (Vec<u32>, Vec<u8>) {
        let mut got_pkts = Vec::with_capacity(expected_packets);
        let mut reassembled = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while got_pkts.len() < expected_packets {
            let frame = next_frame_nonblocking(server, client, deadline);
            assert_eq!(frame.typ, S2C_RESOURCE);
            let body = decrypt_body(&frame.payload, client.key).unwrap();
            got_pkts.push(le32(&body[8..12]).unwrap());
            reassembled.extend_from_slice(&body[20..]);
        }
        (got_pkts, reassembled)
    }

    #[test]
    fn out_of_order_pull_streams_every_packet_in_order_like_dd() {
        let data = incompressible_test_bytes(RES_CHUNK * 3 + 2048);
        let res = ResourceFile::with_id_kind(0x6677_8899, 3, "ooo_bundle.dmi", data.clone());
        let expected = build_bundle(&[BundleFile {
            id: res.id,
            kind: res.kind,
            name: res.name.clone(),
            data,
        }]);

        // Case A: client sends out-of-order pull(rid, 3) immediately after offer.
        // Matches DD: server sends 1..total-1 in sequential order, skipping nothing.
        {
            let config = ServerConfig {
                listen: "127.0.0.1:0".parse().unwrap(),
                resources: vec![res.clone()],
                ..ServerConfig::default()
            };
            let mut server = Server::bind(config).unwrap();
            let addr = server.local_addr().unwrap();
            let mut client = MockClient::login(&mut server, addr);
            client.read_until(S2C_CLIENT_READY);

            client.send(&mut server, C2S_RESDECLARE, &0u32.to_le_bytes());
            let offer = recv_frame(&mut client.stream, &mut client.reader);
            let offer_body = decrypt_body(&offer.payload, client.key).unwrap();
            let rid = le32(&offer_body[..4]).unwrap();
            let total = le32(&offer_body[12..16]).unwrap();
            assert!(total >= 5, "expected >= 5 packets, got {total}");

            client.send(&mut server, C2S_RESOURCE, &make_pull(rid, 3));
            let (got_pkts, reassembled) =
                drain_resource_packets(&mut server, &mut client, (total - 1) as usize);
            assert_eq!(got_pkts, (1..total).collect::<Vec<_>>());
            assert_eq!(reassembled, expected);
            assert!(server.clients[0].transfers.is_empty());
        }

        // Case B: pull(rid, 1), then while active under backpressure send pull(rid, 3).
        // Packet 2 must still be delivered and nothing dropped before transfer finishes.
        {
            let mut limits = crate::net::limits::NetLimits::default();
            limits.max_out_bytes = RES_CHUNK * 2;
            let config = ServerConfig {
                listen: "127.0.0.1:0".parse().unwrap(),
                limits,
                resources: vec![res.clone()],
                ..ServerConfig::default()
            };
            let mut server = Server::bind(config).unwrap();
            let addr = server.local_addr().unwrap();
            let mut client = MockClient::login(&mut server, addr);
            client.read_until(S2C_CLIENT_READY);

            client.send(&mut server, C2S_RESDECLARE, &0u32.to_le_bytes());
            let offer = recv_frame(&mut client.stream, &mut client.reader);
            let offer_body = decrypt_body(&offer.payload, client.key).unwrap();
            let rid = le32(&offer_body[..4]).unwrap();
            let total = le32(&offer_body[12..16]).unwrap();

            client.send(&mut server, C2S_RESOURCE, &make_pull(rid, 1));
            client.send(&mut server, C2S_RESOURCE, &make_pull(rid, 3));
            let (got_pkts, reassembled) =
                drain_resource_packets(&mut server, &mut client, (total - 1) as usize);
            assert_eq!(got_pkts, (1..total).collect::<Vec<_>>());
            assert_eq!(reassembled, expected);
            assert!(server.clients[0].transfers.is_empty());
        }
    }

    #[test]
    fn cancel_during_active_streaming_stops_transfer_and_promotes_waiting_offer() {
        let data_a = incompressible_test_bytes(RES_CHUNK * 10 + 123);
        let res_a = ResourceFile::with_id_kind(0x7777_0001, 3, "stream_cancel.dmi", data_a);
        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_active_transfers = 1;
        limits.max_out_bytes = RES_CHUNK * 12;
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            resources: vec![res_a],
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        client.read_until(S2C_CLIENT_READY);

        client.send(&mut server, C2S_RESDECLARE, &0u32.to_le_bytes());
        let offer_a = recv_frame(&mut client.stream, &mut client.reader);
        let offer_a_body = decrypt_body(&offer_a.payload, client.key).unwrap();
        let rid_a = le32(&offer_a_body[..4]).unwrap();
        let total_a = le32(&offer_a_body[12..16]).unwrap();
        assert!(total_a >= 11, "expected > MAX_STREAM_PACKETS_PER_POLL, got {total_a}");

        // Queue file B behind A while A owns the single active slot.
        let rid_b = 0x8888_0002u32;
        let data_b = vec![0x42u8; 96];
        server.send_file(&[], rid_b, 0, "after_cancel.bin", "", data_b.clone());
        assert_eq!(server.clients[0].waiting_offers.len(), 1);

        // Start active streaming on A (single poll stops mid-stream below total_a).
        client.send(&mut server, C2S_RESOURCE, &make_pull(rid_a, 1));
        assert!(server.clients[0].transfers.contains_key(&rid_a));
        assert!(server.clients[0].stream_queue.contains(&rid_a));
        let next_mid = server.clients[0].transfers[&rid_a].next_pkt;
        assert!(next_mid > 1 && next_mid < total_a, "expected mid-stream cursor, got {next_mid}/{total_a}");

        // Cancel A while it is actively in `stream_queue`.
        client.send(&mut server, C2S_RESOURCE, &make_res_control(rid_a, 1));
        assert!(!server.clients[0].transfers.contains_key(&rid_a));
        assert!(!server.clients[0].stream_queue.contains(&rid_a));
        assert!(server.clients[0].waiting_offers.is_empty());
        assert!(server.clients[0].transfers.contains_key(&rid_b));
        assert_eq!(server.clients[0].pushed_transfer_bytes, data_b.len());

        // Drain queued data packets for A (must stop strictly before final packet) and receive offer B.
        let mut saw_pkts_a = Vec::new();
        let mut saw_offer_b = false;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !saw_offer_b {
            let f = next_frame_nonblocking(&mut server, &mut client, deadline);
            assert_eq!(f.typ, S2C_RESOURCE);
            let body = decrypt_body(&f.payload, client.key).unwrap();
            let rid = le32(&body[..4]).unwrap();
            let pkt = le32(&body[8..12]).unwrap();
            if rid == rid_a {
                saw_pkts_a.push(pkt);
            } else {
                assert_eq!((rid, pkt), (rid_b, 0));
                saw_offer_b = true;
            }
        }
        assert!(saw_pkts_a.len() < (total_a - 1) as usize);

        client.send(&mut server, C2S_RESOURCE, &make_pull(rid_b, 1));
        let pkt_b = next_frame_nonblocking(&mut server, &mut client, deadline);
        assert_eq!(&decrypt_body(&pkt_b.payload, client.key).unwrap()[20..], &data_b[..]);
        assert!(server.clients[0].transfers.is_empty());
        assert!(server.clients[0].stream_queue.is_empty());
        assert_eq!(server.clients[0].pushed_transfer_bytes, 0);
    }

    #[test]
    fn expire_transfers_releases_pushed_bytes_and_honors_transit_allowance() {
        let (mut client, _peer) = loopback_client();
        let t0 = Instant::now();
        let timeout = Duration::from_millis(50);
        client.insert_transfer(1, Transfer::new_file(2, vec![0xaa; 200].into(), t0));
        assert_eq!(client.pushed_transfer_bytes, 200);
        assert_eq!(client.expire_transfers(t0 + Duration::from_millis(40), timeout), 0);
        assert_eq!(client.expire_transfers(t0 + timeout, timeout), 1);
        assert_eq!(client.pushed_transfer_bytes, 0);

        let mut with_transit = Transfer::new_file(3, vec![0xbb; 512].into(), t0);
        with_transit.last_packet_len = 8192; // 2s transit allowance at 4 KiB/s
        client.insert_transfer(2, with_transit);
        assert_eq!(client.expire_transfers(t0 + timeout + Duration::from_secs(1), timeout), 0);
        assert_eq!(client.pushed_transfer_bytes, 512);
        assert_eq!(client.expire_transfers(t0 + timeout + Duration::from_secs(2), timeout), 1);
        assert_eq!(client.pushed_transfer_bytes, 0);

        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_active_transfers = 1;
        limits.transfer_timeout = Duration::from_millis(30);
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut mock = MockClient::login(&mut server, addr);
        mock.read_until(S2C_STAT_PANEL);

        server.send_file(&[], 0x101, 0, "stale.bin", "", vec![0x01; 100]);
        server.send_file(&[], 0x102, 0, "next.bin", "", vec![0x02; 80]);
        server.poll(Duration::ZERO).unwrap();
        let first = recv_frame(&mut mock.stream, &mut mock.reader);
        assert_eq!(le32(&decrypt_body(&first.payload, mock.key).unwrap()[..4]), Some(0x101));

        std::thread::sleep(Duration::from_millis(45));
        server.poll(Duration::ZERO).unwrap();
        let second = recv_frame(&mut mock.stream, &mut mock.reader);
        assert_eq!(le32(&decrypt_body(&second.payload, mock.key).unwrap()[..4]), Some(0x102));
        assert!(!server.clients[0].transfers.contains_key(&0x101));
        assert!(server.clients[0].transfers.contains_key(&0x102));
        assert_eq!(server.clients[0].pushed_transfer_bytes, 80);
    }

    #[test]
    fn send_file_overflows_max_out_bytes_when_queue_cap_exceeded() {
        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_out_bytes = 256;
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let (mut client, _peer) = loopback_client();
        client.stream.set_nonblocking(true).unwrap();
        client.phase = Phase::Active;
        client.key = Some(123);
        client.max_out_bytes = 256;
        server.push_client(client);

        server.send_file(&[], 0x4242, 0, "huge.bin", "", vec![0x77; 512]);
        assert!(server.clients[0].output_overflow);
        assert!(server.clients[0].transfers.is_empty());
        server.poll(Duration::ZERO).unwrap();
        assert!(server.clients.is_empty());
    }

    #[test]
    fn oversized_id_requests_are_capped_by_max_ids_per_message() {
        let mut limits = crate::net::limits::NetLimits::default();
        limits.max_ids_per_message = 2;
        let mut verb_definitions = HashMap::new();
        for id in 1u16..=5 {
            verb_definitions.insert(id, id.to_le_bytes().to_vec());
        }
        let config = ServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            limits,
            verb_definitions,
            ..ServerConfig::default()
        };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client = MockClient::login(&mut server, addr);
        client.read_until(S2C_CLIENT_READY);

        let mut ids = Vec::new();
        for id in 1u32..=5 {
            ids.extend_from_slice(&id.to_le_bytes());
        }
        client.send(&mut server, C2S_VERB_REQUEST, &ids);
        client.send(&mut server, C2S_KEEPALIVE, &[]);
        let verb_replies = client.read_until(S2C_KEEPALIVE);
        let sent_verbs: Vec<&[u8]> = verb_replies
            .iter()
            .filter(|(typ, _)| *typ == 0x0011)
            .map(|(_, body)| body.as_slice())
            .collect();
        assert_eq!(sent_verbs, vec![&1u16.to_le_bytes()[..], &2u16.to_le_bytes()[..]]);

        for appid in 10u32..=14 {
            server.clients[0].sent_appids.insert(appid);
        }
        let mut drop_ids = Vec::new();
        for appid in 10u32..=14 {
            drop_ids.extend_from_slice(&appid.to_le_bytes());
        }
        client.send(&mut server, C2S_APPEARANCE_DROPPED, &drop_ids);
        assert!(!server.clients[0].sent_appids.contains(&10));
        assert!(!server.clients[0].sent_appids.contains(&11));
        for retained in 12u32..=14 {
            assert!(server.clients[0].sent_appids.contains(&retained));
        }

        client.send(&mut server, C2S_AREA_QUERY, &drop_ids);
        client.send(&mut server, C2S_KEEPALIVE, &[]);
        let area_replies = client.read_until(S2C_KEEPALIVE);
        let gone: Vec<Option<u32>> = area_replies
            .iter()
            .filter(|(typ, _)| *typ == S2C_AREA_GONE)
            .map(|(_, body)| le32(body))
            .collect();
        assert_eq!(gone, vec![Some(10), Some(11)]);
    }

    #[test]
    fn pending_latency_waits_for_partial_write_until_out_written_reaches_target() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let (mut client, _peer) = loopback_client();
        client.stream.set_nonblocking(true).unwrap();
        let conn_id = client.conn_id;
        client.out = vec![1; 100];
        client.out_written = 50;
        server.push_client(client);

        server.note_command_dispatched(conn_id, Instant::now(), "move", None);
        server.anchor_pending_latency();
        assert_eq!(server.pending_latency[&conn_id][0].target_written, Some(150));

        server.clients[0].out_written = 100;
        server.complete_pending_latency();
        assert_eq!(server.pending_latency.get(&conn_id).map(Vec::len), Some(1));

        server.clients[0].out_written = 150;
        server.complete_pending_latency();
        assert!(server.pending_latency.is_empty());

        server.note_command_dispatched(conn_id, Instant::now(), "verb", None);
        server.clients[0].output_overflow = true;
        server.poll(Duration::ZERO).unwrap();
        assert!(server.clients.is_empty());
        assert!(server.pending_latency.is_empty());
    }
}
