# Wire protocol, message by message

Scope: every s2c and c2s message DreamDaemon 516.1667 builds or dispatches, against `src/net/`
(plus the VM producers in `runtime/execute.rs`, `runtime/client.rs`, `main.rs`). Read:
`byond-re/ghidra/raw/byondcore.dll/` through `tools/decomp.py get`: `subsys_net` (`ServerSideLink::HandleMsg`, `Server_DispatchLinkMsg`,
`ServerHandleClientMsg`, `ServerHandleKeyMsg`, `ServerSendClientFlags`, `Login_*`, `CheckBans*`,
`Login_KickDuplicateKey`, `ServerSend*`, `BroadcastWorldName`, `ClientSocket::Shutdown`),
`subsys_interp` (`ServerMakeSoundMsg`, `Link_FinishLogin`, `Server_SendMobResync`, the
`maybe_ServerSendMsg_*` builders), `subsys_appearance` `ClientSendGarbageAppearances`,
`notes/_inherited/symbols-net-*.txt`, Fugue `proto/`, `net/session.cpp`, `model/world.cpp`,
`model/prompt.h`, `app/choicefetches.h`, and `docs/NETWORK-TODO.md`. No captures folder exists
in `byond-re`.

## Inventory

DD dispatches c2s in three levels: `ServerSideLink::HandleMsg` (transport: 0x0000, 0x0001,
0x0015, 0x0036, 0x0042, 0x0082/0x001f/0x0028 uploads, 0x009e/0x009f resource control, 0x00bf,
0x00c2), `Server_DispatchLinkMsg` by login state (state 0: 0x002e, 0x0083, 0x0100; state 1:
0x001a only; state 2: everything else) and `ServerHandleClientMsg` (in game: 0x02, 0x03, 0x04,
0x05, 0x0b, 0x0c, 0x0d, 0x10, 0x16, 0x17, 0x19, 0x1d, 0x1e, 0x23, 0x2a, 0x2d, 0x39, 0x3a, 0x3c,
0x3d, 0x3f, 0x5f, 0x62, 0x63, 0x64, 0x67, 0x69, 0x6a, 0x6b, 0x73, 0x77, 0x78, 0x7c, 0x81, 0x85,
0x8f, 0x90, 0x92, 0x9b, 0xa9, 0xb5, 0xb7, 0xd1/0xd7/0xf5 (web), 0xfc, 0xfd, 0x100, 0x101; any
other id ends the link with 0x0000 reason 2).

rustyond handles c2s 0x0001, 0x001a, 0x0002 (subs 0, 2, 3-6, 8), 0x000b, 0x000d, 0x0010,
0x0016 (no-op), 0x0036 (ignored), 0x003c, 0x003d, 0x0062, 0x0063, 0x0064, 0x0081, 0x0090,
0x0092, 0x009f, 0x00a9, 0x00b7, 0x00fc (`server.rs:2455 on_command`).

s2c ids DD builds (builder in brackets): 0x0000 [ServerSendQuitMsg], 0x0001, 0x0007/0x0008,
0x0009 [Server_SendMobResync], 0x000a, 0x000e, 0x0011 [ServerSendVerbMsg], 0x0012/0x0014,
0x0013 (hub port), 0x0016 (ping echo), 0x0018, 0x001a (telnet key), 0x001b (file/browse via
FileSender), 0x001e (reboot), 0x0020, 0x0024, 0x0026, 0x0027, 0x0033/0x0034/0x0035 (images),
0x0036 (cert ack), 0x0037, 0x0038, 0x0039, 0x003b, 0x003e, 0x003f, 0x005f, 0x0061, 0x0062,
0x0068, 0x006a, 0x006c, 0x006d, 0x006e/0x006f, 0x0070, 0x0071, 0x0072, 0x0076, 0x0077,
0x0084, 0x0086/0x0087, 0x008d, 0x008f, 0x0090, 0x0092, 0x0098, 0x009d, 0x009f, 0x00a7, 0x00a8,
0x00a9, 0x00aa/0x00ae (hub), 0x00af, 0x00b4 (window clear), 0x00b6 (host message), 0x00bf,
0x00c7, 0x00c8, 0x00c9, 0x00cf/0x00e7/0x00f7/0x00f8 (web client), 0x00d8, 0x00ef, 0x00f0,
0x00f1, 0x00fc, 0x00fd, 0x00fe, 0x0100, 0x0101.

