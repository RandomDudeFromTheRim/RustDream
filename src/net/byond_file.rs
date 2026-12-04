//! File attachments on BYOND server-to-server Topics.

use super::bytes::{Reader, Writer};
use super::messages::{FILE_PACKET, file_name_type, file_offer, file_packet_count};
use super::resource::{make_data, res_id};
use flate2::read::ZlibDecoder;
use std::io::Read;
use std::time::{Duration, Instant};

pub(super) const SERVER_FILE: u16 = 0x0082;
pub(crate) const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
const FILE_MARKER: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct FileOffer {
    pub id: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TopicFile {
    pub connection: u64,
    pub offer: FileOffer,
}

pub(crate) struct Attachment {
    offer: FileOffer,
    name: String,
    bytes: Vec<u8>,
}

impl Attachment {
    pub(crate) fn new(name: String, bytes: Vec<u8>) -> Option<Self> {
        if bytes.len() > MAX_FILE_BYTES {
            return None;
        }
        let offer = FileOffer { id: res_id(&bytes), size: bytes.len() as u32 };
        Some(Self { offer, name, bytes })
    }

    pub(super) fn offer(&self) -> FileOffer {
        self.offer
    }

    /// Return the requested packet. Completion and cancellation require no reply.
    pub(super) fn answer(&self, body: &[u8]) -> Result<Option<Vec<u8>>, ()> {
        let mut reader = Reader::new(body);
        if reader.u32le() != Some(self.offer.id) || reader.u32le() != Some(FILE_MARKER) {
            return Err(());
        }
        match reader.u8() {
            Some(0) => {},
            Some(1 | 2) => return Ok(None),
            _ => return Err(()),
        }
        let packet = reader.u32le().ok_or(())?;
        let count = file_packet_count(self.bytes.len());
        if packet >= count {
            return Err(());
        }
        if packet == 0 {
            let name = &self.name;
            return Ok(Some(file_offer(self.offer.id, self.bytes.len(), file_name_type(name), name, "")));
        }
        let offset = (packet - 1) as usize * FILE_PACKET;
        let end = (offset + FILE_PACKET).min(self.bytes.len());
        Ok(Some(make_data(self.offer.id, packet, count, offset as u32, &self.bytes[offset..end])))
    }
}

pub(super) enum ImportPacket {
    Next(Vec<u8>),
    Completed(Vec<u8>),
}

pub(super) struct ImportTransfer {
    pub request: u32,
    pub offer: FileOffer,
    pub deadline: Instant,
    next_packet: u32,
    compressed: bool,
    transport_size: usize,
    bytes: Vec<u8>,
}

impl ImportTransfer {
    pub(super) fn new(request: u32, offer: FileOffer) -> Self {
        Self {
            request, offer, deadline: Instant::now() + Duration::from_secs(30),
            next_packet: 0, compressed: false, transport_size: 0, bytes: Vec::new(),
        }
    }

    pub(super) fn pull(&self) -> Vec<u8> {
        let mut request = Writer::new();
        request.u32le(self.offer.id).u32le(FILE_MARKER).u8(0).u32le(self.next_packet);
        request.into_vec()
    }

    pub(super) fn receive(&mut self, body: &[u8]) -> Option<ImportPacket> {
        let mut reader = Reader::new(body);
        if reader.u32le()? != self.offer.id || reader.u32le()? != FILE_MARKER
            || reader.u32le()? != self.next_packet
        {
            return None;
        }
        let count = reader.u32le()?;
        if self.next_packet == 0 {
            if reader.u8()? != 1 || reader.u32le()? != self.offer.size {
                return None;
            }
            reader.u8()?; // file type
            reader.cstr()?; // name
            reader.cstr()?; // params
            self.compressed = reader.u8()? != 0;
            self.transport_size = if self.compressed { reader.u32le()? } else { self.offer.size } as usize;
            if self.transport_size > MAX_FILE_BYTES || count != file_packet_count(self.transport_size) {
                return None;
            }
            self.bytes.reserve(self.transport_size);
        } else {
            if count != file_packet_count(self.transport_size) || reader.u32le()? as usize != self.bytes.len() {
                return None;
            }
            let size = (self.transport_size - self.bytes.len()).min(FILE_PACKET);
            if reader.remaining() != size {
                return None;
            }
            self.bytes.extend_from_slice(reader.take(size)?);
        }
        self.next_packet += 1;
        if self.next_packet < count {
            return Some(ImportPacket::Next(self.pull()));
        }
        let mut bytes = std::mem::take(&mut self.bytes);
        if self.compressed {
            let mut decoded = Vec::new();
            ZlibDecoder::new(bytes.as_slice()).take(u64::from(self.offer.size) + 1)
                .read_to_end(&mut decoded).ok()?;
            bytes = decoded;
        }
        (bytes.len() == self.offer.size as usize && res_id(&bytes) == self.offer.id)
            .then_some(ImportPacket::Completed(bytes))
    }
}
