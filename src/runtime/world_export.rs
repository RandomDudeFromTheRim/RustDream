//! World transfers run off the VM thread. Only completed responses enter DM state.

use super::state::{Frame, TaskState, Val, Vm};
use crate::net::byond_file::{Attachment, FileOffer, MAX_FILE_BYTES, TopicFile};
use crate::net::{byond_export::TopicAddress, server::TopicReply};
use curl::easy::{Easy, HttpVersion};
use xxhash_rust::xxh32::xxh32;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

const MAX_TRANSFERS: usize = 16;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 256 * 1024;
const MAX_LIVE_FILE_BYTES: usize = 64 * 1024 * 1024;
// Compiled cache files have low ids. IconStore's dynamic cache uses bit 31.
const EXPORT_FILE: u32 = 1 << 30;

pub(super) fn is_export_file(value: Val) -> bool {
    value.tag == 0x0c && value.data >> 30 == 1
}

fn is_http_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, address)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !address.is_empty()
    })
}

#[derive(Default)]
struct Response {
    status: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

enum ExportRequest {
    Http(String),
    Topic { address: TopicAddress, source_port: u16, attachment: Option<Attachment> },
}

enum ExportReply {
    Http(Response),
    Topic(TopicReply),
}

impl ExportRequest {
    fn send(self) -> Option<ExportReply> {
        match self {
            Self::Http(url) => Response::get(&url).map(ExportReply::Http),
            Self::Topic { address, source_port, attachment } => address.export(source_port, attachment).map(ExportReply::Topic),
        }
    }
}

fn header_bucket(name: &str, capacity: usize) -> usize {
    let hash = xxh32(name.as_bytes(), u32::MAX).wrapping_mul(0x9e3779b9);
    (hash >> (32 - capacity.trailing_zeros())) as usize
}

// Native HTTP replies expose the transport's header-map iteration through DM lists.
fn ordered_headers(headers: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut buckets: Vec<Vec<(String, String)>> = vec![Vec::new(); 128];
    let mut names = HashSet::new();
    for (original, value) in headers.into_iter().rev() {
        let mut name = original.clone();
        let mut suffix = 2;
        while names.contains(&name) {
            name = format!("{original}32{suffix}");
            suffix += 1;
        }
        names.insert(name.clone());
        let index = header_bucket(&name, buckets.len());
        buckets[index].push((name, value));
        if names.len() > buckets.len() * 3 / 4 {
            let mut grown = vec![Vec::new(); buckets.len() * 2];
            for bucket in buckets.into_iter().rev() {
                for (name, value) in bucket {
                    let index = header_bucket(&name, grown.len());
                    grown[index].push((name, value));
                }
            }
            buckets = grown;
        }
    }
    buckets.into_iter().flatten().collect()
}

impl Response {
    fn get(url: &str) -> Option<Self> {
        if !is_http_url(url) { return None; }
        let mut http = Easy::new();
        http.noproxy("*").ok()?;
        http.follow_location(false).ok()?;
        http.get(true).ok()?;
        http.timeout(Duration::from_secs(60)).ok()?;
        http.http_version(HttpVersion::V11).ok()?;
        http.useragent("libbyond/516.1667").ok()?;
        let mut url = url.to_owned();
        for redirects in 0..=10 {
            http.url(&url).ok()?;
            let response = Self::receive(&mut http)?;
            let Some(next) = http.redirect_url().ok()?.map(str::to_owned) else {
                return Some(response);
            };
            // WinHTTP follows redirects, except a downgrade from HTTPS to HTTP.
            if redirects == 10 || !is_http_url(&next)
                || (url[..5].eq_ignore_ascii_case("https") && !next[..5].eq_ignore_ascii_case("https"))
            {
                return None;
            }
            url = next;
        }
        None
    }

