# Live client smoke test

Connects a stock DreamSeeker to a small world served by dd.exe and by rustyond,
so the two can be compared by screenshot and by server log. The unit tests and
the differential suite never open a real client; this does.

**It never touches the user's session.** The client runs on a separate Windows
desktop that is never shown (`DesktopDriver.cs`): input is posted to its window
handles, screenshots come from the window itself (`PrintWindow`), and servers
start without console windows. There is no focus change, cursor movement,
visible window or screen capture, so it can run while someone is working, and
nothing they type can reach the test. `window_watch.ps1` proves it: run it
around a test and it reports any window that appears on the user's desktop.

`live.dme` is a walled 15x15 room: a red player mob (`world.mob`), three blue
boxes, a green NPC that wanders, and one verb (`Where`). It declares no
`/client`, so it also checks the built-in client path. `LIVE:` lines in the
server log record login, moves and the verb.

## Run (from the repo root, Bash)

```bash
python tests/live/make_dmi.py tests/live/live.dmi
"$BYOND_BIN/dm.exe" tests/live/live.dme          # or C:/Program Files (x86)/BYOND/bin

python -I tools/scripts/serve.py start --engine ours --dmb tests/live/live.dmb --port 26002 --build fast
python -I tools/scripts/serve.py start --engine dd   --dmb tests/live/live.dmb --port 26001

S="powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/live/seeker.ps1"
$S -Action start -Port 26002                        # waits for the port, then the window
$S -Action waitlog -Log "$TEMP/rustyond-serve/26002.err" -Pattern 'world burst sent'
$S -Action keys -Keys up,up,right                   # arrow keys (posted, no focus)
$S -Action text -Text Where                         # command bar + Enter
$S -Action waitlog -Log "$TEMP/rustyond-serve/26002.out" -Pattern 'where verb'
$S -Action shot -Out "$TEMP/live.png"               # PrintWindow capture; view it with an image viewer
$S -Action close                                    # closes the window and its process
$S -Action cleanup                                  # ends any DreamSeeker left on the test desktop

python -I tools/scripts/serve.py stop --all          # stops only servers serve.py started
```

`world burst sent` is rustyond's log line for "the client has the map now";
input sent before it can be lost. dd.exe has no such line, so against dd.exe
wait for `LIVE: login` and allow a moment.

`start` refuses to run while a DreamSeeker is open on the user's desktop: a new
instance might hand its connection to that one and show it there.

What to compare against dd.exe: the room and floor are drawn, the player is
red at 2,2 (the first turf it can enter), the boxes and the wandering NPC are
visible and the NPC moves, arrow keys move the player one tile with a `LIVE:
moved` line each, the `Where` verb is listed and answers. rustyond logs in as
`Guest` because it does not authenticate BYOND keys.

Generated files (`live.dmi`, `live.dmb`, `live.rsc`, screenshots, logs) are not
committed.

## Map planes and offsets

Generate `live.dmi` as above and compile `layers.dme` with Dream Maker.
From the repo root, run the hidden-client comparison:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/live/check_layers.ps1
```

The script saves DD and RustDream captures under `logs/`. The red player
sits above the green cover even though the cover has a higher layer.
The blue box on plane 1 is shifted up 13 DM pixels and the identical
box on plane -1 is hidden by the floor. Compare the map region of the
two captures. An optional `-BaselineExe` captures an older build.
