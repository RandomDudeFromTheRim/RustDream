# Game-over colour and turf context menus

## Game-over appearance: confirmed colour-inheritance bug

The user clarified that the shot/stabbed figure exists but is black against
the blackout. Saved release capture `playtest-round-profile.1795388995031.html`
also records `show_buttons` returning with both buttons in client.screen,
alpha 255, at world.time 1662.5 (32 deciseconds after game-over creation).
The figure and buttons have null colour in the VM; the parent blackout is black.

TG `voidcrew/modules/fnf/game_over.dm` defines a black fullscreen parent,
then explicitly sets `color = null` on figure and button children. The wire
publisher ignored null colour and continued into inherited defaults, sending
the parent's black tint. This explains a present, animated silhouette blending
into the background without requiring a missing callback.

The publisher now treats colour nulls as meaningful. Nulls stop the existing
null-aware field lookup at both runtime and compiled class defaults. The
expanded visualgraph fixture covers a child class clearing a black parent,
an instance clearing a black class, and a delayed child-screen button.

Before the change, the hidden stock-client comparison differed at 5,941 map
pixels. After it, initial/moved/returned images match DD exactly, 160,000
pixels each. This tests the actual inheritance/publication mechanism; a full
FNF fight/death replay on the user's character is still the acceptance check
for any other simultaneous game-specific problem.

## Context menu: confirmed missing default-turf verbs

The focused contextmenu fixture places the player above a turf and a full-view
opaque-to-mouse catcher on a lower plane. The same hidden DreamSeeker initially
listed Player and Floor under DD, but only Player under rustyond. The popup
sizes were 169x46 versus 169x26 pixels.

The implicit default-turf appearance publisher always sent an empty verb list.
Other atom publication paths already include verbs. The default turf now
publishes its verbs too. Afterward, both menus match pixel-for-pixel at 169x46.
This is a missing turf menu target, not evidence that every reported extra
catcher entry is fixed. The catcher never appeared as a menu entry in this
reduction. Real TG plane/relay targeting remains a follow-up if the symptom
persists; do not suppress objects by their names.

The reusable hidden-desktop test is:

```
python tools/scripts/machine_slot.py live -- powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/live/check_context_menu.ps1 -Build release
```

It posts right-button window messages with the Shift modifier flag, captures
the popup window itself, and compares images. It does not send input to the
user's desktop or alter their keyboard state. Window-message modifiers are
not proof of a physical keyboard's asynchronous Shift state.

## Source-reader findings and scope

BYOND 516.1667 `GetCidMouseOpacity` at 0x1002d780 decodes the appearance's
two-bit mouse-opacity field with the corresponding plus-one transformation.
Our normal 0/1/2 encoding agrees; no speculative flag patch was made.
TG click.dm's catcher forwards ordinary Click to a parsed turf, but a native
context menu can be built before that DM proc runs.

The source reader separately found that live render_source/render_target nulls
also use a fallback lookup. Their connection to the reported catcher symptom
is unproven and that separate change is not included here. No decompiled code
or raw oracle output is committed.

## Regression validation

- cargo build --release: pass.
- cargo test --release -- --test-threads=1: 235 passed, zero failures.
- run_diff.ps1 -Build release -ReuseOracle -Quiet -Jobs 6: 2301 checks,
  2250 PASS, zero FAIL, 51 N/A.
- check_layers.ps1 -Build release -Fixture visualgraph -CaptureWire: three
  image comparisons pass after the colour fix.
- check_context_menu.ps1 -Build release: native popup images match DD exactly.
- Watched release boot of G:/Voidcrew-mothgen/tgstation.dmb reaches MC at
  tick 4131 after 87.471 seconds, with two runtime-error lines. Command:
  watch_boot.py --build release --max-sec 240 --every 15 --until-mc 10000
  (pass the tick limit after --). Logs remain in logs/gameover-boot and
  logs/gameover-boot-watch.txt. All owned test servers/clients are stopped.
