# Voidcrew FNF and movement runtime review

## End-of-session handover

The user reports that runtime errors are now rare, but substantial behavioral
failures remain. Next session should start from the owning game/runtime source
and the relevant protocol or implementation evidence, using probes to confirm
the rule and live testing to verify the actual feature. Passing reduced probes
does not establish working FNF, movement, sprites or lighting in the full game.
No further fixes were attempted after this feedback.

Stopped the tracked server on port 25566 at the user's request. Preserved the
final run locally under
`logs/handover-2026-11-22-final-session/`: `25566.out`, `25566.err`, the running
commit in `commit.txt`, recently modified game logs under `game-logs/`, and a
SHA-256 manifest. The game-log collection covers the preceding three hours,
so it can include earlier test runs as well as this final session. These raw
logs are ignored local artifacts and must stay out of git. Start the next
investigation from this archive before launching another server.

The input is the user's live run on Voidcrew-Mothgen and the stdout retained
before stopping the tracked server on port 25566. That stdout has 304 rendered
runtime reports at 25 normalized sites. The UI reported 988 runtimes and 685
skipped reports at its capture time. These are different counters and capture
windows. No full-game DreamDaemon comparison was supplied, so the normalizer's
RUST_ONLY labels do not prove that every site is a runtime bug.

## Confirmed runtime divergences

| Chain | Reports in retained stdout | Evidence and correction |
| --- | ---: | --- |
| Limb-rig pose construction | 222 | `rig_chain` tries `list += matrix`; the matrix handler rejected it before list append ran. DD appends the matrix as one element. Missing pose entries then cause the chain-index and matrix-times-null failures. The shared matrix handler now leaves list addition/removal to list operations. `rigmatrix` checks aliases, binary addition, removal and a three-segment pose update/composition against DD. |
| AI interaction | 51 | The caller passes null modifiers to `list2params`. DD returns empty text; Rust raised an error. `nullparams` locks down the empty text result. |
| Signal registration and movement | 3 | Logged calls include `RegisterSignal(0, ...)`, `UnregisterSignal(0, ...)`, and `/list/Exit()`. Rust allowed non-atoms to become movable locations. DD clears invalid locations to null, including when the old location was valid. `invalidloc` covers numbers, lists, datums, paths and null. Correlation with these exact full-game sites still needs the new live run. |
| Pickup animation | 2 | `image(icon=src).transform.Scale()` reads a null transform. DD supplies an identity matrix. The image transform read now supplies the normal shared identity/copy behavior. `imagetransform` checks scaling the image while the donor stays unchanged. |

Overanimated enables the limb rig, and FNF opponents also add that quirk. The
game draws rig parts through visual contents and updates their poses when they
move. The confirmed pose-construction failure is therefore a direct candidate
for the disappearing mob. A full Overanimated/FNF movement replay is required
before claiming that the visible symptom is eliminated.

## Other reported sites

| Site or group | What current evidence establishes | Next check |
| --- | --- | --- |
| `getrev.dm:45` | Reads `.len` on null test-merge metadata. | Check the TGS default return and game fallback with DD. |
| Ship crew outfit / Backup Shuttle occupancy | Explicit game validation rejects the supplied job/outfit or shuttle definition. | Inspect the rejected type and effective defaults before changing validation. |
| Profiler warnings | Game emits these when `world.Profile()` returns no data. This runtime still lacks the profiling data expected there. | Implement and probe the profiling API separately. |
| TTS | Actual HTTP connection to configured localhost:5002 is refused. | Start/configure TTS if that optional feature is wanted. |
| Grown object without seed | Explicit initializer validation sees no usable seed. | Reduce the spawner/outfit call chain and seed default. |
| `tgfont.eot` and null asset `.legacy` | The exact filesystem font path is absent; an asset lookup later returns null. | Check packaged resources and registration before deciding whether the runtime or checkout is responsible. |
| Missing ckey in role-ban lookup | The game called `is_banned_from` without a key. | Trace the caller and client/mob lifecycle. Guest identity alone does not prove the cause. |
| Null security-level shuttle `.mode` | The code reads `SSshuttle.emergency.mode` while the emergency reference is null. | Inspect shuttle initialization and its earlier failures. |
| Legacy signal-list warning | An explicit deprecation warning in the game; distinct from the indexing errors. | Update game callers separately if desired. |
| Empty serialized logging data | The game rejects an empty serialized list. | Inspect `serialize_list`'s implementation/return for that datum. |
| `shell()` safety violation | The runtime's configured safe mode refuses the shell request. | Identify the caller; retain the security setting. |

## Main update

Merged main through `968507d`. Its five new commits add reference documentation
and oracle probes. The added world-state probe exposed a separate `sleep(0)`
ordering divergence: Rust delayed it one tick. Zero sleep now yields through the
scheduler in the current tick, matching the DD order in that probe. Focused
world-state, control-flow and lifecycle checks pass.

Probe output and the original server log are generated local artifacts under
`logs/` and the differential fixture folders. They are excluded from commits.

## Post-fix boot window

The release reached MC initialization at tick 4,428 after 85.28 seconds. The
audit covers that boot and four following ticks, not the played FNF session.
It records 15 errors at ten distinct messages (13 call-chain rows). The retained
boot audit contains no limb-rig matrix cascade, signal-index failure, invalid
location `Exit`, or pickup-transform failure. It still reports revision metadata,
outfit validation, profiling, TTS, Backup Shuttle validation, missing seed, font
registration and the safe-mode shell refusal.

The background-loop regression also exposed an inadequate test-driver window:
after its 25 fixed reads the counter was at 2,996,874 of 3,000,000 iterations.
The driver now supports bounded completion polling with `--exec-seq-until` and
compares the completed result with the same full DD result. The fixture reports
its partial counter if unfinished, making a timeout diagnosable.