rustyond sends 0x0001, 0x0007, 0x0008, 0x0009, 0x000e, 0x0011, 0x0018, 0x001e, 0x0020, 0x0024,
0x0026, 0x0027, 0x0037, 0x0038, 0x0039, 0x003b, 0x003e, 0x003f, 0x0061, 0x0062, 0x006a,
0x006c, 0x006d, 0x006e, 0x006f, 0x0071, 0x0072, 0x0076, 0x0084, 0x008d, 0x0092, 0x009f,
0x00a7, 0x00a8, 0x00a9, 0x00af, 0x00c7, 0x00c8, 0x00cd, 0x00ef, 0x00f1, 0x00fc, 0x00fe.

## Gap table

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| **Handshake / login** ||||||
| 0x0001 version gate | proto < 490 or below the configured minimum: 0x0000 reason 5 + u32 required version; field2 >= 0x205: reason 4 | accepts any version (`server.rs:2021 establish_key`) | missing | rare | S |
| second 0x0001 | outside a recycled (rebooted) link a second version message is "unexpected": 0x0000 reason 2 | re-keys and replays the login burst at any time (`server.rs:2042 on_rehandshake`) | wrong | rare | S |
| 0x001a leading string | the first cstring is the connect URL's query (TopicData, leading `#`/`?` dropped); it goes to `client/New(TopicData)` and then `client/Topic`. The key comes from the record (mode 0) or is `Guest` (mode 0xff) | the first cstring **is used as the key** (`server.rs:91 login_ckey`, `:117 login_display_key`): `byond://host:port?SomeAdmin` logs in as `SomeAdmin`; TopicData is lost | wrong | TG | S |
| guest identity | tail length from the byte 6 from the end (0 -> 6, 1..5 -> 12, n -> n+6); tail = [u8][u32][u8 rsc flags][16-byte digest][u32 check]. computer_id = CRC32 (Fugue: CRC-32/XFER) of the lowercase hex of the digest up to its last nonzero byte; key `Guest-<computer_id>`; the u32 must equal CRC32("Guest"+hex) | Fugue's 47-byte layout only; a stock 56-byte body gets a random per-connection id (`server.rs:97-118`) | wrong | TG | S |
| rsc-accept flags | login tail u8 and c2s 0x0069 [u8] set the link's resource-accept flags; bit 0x02 newly set triggers the full 0x0003 resend | ignored | missing | rare | M |
| member login + hub cert | mode 0 record (two Tfm passes, xor/add checksums, clock-skew check, reason 7) -> s2c 0x001c challenge -> c2s 0x0036 -> hub -> s2c 0x0036 ack and re-key; login priority from the record | `--dd-auth` uses that exchange with a [private DreamDaemon oracle](../../tools/dd_auth/README.md) and checks the public client's re-keyed response before it queues the VM login. Login priority is still missing | partial | TG | M |
| world/IsBanned at login | `CheckBans` calls `world/IsBanned(key, address, computer_id, type)`; a true result logs "Denied access", sends 0x00b6 "Banned by host: <message>" and 0x0000 reason 10 | done before the init burst (`server_lifecycle.rs`, `lifecycle.rs:gate_login`); see lifecycle.md for what is left | partial | TG | S |
| duplicate key | `Login_KickDuplicateKey`: of two links with one key, the higher login priority stays; on a tie the less recently active one gets 0x0000 reason 3 and is dropped | matched on ckey (decoded member keys or guests), but login priority is not stored, so the input tick decides; the ended older client is deleted before the new `client/New` (`server_lifecycle.rs:resolve_duplicate_key`). The initial input tick is unverified | partial | TG | M |
| hosting restrictions | friends-only / invite worlds refuse with 0x00b6 + reason 10; reserved key slot | none | missing | rare | M |
| Steam / web / telnet links | mode 0xff Steam ids, web-client 0x00d1/0x00d7/0x00f5, 0x00cf/0x00e7/0x00f7/0x00f8, telnet 0x001a/0x003a | none | missing | rare | L |
| 0x0070 | `Link_FinishLogin` sends [u8 map-format byte] once after the client bind | never sent | unverified | client | S |
| login burst order | `Login_Complete`: 0x003b, 0x00ef (build > 0x1f2), 0x000e; on 0x00b7 `Login_SendWorldInit`: (0x0072 only when reachability changes), 0x00c8, 0x003e, 0x008d, 0x00af | replays a captured order including 0x00cd, MOTD 0x00a7 and 0x0011 frames (`server.rs:2081`, `:2124`) | unverified | client | M |
| **0x003b client flags** ||||||
| bytes 0-1 | 1 if `/client` overrides built-in proc 9 / 10 (or FormatFlags bit 4 / 8) | constant 1, 1 (`messages.rs:126`) | unverified | client | S |
| bytes 3, 6, 7 | `!(FormatFlags bit 6)`, `FormatFlags bit 11`, `FormatFlags bit 12` | constant 1, 0, 0 (`messages.rs:126-128`) | wrong | client | S |
| bit-31 word | an extra u32 follows FormatFlags when bit 31 is set | never written | missing | rare | S |
| 0x0204 / 0x01ea | server protocol version 516 and minimum client 490 (constants) | replayed as "unexplained captured words" (`messages.rs:135`) | doc | - | S |
| local/listed bytes | 1 only when the client's address is local or listed in config section 7; the second byte also needs server option 0x20000 | always 1, 1 (`messages.rs:137`) | wrong | client | S |
| command text | cstring from `client.command_text` | always empty (`messages.rs:137`) | wrong | SS13 | S |
| trailing word | DMB compile version | constant 0x204 (`messages.rs:145`) | wrong | rare | S |
| **Keepalive / idle / errors** ||||||
| c2s 0x0016 | echoes an empty s2c 0x0016, which clears the client's ping-outstanding flag | no reply (`server.rs:2486`) | missing | client | S |
| c2s 0x008f | echoed back unchanged as s2c 0x0090 (prompt sync marker) | unhandled | missing | client | S |
| idle probe | s2c 0x008f after about 10 min without input; 0x0000 reason 8 about 5 min later without the 0x0090 | never | missing | rare | M |
| unknown c2s id | 0x0000 reason 2 and drop the link | logged and ignored (`server.rs:2669`) | wrong | rare | S |
| **Disconnect / reboot** ||||||
| kick (`del client`) | `DeallocateLink` -> `ClientSocket::Shutdown(0)` -> TCP EOF; no message | sends s2c 0x001e, the *world reboot* frame, so DreamSeeker reconnects (`server.rs:1281`) | wrong | TG | S |
| 0x0000 reasons | 0 no mob after `client/New`, 2 unexpected, 3 duplicate key, 4/5 version, 6 bad key, 7 clock skew, 8 timeout, 9 cert, 10 banned | 0, 2, 3, 4, 5 and 10 are sent; 6-9 are not | partial | client | S each |
| world reboot | `world.Reboot()` sends 0x001e to every link and recycles it (key, version, cid kept); the client's c2s 0x001e runs `RecycleLink` | no `/world/Reboot` built-in; c2s 0x001e unhandled | missing | TG | L |
| c2s 0x002a | host's "Reboot World": `world/Reboot(1)` if the link is local/listed (remote needs config permission 7) | unhandled | missing | rare | S |
| **Hub / pager / world Topic** ||||||
| hub reporting | 0x00aa world info / 0x00ae offline status every 30 s, 0x0013 port, reachability test, 0x0072 rebroadcast | none | missing | TG | L |
| c2s 0x00bf | connection test: s2c 0x00bf [1] then close | unhandled | missing | rare | S |
| world.name change | `BroadcastWorldName` sends a fresh 0x0072 to every client | only at login (`server.rs:2240`) | missing | client | M |
| 0x0072 body | per-link body comes from an undecompiled helper; the broadcast form is name, "SR", "SR", u32 0, u32 0, u32 id, u8 0, hub path, u8 visibility | replays a capture with a digest and process word (`messages.rs:160-181`) | unverified | client | M |
| world Topic (0x0083) | a state-0 link may send [flags][port][query][keys][key] -> `world/Topic(T, Addr, Master, Keys)` with reply; per-IP flood limiter | parsed on a fresh link and answered for number/text results, also after `world/Topic` sleeps (`server_lifecycle.rs`); DD's per-IP flood limiter applies (`TopicFlood`); the key tail is not decrypted, Master is never set, the reply bytes are not checked against dd.exe | partial | TG | S |
| **Appearances and object tables** ||||||
| c2s 0x000c / 0x0023 | the client asks for appearances it lacks; DD resends each 0x0026 (forced) | ignored | missing | client | S |
| c2s 0x0073 | the client lists appearances it dropped; DD removes them from the link's sent set so they are resent when next named | ignored; `sent_appids` keeps them (`server.rs:323`), so a dropped appearance is never resent | missing | TG | S |
| c2s 0x0004 / 0x0005 | single mob / obj resync, same answer as 0x000b / 0x003d | ignored | missing | client | S |
| 0x006e / 0x006f | one frame per gone id ([id u32]) | one frame listing all gone ids (`server.rs:2449`); Fugue reads both | unverified | client | S |
| c2s 0x000d | stores a u16 on the link; no reply | replies 0x0009 + empty 0x0018 (`server.rs:2492`), duplicating the 0x0009 already sent for the client's 0x000b | wrong | client | S |
| c2s 0x0019 | s2c 0x0018 with one u32 per id in a mob list (offset 0xb8, probably `group`), sent to that mob's link | unhandled; the empty 0x0018 comes from the 0x000d handler instead | partial | client | S |
| c2s 0x0017 | [u16] client rate (0 -> 1, >= 256 -> 255) | ignored | missing | rare | S |
| c2s 0x0003 | full map/view resend | ignored | missing | client | M |
| c2s 0x0067 | per id: s2c 0x0068 [id][appid...] plus those appearances | ignored | missing | client | M |
| c2s 0x0085 | per area: s2c 0x0086 [area][appid] (appearance first) or 0x0087 [id] when gone | ignored | missing | client | S |
| c2s 0x0077 | s2c 0x0077 [name][u32 id] per name (a name-to-id lookup) | ignored | missing | rare | S |
| 0x0026 overlays / underlays | layer-sorted overlay and underlay appid lists, each sent first | written for map atoms, nested appearances interned and sent first (`appearance.rs` `sort_layered`, `referenced_appids`); screen objects and the live mob send empty lists | partial | TG | M |
| 0x0026 maptext | maptext + width/height (+x/y on 508+) | live records carry maptext and its box; boot map records send the template's empty maptext | partial | TG | M |
| 0x0026 other vars | every mask bit 0x1..0x8000 | all encoded with DD's conditions (`AppearanceVars`); 0x800 filters are encoded (`FilterRecord`) but not filled from DM filters | partial | TG | L |
| object arrays 7-10 | bounds, step (step_x/y), vis_contents, particles per record | always zero counts (`wire.rs:3109`) | missing | TG | L |
| 0x00d8 / 0x00f1 | 0x00d8 carries turf (tag 1) and obj/mob (tag 2/3) vis_contents; stock captures also send 0x00f1 for the holder turfs first | 0x00d8 sent (`src/net/vis.rs`, byte tests from the visanim/zas/dragout captures), turf entries only inside the client's cache; the preceding 0x00f1 is not | partial | client | S |
| 0x000a usr.contents | add/remove/bind deltas of `usr.contents` (verbs and `in usr` arguments) | never sent | missing | TG | M |
| 0x0012 / 0x0014 | map refresh when the window origin moves | re-sends 0x0061 only on a view resync | partial | client | M |
| images 0x0033-0x0035 | create / delete (deferred, flushed per link) / modify for `client.images` | VM add/remove/update events replayed in order: removals queued and flushed before the next `0x0033` or at tick end (`src/net/images.rs`); image-target animate frames fixed TG balloon alerts and runechat in a user live check, remaining differences in `docs/NETWORK-TODO.md` | partial | TG | S |
| animate 0x00f0 | per step from/to appid, time, loop, easing, flags; chain flag; version-gated fields | `net/animate.rs` builds the 516.1667 layout (decoder unit test); sent for held map obj/mob records, the client's own mob, screen atoms and `/image` targets, and on entering view. One frame per `animate()` call (fresh, then append), with DD's previous-tick delay; shape and delays compared with a fresh dd.exe balloon capture and confirmed in a fresh rustyond TG capture (`tools/proxy/animate_summary.py`) | partial | TG | M |
| flick 0x00c7 / 0x006c | flick target and state | implemented for screen atoms and held records | unverified | client | S |
| 0x0101 | [arg][type][data] about an atom, deferred until the client can see it | none | missing | rare | M |
| **Sound 0x006d** ||||||
| channel | channel >= 128: byte `(ch-1)%127+1` plus flag 0x10 and the u16 channel; below -127: 0xff | matches (`messages.rs sound_play`) | done | TG | S |
| flag 0x01 | set when pan != 0x80, frequency != 0, priority, status, or environment != -1; writes the stored environment | matches; pan/volume/status bytes converted as DD does (`execute.rs sound_fields`) | done | TG | S |
| flag 0x02 | set only when x, y or z is nonzero | matches | done | TG | S |
| other flags | 0x04 echo (18 f32), 0x08 environment block (23 f32), 0x20 extra files, 0x40/0x100 floats, 0x200 params, 0x400 atom, 0x800 transform, 0x80 u32 flag word | all written in DD's order; the atom block's u16 is assumed to be the generation key; no flag byte when no flag is set | unverified | SS13 | M |
| client sound prefs | sent only when the link's pref flags & 0xc | always sent | unverified | client | S |
| `<< 'x.ogg'` | a music/sound resource plays with the plain Sound state (pan 0xffff, volume 0xff, env -1) | matches; other files are pushed as `##action=output_file` | done | TG | S |
| **Text, browse and skin** ||||||
| 0x0027 / 0x00a7 newline | text ending in the `\...` macro (0xff 0x12) is sent without the trailing newline | the macro is dropped by `dm_format_str` (`state.rs:1964`) and a newline is always added (`messages.rs:209`) | wrong | SS13 | M |
| c2s 0x0081 | leading `#` or `?` stripped before `client/Topic` | href passed with the `?`; only `params2list` strips it (`server.rs:83`) | wrong | TG | S |
| winclone | sends a clone message to the client; "bad client" unless `player` is one connected client | s2c 0x00b1 [template][clone] (Fugue layout); bad client per probe `clientui` | unverified | TG | M |
| winshow | its own message (500 symbol `ServerSendWinshowMsg`) | s2c 0x00b2 [window][u8] (Fugue layout); bad client per probe `clientui` | unverified | client | S |
| window clear 0x00b4 | [window name] | none | unverified | rare | S |
| MeasureText | s2c 0x00fc query; the proc sleeps until c2s 0x00fc [w][h][id] ("WxH", null for 0xffff) | estimated server-side (`client.rs:221`); the c2s 0x00fc handler parses a query and answers with an s2c 0x00fc (`server.rs:2606`), the client's role | wrong | TG | M |
| ftp / run / link / file | 0x009f FileSender modes (ftp, run, addkey, browse_file, browse_rsc, browse_text, load_rsc, output_file) and 0x001b | link: s2c 0x0079 [url]; ftp/run/`<< file`: whole-file 0x009f offer `[id][-1][0][count][1][len][type][name][##action=...][0]`, 0x7fe00-byte packets, "bad file" for numbers/lists (probe `clientui`); key(), browse_file/browse_text and icon/savefile sources not done | partial | TG | L |
| client.Export / Import, uploads | c2s 0x0082/0x001f/0x0028 file data, 0x009e/0x009f control | none | missing | SS13 | L |
| **Stat panel, verbs, prompts, input** ||||||
| stat panel | `client.Stat()`/`stat()`/`statpanel()` rows in 0x006a; c2s 0x006a [u8][u32] tab select, 0x0078, 0x006b | `runtime/statpanel.rs` builds the panels and `0x006a` frames from the decompiled server; c2s 0x006b selects a tab; no oracle or live check yet | partial | SS13 | M |
| verb argument lists | c2s 0x0039 (typed/runtime-list arg) -> s2c 0x0039; c2s 0x003f (arg dialog) -> s2c 0x003f choices; c2s 0x002d (`in world`) | none | missing | TG | M |
| c2s 0x003a | a command line (CR/LF trimmed) -> `client/Command(text)` | unhandled | missing | rare | S |
| prompt withdrawal 0x009d | [id u32][u8] when a pending input()/alert() is abandoned | never | missing | client | M |
| 0x005f / 0x009b | list prompt s2c 0x005f; numeric answer c2s 0x005f [i16][id]; c2s 0x009b [id][i8][wide str] | none | missing | rare | M |
| c2s 0x0002 sub 7 | MouseDrag / MouseDrop / MouseWheel | `[07 00][proc u16][00 ff ff 00 00][argc][values]` parsed (`messages.rs parse_mouse_ext`), client proc or atom default called (`main.rs dispatch_mouse_ext`) | unverified | TG | M |
| verb src for mob verbs | (NETWORK-TODO P1) | dispatches to the current mob | unverified | TG | M |
| debug topics | c2s 0x001d / 0x00b5, `byond://?debug=profile` report | none | missing | rare | M |

