"""Run a command while holding one of N machine-wide slots for a named resource.

Many agents share this machine (16 GB RAM, 12 CPUs). A /tg/station boot needs about
2.7 GB and a release build several GB, so parallel workers must queue for them:

    python tools/scripts/machine_slot.py build -- cargo build --profile fast
    python tools/scripts/machine_slot.py tgboot -- python tools/scripts/watch_boot.py
    python tools/scripts/machine_slot.py suite -- powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Build fast -Quiet -Jobs 3

Slots are OS file locks under %TEMP%/rustyond-slots/<resource>/, so a crashed holder
releases its slot automatically. Default slot counts: build 3, suite 2, tgboot 1,
live 1 (the hidden-desktop DreamSeeker kit); override with --slots N, or for every
waiting caller at once with %TEMP%/rustyond-slots/slots.json ({"tgboot": 2, "build": 4}),
re-read while waiting. Waiting prints a line every 30 s. The command's exit code is
returned.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

DEFAULT_SLOTS = {"build": 3, "suite": 2, "tgboot": 1, "live": 1}
SLOT_ROOT = os.path.join(tempfile.gettempdir(), "rustyond-slots")


def slot_count(resource):
    """Slot count from %TEMP%/rustyond-slots/slots.json ({"tgboot": 2}) if present, so counts
    can be raised or lowered while agents run, else the default."""
    try:
        with open(os.path.join(SLOT_ROOT, "slots.json"), encoding="utf-8") as handle:
            value = json.load(handle).get(resource)
        if isinstance(value, int) and value > 0:
            return value
    except (OSError, ValueError, AttributeError):
        pass
    return DEFAULT_SLOTS.get(resource, 1)


def try_lock(path):
    handle = open(path, "a+b")
    try:
        if os.name == "nt":
            import msvcrt

            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl

            fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        return handle
    except OSError:
        handle.close()
        return None


def acquire(resource, slots):
    folder = os.path.join(SLOT_ROOT, resource)
    os.makedirs(folder, exist_ok=True)
    started = time.monotonic()
    last_note = started
    while True:
        if slots is None:
            count = slot_count(resource)
        else:
            count = slots
        for index in range(count):
            handle = try_lock(os.path.join(folder, f"{index}.lock"))
            if handle:
                waited = time.monotonic() - started
                if waited > 1:
                    print(f"[slot] {resource} slot {index} acquired after {waited:.0f}s", flush=True)
                return handle
        now = time.monotonic()
        if now - last_note >= 30:
            print(f"[slot] waiting for {resource} ({count} slots busy, {now - started:.0f}s)", flush=True)
            last_note = now
        time.sleep(1)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("resource", help="build, suite, tgboot, live, or any name")
    parser.add_argument("--slots", type=int, help="slot count (default per resource, else 1)")
    argv = sys.argv[1:]
    if "--" not in argv:
        parser.error("usage: machine_slot.py RESOURCE [--slots N] -- COMMAND ...")
    split = argv.index("--")
    args = parser.parse_args(argv[:split])
    command = argv[split + 1 :]
    if not command:
        parser.error("no command given")
    # CreateProcess doesn't search PATHEXT, so resolve "cargo" -> cargo.exe, "python" -> python.exe.
    command[0] = shutil.which(command[0]) or command[0]
    handle = acquire(args.resource, args.slots)
    try:
        return subprocess.call(command)
    finally:
        handle.close()


if __name__ == "__main__":
    sys.exit(main())
