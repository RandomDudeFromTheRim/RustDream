//! Link lifecycle the VM decides: the login gate (`world/IsBanned`, duplicate
//! keys, `client/New` refusing), world Topic links (c2s `0x0083`), and
//! closing every link when the world shuts down.
//!
//! DD's order on a login (byond-re `CheckBans`, `CheckBans_Finish`,
//! `Login_KickDuplicateKey`, `Login_Complete`): the 0x001a credential arrives,
//! `world/IsBanned(key, address, computer_id, type)` runs, a duplicate key is
//! resolved, and only then does the link get its config/skin/resource frames.
//! With the gate on (`set_login_gate`), `on_login` queues the login and holds
//! those frames until the VM calls `admit_login`.

use super::*;

/// s2c `0x00b6`: text DreamSeeker prints for the host ("Banned by host: ...").
pub const S2C_HOST_TEXT: u16 = 0x00b6;
/// c2s/s2c `0x0083`: a world Topic query on a link that never handshook, and
/// its reply.
pub const WORLD_TOPIC: u16 = 0x0083;

/// `0x0000` quit reasons the lifecycle sends (the reason word DreamSeeker
/// reads to explain why the link ended).
pub mod quit {
    /// `Link_FinishLogin`: no mob carries the client's key after `client/New`.
    pub const NO_MOB: u16 = 0;
    /// `Login_KickDuplicateKey`: another link logged in with the same key.
    pub const DUPLICATE_KEY: u16 = 3;
    /// `CheckBans` / `CheckBans_Finish`: banned by the host.
    pub const BANNED: u16 = 10;
}

/// A world Topic query from another server, TGS or a status tool.
#[derive(Clone, Debug)]
pub struct WorldTopic {
    pub connection: u64,
    /// The query with one leading `?` or `#` dropped (`T`).
    pub query: String,
    /// `Addr`: the peer's IP, then `:port` when the message named a port.
    pub addr: String,
    /// `Keys`: present only when the sender set flag 2.
    pub keys: Option<Vec<String>>,
}

/// What `world/Topic` returned, as the reply frame carries it.
#[derive(Clone, Debug, PartialEq)]
pub enum TopicReply {
    Num(f32),
    Text(String),
}

/// Lifecycle state the server keeps beside its links.
#[derive(Default)]
pub struct LinkGate {
    /// Hold the post-login frames until the VM admits the login.
    pub(super) gate: bool,
    /// Connections whose login waits for `admit_login`/`refuse_login`.
    pub(super) held: HashSet<u64>,
    pub(super) world_topics: Vec<WorldTopic>,
    /// DD's global tick counter, as the VM reports it (`set_tick`).
    pub(super) tick: u64,
    /// Per connection: the tick it connected, then the tick of its latest
    /// in-game input (DD's link +0x428, compared on a duplicate key).
    pub(super) last_input: HashMap<u64, u64>,
}

/// c2s ids whose handler stamps the link's input tick in DD's
/// `ServerHandleClientMsg` (moves, verbs, clicks, topics, uploads).
fn stamps_input(typ: u16) -> bool {
    matches!(typ, 0x0002 | 0x003a | 0x007c | 0x0081 | 0x0082 | 0x00d1)
}

/// Body of a `0x0083` reply: `[0x2a][f32 LE]` for a number, `[0x06][cstring]`
/// for text (the format status tools and OpenDream use).
pub fn world_topic_reply_body(reply: &TopicReply) -> Vec<u8> {
    match reply {
        TopicReply::Num(n) => {
            let mut out = vec![0x2a];
            out.extend_from_slice(&n.to_le_bytes());
            out
        }
        TopicReply::Text(text) => {
            let mut out = vec![0x06];
            out.extend(text.bytes().filter(|&b| b != 0));
            out.push(0);
            out
        }
    }
}

