//! A private DreamDaemon link for one public DreamSeeker login.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

use super::cipher::decrypt_body;
use super::frame::{encode_frame, Frame, FrameReader};
use super::messages::{S2C_CONFIG, S2C_TEXT_OUTPUT, measure_text_query};

pub const CERT_CHALLENGE: u16 = 0x001c;
pub const CERT_ACK: u16 = 0x0036;
const MAX_BUFFER: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);
const CATEGORY: &[u8] = b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const CONFIG_TRAILER: &[u8] = b"\0\xff\x83\x06\0\0\x04\x02\0\0";
const MARKER: &[u8] = b"RustDream auth ";

pub fn next_sequence(seq: u16) -> u16 {
    ((u32::from(seq) * 0x43d4) % 0xfff1).max(1) as u16
}

pub struct Oracle {
    stream: TcpStream,
    input: FrameReader,
    output: Vec<u8>,
    deadline: Instant,
    pub stage: Stage,
}

pub enum Stage {
    Handshake { base: u32 },
    Login,
    Challenge,
    Answer,
    Ack { next_seq: u16 },
    Config { ack: Frame, next_seq: u16 },
    Marker { ack: Frame, key: u32 },
}

pub struct Identity {
    pub key: String,
    pub computer_id: String,
    pub member_days: i32,
}

pub fn proof_query() -> Result<(u32, Vec<u8>), &'static str> {
    let mut random = [0; 20];
    getrandom::fill(&mut random).map_err(|_| "DD auth challenge random source failed")?;
    let nonce = u32::from_le_bytes(random[..4].try_into().unwrap());
    let mut text = String::new();
    for byte in &random[4..] {
        use std::fmt::Write as _;
        write!(&mut text, "{byte:02x}").unwrap();
    }
    Ok((nonce, measure_text_query(&text, "", 100, nonce)))
}

impl Oracle {
    pub fn connect(addr: SocketAddr, base: u32) -> io::Result<Self> {
        // DD bypasses live certification for a peer at exactly 127.0.0.1.
        // Keep the sidecar link private while exercising its normal hub path.
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        socket.bind(&SocketAddr::from(([127, 0, 0, 2], 0)).into())?;
        socket.connect_timeout(&addr.into(), Duration::from_millis(20))?;
        let stream = TcpStream::from(socket);
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            input: FrameReader::new(),
            output: Vec::new(),
            deadline: Instant::now() + TIMEOUT,
            stage: Stage::Handshake { base },
        })
    }

    pub fn send(&mut self, seq: Option<u16>, frame: Frame) -> Result<(), &'static str> {
        let data = encode_frame(frame.typ, &frame.payload).ok_or("oversized DD auth frame")?;
        if self.output.len() + data.len() + 2 > MAX_BUFFER {
            return Err("oversized DD auth send queue");
        }
        if let Some(seq) = seq {
            self.output.extend_from_slice(&seq.to_be_bytes());
        }
        self.output.extend_from_slice(&data);
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Option<Frame>, &'static str> {
        if Instant::now() >= self.deadline {
            return Err("DD auth exchange timed out");
        }
        while !self.output.is_empty() {
            match self.stream.write(&self.output) {
                Ok(0) => return Err("DD auth socket closed"),
                Ok(n) => { self.output.drain(..n); }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err("DD auth socket write failed"),
            }
        }
        let mut bytes = [0; 4096];
        loop {
            if let Some(frame) = self.input.next().map_err(|_| "invalid DD auth framing")? {
                return Ok(Some(frame));
            }
            match self.stream.read(&mut bytes) {
                Ok(0) => return Err("DD auth socket closed"),
                Ok(n) if self.input.buffered() + n <= MAX_BUFFER => self.input.feed(&bytes[..n]),
                Ok(_) => return Err("oversized DD auth frame"),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err("DD auth socket read failed"),
            }
        }
    }
}

/// The oracle's fixed default verb category in the 516.1667 config exposes
/// the new 32-bit transport key. This runs only after a fresh hub ack, on the
/// private DD socket. Use the checksum and fixed trailer to find the running
/// sum at the category. Its 'A' bytes advance the cipher's shift by one each.
pub fn config_key(frame: &Frame) -> Option<u32> {
    if frame.typ != S2C_CONFIG {
        return None;
    }
    let (&checksum, cipher) = frame.payload.split_last()?;
    let category_start = cipher.len().checked_sub(CATEGORY.len() + CONFIG_TRAILER.len())?;
    let mut sum = CATEGORY.iter().chain(CONFIG_TRAILER).fold(checksum, |sum, &byte| sum.wrapping_sub(byte));
    let mut key = 0u32;
    for (&byte, &plain) in cipher[category_start..].iter().zip(CATEGORY) {
        let window = u32::from(byte.wrapping_sub(plain).wrapping_sub(sum));
        key |= window << (sum & 31);
        sum = sum.wrapping_add(plain);
    }
    let plain = decrypt_body(&frame.payload, key).ok()?;
    let tail = plain.strip_suffix(CONFIG_TRAILER)?;
    tail.ends_with(CATEGORY).then_some(key)
}

/// Read the authenticated account and membership from the oracle's client/New.
pub fn identity(frame: &Frame, key: u32) -> Option<Identity> {
    if frame.typ != S2C_TEXT_OUTPUT {
        return None;
    }
    let plain = decrypt_body(&frame.payload, key).ok()?;
    let fields = plain.strip_prefix(MARKER)?.strip_suffix(b"\n\0")?;
    let mut fields = std::str::from_utf8(fields).ok()?.splitn(3, ' ');
    let computer_id = fields.next()?.parse::<u32>().ok()?.to_string();
    let member_days = fields.next()?.parse::<i32>().ok()?;
    let key_name = fields.next()?;
    if key_name.is_empty() || key_name.len() >= 31 || key_name.starts_with("Guest-") {
        return None;
    }
    Some(Identity { key: key_name.to_owned(), computer_id, member_days })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::cipher::encrypt_body;

    #[test]
    fn oracle_config_recovers_full_transport_key() {
        let plain = super::super::messages::world_config(0x2100, 0, 1667,
            Some(std::str::from_utf8(CATEGORY).unwrap()));
        for key in [0, u32::MAX, 0x8123_abcd] {
            let frame = Frame::new(S2C_CONFIG, encrypt_body(&plain, key));
            assert_eq!(config_key(&frame), Some(key));
        }
        let frame = Frame::new(S2C_TEXT_OUTPUT, encrypt_body(b"ordinary output\n\0", 1));
        assert!(config_key(&frame).is_none());
    }

    #[test]
    fn oracle_identity_keeps_display_key_and_signed_membership() {
        let frame = Frame::new(S2C_TEXT_OUTPUT,
            encrypt_body(b"RustDream auth 12345 -1 Test Player\n\0", 0x8123_abcd));
        let identity = identity(&frame, 0x8123_abcd).unwrap();
        assert_eq!(identity.key, "Test Player");
        assert_eq!(identity.computer_id, "12345");
        assert_eq!(identity.member_days, -1);
    }
}
