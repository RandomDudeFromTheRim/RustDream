# BYOND Hub publishing

RustDream's DreamDaemon sidecar currently certifies accounts. It closes the
private DreamDaemon link after the authentication exchange, before the game
creates its client. RustDream's `--hub` option supplies Hub metadata to
DreamSeeker as part of skin initialization. BYOND's Hub listing is a separate
registration by a running world. [BYOND publishing guide](https://www.byond.com/docs/publish)

## What DreamDaemon advertises

| Card field | Source |
|---|---|
| Game category | `world.hub` selects the registered game. The operator supplies its Hub password if required. |
| Description, round time and map | `world.status` carries the game-authored text. |
| Full server indicator | `world.game_state` reports full when set to 1. |
| Join | The Hub advertises the port actually opened by the reporting DreamDaemon. |
| Player count | DreamDaemon counts its own eligible live client links. A value in the status text does not populate this field. |

`world.visibility` and the operator's reporting settings control advertising.
DreamDaemon 516.1667 coalesces updates on a timer and sends periodic reports.
The source shows a 30-second default and a Hub-controlled minimum of
30 seconds. [DM reference](https://www.byond.com/docs/ref/contents.html)

## Deployment design

1. Use the same TCP port on a specific game-facing interface for RustDream
   and on `127.0.0.1` for DreamDaemon. A wildcard RustDream bind would overlap
   with the private listener. The public route or NAT must send traffic for
   that port to RustDream. Both processes must share the public endpoint
   seen by the Hub. RustDream already answers the same BYOND connection test
   as DreamDaemon.
2. Carry the running game's name, status, full flag and effective visibility
   to an explicitly enabled publisher. An operator sets the registered Hub
   path and supplies its credentials locally. Round time and map formatting
   remain in the game. Keep the listing disabled while the game is starting
   or unavailable.
3. Keep one genuine DreamDaemon client link for each eligible RustDream game
   session after the VM admits it. This includes the native guest path if
   the game serves guests. Close or decline the link when the game rejects,
   disconnects, replaces or kicks that session. Mirroring authenticated
   socket lifetimes is what lets native DreamDaemon report the population.
   The current certification sidecar needs additional lifecycle integration
   to do this.

The shared-port layout and reachability response were verified locally on
Windows using DreamDaemon 516.1667 and RustDream. The preflight launches an
invisible fixture without a Hub path or credentials, checks both interfaces
and stops both processes.

```powershell
python -I tools/scripts/check_hub_port.py
```

Public registration still needs a controlled test with a Hub entry the
operator can publish to. That test must confirm which external address the
Hub assigned, that Join reaches RustDream, that status and population follow
game changes, and that stopping the game withdraws or expires the listing.