/// Parse a `0x0083` body: `[u8 flags]`, flag 1 adds two u32s, `[u32 port]`,
/// `[cstring query]`, flag 2 adds `[u16 n]` key strings. Bytes after that
/// (an encrypted key) are not read.
pub fn parse_world_topic(body: &[u8]) -> Option<(u32, String, Option<Vec<String>>)> {
    let mut pos = 0usize;
    let flags = *body.first()?;
    pos += 1;
    if flags & 1 != 0 {
        pos += 8;
    }
    let port = le32(body.get(pos..pos + 4)?)?;
    pos += 4;
    let cstr = |pos: &mut usize| -> Option<String> {
        let rest = body.get(*pos..)?;
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        let text: String = rest[..end].iter().map(|&b| b as char).collect();
        *pos += (end + 1).min(rest.len());
        Some(text)
    };
    let query = cstr(&mut pos)?;
    let keys = if flags & 2 != 0 {
        let n = body.get(pos..pos + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        pos += 2;
        let mut keys = Vec::new();
        for _ in 0..n {
            if pos >= body.len() {
                break;
            }
            keys.push(cstr(&mut pos)?);
        }
        Some(keys)
    } else {
        None
    };
    Some((port, query, keys))
}

impl Server {
    /// Hold each login's config/skin/resource frames until the VM has run
    /// `world/IsBanned` and admitted it. The no-VM server leaves this off.
    pub fn set_login_gate(&mut self, on: bool) {
        self.lifecycle.gate = on;
    }

    /// DD's global tick counter, for duplicate-key resolution.
    pub fn set_tick(&mut self, tick: u64) {
        self.lifecycle.tick = tick;
    }

    pub(super) fn note_connect(&mut self, conn: u64) {
        self.lifecycle.last_input.insert(conn, self.lifecycle.tick);
    }

    pub(super) fn note_input(&mut self, conn: u64, typ: u16) {
        if stamps_input(typ) {
            self.lifecycle.last_input.insert(conn, self.lifecycle.tick);
        }
    }

    /// `on_login` with the gate on: hold the init burst for the VM.
    pub(super) fn hold_login(&mut self, idx: usize) -> bool {
        if !self.lifecycle.gate {
            return false;
        }
        self.lifecycle.held.insert(self.clients[idx].conn_id);
        true
    }

    fn index_of(&self, conn: u64) -> Option<usize> {
        self.clients.iter().position(|c| c.conn_id == conn)
    }

    /// The login passed the ban and duplicate-key checks: send the frames
    /// DD's `Login_Complete` sends (config, skin, resource list).
    pub fn admit_login(&mut self, conn: u64) -> bool {
        let Some(idx) = self.index_of(conn) else { return false };
        if self.lifecycle.held.remove(&conn) {
            self.send_init_burst(idx);
        }
        true
    }

    /// End one link the way DD's `DeallocateLink` does after a refusal:
    /// queue `frames`, flush, close the socket. A link that already has a VM
    /// `/client` is reported through `take_closed_clients` so its
    /// `/client/Del` runs, unless `report` is false (the VM ends it itself).
    fn end_link(&mut self, conn: u64, frames: &[(u16, Vec<u8>)], report: bool) -> bool {
        let Some(idx) = self.index_of(conn) else { return false };
        let mut c = self.clients.remove(idx);
        for (typ, body) in frames {
            if c.key.is_some() {
                c.send(*typ, body);
            } else {
                c.send_raw_frame(*typ, body.clone());
            }
        }
        let _ = c.flush();
        let _ = c.stream.shutdown(std::net::Shutdown::Both);
        self.lifecycle.held.remove(&conn);
        self.lifecycle.last_input.remove(&conn);
        if report && let Some(object) = c.vm_client {
            self.closed_clients.push(object);
        }
        eprintln!("[net] ended link {} ({:?})", c.addr, c.connected.elapsed());
        true
    }

    /// `world/IsBanned` said no: `0x00b6` "Banned by host: <message>\n" when
    /// the result carried a message, then `0x0000` reason 10.
    pub fn refuse_banned(&mut self, conn: u64, message: Option<&str>) -> bool {
        let mut frames = Vec::new();
        if let Some(message) = message.filter(|m| !m.is_empty()) {
            let mut body = format!("Banned by host: {message}\n").into_bytes();
            body.push(0);
            frames.push((S2C_HOST_TEXT, body));
        }
        frames.push((S2C_QUIT, quit::BANNED.to_le_bytes().to_vec()));
        self.end_link(conn, &frames, false)
    }

    /// End a link with a bare `0x0000 [reason]`. `report` passes its VM client
    /// to `take_closed_clients`.
    pub fn end_with_reason(&mut self, conn: u64, reason: u16, report: bool) -> bool {
        self.end_link(conn, &[(S2C_QUIT, reason.to_le_bytes().to_vec())], report)
    }

    /// DD's `Login_KickDuplicateKey` for a new login: every other logged-in
    /// link with the same key is compared by its latest input tick. The new
    /// link is dropped when its tick is not later than the other's (a tie
    /// drops the newcomer); otherwise the other link is dropped. Either way
    /// the dropped link gets `0x0000` reason 3. Returns false when the new
    /// link itself was dropped.
    pub fn resolve_duplicate_key(&mut self, conn: u64) -> bool {
        let Some(idx) = self.index_of(conn) else { return false };
        let key = self.clients[idx].display_key.clone();
        if key.is_empty() {
            return true;
        }
        let others: Vec<u64> = self.clients.iter()
            .filter(|c| c.conn_id != conn && c.phase == Phase::Active && c.display_key == key)
            .map(|c| c.conn_id)
            .collect();
        for other in others {
            let mine = self.lifecycle.last_input.get(&conn).copied().unwrap_or(0);
            let theirs = self.lifecycle.last_input.get(&other).copied().unwrap_or(0);
            if mine <= theirs {
                eprintln!("[net] duplicate key {key:?}: dropping the new connection={conn}");
                self.end_with_reason(conn, quit::DUPLICATE_KEY, true);
                return false;
            }
            eprintln!("[net] duplicate key {key:?}: dropping connection={other}");
            self.end_with_reason(other, quit::DUPLICATE_KEY, true);
        }
        true
    }

    /// c2s `0x0083` on a link that has not handshaken: queue the query for
    /// `world/Topic`.
    pub(super) fn on_world_topic(&mut self, idx: usize, body: &[u8]) -> Result<(), String> {
        let (port, query, keys) = parse_world_topic(body).ok_or("malformed world topic")?;
        let c = &self.clients[idx];
        let ip = c.addr.ip().to_string();
        let addr = if port == 0 { ip } else { format!("{ip}:{port}") };
        let query = query.strip_prefix(['?', '#']).map(str::to_owned).unwrap_or(query);
        c.log(format!("world topic {query:?} from {addr}"));
        self.lifecycle.world_topics.push(WorldTopic { connection: c.conn_id, query, addr, keys });
        Ok(())
    }

    /// World Topic queries since the previous call.
    pub fn take_world_topics(&mut self) -> Vec<WorldTopic> {
        std::mem::take(&mut self.lifecycle.world_topics)
    }

    /// Send `world/Topic`'s result back on its link.
    pub fn reply_world_topic(&mut self, conn: u64, reply: &TopicReply) -> bool {
        let Some(idx) = self.index_of(conn) else { return false };
        let c = &mut self.clients[idx];
        c.send_raw_frame(WORLD_TOPIC, world_topic_reply_body(reply));
        let _ = c.flush();
        true
    }

    /// The world is shutting down: flush and close every link.
    pub fn close_all(&mut self) {
        for mut c in self.clients.drain(..) {
            let _ = c.flush();
            let _ = c.stream.shutdown(std::net::Shutdown::Both);
        }
        self.lifecycle = LinkGate::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_topic_body_parses_like_status_tools_send_it() {
        // `00 83 <len> 00 00000000 "?status" 00`: flags 0, port 0.
        let mut body = vec![0u8, 0, 0, 0, 0];
        body.extend_from_slice(b"?status\0");
        let (port, query, keys) = parse_world_topic(&body).unwrap();
        assert_eq!((port, query.as_str(), keys), (0, "?status", None));

        // Flag 1 skips two words; flag 2 adds a key list.
        let mut body = vec![3u8];
        body.extend_from_slice(&[1, 0, 0, 0, 2, 0, 0, 0]);
        body.extend_from_slice(&4321u32.to_le_bytes());
        body.extend_from_slice(b"ping\0");
        body.extend_from_slice(&2u16.to_le_bytes());
        body.extend_from_slice(b"a\0bb\0");
        let (port, query, keys) = parse_world_topic(&body).unwrap();
        assert_eq!(port, 4321);
        assert_eq!(query, "ping");
        assert_eq!(keys, Some(vec!["a".to_owned(), "bb".to_owned()]));
        assert!(parse_world_topic(&[0, 1]).is_none());
    }

    #[test]
    fn world_topic_reply_encodes_number_and_text() {
        assert_eq!(world_topic_reply_body(&TopicReply::Num(1.5)), [0x2a, 0, 0, 0xc0, 0x3f]);
        assert_eq!(world_topic_reply_body(&TopicReply::Text("ok".into())), b"\x06ok\0");
    }

    #[test]
    fn world_topic_query_is_queued_and_answered_unencrypted() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        let addr = server.local_addr().unwrap();
        let mut peer = TcpStream::connect(addr).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut body = vec![0u8];
        body.extend_from_slice(&5000u32.to_le_bytes());
        body.extend_from_slice(b"?players\0");
        peer.write_all(&encode_frame(WORLD_TOPIC, &body).unwrap()).unwrap();
        let mut topics = Vec::new();
        for _ in 0..50 {
            server.poll(Duration::from_millis(5)).unwrap();
            topics = server.take_world_topics();
            if !topics.is_empty() {
                break;
            }
        }
        assert_eq!(topics.len(), 1);
        assert_eq!(topics[0].query, "players");
        assert_eq!(topics[0].addr, "127.0.0.1:5000");
        assert!(server.reply_world_topic(topics[0].connection, &TopicReply::Num(3.0)));
        let mut buf = [0u8; 9];
        peer.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [0x00, 0x83, 0x00, 0x05, 0x2a, 0, 0, 0x40, 0x40]);
    }

    #[test]
    fn duplicate_key_drops_the_link_with_the_older_input() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        server.set_login_gate(true);
        let addr = server.local_addr().unwrap();
        server.set_tick(10);
        let _a = super::super::tests::MockClient::login(&mut server, addr);
        server.set_tick(20);
        let _b = super::super::tests::MockClient::login(&mut server, addr);
        let logins = server.take_logins();
        assert_eq!(logins.len(), 2);
        assert_eq!(logins[0].key, logins[1].key, "the same guest credential is the same key");
        // Both are held: nothing was sent past the 0x0001 reply.
        assert_eq!(server.lifecycle.held.len(), 2);
        // The newer link connected later than the old one's last input: the
        // old one is dropped.
        assert!(server.resolve_duplicate_key(logins[1].connection));
        assert!(server.clients.iter().all(|c| c.conn_id != logins[0].connection));
        // A tie drops the newcomer.
        let _c = super::super::tests::MockClient::login(&mut server, addr);
        let third = server.take_logins().pop().unwrap();
        assert!(!server.resolve_duplicate_key(third.connection));
        assert!(server.clients.iter().any(|c| c.conn_id == logins[1].connection));
    }

    #[test]
    fn banned_login_gets_host_text_then_reason_ten() {
        let config = ServerConfig { listen: "127.0.0.1:0".parse().unwrap(), ..ServerConfig::default() };
        let mut server = Server::bind(config).unwrap();
        server.set_login_gate(true);
        let addr = server.local_addr().unwrap();
        let mut a = super::super::tests::MockClient::login(&mut server, addr);
        let login = server.take_logins().pop().unwrap();
        assert!(server.refuse_banned(login.connection, Some("go away")));
        let frames = a.read_until(S2C_QUIT);
        assert_eq!(frames[0].0, S2C_HOST_TEXT);
        assert_eq!(frames[0].1, b"Banned by host: go away\n\0");
        assert_eq!(frames[1], (S2C_QUIT, vec![10, 0]));
        assert!(server.clients.is_empty());
    }
}
