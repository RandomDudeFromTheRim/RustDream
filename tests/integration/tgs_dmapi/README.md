# TGS DMAPI integration check

```powershell
python -B -I tests/integration/tgs_dmapi/check.py
```

The check uses Dream Maker and DreamDaemon 516.1667 from `BYOND_BIN` or the default BYOND installation, the release RustDream executable, and the `larp-daemon` checkout next to this repository. Use a TGS checkout with RustDream DMAPI support, such as `ab080de` on `codex/rustdream-engine`. Pass `--tgs`, `--byond-bin`, or `--runtime` to use a different checkout or binary. Use `--engine dd` or `--engine rustdream` to run a single engine.

Dream Maker builds the actual TGS DMAPI sources with `-DRUSTDREAM` in a temporary directory. The same DMB runs on both engines. A local HTTP test peer implements the TGS Bridge controller's relevant request and response fields. The game uses DMAPI's native `world.Export()` and `file2text()` path.

Each engine must exit successfully after validation-only Startup. A separate normal session must decode the TGS runtime information and complete Startup and Prime. The check verifies the reported engine, interop and host versions, instance, security, visibility and revision, then sends a health Topic with the correct and incorrect access identifiers.

All listeners use IPv4 loopback, and DreamDaemon runs invisible with its web client disabled. The runner stops child processes it launched and discards generated assets and logs. TGS installation and deployment orchestration require separate host-level checks.
