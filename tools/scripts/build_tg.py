#!/usr/bin/env python3
"""Build /tg/station with one of its own compile-flag presets, beside the normal build.

    python tools/scripts/build_tg.py --list                 # TG's presets and flags
    python tools/scripts/build_tg.py LOW_MEMORY             # -> ../tgstation/tgstation.low_memory.dmb
    python tools/scripts/build_tg.py LOW_MEMORY -D TESTING  # a preset plus extra defines
    python tools/scripts/build_tg.py --name live -D SKIP_LAVALAND -D FORCE_MAP=runtimestation

TG documents its test and debug defines in `tools/build/build_flags.jsonc` (flags and
presets; its VS Code build tasks use the same file). This reads that file, so the presets
are always TG's own:

- LOW_MEMORY: Runtime Station (a small real station), no Lavaland, no space levels. MC
  init in about 21 s; use it for TG boots while iterating and for live-client checks.
- ABSOLUTE_MINIMUM: runtimestation_minimal, a patch of space with no station, plus the
  minimal CentCom and round autostart. No faster than LOW_MEMORY.
- TESTING, TESTING_LOW_MEMORY, MAP_TESTING: TG's debug builds.

The .dme is copied to `tgstation.<name>.dme` (includes are relative, so the copy sits in
the tgstation checkout), compiled with `dm.exe -DCBT -D<flag>...` as TG's build does, and
the copy is removed again. The result is `tgstation.<name>.dmb` / `.rsc`; the normal
`tgstation.dmb` is never touched. tgui must already be built (TG's own build does that).
Boot the result with `watch_boot.py --dmb <path>` or serve it with `serve.py --dmb <path>`.
Run it under `machine_slot.py build` when other agents may be compiling.
"""

import argparse
import json
import os
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc  # noqa: E402
from checkout import sibling  # noqa: E402

TG = sibling("tgstation")
FLAGS_FILE = TG / "tools" / "build" / "build_flags.jsonc"


def load_flags():
    """build_flags.jsonc as a dict (strips // comments and trailing commas)."""
    text = FLAGS_FILE.read_text(encoding="utf-8")
    out, i, in_str = [], 0, False
    while i < len(text):
        c = text[i]
        if in_str:
            out.append(c)
            if c == "\\":
                out.append(text[i + 1])
                i += 1
            elif c == '"':
                in_str = False
        elif c == '"':
            in_str = True
            out.append(c)
        elif text.startswith("//", i):
            while i < len(text) and text[i] != "\n":
                i += 1
            continue
        else:
            out.append(c)
        i += 1
    return json.loads(re.sub(r",(\s*[}\]])", r"\1", "".join(out)))


def flag_define(flags, flag_id, value=None):
    """The -D argument for a flag id, quoting its value the way the flag says."""
    flag = next((f for f in flags["flags"] if f["id"].lower() == flag_id.lower()), None)
    define = flag["define"] if flag else flag_id
    if value is None:
        return define
    if flag and flag.get("valueFormat") == "quoted" and not value.startswith('"'):
        value = f'"{value}"'
    return f"{define}={value}"


def preset_defines(flags, preset_id):
    preset = next((p for p in flags["presets"] if p["id"].lower() == preset_id.lower()), None)
    if preset is None:
        sys.exit(f"no preset {preset_id!r} in {FLAGS_FILE}; --list shows them")
    defines = [flag_define(flags, f) for f in preset.get("flags", [])]
    defines += [flag_define(flags, k, v) for k, v in preset.get("values", {}).items() if v]
    return preset["id"], defines


# What dm.exe compiles in. Icons are left out: TG rewrites some at run time
# (SSmap_previews regenerates icons/obj/fluff/map_previews.dmi every boot).
SOURCE_SUFFIXES = {".dm", ".dme", ".dmm", ".dmf"}


