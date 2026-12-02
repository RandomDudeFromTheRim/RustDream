"""Exercise the non-deleting root report using a tiny headless release fixture.

No server is opened and dd.exe is not started. The DM compiler builds the fixture
in an owned temporary directory; generated output is never a checked-in oracle.
"""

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
    result = run(command, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60, **kwargs)
    if result.returncode:
        raise AssertionError(f"command failed ({result.returncode}): {result.stdout[-1500:]}{result.stderr[-1500:]}")
    return result.stdout, result.stderr


def main():
    runtime = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    compiler = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin")) / "dm.exe"
    if not runtime.is_file() or not compiler.is_file():
        raise SystemExit("Build the release runtime and install BYOND (or set BYOND_BIN) first.")
    logs = ROOT / "logs"
    logs.mkdir(exist_ok=True)
    base = {key: value for key, value in os.environ.items() if not key.startswith("RUSTYOND_REFCOUNT_")}
    with tempfile.TemporaryDirectory(prefix="root-report-", dir=logs) as temporary:
        work = Path(temporary).resolve()
        assert work.is_relative_to(logs.resolve())
        for source in (ROOT / "tests/tools/root_report").iterdir():
            shutil.copyfile(source, work / source.name)
        dme = work / "root_report.dme"
        checked([str(compiler), str(dme)], cwd=work)
        dmb = dme.with_suffix(".dmb")
        output, _ = checked([str(runtime), str(dmb), "--auto"], cwd=work, env=base)
        match = re.search(r"(?m)^proc\[(\d+)\] path=/proc/run_report_case\b", output)
        assert match, "fixture proc not found"
        command = [str(runtime), str(dmb), "--auto", "--quiet", "--exec", match[1]]

        def case(name, **settings):
            output, error = checked(command, cwd=work, env=dict(base, **settings))
            match = re.search(r'EXEC ok result="(\d+):([01])"', output)
            assert match, f"{name}: missing result: {output[-1500:]}{error[-1500:]}"
            assert match[2] == "1", f"{name}: live global was lost"
            reports = [json.loads(line.split("] ", 1)[1]) for line in error.splitlines()
                       if line.startswith("[refcount-dry-run] ")]
            print(f"{name}: destroyed={match[1]} reports={len(reports)}", flush=True)
            return int(match[1]), reports

        normal, reports = case("default")
        assert normal > 0 and not reports
        disabled, reports = case("explicitly-disabled", RUSTYOND_REFCOUNT_DRY_RUN="0")
        assert disabled == normal and not reports
        settings = dict(RUSTYOND_REFCOUNT_DRY_RUN="1", RUSTYOND_REFCOUNT_DRY_RUN_EVERY="1",
                        RUSTYOND_REFCOUNT_DRY_RUN_LIMIT="32", RUSTYOND_REFCOUNT_DRY_RUN_SAMPLE="8")
        for name, overrides, reason in [
            ("dry-run", {}, "complete"),
            ("collapse-override", {"RUSTYOND_REFCOUNT_COLLAPSE": "1"}, "complete"),
            ("edge-limit", {"RUSTYOND_REFCOUNT_DRY_RUN_WALK_EDGES": "1"}, "edge-limit"),
            ("slot-limit", {"RUSTYOND_REFCOUNT_DRY_RUN_WALK_SLOTS": "1"}, "slot-limit"),
            ("report-limit", {"RUSTYOND_REFCOUNT_DRY_RUN_LIMIT": "1"}, "complete"),
        ]:
            count, reports = case(name, **(settings | overrides))
            assert count == 0, f"{name}: automatic Del ran"
            assert 0 < len(reports) <= int(overrides.get("RUSTYOND_REFCOUNT_DRY_RUN_LIMIT", 32))
            assert any(row["walk_reason"] == reason for row in reports), f"{name}: missing {reason}"
            for report in reports:
                assert report["automatic_deletion"] is False
                assert report["sampled"] == len(report["rows"]) <= 8
                for row in report["rows"]:
                    if not report["walk_complete"]:
                        assert row["walk_reachable"] is None, "partial walk claimed unreachability"
            if name == "dry-run":
                assert any(row["eligibility"] == "candidate" and row["walk_reachable"] is False
                           for report in reports for row in report["rows"]), "no unreachable candidate sampled"
        print("PASS: default behavior, no automatic deletion, bounded reports, unknown partial walks", flush=True)


if __name__ == "__main__":
    main()
