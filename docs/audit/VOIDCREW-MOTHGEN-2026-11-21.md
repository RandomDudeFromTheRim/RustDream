# Voidcrew Mothgen runtime triage, 2026-11-21

The capture is from `G:\Voidcrew-mothgen`. It shows Master completing
initialization in 246 seconds, a player joining, and the map reaching z5.
The captured server build was not identified, so each finding below records
whether it comes from the capture, current source, or a current-build probe.
The header reports 186 runtimes and 15 skipped. The attachment has 43 summary
rows and 53 timestamped detail blocks. They overlap and are an excerpt.

## Rendering and map placement

| Symptom | Evidence and next check |
| --- | --- |
| Mobs below tiles | Before the fix below, the initial `appid_for` path in `src/net/wire.rs` omitted the plane and other appearance variables sent on live updates. The initial player record also omitted that tail. The fixture now covers plane ordering at login. |
| Walls do not connect | Voidcrew's `set_smoothed_icon_state` writes a junction-suffixed state. Read `smoothing_junction` and `icon_state` on a two-wall fixture, then check the state in the wire appearance and the requested DMI. This distinguishes smoothing inputs from appearance delivery. |
| Legacy hyperspace visuals | The capture aborts `update_parallax` at line 216. On that call the division can fail if glide size is zero, which BYOND documents as a valid automatic-glide value. The source also attaches contextual layers through `parallax_rock.vis_contents`, and the current wire code has no `vis_contents` delivery path. Reproduce the context change and sample the mob's glide size before adjusting the calculation or appearance transport. |
| Missing PDAs, consoles and possibly mood | Role PDAs declare explicit icon states. Mood is a screen atom with its own `screen_loc` and `mood5` state. Check the live placement, resource ordinal and state for one PDA, one console and the mood atom before linking them to the DMI preview errors. The capture's HUD stack traces name the health doll. |
| APCs look unattached | The mapper warning at `apc_main.dm:240` reports the original offset even though initialization has already recomputed the offset from `dir`. APCs are placed on an area turf and drawn into the wall. The wire fix below covers movable offsets. Check final `dir`, `pixel_x/y`, area registration and the terminal on a real APC. |

The current wire appearance records also omit overlays and underlays. That is
a separate gap to include in a layered stock-client comparison. The small
live-client baseline in RUNTIME-STATUS does not exercise the full Voidcrew
plane and overlay setup.

The first rendering fix shares the map appearance encoder across snapshot and
live updates. The snapshot keys appearance IDs by the encoded body, which
keeps distinct planes distinct. A stock-client packet comparison showed that
movable offsets belong to the `0x0008` in-view records. Those records now send
the VM offsets on the initial map and on subsequent movable updates. The
initial world burst also retains the connection's live player appearance
instead of replacing it with the pre-login snapshot.

The hidden DreamSeeker run from `tests/live/layers.dme` matched DreamDaemon
on all 160,000 map pixels. It verifies the player above a higher-layer
object, an occluded negative-plane box and a positive-plane box with a
13-pixel offset. It covers a likely cause of the Voidcrew layering and APC
display reports. The full game's wall smoothing, PDA and console visuals,
contextual hyperspace, and WebView2 panels still require their own
reproductions.

## Runtime log findings

| Cluster | Assessment |
| --- | --- |
| Profiler write error | Reproduced with current Rust and DD 516.1667. `file(path) << text` failed when parent directories were missing. Rust now creates those directories and appends in DD's format. `tests/probes_diff/fileoutput` covers a fresh nested path and two writes. |
| Profiler stopped warnings | Separate from the write failure. Voidcrew checks for data from `world.Profile(PROFILE_REFRESH)`. The current builtin returns null for all commands. |
| Antagonist/species preview icons | 16 null icon-method rows in the summary. At least the generic antagonist path passes the result of `getFlatIcon()` into `finish_preview_icon()`. Capture the first failure inside the flattening call on the current build. Existing icon and DMI changes postdate some earlier captures, and these rows do not pin down the producer. |
| Atmos and shuttle rotation | The detail excerpt has 29 pipeline gasmix warnings and six bounds errors at `shuttle_rotate_callbacks.dm:102`. That assignment uses the result of `Find(node_dir)` as an index, so compare the pre/post-rotation directions, node slots and pipe initialization with DD before changing list behavior. The handoff records prior DD reproductions of the component bounds paths and related pipeline warnings. It does not establish parity for this exact Silverscale rotation. |
| Revision display, font asset and TTS | `TgsTestMerges()` can return null outside TGS and the game then reads `testmerge.len`. The game declares `tgfont.eot`, but that exact file is absent in this checkout. The TTS connection to localhost:5002 was refused. Treat those sites separately from HUD and rendering. |
| Legacy signal warning and bounds errors | The legacy list-form warning is emitted explicitly by `RegisterSignal()`. The separate indexing failures in registration and unregistration still warrant a reduction using the exact signal keys and lists. |
| Rejected live inputs | The capture shows refused stale or unknown mouse refs and rejected client-proc ids that were presented as verbs. Confirm whether the target was published to the connection and what stock DreamSeeker sent before changing those checks. |

The prior full DD comparison stopped in `navmap_pathfinder.dll` before
Master completed. It cannot establish parity for the live portion of this
capture. No raw server or oracle output is included here.

## Follow-up after the live run

Merged `origin/main` at `41eaf7d` and stopped the tracked server on port
25566. The later runtime list includes a repeatable failure in the
stutter status effect. The Rust regex parser interpreted the literal
opening bracket inside its character class as a nested set. The
translator now escapes that bracket. The exact game pattern, a bracket
at the start of a class, and the POSIX-looking spelling are covered by
the DreamDaemon `regexclass` probe.

DreamDaemon also resets an atom's transform to an identity matrix when
assigned zero or null. Rust formerly exposed the scalar or null to
subsequent reads, including calls like the reported `0.Turn()`. The
`transformreset` probe checks both resets. A full game run still needs
to verify the grown-item call site.

The aquarium failure reproduces without the game. Fresh objects have
empty `vis_contents` and `vis_locs` lists in DreamDaemon. Adding an object
to one list updates the reciprocal list. Assigning null clears both
sides and updates a previously fetched list reference. Rust errors on
the first union because its receiver is unset. The probe isolates the
required list semantics from wire delivery. The cryo initializer also
does `vis_contents += occupant_vis` before its destructor calls
`vis_contents.Cut()`. The error reports that the receiver is the
occupant itself. This matches the unset-list path storing the movable
directly, which the aquarium reduction also exposes.

The later log has 50 pipeline gasmix errors, 50 outlet injector
temperature errors, 21 component bounds errors, and 13 shuttle rotation
bounds errors. Compare the node, parent and gasmix lists at their first
failure and across a shuttle rotation. Prior DreamDaemon reductions
confirm several component errors. Full game parity for this later run
remains open.

The remaining listed sites include the preview icon producer, default
transforms on grown items, health HUD lists, movement and signal
callbacks, and round-start shuttle configuration. The TGS revision,
missing font, legacy signal warning, absent TTS endpoint, invalid decal
locations, and profiler warnings each have distinct game, environment,
or runtime entry points. They remain tracked individually.
