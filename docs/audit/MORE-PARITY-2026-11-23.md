# More-parity integration and round investigation

Merged experiments/more-parity through `c46cc3b` on mothgentake2. The first
three commits fix appearance transform copying, transform copy-on-read and
built-in client vars; the later commit changes ordered HUD diffing. Retained
our null-transform identity handling alongside the incoming copy-on-read rule.
Two GPT-6.1 Terra medium source readers reviewed the merged runtime baseline
`9fb80cd`; the later screen commit was inspected separately.

## Live report

The supplied logged.txt is preserved locally in
`logs/more-parity-reported-session.txt`: 22 runtime events, 17 verbatim messages.
Six events are profiler warnings; three are old-style signal-registration
warnings, and three concern invalid assets/the missing font. The font failure
also precedes null.legacy during asset URL lookup. TTS connection refusal is
an unavailable localhost service. Remaining validation/null-read reports are
not established as runtime-versus-DD discrepancies by this log alone. No FNF
exception in the log proves why player animation/buttons failed. The gag-room
sound-length error passes null; it does not establish failure to spawn a train.

[Game/source review](FNF-SOURCE-2026-11-23.md) separates those unknowns from
verified code paths. Train dialogue uses absolute deadlines set before room
loading; long loads can make successive lines overdue. Weird Route prepares
the large factory and lake before teleporting. Those are timing explanations
to measure, not confirmed diagnoses of this session. Player-only animation,
opponent portrait position, black corpse, buttons, walls and parallax require
post-merge replay. The named OpenDream attempt was compared directly: its
normal-direction get_step path provides no demonstrated titanium/pod smoothing
fix. Its bilinear smoothing notes concern transformed sprites, not adjacency.

## Round performance evidence

The release profile in `logs/more-parity-round-profile` used the same production
DMB, `--until-mc 300000 --headless-round 300000 --round-sim 2000 --serve 4`,
4 GiB explicit guard and a 270-second boot wall limit. It completed with exit 0:
MC tick 3940 at 139.351 seconds; playing tick 4069; final tick 6069. It contains
actual round processing, but no live client or FNF battle. Profiling overhead
and bootstrap cost prohibit treating its total time as live input latency.

In the final 30-second profile window (tick 5540), weakref.resolve has 17.693
seconds self time across 1085 calls; garbage HandleQueue has 1.755 seconds,
RunQueue 1.050 seconds and light_source/update_corners 0.552 seconds. These
are instrumented wall-time costs, not a controlled CPU benchmark. Locate is
expensive in the same window. BYOND uses a keyed tag tree; our tag fallback
scans the heap. Confirm actual lookup inputs before attributing all locate
time to tags. A faithful index requires assignment/deletion coverage and
duplicate-tag ordering; it is not implemented here.

An immutable-class-default cache experiment preserved the tag probe but its
three-run release microbenchmark medians were 0.210437 versus 0.208021 seconds.
That difference is noise; the cache was discarded. Benchmark tool and fixture
remain reproducible. The baseline executable preceded the last HUD merge;
the workload exercises no HUD operations. No speedup is claimed.

[Engine performance review](PERFORMANCE-SOURCE-2026-11-23.md) ranks tag indexing,
owned continuation resumption, complete HUD invalidation and reference-count
accounting. Do not increase refcount snapshot staleness or alter sleep ordering
to improve a number.

## Live instrumentation

`RUSTYOND_SERVE_TIMING=1` enables command queue wait and command execution
records, plus VM, map/HUD and poll-gap records for stalls of at least 100 ms.
Use it with `RUSTYOND_WIRE_LOG=hud` on an actual FNF session; it does not change
tick scheduling. Low ping and displayed TD do not substitute for these wall
times. `hud_detail` is separate, verbose screen-membership tracing.

## Additional screen issue found while validating the merge

The new live fixture adds the same object through both += and Add, then removes
it. DD keeps unique client.screen membership. Previously ours kept duplicates,
so removal left a stale object and produced 2341 differing pixels. Ordinary
list subtraction correctly removes only the last matching occurrence and is
covered separately by screenorder. The fix handles screen insertion through
+= and Add without changing ordinary-list behavior. Other special screen-list
operations and assignment alias semantics are not claimed complete.

The SQLite marker-string regression is also fixed: raw database text that
matches a compiled string reuses that identity without confusing a genuine
Unicode replacement character with a raw BYOND control byte.

From the user's latest instruction onward, validation and performance tests
use release builds; earlier fast-build results are not performance evidence.

Final parity validation at `66fabcc`: release Rust tests 235/235; differential
2292 checks, 2241 PASS, zero FAIL, 51 N/A. The release visualgraph comparison
passes all three 160,000-pixel map images including repeated screen adds and
removal. Four raw name cases match DD. The new client.vars live case also
matches both engines. These are focused checks, not a full FNF acceptance run.
