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

Each client gets its own WebView2 profile under `%TEMP%\rustyond-live-webview`
(`cleanup` deletes them). DreamSeeker's default profile is shared with the
BYOND pager, whose browser process runs on the user's desktop; a hidden client
that joins it gets no working browser controls, so every HTML pane (TG's Status
tab, chat, lobby) stays blank or on "Loading..." and no page sends a Topic.

## Several clients, browser panes and captures

```bash
$S -Action start -Port 26002 -DevTools 9333         # prints the client's pid
$S -Action start -Port 26002 -DevTools 9334         # a second client, its own port
$S -Action keys -ClientPid <pid> -Keys up,right     # act on one of them
$S -Action shot -ClientPid <pid> -Out "$TEMP/b.png"

python -I tests/live/devtools.py list --port 9333                 # the client's pages
python -I tests/live/devtools.py console --port 9333 statbrowser  # console + network errors
python -I tests/live/devtools.py eval --port 9333 statbrowser "status_tab_parts"

# Wire capture: point the client at the relay instead of the server.
python -I tools/proxy/wire_relay.py 26012 26002 cap.txt          # cap.txt, cap.txt.2, ...
python -I tools/proxy/decode_capture.py cap.txt --hex 32
```

For TG, pass `-Title 'Station 13'` (from Git Bash a leading `/` in `-Title`
is rewritten into a path). Serve TG's minimal Runtime Station for this
(`python tools/scripts/build_tg.py ABSOLUTE_MINIMUM`, then
`serve.py --dmb ../tgstation/tgstation.absolute_minimum.dmb`) unless the check
needs the full station. A localhost client is a TG admin (`!localhost!` rank).

What to compare against dd.exe: the room and floor are drawn, the player is
red at 2,2 (the first turf it can enter), the boxes and the wandering NPC are
visible and the NPC moves, arrow keys move the player one tile with a `LIVE:
moved` line each, the `Where` verb is listed and answers. With two clients,
each sees the other's mob and its moves.

Keys: every DreamSeeker on one machine sends the same machine digest, so
rustyond keys them all as one `Guest-<computer id>`, and, as on dd.exe, a
second connection with that key ends the first. dd.exe logs the client in with
the BYOND account the pager is signed in to, with the same result. To keep two
clients on one rustyond server, connect the second through `key_relay.py`,
which rewrites one byte of the login's machine digest so the client gets a
distinct, stable computer id (each `--salt` 1-255 is its own key):

```bash
python -I tests/live/key_relay.py 26003 26002 --salt 1 &   # prints the new Guest key
$S -Action start -Port 26002 -DevTools 9333                # client A, direct
$S -Action start -Port 26003 -DevTools 9334                # client B, through the relay
```

Generated files (`live.dmi`, `live.dmb`, `live.rsc`, screenshots, logs) are not
committed.

## client/New return value

`client_new.py` serves `clientnew/case_a.dme` .. `case_e.dme` (cases in
`clientnew/clientnew.dm`) on dd.exe and rustyond, connects one hidden client to
each and compares what the worlds log:

```bash
python tools/scripts/machine_slot.py live -- python -I tests/live/client_new.py --build fast
```

dd.exe ignores the value `client/New` returns; what decides the connection is
whether the client has a mob afterwards.
