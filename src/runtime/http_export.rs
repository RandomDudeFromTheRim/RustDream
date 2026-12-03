//! HTTP Export runs off the VM thread. Only completed responses enter DM state.

use super::state::{Frame, TaskState, Val, Vm};
use curl::easy::{Easy, HttpVersion};
use xxhash_rust::xxh32::xxh32;
use std::collections::{BTreeMap, HashMap, HashSet};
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
pub(crate) struct HttpExports {
    running: BTreeMap<u32, Receiver<Option<Response>>>,
    next_request: u32,
    files: HashMap<u32, Vec<u8>>,
    next_file: u32,
    file_bytes: usize,
    unswept_files: usize,
    unswept_bytes: usize,
}

impl HttpExports {
    fn start(&mut self, url: String) -> Option<u32> {
        if self.running.len() >= MAX_TRANSFERS {
            return None;
        }
        let id = self.next_request;
        self.next_request = id.checked_add(1)?;
        let (send, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("dm-http-export".into()).spawn(move || {
            let _ = send.send(Response::get(&url));
        }).ok()?;
        self.running.insert(id, receive);
        Some(id)
    }

    fn take_ready(&mut self) -> Vec<(u32, Option<Response>)> {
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
        if bytes.is_empty() || self.next_file >= EXPORT_FILE
            || self.file_bytes + bytes.len() > MAX_LIVE_FILE_BYTES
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
        self.file_bytes = self.files.values().map(Vec::len).sum();
        self.unswept_files = 0;
        self.unswept_bytes = 0;
    }

    pub(super) fn file(&self, id: u32) -> Option<Vec<u8>> {
        self.files.get(&id).cloned()
    }
}

impl Vm<'_> {
    pub(super) fn start_http_export(&self, argv: &[Val], f: &Frame) -> Result<Val, String> {
        let address = argv.first().copied().unwrap_or_else(Val::null);
        if address.tag != 0x06 {
            return Ok(Val::null());
        }
        let url = self.string_of(address.data);
        if !is_http_url(&url) {
            self.diagnose(f, "world.Export URL protocol is not implemented".into());
            return Ok(Val::null());
        }
        if let Some(method) = argv.get(4).filter(|v| v.tag != 0) {
            let method = (method.tag == 0x06).then(|| self.string_of(method.data));
            if method.as_deref() != Some("GET") {
                self.diagnose(f, "world.Export HTTP request method is not implemented".into());
                return Ok(Val::null());
            }
        }
        let Some(id) = self.http_exports.borrow_mut().start(url) else {
            self.diagnose(f, "world.Export could not start an HTTP transfer".into());
            return Ok(Val::null());
        };
        self.pending.borrow_mut().push(TaskState {
            frames: Vec::new(),
            wake: u64::MAX,
            winget: None,
            prompt: None,
            http_export: Some(id),
        });
        self.suspended.set(true);
        Ok(Val::null())
    }

    pub(super) fn pump_http_exports(&self) {
        let sweep = self.http_exports.borrow().sweep_due();
        if sweep {
            self.sweep_export_files();
        }
        let ready = self.http_exports.borrow_mut().take_ready();
        for (id, reply) in ready {
            let position = self.pending.borrow().iter().position(|task| task.http_export == Some(id));
            let Some(position) = position else { continue };
            let task = self.pending.borrow_mut().remove(position);
            let value = reply.map_or_else(Val::null, |reply| self.export_reply(reply));
            self.resume_chain_with(task.frames, Some(value));
        }
    }

    fn export_reply(&self, reply: Response) -> Val {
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
        let content = self.http_exports.borrow_mut().keep_file(reply.body);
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
