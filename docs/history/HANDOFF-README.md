The runtime (runtime-modular/):
- src/ — full current source tree (main, binary, bytecode, opcodes, format/, net/, runtime/)
- Cargo.toml / Cargo.lock
- target/release/byond-dmb.exe — prebuilt release binary (3.5 MB)
The extra files (proxy tooling, moved out of temp):
- proxy/wire_relay.py — the transparent wire relay (usage: python wire_relay.py <listen_port> <target_port> <log_path>)
- proxy/decrypt_relay.py — capture decryptor
Excluded from the handoff (as you asked — only runtime + extra files):
- All the debug/diagnostic clutter (analyze_*.py, dump_*, inspect_*, parse_*, stock_*, tg_ours_*, tg_verbs_*, timelines, frame captures, etc.)
- probe/, audit/, docs/, other project folders (they live in the main tree, untouched)
To run the proxy from the handoff later
C:\RustyondProject\byond500-handoff\proxy\wire_relay.py   4003  4000  <logfile>
C:\RustyondProject\byond500-handoff\runtime-modular\target\release\byond-dmb.exe C:\SS13Dev\Voidcrew-mothgen\tgstation.dmb --listen 127.0.0.1:4000 --auto
Then connect stock DreamSeeker → 127.0.0.1:4003.