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
| `--net-max-out-bytes` | 8,388,608 | Combined queued socket output, deferred UI bytes, and unsent pushed whole-file transfer/deferred-offer bytes per link |
| `--net-max-active-transfers` | 64 | Concurrent active resource/file transfers tracked per link |
| `--net-transfer-timeout-secs` | 60 | Base idle timeout in seconds for active transfers (plus 4 KiB/s last-packet transit allowance) |
| `--net-max-ids-per-message` | 4096 | Maximum 4-byte IDs processed per poll, area, appearance, or verb request frame |
| `--net-topics-per-tick` | 32 | `Topic()` requests (`0x0024`) admitted per link per tick |
| `--net-mouse-per-tick` | 64 | Mouse input events (`0x0002` subtypes 3..=8) admitted per link per tick |
| `--net-list-requests-per-tick` | 16 | Prompt/verb list expand/resolve and verb-definition requests per link per tick |
| `--net-world-args-per-tick` | 1 | `in world` expand/resolve (`0x007c`, plain `0x002d`) requests per link per tick |
| `--net-stat-tabs-per-tick` | 4 | Stat-panel tab selections (`0x006b`) admitted per link per tick |
| `--net-commands-per-tick` | 64 | Movement and verb commands (`0x0002` subtypes 0/2) admitted per link per tick |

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
the entire process heap. Static/dynamic `load_rsc` bundles stream lazily via shared
`Arc<[u8]>` slices (`BundleStream`) instead of per-connection buffer copies, while
pushed whole-file transfers charge unsent payload and deferred offer bytes against
`--net-max-out-bytes` until pulled, expired, or cleared on reboot. Duplicate packet
pulls are ignored, active transfers beyond `--net-max-active-transfers` refuse extra
bundle declarations and queue deferred file offers per link, idle active transfers
expire after `--net-transfer-timeout-secs` plus a 4 KiB/s last-packet transit allowance
(refreshed while queued output progresses on socket writes), and multi-ID request frames
(`ref poll`, `area query`, `appearance resend/drop`, `verb request`) truncate beyond
`--net-max-ids-per-message` with rate-limited diagnostics. Per-link per-tick VM command
work budgets hold at most one excess frame at the head of the link (`Intake`) while leaving
later input untouched in the frame reader and TCP receive buffer until the next tick;
`advance_tick_after_poll` carries over events admitted during the poll that started a tick
so bursts straddling a tick boundary cannot admit double the budget, EOF does not drop
buffered budgeted frames, and `in world` expand/resolve verifies verb ownership and reuses
a per-tick lazy world-atom name cache. These protections do not establish complete
denial-of-service resistance.

When the shared receive cap is full and every buffered holder has an incomplete
frame, one holder is closed to recover capacity. Non-active links are preferred,
then the largest buffer and oldest connection. Complete/invalid frames instead
progress through ordinary dispatch/teardown. This also breaks pressure deadlocks
that would otherwise prevent reading EOF. Recovery diagnostics are rate-limited.