    fn receive(http: &mut Easy) -> Option<Self> {
        let mut response = Self::default();
        let mut header_bytes = 0usize;
        let mut header_complete = false;
        let mut exceeded_body = false;
        let mut invalid_headers = false;
        {
            let mut transfer = http.transfer();
            transfer.header_function(|bytes| {
                header_bytes += bytes.len();
                if header_bytes > MAX_HEADER_BYTES {
                    return false;
                }
                let line = String::from_utf8_lossy(bytes);
                let line = line.trim_end_matches(['\r', '\n']);
                if let Some((_, status)) = line.split_once(' ').filter(|(version, _)| version.starts_with("HTTP/")) {
                    let code = status.split_ascii_whitespace().next().unwrap_or("0");
                    // The Windows transport leaves BYOND's reason-text pointer unset.
                    response.status = format!("{code} (null)");
                    response.headers.clear();
                    header_complete = false;
                } else if line.is_empty() {
                    header_complete = !response.status.starts_with('1') && !response.status.is_empty();
                } else if let Some((key, value)) = line.split_once(':') {
                    if !key.bytes().all(|byte| byte.is_ascii_alphanumeric()
                        || b"!#$%&'*+-.^_`|~".contains(&byte))
                    {
                        invalid_headers = true;
                        return false;
                    }
                    response.headers.push((key.to_owned(), value.trim_ascii().to_owned()));
                }
                true
            }).ok()?;
            transfer.write_function(|bytes| {
                if response.body.len() + bytes.len() > MAX_BODY_BYTES {
                    exceeded_body = true;
                    return Ok(0);
                }
                response.body.extend_from_slice(bytes);
                Ok(bytes.len())
            }).ok()?;
            // DreamDaemon can return headers received before a transfer fails.
            let _ = transfer.perform();
        }
        if invalid_headers || !header_complete {
            return Some(Self { status: "0 (null)".into(), ..Self::default() });
        }
        (header_bytes <= MAX_HEADER_BYTES && !exceeded_body).then_some(response)
    }
}

#[derive(Default)]
pub(crate) struct WorldExports {
    running: BTreeMap<u32, Receiver<Option<ExportReply>>>,
    next_request: u32,
    imports: Vec<(u32, TopicFile)>,
    imported: HashMap<FileOffer, u32>,
    files: HashMap<u32, Vec<u8>>,
    next_file: u32,
    file_bytes: usize,
    unswept_files: usize,
    unswept_bytes: usize,
}

impl WorldExports {
    fn request_id(&mut self) -> Option<u32> {
        let id = self.next_request;
        self.next_request = id.checked_add(1)?;
        Some(id)
    }

    fn start(&mut self, request: ExportRequest) -> Option<u32> {
        if self.running.len() >= MAX_TRANSFERS {
            return None;
        }
        let id = self.request_id()?;
        let (send, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("dm-world-export".into()).spawn(move || {
            let _ = send.send(request.send());
        }).ok()?;
        self.running.insert(id, receive);
        Some(id)
    }

    fn take_ready(&mut self) -> Vec<(u32, Option<ExportReply>)> {
        let mut ready = Vec::new();
        self.running.retain(|&id, recv| {
            let reply = match recv.try_recv() {
                Ok(reply) => reply,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => return true,
            };
            ready.push((id, reply));
            false
        });
        ready
    }

    fn keep_file(&mut self, bytes: Vec<u8>) -> Val {
        if self.next_file >= EXPORT_FILE || self.file_bytes + bytes.len() > MAX_LIVE_FILE_BYTES
        {
            return Val::null();
        }
        let id = self.next_file | EXPORT_FILE;
        self.next_file += 1;
        self.unswept_files += 1;
        self.unswept_bytes += bytes.len();
        self.file_bytes += bytes.len();
        self.files.insert(id, bytes);
        Val { tag: 0x0c, data: id }
    }

    fn sweep_due(&self) -> bool {
        self.unswept_files >= 32 || self.unswept_bytes >= 4 * 1024 * 1024
    }

    pub(super) fn retain_files(&mut self, live: &HashSet<u32>) {
        self.files.retain(|id, _| live.contains(id));
        self.imported.retain(|_, id| self.files.contains_key(id));
        self.file_bytes = self.files.values().map(Vec::len).sum();
        self.unswept_files = 0;
        self.unswept_bytes = 0;
    }

    pub(super) fn file(&self, id: u32) -> Option<Vec<u8>> {
        self.files.get(&id).cloned()
    }

    pub(super) fn contains_file(&self, id: u32) -> bool {
        self.files.contains_key(&id)
    }

    fn imported_file(&self, offer: FileOffer) -> Option<Val> {
        self.imported.get(&offer).map(|&data| Val { tag: 0x0c, data })
    }
}

impl Vm<'_> {
    pub(super) fn start_world_export(&self, argv: &[Val], f: &Frame) -> Result<Val, String> {
        let address = argv.first().copied().unwrap_or_else(Val::null);
        if address.tag != 0x06 {
            return Ok(Val::null());
        }
        let url = self.string_of(address.data);
        let request = if is_http_url(&url) {
            if let Some(method) = argv.get(4).filter(|v| v.tag != 0) {
                let method = (method.tag == 0x06).then(|| self.string_of(method.data));
                if method.as_deref() != Some("GET") {
                    self.diagnose(f, "world.Export HTTP request method is not implemented".into());
                    return Ok(Val::null());
                }
            }
            ExportRequest::Http(url)
        } else if let Some((_, address)) = url.split_once("://").filter(|(scheme, _)| scheme.eq_ignore_ascii_case("byond")) {
            if argv.get(2).is_some_and(|value| self.truthy(value))
                || argv.get(3).is_some_and(|value| value.tag != 0)
            {
                self.diagnose(f, "world.Export BYOND Persist and Clients are not implemented".into());
                return Ok(Val::null());
            }
            let Some(address) = TopicAddress::parse(address) else {
                self.diagnose(f, "world.Export BYOND address requires a host and explicit port".into());
                return Ok(Val::null());
            };
            let source_port = self.world_listener.as_ref().and_then(|listener| listener.local_addr())
                .map_or(0, |address| address.port());
            let attachment = argv.get(1).and_then(|&file| self.export_attachment(file));
            ExportRequest::Topic { address, source_port, attachment }
        } else {
            self.diagnose(f, "world.Export URL protocol is not implemented".into());
            return Ok(Val::null());
        };
        let Some(id) = self.world_exports.borrow_mut().start(request) else {
            self.diagnose(f, "world.Export could not start a transfer".into());
            return Ok(Val::null());
        };
        self.park_world_transfer(id);
        Ok(Val::null())
    }

