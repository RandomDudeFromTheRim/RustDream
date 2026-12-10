"""Check scheduled heap-summary preparation without a server or live client."""

import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
from winproc import run


def checked(command, **kwargs):
    result = run(command, capture_output=True, text=True, encoding="utf-8",
                 errors="replace", timeout=60, **kwargs)
    assert result.returncode == 0, (result.stdout + result.stderr)[-3000:]
    return result.stdout, result.stderr


def main():
    runtime = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    compiler = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin")) / "dm.exe"
    assert runtime.is_file() and compiler.is_file(), "Build release and install BYOND first"
    logs = ROOT / "logs"
    logs.mkdir(exist_ok=True)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("RUSTYOND_VALUE_GC", "RUSTYOND_STRING_RECLAIM", "RUSTYOND_TEST_VALUE_GC"))}
    with tempfile.TemporaryDirectory(prefix="value-pages-", dir=logs) as temporary:
        work = Path(temporary)
        for source in (ROOT / "tests/tools/value_pages").iterdir():
            shutil.copyfile(source, work / source.name)
        checked([str(compiler), str(work / "value_pages.dme")], cwd=work)
        dmb = work / "value_pages.dmb"
        output, _ = checked([str(runtime), str(dmb), "--auto"], cwd=work, env=env)
        procs = dict((name, index) for index, name in re.findall(
            r"(?m)^proc\[(\d+)\] path=/proc/(\w+)\b", output))
        sequence = ",".join([procs["prepare_value_pages_case"]] + [procs["check_value_pages_case"]] * 200)
        command = [str(runtime), str(dmb), "--auto", "--quiet", "--exec-seq", sequence]
        for name, options in [
            ("disabled", {}),
            ("observe-sliced", {"RUSTYOND_VALUE_GC": "observe", "RUSTYOND_VALUE_GC_MARK_SLICE_US": "100"}),
            ("observe-inline", {"RUSTYOND_VALUE_GC": "observe", "RUSTYOND_VALUE_GC_MARK_SLICE_US": "0"}),
            ("reclaim-sliced", {"RUSTYOND_VALUE_GC": "guard", "RUSTYOND_STRING_RECLAIM": "on",
                                "RUSTYOND_VALUE_GC_MARK_SLICE_US": "100"}),
        ]:
            output, error = checked(command, cwd=work, env=env | options | {"RUSTYOND_TEST_VALUE_GC": "tick"})
            (logs / f"value-pages-{name}.txt").write_text(output + error, encoding="utf-8")
            assert "SEQ proc[" in output and len(re.findall(r" -> 1 \(tag", output)) == 200, output[-1500:]
            assert not re.search(r"runtime error:|SEQ .*error:|panic", output + error, re.I), error[-1500:]
            rows = [json.loads(line[len("[value-gc] "):]) for line in error.splitlines()
                    if line.startswith("[value-gc] ")]
            if name == "disabled":
                assert not rows and "[value-gc-prepare]" not in error
            else:
                assert len(rows) >= 2, f"{name}: never completed two scans: {error[-2000:]}"
                assert all(row["heap_pages"][store]["ready"] for row in rows
                           for store in ("objects", "lists", "associations"))
                assert rows[-1]["heap_pages"]["lists"]["keys"] > 4000
                if name.endswith("sliced"):
                    assert "[value-gc-prepare]" in error, "small budget did not defer preparation"
                else:
                    assert "[value-gc-prepare]" not in error
            print(f"PASS {name}: 200 held-value checks, completed_scans={len(rows)}", flush=True)


if __name__ == "__main__":
    main()
