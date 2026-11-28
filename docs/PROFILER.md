# Live round profiler

## Per-command text timings

Set `RUSTYOND_INPUT_LOG` to an absolute, **new** `.txt` path in an existing
directory before starting a release server. It writes one TSV event per receive,
enqueue, dequeue, dispatch start/end and following server flush boundary. Command
IDs connect those events; columns include connection, move direction or verb ID,
inter-input gap, age since the socket read, queue depth, dispatch slice duration,
world tick and proc path. Command arguments and chat text are not recorded.

```powershell
$env:RUSTYOND_INPUT_LOG = Join-Path $PWD 'logs/input-session.txt'
# Start the release server normally. The file appears at its first command.
# Read a running or completed trace:
python tools/scripts/input_latency_report.py logs/input-session.txt --out logs/input-summary.txt
```

The summary groups p50/p95/p99/max delays by proc and lists the worst individual
commands. Inspect queue wait separately from dispatch slice time and the gap to
the next flush. An input gap is between socket-read observations, not between
physical keypresses. Packets can wait in the kernel while the VM is busy; use the
sampled profiler's poll gaps and serve stages to diagnose that missing interval.
A flush boundary is a server flush attempt, not proof that an effect was sent,
acknowledged or rendered. A sleeping proc's later work is outside its first
dispatch slice; the sampled call tree and VM-drain timings cover that work.

The VM uses a nonblocking channel with at most 8,192 queued events. A worker
buffers disk writes, flushes every 250 ms, reports dropped events and stops at
256 MiB. The report warns about loss/capping. File creation and writer failures
are also logged to stderr. Existing files are never overwritten. Graceful server
shutdown drains the worker; forced termination can lose queued/buffered events.
The command log is independent of capture flags and can run alongside sampled
captures without enabling the expensive per-opcode timers.

`python tests/live/check_input_latency.py` checks complete command timelines using
the hidden client kit and a small generic world. It always uses the release build.

The release server can record sampled DM stacks, slow serve stages and selected
FNF or Weird Route callbacks in a self-contained HTML report. The page opens
locally and makes no network requests. The sampler and the older
`RUSTYOND_PROFILE` per-call/opcode timer are independent. Leave the latter
unset when measuring a normal round.

## Capture a round

Set an **absolute** flag path before launching the server. Use a path in an
existing local folder where the server can create a report. The environment
belongs to the server process at launch. Servers already launched without it
cannot see later changes to the shell environment.

```powershell
$env:RUSTYOND_CAPTURE_FLAG = Join-Path $PWD 'logs/round-profile.flag'
# Optional for a targeted reproduction. Leave unset for an overhead comparison.
$env:RUSTYOND_CAPTURE_GAME_TRACE = '1'
# Use your normal release serve command and existing launch options.
python tools/scripts/serve.py start --engine ours --build release --dmb 'G:/Voidcrew-mothgen/tgstation.dmb' --port 26002 --max-sec 0
```

Once the round is ready, create the empty flag. Wait for `[capture] started`
in the server stderr before starting the reproduction. Remove the flag when
the symptom has occurred and wait for `[capture] saved`.

```powershell
New-Item -ItemType File -Path $env:RUSTYOND_CAPTURE_FLAG
# Play through the hitch, FNF death screen or Weird Route transition.
Remove-Item -LiteralPath $env:RUSTYOND_CAPTURE_FLAG
```

Open the timestamped `round-profile.*.html` next to the flag. Send that file
and the approximate in-game action/time if you want someone to inspect a
hitch. It contains DM proc names and, with tracing enabled, selected runtime
object and appearance state. Keep the file local unless you intend to share
that data. Use the same flag for another capture after the previous save. A
capture ends automatically after 15 minutes, checked between serve-loop
iterations. Remove the flag before starting another window. A graceful shutdown
also flushes the report. Stop and save before using a tool that terminates the
process.

## Read the report

- **Serve timings** include command queue wait, command dispatch, VM drain,
  world tick/Stat, map mutations, view sync, HUD, outbound and network poll.
  Poll includes its intentional wait. Stage durations can overlap. Queue wait
  starts when the serve loop enqueues a decoded move or verb. Mouse and Topic
  execution have separate rows.
- **Call tree** counts sampled stacks. Inclusive counts include descendants and
  self counts show where the sampled stack ends. The nominal 5 ms clock
  advances during DM execution, excluding time between root invocations. The
  VM checks it at bytecode checkpoints, root returns and a subset of nested
  returns. Long native calls or uninterrupted work can miss several sample
  intervals. Frame error counts can include several frames unwinding the same
  runtime error. Existing error logs still carry the runtime diagnostics.
- **Hitches and game trace** are ordered by when the event was recorded.
  Stages lasting at least 100 ms enter this timeline. Profiled game callbacks
  show per-slice enter/resume/yield/return/error, world time in deciseconds,
  object identity, available button/actor/rig/HUD fields, appearance fields,
  client.screen membership and up to 12 IDs on each vis relation. Filter by
  `show_buttons`, `pop_in`, `weird_route_build_factory`, `prepare` or `put`.
  A yield with no subsequent resume in the window can help narrow the issue.
  The trace matches a small set of known game proc paths. It observes VM state
  at boundaries, so client rendering and intermediate changes need separate
  evidence.
- Capture memory is bounded to 8,192 distinct stacks at up to 64 frames and
  the latest 2,048 events. The page shows saturated or truncated samples,
  missed intervals, and older events evicted by the ring. Completed files
  stay on disk until you remove them. A worker thread renders and writes the
  report after stop. The VM takes the live snapshots on its own thread.

## Release smoke test and overhead

```powershell
python tools/scripts/machine_slot.py build --slots 1 -- cargo build --release
python tools/scripts/machine_slot.py live -- python tests/profiler/check.py
```

The smoke test uses a small local DM serve fixture. It checks trace
enter/yield/resume/return, samples and hitch timings, then alternates active
and inactive runs with tracing disabled. It reports wall time and checks an
identical workload checksum. In seven release pairs, the medians were 888.4 ms
inactive and 893.2 ms active (+0.5%). Individual runs varied by more than the
median difference. HUD-heavy live-round overhead requires a paired round
capture with comparable actions.
