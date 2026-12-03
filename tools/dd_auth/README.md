# DreamDaemon account certification

Start the dedicated oracle world from this directory with BYOND 516.1667.
The listener is private to the host.

```powershell
& 'C:/Program Files (x86)/BYOND/bin/dm.exe' oracle.dme
& 'C:/Program Files (x86)/BYOND/bin/dd.exe' oracle.dmb 27101 -ip 127.0.0.1 -safe -invisible -nowebclient
```

Add the private endpoint when launching the RustDream game.

```powershell
byond-dmb.exe game.dmb --auto --listen 0.0.0.0:27100 --dd-auth 127.0.0.1:27101
```

Managed hosts can instead set `RUSTDREAM_DD_AUTH=127.0.0.1:27101` in the
engine installation's `server.env`. An explicit `--dd-auth` takes precedence.
Only IPv4 loopback endpoints with nonzero ports are accepted.

Stock DreamSeeker connects to the game port. RustDream creates a private
DreamDaemon connection for that one socket and forwards its version handshake,
account login and response to the live hub challenge. It requires the fresh
DreamDaemon acknowledgement and checks that DreamSeeker can read and echo a
random challenge under the negotiated post-certification transport key. It
then runs the game's ordinary login gate with the account key, computer ID
and membership result supplied by DreamDaemon. The game receives the actual
RustDream peer address and the original TopicData.

The verifier endpoint must run this oracle on a trusted host. Its configured
loopback connection originates at `127.0.0.2`, which uses DreamDaemon's
ordinary hub path. Keep the port private and use the same `world.domain`
as the game if it has a nonempty domain. The BYOND hub must be reachable.
RustDream closes an account login if it can't complete the live challenge,
including offline and cached-only DreamDaemon acknowledgements. With no
verifier configured, logins receive unverified guest identities.

The stock-client test uses the local BYOND login and a hidden desktop. It
checks two account logins on the same server and an unsigned guest login.
The in-process tests reject the offline certificate challenge and verify
that concurrent sockets keep separate certification state.

```powershell
python tools/scripts/machine_slot.py live -- python -I tests/live/check_dd_auth.py
```

[BYOND Hub publishing design](../../docs/HUB-PUBLISHING.md)
