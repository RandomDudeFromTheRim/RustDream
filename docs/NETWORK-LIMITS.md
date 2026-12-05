# Network limit policy

These are configurable RustDream operator protections, not claims about native
DreamDaemon limits. Defaults apply to the existing server and DD certification
bridge. Positive integer arguments are required; invalid options are reported.

| CLI flag | Default | Scope |
|---|---:|---|
| `--net-max-connections` | 512 | All connected links |
| `--net-max-preadmit` | 64 | Links not yet active |
| `--net-max-preadmit-per-ip` | 16 | Non-active links from one normalized IP |
| `--net-connects-per-window` | 32 | Accepted connections per IP/window |
| `--net-connect-window-seconds` | 10 | Sliding admission-rate window |
| `--net-tracked-ips` | 4096 | Rate-history entries; unexpired entries are not evicted to admit rotating IPs |
| `--net-preadmit-frame-bytes` | 4096 | Declared pre-admission frame payload |
| `--net-buffer-bytes` | 16,777,227 | Unread framed bytes per link, including prefix/header |
| `--net-total-buffer-bytes` | 67,108,864 | Unread framed bytes across links |
| `--net-read-bytes-per-poll` | 262,144 | Socket read work per link/poll |
| `--net-frames-per-poll` | 64 | Dispatch work per link/poll |
| `--net-accepts-per-poll` | 64 | Listener accept attempts per poll |
| `--net-max-out-bytes` | 8,388,608 | Combined queued socket output and deferred UI bytes per link |

Loopback bypasses IP rate/per-IP admission caps by default, while global connection
and pre-admission caps still apply. `--net-limit-loopback` enables the IP caps for
local addresses too. IPv4-mapped IPv6 addresses share IPv4 admission history.

Byte/frame work beyond a poll budget is deferred in original order. EOF does not
discard complete buffered frames. Frame headers announcing a payload beyond the
configured capacity are rejected before waiting for that payload. Resource
declarations exceeding the number of manifest entries announced to the client are
rejected explicitly, rather than silently truncating the request.

Output overflow is sticky and ends only that link. It applies to normal encrypted
output, pre-skin UI, raw handshake frames and forwarded DD authentication frames.
Queued live UI frames are not silently dropped to keep an overflowing link alive.
Admission-limit/accept-error messages are aggregated to at most one per minute.

The receive caps count unread data, not allocator-retained vector capacities or
the entire process heap. Output caps exclude retained resource-transfer payloads.
Per-tick VM command budgets, transfer expiry/retention budgets and request-specific
appearance/resource work quotas remain separate follow-up work. These protections
do not establish complete denial-of-service resistance.

When the shared receive cap is full and every buffered holder has an incomplete
frame, one holder is closed to recover capacity. Non-active links are preferred,
then the largest buffer and oldest connection. Complete/invalid frames instead
progress through ordinary dispatch/teardown. This also breaks pressure deadlocks
that would otherwise prevent reading EOF. Recovery diagnostics are rate-limited.