def stale_reason(dmb):
    """Why a .dmb in the tgstation checkout is older than its source, or None.

    Compares the build's time with the checkout's last commit and with any
    uncommitted edit to a tracked source file (git status, about 0.1 s).
    """
    dmb = Path(dmb).resolve()
    if dmb.parent != TG.resolve() or not dmb.is_file():
        return None
    built = dmb.stat().st_mtime
    git = lambda *a: winproc.run(["git", "-C", str(TG), *a], capture_output=True, text=True).stdout
    try:
        head = int(git("log", "-1", "--format=%ct").strip() or 0)
        if head > built:
            return "the tgstation checkout has commits newer than this build"
        for line in git("status", "--porcelain", "-uno").splitlines():
            path = TG / line[3:].strip().strip('"')
            if path.suffix in SOURCE_SUFFIXES and path.is_file() and path.stat().st_mtime > built:
                return f"{line[3:].strip()} was edited after this build"
    except (OSError, ValueError):
        return None
    return None


def rebuild_hint(dmb):
    """The command that rebuilds a tgstation .dmb."""
    name = Path(dmb).stem
    if name == "tgstation":
        return r"..\tgstation\tools\build\build.bat (TG's own build)"
    return f"python tools/scripts/build_tg.py {name.split('.', 1)[1].upper()}"


def warn_if_stale(dmb):
    """Print a warning when a tgstation .dmb is older than its source."""
    reason = stale_reason(dmb)
    if reason:
        print(f"warning: {Path(dmb).name} may be stale: {reason}. Rebuild: {rebuild_hint(dmb)}", flush=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("preset", nargs="?", help="a preset id from build_flags.jsonc")
    ap.add_argument("-D", dest="defines", action="append", default=[],
                    help="extra define, NAME or NAME=value (a flag id works too)")
    ap.add_argument("--name", help="output name (default: the preset id, lowercase)")
    ap.add_argument("--list", action="store_true", help="print TG's presets and flags")
    args = ap.parse_args()

    flags = load_flags()
    if args.list:
        print(f"presets ({FLAGS_FILE}):")
        for p in flags["presets"]:
            vals = " ".join(f"{k}={v}" for k, v in p.get("values", {}).items())
            print(f"  {p['id']:<20} {p['label']}: {' '.join(p.get('flags', []))} {vals}".rstrip())
        print("flags:")
        for f in flags["flags"]:
            print(f"  {f['define']:<28} {f['description']}")
        return

    defines, name = [], args.name
    if args.preset:
        pid, defines = preset_defines(flags, args.preset)
        name = name or pid.lower()
    for d in args.defines:
        k, _, v = d.partition("=")
        defines.append(flag_define(flags, k, v if _ else None))
    if not name:
        sys.exit("give a preset or --name")

    dm = Path(os.environ.get("BYOND_BIN") or r"C:\Program Files (x86)\BYOND\bin") / "dm.exe"
    if not dm.exists():
        sys.exit(f"missing {dm}; install BYOND 516.1667 or set BYOND_BIN")
    dme = TG / f"tgstation.{name}.dme"
    dme.write_bytes((TG / "tgstation.dme").read_bytes())
    cmd = [str(dm), "-DCBT", *[f"-D{d}" for d in defines], dme.name]
    print("defines:", ", ".join(["CBT", *defines]), flush=True)
    try:
        proc = winproc.run(cmd, cwd=TG, capture_output=True, text=True, errors="replace")
    finally:
        dme.unlink(missing_ok=True)
    tail = [l for l in proc.stdout.splitlines() if l.strip()]
    errors = [l for l in tail if re.search(r":\s*error\b", l)]
    print("\n".join(errors[:40] + tail[-2:]))
    dmb = dme.with_suffix(".dmb")
    if proc.returncode != 0 or not dmb.exists():
        sys.exit(f"dm.exe failed (exit {proc.returncode})")
    print(f"built {dmb}")


if __name__ == "__main__":
    main()
