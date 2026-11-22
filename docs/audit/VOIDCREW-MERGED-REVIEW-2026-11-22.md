# Merged Voidcrew source review

## Baseline and scope

Main `4f28f48` and experiments/new `1ef515d` are merged on mothgentake2.
Runtime review baseline is `6f52b5120191f1aadaec196e1f865b49b4c48531`.
Main's newer shared HUD, own-mob, overlay and resource publication supersedes
older parallel implementations in experiments/new. The latter's turf VV
argument-resolution work is included; its T64 overlay-direction check was
already present and passes.

The user reduced the original six-reviewer plan to two GPT-6.1 Terra reviewers
to conserve usage. Both were paused during integration and explicitly resumed
against the completed baseline. Their task was analysis, with behavior-only
notes crossing from byond-re to this repository. No decompiled implementation
was imported. This is a bounded review, not a complete source-coverage audit.

## Historical symptoms supplied by the user

These describe earlier builds and require post-merge replay:

- FNF songs played, but notes/music HUD did not appear.
- The boombox appeared and sometimes shifted awkwardly.
- Death produced an incomplete black cover without the expected buttons/audio.
- Much earlier Weird Route builds loaded the map under a full white cover.

Do not equate the old symptoms with current defects solely because they look
similar. Main changes address several publication and vision paths, while the
small pixel fixtures cover only their own scenes.

## VM review

See [the behavioral VM note](VOIDCREW-SOURCE-VM-2026-11-22.md).
Weird Route's wave-filter animation and its omitted-target continuation expose
a current gap: the filter is applied immediately and continuation loses its
filter target. The source review does not establish this as the cause of the
historical all-white screen. The initial sound interpretation was corrected
after tracing modern datum output separately from legacy output. The missing
conversion belongs to construction, as described below. Full timer, movement,
callback and argument parity remain unproven.

## Sound fix after source review

The implementation reader inspected the probe's own compiled `/sound/New`
using `--disasm 12` (proc indices are fixture-specific). This stddef proc
copies a scalar file through FCopyRsc, preserves a list, assigns the other
constructor arguments, and calls its parent. Our built-in allocation skipped
that proc. The fix runs it after allocation, including normal named-argument
binding and suspension handling. No decompiled engine implementation was used.

The native source reader separately established that modern datum output
converts non-resource slots into empty references; it does not cache arbitrary
strings assigned later to `.file`. Output now follows that rule instead of
dropping the whole sound. Legacy output has a separate conversion path and
has not been claimed complete in this fix.

FCopyRsc now reuses matching compiled or dynamic file-cache entries. This
preserves resource equality and avoids a fresh byte allocation for each
repeated sound. At delivery, VM cache handles are mapped to client resource
ordinals; newly cached files are declared before the sound message. Sound
resources retain their file kind rather than being declared as generated icons.

The expanded soundargs oracle covers scalar text/file/resource input, missing
paths, direct field assignment, an unconverted file list, identical compiled
bytes under another filename, and repeated dynamic caching. Its 13 checks
pass. Packet unit coverage checks declaration-before-play and manifest reuse.
This fixes a concrete FNF death-audio dependency; actual playback and full
death-screen behavior still need live game testing. It does not fix buttons.

## Visual publication review

See [the behavioral visual note](VOIDCREW-SOURCE-VISUAL-2026-11-22.md), including
its engine-source follow-up. Screen membership, visual-content mutation and
visual invalidation functions were inspected. The runtime's `vis_records`
requires both movable holder and child in the held map-object table. Nullspace
screen holders and the client's own mob use other publication paths. FNF's
death figure embeds the singer with `vis_contents`, exposing an omitted case
in this path. Exact engine wire handling and a DD client comparison remain
required before changing it or attributing the historical symptom to it.

The stock client owns screen-coordinate parsing and range expansion. Merely
using `WEST,SOUTH to EAST,NORTH` is not evidence of a server bug. No independent
DMI/resource defect was established. The filter and visual-publication findings
remain open; only the sound construction/output path has been fixed here.

## Merge verification

- Fast and release builds pass; 229 Rust tests pass.
- Differential suite: 2,263 checks, 2,212 passes, zero failures, 51 N/A.
- Layers and run-time-icon hidden-client fixtures match DD in all three map
  images each: initial, scrolled, and returned, 160,000 pixels per image.
- Watched Voidcrew release boot reaches MC at tick 3,565 in 92.21 seconds.
- Background-loop T3 now uses bounded completion polling, as T5 already did,
  before comparing its full DD result. Fixed read counts were insufficient
  during a simultaneous build; oracle values were not altered.

These checks establish regression status for the merge. They do not establish
that a complete FNF battle, death screen or Weird Route cutscene works.

After sound fix `6e8d29e`: fast/release builds pass; 231 Rust tests pass;
differential 2,272 checks, 2,221 passes, zero failures, 51 N/A. The hidden-client
layers fixture was rerun and matches all three map images. Runtimeicon's six-
image combined coverage above belongs to the pre-sound merge validation.
The post-fix watched release boot reaches MC at tick 4,487 in 82.079 seconds;
local logs are `logs/voidcrew-sound-fix-boot`. The watcher counts two runtime
error lines, not all game `SERVE-ERR` reports. This is a boot check, not a
controlled performance comparison with the earlier run.
