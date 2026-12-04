//! BYOND server-to-server Topics use a separate hello from DreamSeeker login.

use super::byond_file::{Attachment, SERVER_FILE};
use super::bytes::{Reader, Writer, le32};
use super::cipher::{decrypt_body, encrypt_body};
use super::frame::{Frame, FrameReader, encode_frame};
use super::server::{TopicReply, WORLD_TOPIC};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

pub(super) const SERVER_HELLO: u16 = 0x0015;
const VERSION: u32 = 0x204;
const MINIMUM: u32 = 0x1db;
const ACCEPTED_VERSION: u32 = 0x114;
const HELLO_KEY_MASK: u32 = 0x71d8c2a9;
const REPLY_KEY_OFFSET: u32 = 0x2ed486ae;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) struct TopicAddress {
    host: String,
    port: u16,
    topic: String,
}

impl TopicAddress {
    pub(crate) fn parse(address: &str) -> Option<Self> {
        let address = address.split('#').next()?;
        let topic_start = address.find(['/', '?']).unwrap_or(address.len());
        let (authority, topic) = address.split_at(topic_start);
        // Address resolution through a BYOND Hub identifier is separate from
        // connecting directly to a server with a known port.
        let (host, port) = authority.rsplit_once(':')?;
        let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
        let port = port.parse().ok().filter(|&port| port != 0)?;
        if host.is_empty() || host.contains('\0') || topic.contains('\0') {
            return None;
        }
        Some(Self { host: host.to_owned(), port, topic: topic.to_owned() })
    }

    pub(crate) fn export(self, port: u16, attachment: Option<Attachment>) -> Option<TopicReply> {
        let deadline = Instant::now() + TRANSFER_TIMEOUT;
        let mut stream = connect(&self.host, self.port, deadline)?;
        let mut frames = FrameReader::new();
        let (hello, old_key) = make_hello()?;
        write_frame(&mut stream, SERVER_HELLO, &hello, deadline)?;
        let reply = read_frame(&mut stream, &mut frames, deadline)?;
        let key = (reply.typ == SERVER_HELLO).then(|| hello_key(&reply.payload, old_key))??;
        let mut request = Writer::new();
        request.u8(u8::from(attachment.is_some()));
        if let Some(attachment) = &attachment {
            let offer = attachment.offer();
            request.u32le(offer.id).u32le(offer.size);
        }
        request.u32le(u32::from(port)).cstr_wire(&self.topic);
        let request = encrypt_body(&request.into_vec(), key);
        write_frame(&mut stream, WORLD_TOPIC, &request, deadline)?;
        loop {
            let reply = read_frame(&mut stream, &mut frames, deadline)?;
            let body = decrypt_body(&reply.payload, key).ok()?;
            match reply.typ {
                WORLD_TOPIC => return parse_reply(&body),
                SERVER_FILE => {
                    if let Some(packet) = attachment.as_ref()?.answer(&body).ok()? {
                        let packet = encrypt_body(&packet, key);
                        write_frame(&mut stream, SERVER_FILE, &packet, deadline)?;
                    }
                }
                _ => return None,
            }
        }
    }
}

fn connect(host: &str, port: u16, deadline: Instant) -> Option<TcpStream> {
    for address in (host, port).to_socket_addrs().ok()? {
        if let Ok(stream) = TcpStream::connect_timeout(&address, time_left(deadline)?) {
            return Some(stream);
        }
    }
    None
}

fn time_left(deadline: Instant) -> Option<Duration> {
    deadline.checked_duration_since(Instant::now()).filter(|time| !time.is_zero())
}

fn write_frame(stream: &mut TcpStream, typ: u16, body: &[u8], deadline: Instant) -> Option<()> {
    let bytes = encode_frame(typ, body)?;
    stream.set_write_timeout(Some(time_left(deadline)?)).ok()?;
    stream.write_all(&bytes).ok()
}

fn read_frame(stream: &mut TcpStream, frames: &mut FrameReader, deadline: Instant) -> Option<Frame> {
    let mut buffer = [0; 4096];
    loop {
        if let Some(frame) = frames.next().ok()? {
            return Some(frame);
        }
        stream.set_read_timeout(Some(time_left(deadline)?)).ok()?;
        match stream.read(&mut buffer) {
            Ok(0) => return None,
            Ok(size) => frames.feed(&buffer[..size]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
}

fn make_hello() -> Option<(Vec<u8>, u32)> {
    let key = getrandom::u32().ok()?.max(1);
    let mut hello = Writer::new();
    hello.u32le(VERSION).u32le(MINIMUM)
        .u32le(getrandom::u32().ok()?)
        .u32le(key ^ HELLO_KEY_MASK)
        .u32le(getrandom::u32().ok()?);
    Some((hello.into_vec(), key))
}

fn hello_key(body: &[u8], old_key: u32) -> Option<u32> {
    let response = decrypt_body(body, old_key).ok()?;
    if !(21..=37).contains(&response.len()) || response.len() % 4 != 1 || response[0] != 0 {
        return None;
    }
    let key_word = 5 + (old_key as usize & 3) * 4;
    Some(le32(&response[key_word..])?.wrapping_sub(REPLY_KEY_OFFSET))
}

/// Answer a native server's hello, which may contain up to three random words
/// before its two trailer words. Errors are returned under the old key too.
pub(super) fn answer_hello(body: &[u8]) -> Option<(Vec<u8>, Option<u32>)> {
    if !(20..=32).contains(&body.len()) || body.len() % 4 != 0 {
        return None;
    }
    let old_key = le32(&body[body.len() - 8..])? ^ HELLO_KEY_MASK;
    if old_key == 0 {
        return None;
    }
    let version = le32(body)?;
    let minimum = le32(&body[4..])?;
    let error = if version < ACCEPTED_VERSION { 8 } else if minimum > VERSION { 9 } else { 0 };
    let new_key = getrandom::u32().ok()?.max(1);
    let mut reply = Writer::new();
    reply.u8(error).u32le(VERSION);
    for index in 0..4 {
        let value = if index == old_key & 3 {
            new_key.wrapping_add(REPLY_KEY_OFFSET)
        } else {
            getrandom::u32().ok()?
        };
        reply.u32le(value);
    }
    Some((encrypt_body(&reply.into_vec(), old_key), (error == 0).then_some(new_key)))
}

fn parse_reply(body: &[u8]) -> Option<TopicReply> {
    let mut reader = Reader::new(body);
    match reader.u8()? {
        0 => Some(TopicReply::Null),
        0x06 => Some(TopicReply::Text(reader.cstr_lossy()?)),
        0x2a => Some(TopicReply::Num(f32::from_bits(reader.u32le()?))),
        _ => None,
    }
}