Checked OK (fields and triggers match DD or Fugue's model of the stock client): 0x0001 reply
layout and key derivation, 0x000e list, 0x0011 verb frames, 0x0026 head/tail fields emitted,
0x0038, 0x003e, 0x0061/0x0020, 0x0062 prompt, c2s 0x0062 answer, 0x0063/0x0064 -> 0x0039/0x003f,
0x0071, 0x0076, 0x0084 browse (incl. close flag), 0x0092 alert and answer, 0x00a7 output,
0x00a8 winset, 0x00a9 winget/winexists and answer, 0x00af, 0x00c8, 0x00ef, 0x00fe browse_rsc,
0x000b/0x003d poll answers, 0x0081 dispatch: 22.

NETWORK-TODO re-check: P1 `new` on a verb path and P1 verb src are VM-side and still open;
P1 large-world eye still unverified; `0x000a` still never sent; `0x006d` now has DD's layout
(rows above); "captured constants": the `0x003b` words are explained (516/490), the `0x0072`
digest/process word and the teleport `0x0008` preamble / `0x006a` body are still unexplained;
the stock guest body is no longer a mystery (guest identity row).

## Quick fixes

1. `net/server.rs:on_login` / `login_ckey` — treat the first cstring as TopicData (drop a
   leading `#`/`?`, hand it to `client/New` and `client/Topic`), never as the key; key is
   `Guest-<computer_id>` unless a verified record says otherwise. Evidence:
   `ServerHandleKeyMsg` reads that string into the link's query id; `DoEventNewLink` passes it
   to `Client_CallTopic`.
2. `net/server.rs:guest_computer_id` — implement DD's tail rule: `L = body[len-6]`, tail length
   6 (L=0), 12 (L 1..5) or L+6; tail = [u8][u32][u8 rsc flags]; if the tail is at least 22
   bytes, the next 16 bytes are the digest; hex = lowercase hex of the digest up to its last
   nonzero byte; computer_id = CRC32 of that hex (Fugue `net/guest.h computerId`, CRC-32/XFER);
   key `Guest-<id>`; drop `fallback_computer_id`. Evidence: `ServerHandleKeyMsg` tail parse and
   `"Guest%s"` / `"Guest-%u"` formatting.
3. `net/server.rs:disconnect_vm_client` — do not send `S2C_DISCONNECT` (0x001e is world
   reboot); flush and close the socket. Evidence: `DeallocateLink` -> `ServerCloseLink` ->
   `ClientSocket::Shutdown(0)` -> `SendEOF`; 0x001e is built only in `Login_Complete` (pending
   reboot) and the reboot recycle. Rename the constant to `S2C_REBOOT`.
4. `net/server.rs:on_command` `C2S_KEEPALIVE` — reply `c.send(0x0016, &[])`. Evidence:
   `ServerHandleClientMsg` case 0x16; Fugue `session.cpp` clears ping-outstanding on it.
5. `net/server.rs:on_command` — add `0x008f`: send the same body back as type 0x0090.
   Evidence: `ServerHandleClientMsg` case 0x8f retypes the message to 0x90 and sends it.
6. `net/server.rs:on_command` — add `0x000c` (u32 list) and `0x0023` (one u32): for each appid,
   `sent_appids.remove(&id)` then `ensure_appid`. Evidence: both call
   `ServerSendAppearanceMsg(link, id, force=1)`.
7. `net/server.rs:on_command` — add `0x0073`: for each u32, `sent_appids.remove(&id)`.
   Evidence: case 0x73 removes ids from the link's sent-appearance tree; the client sends it
   from `ClientSendGarbageAppearances`.
8. `net/server.rs:on_command` — add `0x0004` -> `answer_poll(idx, Table::Mob, body[..4])` and
   `0x0005` -> `answer_poll(idx, Table::Obj, body[..4])`. Evidence: cases 4/5 call the same
   resync helpers as 0x0b/0x3d.
9. `net/server.rs:on_command` `0x000d` — send nothing (store the u16 if wanted); add `0x0019`
   that sends 0x0018 with one u32 per member of the client mob's `group` (empty when none).
   Evidence: case 0xd only reads a u16 into the link; case 0x19 builds 0x0018 from the mob's
   list at +0xb8 and sends it to that mob's link.
10. `net/server.rs:topic_href` — strip one leading `#` or `?`. Evidence: case 0x81.
11. `net/server.rs:on_command` `_` arm — send 0x0000 [u16 2] and close. Evidence: default case
    of `ServerHandleClientMsg` ("Unexpected message", reason 2, `DeallocateLink`). Keep a
    log-only escape hatch for unknown ids seen from DreamSeeker if needed.
12. `net/server.rs:on_handshake` — before `establish_key`: if `proto < 490` send 0x0000
    [u16 5][u32 490] and close; if `field2 >= 0x205` send [u16 4][u32 0]. Evidence:
    `ServerSideLink::HandleVersionMsg`. `on_rehandshake` should only be accepted after a reboot
    recycle (else reason 2).
13. `net/messages.rs:world_config` — derive byte 3 = `(flags >> 6 & 1) ^ 1`, byte 6 =
    `flags >> 11 & 1`, byte 7 = `flags >> 12 & 1`; write the second flags word when bit 31 is
    set; pass the DMB compile version for the last u32; take `client.command_text`'s default
    for the cstring after the two local bytes; compute the local byte from the peer being
    loopback (second byte 0 unless the server option 0x20000 applies). Evidence:
    `ServerSendClientFlags`.
14. `net/messages.rs:world_config` comment and `docs/NETWORK-TODO.md` "Captured constants" —
    0x0204/0x01ea are the server protocol version (516) and the minimum client (490).
15. `runtime/execute.rs:sound_fields` + `net/messages.rs:sound_play` — channel: `< 128` byte as
    is (below -127 -> 0xff), `>= 128` byte `((ch-1) % 127) + 1` and wide u16 = ch; read
    `environment` (default -1) and include `environment != -1` in the 0x01 condition, writing
    it as i8; keep `frequency` raw (default 0, condition `!= 0`); flag 0x02 only for nonzero
    x/y/z. Evidence: `ServerMakeSoundMsg`.
16. `net/server.rs:on_command` `0x00fc` — remove the query-and-answer handler; it plays the
    client's side. (Wiring the real MeasureText round trip is M.) Evidence: c2s 0x00fc is
    `[w u16][h u16][id u32]` resolving a pending request.
17. `net/server.rs:on_command` — add `0x00bf`: send 0x00bf [1] and close. Evidence:
    `ServerSendWorldConnectionTestMsg`.
18. `net/server.rs:on_command` — add `0x0085`: per u32 area id, send its appearance then 0x0086
    [id][appid], or 0x0087 [id] when unknown. Evidence: case 0x85.
19. `net/server.rs:on_command` — add `0x003a`: trim one trailing LF and CR, call
    `client/Command(text)`. Evidence: case 0x3a.
20. `net/server.rs:on_command` — add `0x0017`: store the u16 clamped to 1..255. Evidence:
    case 0x17 (effect unknown; no reply).
21. `net/server.rs:on_command` — add `0x002a`: call `world/Reboot(1)` when the peer is loopback
    (needs the Reboot built-in). Evidence: case 0x2a.

## Open questions

- Which `/client` built-ins are proc ids 9 and 10 (0x003b bytes 0-1)? A capture of a world
  that overrides `client/MouseMove`/`MouseDrag` settles it.
- `Sound.pan`'s stored form: DD's default compare is 0x80; is the wire u16 `pan + 128`? Capture
  `sound(pan=0, environment=0)` and `pan=-100`.
- Does stock send 0x0070 to a DreamSeeker client? The captured burst lacks it.
- 0x00f1 vs 0x00d8 for a runtime turf appearance change: capture a `ChangeTurf` on dd.exe.
- What 0x0077, 0x0068, 0x0101, 0x0098, 0x00fd, 0x005f/0x009b carry and when DD sends them.
- winclone / winshow s2c ids in 516 (not in the annotated set).
- Whether DD answers a single-id 0x000b with one 0x006e per id when several are gone (frame
  count only).
