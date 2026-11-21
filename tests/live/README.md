# Live client smoke test

Connects a stock DreamSeeker to a small world served by dd.exe and by rustyond,
so the two can be compared by screenshot and by server log. The unit tests and
the differential suite never open a real client; this does.

`live.dme` is a walled 15x15 room: a red player mob (`world.mob`), three blue
boxes, a green NPC that wanders, and one verb (`Where`). It declares no
`/client`, so it also checks the built-in client path. `LIVE:` lines in the
server log record login, moves and the verb.

## Run

```powershell
cd tests\live
python make_dmi.py live.dmi
& "$env:BYOND_BIN\dm.exe" live.dme          # or C:\Program Files (x86)\BYOND\bin

# Reference: dd.exe on 26001
& "$env:BYOND_BIN\dd.exe" live.dmb 26001 -trusted -invisible
# rustyond on 26002
..\..\target\release\byond-dmb.exe live.dmb --auto --listen 127.0.0.1:26002 --ticks
```

Then drive the client with `seeker.ps1` (Windows; screenshots need the window
visible on screen):

```powershell
.\seeker.ps1 -Action start -Port 26002          # launch DreamSeeker
.\seeker.ps1 -Action shot -Out $env:TEMP\live.png
.\seeker.ps1 -Action keys -Keys up,up,right      # arrow keys
.\seeker.ps1 -Action text -Text Where           # type a command and press Enter
.\seeker.ps1 -Action close                       # close the game window and its process
```

DreamSeeker hands a new connection to an already-running instance, so the
helper finds the game window by its title (`-Title`, default `Live Test`)
rather than by the launched process. `close` closes the game window and then
ends its DreamSeeker process only if that process shows no other window (so a
pager or another game stays up); WM_CLOSE alone leaves the process running.

What to compare against dd.exe: the room and floor are drawn, the player is
red at 2,2 (the first turf it can enter), the boxes and the wandering NPC are
visible and the NPC moves, arrow keys move the player one tile with a `LIVE:
moved` line each, the `Where` verb is listed and answers. rustyond logs in as
`Guest` because it does not authenticate BYOND keys.

Generated files (`live.dmi`, `live.dmb`, `live.rsc`, screenshots, logs) are not
committed.
