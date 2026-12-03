"""Bounded post-boot reclamation above 200k slots, without a network listener."""

import json
import os
from pathlib import Path
import shutil
import tempfile

from check_large_roots import ROOT, checked


def main():
    executable = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    compiler = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin")) / "dm.exe"
    if not executable.is_file() or not compiler.is_file():
        raise SystemExit("Build the release runtime and install BYOND (or set BYOND_BIN) first.")
    logs = ROOT / "logs"
    logs.mkdir(exist_ok=True)
    base = {key: value for key, value in os.environ.items()
            if not key.startswith("RUSTYOND_REFCOUNT_") and key != "RUSTYOND_MEM_LOG"}
    with tempfile.TemporaryDirectory(prefix="large-boot-", dir=logs) as temporary:
        work = Path(temporary).resolve()
        assert work.is_relative_to(logs.resolve())
        for source in (ROOT / "tests/tools/large_roots").iterdir():
            shutil.copyfile(source, work / source.name)
        checked([str(compiler), "large_boot.dme"], cwd=work)
        for name, explicit, guard in (("default", False, False), ("enabled", True, False), ("guarded", True, True)):
            result_file = work / "post_boot.txt"
            if result_file.exists():
                result_file.unlink()
            env = dict(base, RUSTYOND_MEM_LOG="1")
            if explicit:
                env["RUSTYOND_REFCOUNT_COLLAPSE"] = "1"
            if guard:
                env["RUSTYOND_REFCOUNT_GUARD"] = "1"
            output, error = checked([str(executable), "large_boot.dmb", "--auto", "--quiet",
                                     "--boot", "--serve", "4"], cwd=work, env=env)
            assert "SERVE-ERR:" not in output and "runtime error:" not in error.lower(), (output + error)[-2000:]
            fields = result_file.read_text().strip().split(":")
            assert fields[0] == "1" and float(fields[1]) >= 1, fields
            assert fields[2:] == ["256", "5", "261"], fields
            rows = [json.loads(line.split("] ", 1)[1]) for line in error.splitlines()
                    if line.startswith("[mem-detail] ")]
            assert rows, error[-2000:]
            row = rows[-1]
            assert row["tick"] >= 4 and row["object_slots"] + row["list_slots"] >= 200000, row
            assert row["dead_objects"] >= 261 and row["refcounts"]["builtin_view_owners"] == 0, row
            assert row["refcounts"]["view_alias_entries"] == 0 and row["refcounts"]["pinned_lists"] == 0, row
            assert row["refcounts"]["pending_list_releases"] == 0, row
            print(json.dumps({"mode": name, "guard": guard, "post_boot": fields, **row}), flush=True)
    print("PASS: post-boot reclamation, retained aliases, release and metadata cleanup; no listener", flush=True)


if __name__ == "__main__":
    main()