    fn export_attachment(&self, value: Val) -> Option<Attachment> {
        if matches!(value.tag, 0x06 | 0x27) {
            let raw = self.string_of(value.data);
            let path = self.resolve_path(&raw).canonicalize().ok()?;
            if !super::security::trusted() {
                let base = if self.base_dir.is_empty() { "." } else { &self.base_dir };
                if !path.starts_with(std::path::Path::new(base).canonicalize().ok()?) {
                    return None;
                }
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            let mut bytes = Vec::new();
            std::fs::File::open(path).ok()?.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
            return Attachment::new(name, bytes);
        }
        Attachment::new(String::new(), self.file_bytes(value)?.into_owned())
    }

    pub(super) fn start_world_import(&self) -> Val {
        let Some(file) = self.take_topic_file() else { return Val::null() };
        {
            let mut exports = self.world_exports.borrow_mut();
            if let Some(value) = exports.imported_file(file.offer) {
                return value;
            }
            let Some(request) = exports.request_id() else { return Val::null() };
            exports.imports.push((request, file));
            self.park_world_transfer(request);
        }
        Val::null()
    }

    fn park_world_transfer(&self, id: u32) {
        self.pending.borrow_mut().push(TaskState {
            frames: Vec::new(),
            wake: u64::MAX,
            winget: None,
            prompt: None,
            world_export: Some(id),
        });
        self.suspended.set(true);
    }

    pub(crate) fn take_world_import_requests(&self) -> Vec<(u32, TopicFile)> {
        std::mem::take(&mut self.world_exports.borrow_mut().imports)
    }

    pub(crate) fn complete_world_import(&self, id: u32, offer: FileOffer, bytes: Option<Vec<u8>>) {
        let value = bytes.map_or_else(Val::null, |bytes| {
            let mut exports = self.world_exports.borrow_mut();
            if let Some(file) = exports.imported_file(offer) {
                return file;
            }
            let file = exports.keep_file(bytes);
            if file.tag == 0x0c {
                exports.imported.insert(offer, file.data);
            }
            file
        });
        self.resume_world_transfer(id, value);
    }

    fn resume_world_transfer(&self, id: u32, value: Val) {
        let position = self.pending.borrow().iter().position(|task| task.world_export == Some(id));
        let Some(position) = position else { return };
        let task = self.pending.borrow_mut().remove(position);
        self.resume_chain_with(task.frames, Some(value));
    }

    pub(super) fn pump_world_exports(&self) {
        let sweep = self.world_exports.borrow().sweep_due();
        if sweep {
            self.sweep_export_files();
        }
        let ready = self.world_exports.borrow_mut().take_ready();
        for (id, reply) in ready {
            let value = match reply {
                Some(ExportReply::Http(reply)) => self.export_http_reply(reply),
                Some(ExportReply::Topic(TopicReply::Num(number))) => Val::num(number),
                Some(ExportReply::Topic(TopicReply::Text(text))) => Val { tag: 0x06, data: self.alloc_string(text) },
                Some(ExportReply::Topic(TopicReply::Null)) | None => Val::null(),
            };
            self.resume_world_transfer(id, value);
        }
    }

    fn export_http_reply(&self, reply: Response) -> Val {
        let lists = self.lists();
        let result = lists.create(Vec::new(), false);
        let text = |s: String| Val { tag: 0x06, data: self.alloc_string(s) };
        lists.set(result, text("STATUS".into()), text(reply.status));
        for (name, value) in ordered_headers(reply.headers) {
            let key = text(name);
            let value = text(value);
            if let Some(previous) = lists.get(result, key) {
                if previous.tag == 0x28 {
                    lists.append(previous.data, &[value], &[]);
                } else {
                    let duplicates = lists.create(vec![previous, value], false);
                    lists.set(result, key, Val { tag: 0x28, data: duplicates });
                }
            } else {
                lists.set(result, key, value);
            }
        }
        let content = if reply.body.is_empty() {
            Val::null()
        } else {
            self.world_exports.borrow_mut().keep_file(reply.body)
        };
        lists.set(result, text("CONTENT".into()), content);
        Val { tag: 0x28, data: result }
    }
}


#[cfg(test)]
mod tests {
    use super::is_http_url;

    #[test]
    fn http_export_accepts_generic_http_addresses() {
        assert!(is_http_url("http://127.0.0.1:5000/other"));
        assert!(is_http_url("https://example.test/path?query=value"));
        assert!(is_http_url("HTTP://localhost:5000/"));
        assert!(!is_http_url("http://"));
        assert!(!is_http_url("file:///private.txt"));
        assert!(!is_http_url("ftp://example.test/file"));
    }
}
