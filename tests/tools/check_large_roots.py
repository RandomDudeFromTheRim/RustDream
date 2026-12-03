"""Offline allocation/release regression above the large-world collection gate.

Compiles a tiny fixture and runs headless --exec processes, never a game server
or DreamDaemon. This is a payload/counter invariant check, not a long-round proof.
"""

import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
from winproc import run


def checked(command, **kwargs):
    result = run(command, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120, **kwargs)
    if result.returncode:
        raise AssertionError(f"command failed ({result.returncode}): {result.stdout[-1500:]}{result.stderr[-1500:]}")
    return result.stdout, result.stderr


def main():
    executable = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    compiler = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin")) / "dm.exe"
    if not executable.is_file() or not compiler.is_file():
        raise SystemExit("Build the release runtime and install BYOND (or set BYOND_BIN) first.")
    logs = ROOT / "logs"
    logs.mkdir(exist_ok=True)
    base = {key: value for key, value in os.environ.items()
            if not key.startswith("RUSTYOND_REFCOUNT_") and key != "RUSTYOND_MEM_LOG"}
    with tempfile.TemporaryDirectory(prefix="large-roots-", dir=logs) as temporary:
        work = Path(temporary).resolve()
        assert work.is_relative_to(logs.resolve())
        for source in (ROOT / "tests/tools/large_roots").iterdir():
            shutil.copyfile(source, work / source.name)
        dme = work / "large_roots.dme"
        checked([str(compiler), str(dme)], cwd=work)
        dmb = dme.with_suffix(".dmb")
        output, _ = checked([str(executable), str(dmb), "--auto"], cwd=work)
        procs = {name: index for index, name in re.findall(r"(?m)^proc\[(\d+)\] path=/proc/(\w+)\b", output)}
        assert "run_large_roots" in procs and "run_large_visual_roots" in procs, "large-roots fixture procs missing"

        def case(name, enabled, guard=False, visual=False, default=False):
            env = dict(base, RUSTYOND_MEM_LOG="1")
            if not default:
                env["RUSTYOND_REFCOUNT_COLLAPSE"] = str(int(enabled))
            if guard:
                env["RUSTYOND_REFCOUNT_GUARD"] = "1"
            proc = "run_large_visual_roots" if visual else "run_large_roots"
            command = [str(executable), str(dmb), "--auto", "--quiet", "--exec", procs[proc]]
            started = time.monotonic()
            output, error = checked(command, cwd=work, env=env)
            assert not re.search(r"runtime error:|EXEC error:", output + error, re.I), (output + error)[-2000:]
            expected = 256 if enabled else 0
            result = f"{expected}:5:{261 if enabled else 0}" if visual else f"{expected}:1025:210000:42"
            assert f'EXEC ok result="{result}"' in output, output[-1500:] + error[-1500:]
            rows = [json.loads(line.split("] ", 1)[1]) for line in error.splitlines()
                    if line.startswith("[mem-detail] ")]
            assert len(rows) == 1, f"{name}: expected one headless memory report"
            row = rows[0]
            assert row["object_slots"] + row["list_slots"] >= 200000
            assert row["zero_count_reclamation_allowed"] == enabled
            assert row["dead_objects"] >= expected
            if visual:
                assert row["refcounts"]["builtin_view_owners"] == (0 if enabled else 261), row["refcounts"]
                assert row["refcounts"]["view_alias_entries"] == (0 if enabled else 1305), row["refcounts"]
            print(json.dumps({"case": name, "seconds": round(time.monotonic() - started, 3),
                              "destroyed": expected, **row}), flush=True)
            return row

        disabled = case("disabled", False)
        normal = case("default", True, default=True)
        enabled = case("enabled", True)
        guarded = case("guarded", True, True)
        for row in (normal, enabled, guarded):
            assert disabled["list_storage_bytes"] - row["list_storage_bytes"] >= 256 * 1024 * 8
            assert disabled["object_field_heap_bytes"] > row["object_field_heap_bytes"]
            assert disabled["assoc_entries"] - row["assoc_entries"] >= 256
        for enabled, guard in ((False, False), (True, False), (True, True)):
            case(f"visual-{'enabled' if enabled else 'disabled'}{'-guarded' if guard else ''}", enabled, guard, visual=True)
        case("visual-default", True, visual=True, default=True)
        print("PASS: large-world payload reclamation, retained roots, guarded agreement; stable-ID tables remain", flush=True)


if __name__ == "__main__":
    main()
