# Native Linux and TGS integration

RustDream's runtime is native Rust on Linux. DreamMaker is still required to
compile DM source into DMB bytecode; this is not a replacement DM compiler.

## Runtime launch contract

Build with `cargo build --release --locked` and run from the game's directory:

```sh
/opt/rustdream/byond-dmb world.dmb --auto --listen 0.0.0.0:1337
```

`--auto` enables DMB layout discovery. Omitting `--serve` and `--until-mc` keeps
the listener running. A manager can pass URL-encoded world parameters through
repeated `--params` options (the native `-params` spelling is also accepted).
They are joined and decoded through the ordinary params2list implementation
before global initialization and world/New. The configured listen port is also
visible to those startup procs. A requested ephemeral port is not resolved before
world/New; managed deployments must use a concrete port.

Native extensions must match the runtime host architecture. Linux x86_64 uses
ELF x64 libraries, not Windows DLLs or BYOND's 32-bit extensions. A native ARM64
runtime does not make the x86 DreamMaker compiler an ARM64 program. Compiler
availability and native libraries remain separate deployment dependencies.

## TGS fork

The initial adapter is in
[larp-daemon/codex/rustdream-engine](https://github.com/RandomDudeFromTheRim/larp-daemon/tree/codex/rustdream-engine).
It adds a distinct engine type, commit-SHA version identity, DMB artifacts,
private package installation, native runtime arguments, DreamMaker compilation
and DMAPI engine identity. BYOND and OpenDream remain separate engine choices.

Read that fork's RustDream package instructions before uploading a custom engine.
The operator supplies the runtime, a native DreamMaker installation and its
required libraries privately; RustDream releases do not redistribute BYOND.
The installer rejects missing or escaping package paths. Existing deployment
validation remains enabled.

This is an experimental engine adapter, not verified production TGS support.
The runtime still lacks world.Export HTTP callbacks used by DMAPI v5, and its
default world.Reboot does not reload/reconnect the world. Full startup validation,
watchdog updates, deployment swapping, port reassignment and reboot/reattach must
be exercised end to end before declaring the managed lifecycle supported.
Initial process termination uses TGS's existing forced-stop fallback; graceful
POSIX shutdown must not be assumed.

## Authentication and Hub listing

TGS already loads each engine installation's `server.env`. Optional native DD
certification can be configured there without adding host flags to world.params:

```text
RUSTDREAM_DD_AUTH=127.0.0.1:27101
```

The explicit `--dd-auth` option takes precedence. The backend must be an IPv4
loopback endpoint with a nonzero port; see [the verifier setup](../tools/dd_auth/README.md).
This optional path still needs a native DreamDaemon and the BYOND hub. It does
not register a game on a public Hub or prove independent WAN-client acceptance.
See [Hub publishing](HUB-PUBLISHING.md) for the separate advertisement design.

## Validation

`.github/workflows/native.yml` builds and runs release unit tests on native
Ubuntu and Windows runners. Those jobs are not DreamDaemon oracle checks or a
Linux full-game soak. Local oracle tools still need BYOND installed; use
`BYOND_BIN` to select its native binary directory.

`python -I tests/tools/check_launch_params.py` compiles a tiny world and compares
empty/repeated encoded parameters, global-initializer visibility and pre-New
world.port against DreamDaemon. The test stores generated files in a temporary
directory. `tests/live/check_dd_auth.py --environment` checks the TGS-style
environment configuration with the stock client.
