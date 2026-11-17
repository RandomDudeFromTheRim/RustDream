# NETWORKING — future DreamSeeker layer (notes + links)

**Status: not started.** This file is a map for later, not a design commitment. Runtime correctness
and the Voidcrew round remain the priority.

## What exists locally

- `audit/claude-archive/INDEX.md` + `RUNTIME-NOTES.md` — what the Claude archive found about BYOND
  symbols, the Genesis/static-init story, and the server-side networking symbol names.
- `audit/claude-archive/byond500-libbyond-symbols.txt` — 8,256 demangled exported symbol names from
  the 2013 **500.1205** linux `libbyond.so` (`nm -DC`, names only, no code).
- Filtered groups:
  - `symbols-net-server-send.txt` — `ServerSend*`, `ServerHandleMsg`, `NetMsg`, `DungServer`,
    `ClientNet`, `CDantomClient`, `HandleWebIdLogin`
  - `symbols-net-client-login.txt` — version/key/hub/auth/cert/login helpers
  - `symbols-appearance-map.txt` — `Appearance_*`, `AlphaTable`, `MapPop*`, `LocAdd*`,
    `Animation::ScanAppearances` (server appearance diffing)
  - `symbols-vm-codegen.txt` — DreamMaker codegen names (useful for compiler/opcode semantics, not
    networking)
- No packet captures, protocol spec, or Fugue checkout is vendored here.

## Key caveats

- 500.1205 is a 2013 build; it predates `call_ext`, alist, regex, JSON, filters, `vis_contents`,
  pixloc and modern protocol changes. Treat its symbols as a **function-name map**, not a wire spec.
- 516.1688's `libbyond.so` exports only ~2,240 names (stripped build); no code.
- BYOND's DreamSeeker protocol is undocumented. The realistic path is black-box capture + Fugue's
  decoder, not symbol-name guessing.
- The Claude archive records a hard rule: OpenDream work must not use/load reverse-engineered BYOND
  material (symbols, dmasm, libbyond disassembly, Fugue protocol code). Keep all RE work **local**
  to this runtime tree, never in OpenDream PRs/notes. Same caution for anything published.
- Real DreamDaemon/DreamSeeker can only be run on Windows here; BYOND pager/offline mode and
  trusted mode affect login flows.

## Useful external starting points

| Link | Why |
|---|---|
| https://github.com/toomykins/fugue | **Fugue** — the BYOND client-side protocol work used by the archive; look for `proto/dec_s2c_*` message IDs and client decoding. Best starting point for a decoder. |
| https://github.com/OpenDreamProject/OpenDream | Open-source DM implementation (.NET/RobustToolbox). Server + client + `OpenDreamByondApi`; useful for seeing a second implementation of DM semantics and its own network layer. |
| https://github.com/Arturlang/OpenDream | Fork used in the Pi/OpenDream work per the archive (`MOFFUH-attempt` branch); contains tgui/render fixes and client work. |
| https://github.com/space-wizards/RobustToolbox | Engine OpenDream is built on; relevant if we ever need a reference client/server stack rather than raw sockets. |
| https://github.com/tgstation/tgstation | The real game code whose network-facing behavior matters (`world.Export`, `Topic`, `client`, hub, assets). |
| https://github.com/tgstation/rust-g | The `rust_g` native extension used by tg; reference for `call_ext` extension ABI and file/JSON functions our runtime shims. |
| https://github.com/SpaceManiac/SpacemanDMM | DM language parser/tooling; useful for compiler semantics and dmb internals when checking networking-related builtins. |
| https://www.byond.com/docs/ref/ | Official **DM Reference** — `world.Export`/`Topic`, `client`, `href_list`, `winset/winget`, `browse`, `link`, file/resource rules. |
| https://www.byond.com/docs/guide/ | Official **Dream Maker guide** (language/library behavior; the source of some semantics we probe). |
| https://www.byond.com/ | Hub/portal; BYOND client/server downloads. |
| https://www.byond.com/download/ | Official downloads (we use 516.1667 locally at `C:\Program Files (x86)\BYOND\bin`). |
| https://www.wireshark.org/ | Capture/decoding (tshark) for real DD ↔ DreamSeeker traffic. |

Optional, extension-ABI adjacent (not networking): Auxtools (`willox/auxtools` on GitHub) is the
other well-known BYOND native-extension/debug API; relevant if the generic `call_ext` ABI work
starts reading extensions.

## Suggested approach when we get there

1. **Capture first.** Run real DreamDaemon + DreamSeeker on Windows, capture TCP/UDP with tshark,
   exercise login → world load → map → a few actions/topics.
2. **Decode with Fugue.** Match observed message IDs to Fugue's `dec_s2c_*` definitions; annotate
   with the local `ServerSend*`/`NetMsg`/`Appearance_*` symbol names (remember the 2013 caveat).
3. **Minimal server:** handshake/version/key → world/map resource streaming → topic commands →
   appearance updates. Implement only what the capture proves.
4. **Don't fork OpenDream's code into this runtime** unless the license/architecture say so; use it
   as reference for DM semantics/protocol shape where useful.
5. **Prerequisites in our runtime:** stable `world.Export`/`Topic`/`href`, client/mob lifecycle,
   resource cache (`.rsc`) and icon/appearance support, scheduler + world ticks. Most of that is
   still TODO (`docs/TODO-BYOND500.md` P0–P3).
6. **Keep captures and notes local** (`audit/claude-archive/` or a new `audit/net/`), never shared
   with OpenDream upstream.

## What "done" would look like (eventually)

A DreamSeeker (or compatible) client can connect to our runtime, authenticate with trusted/local
credentials, receive the world/map/resources, and interact via topic commands — enough to walk a
mob and see a few appearance updates. That is a much later milestone than the current one
(Batch-2 opcodes → ship placement → headless Voidcrew round).
