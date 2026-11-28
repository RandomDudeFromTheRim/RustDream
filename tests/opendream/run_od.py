"""Differential harness over OpenDream's DM test corpus.

OpenDream (MIT) ships ~700 small DM tests under Content.Tests/DMProject/Tests, each
defining /proc/RunTest(). This harness wraps every test in a tiny world, runs it under
real BYOND (dd.exe, the oracle) and under rustyond, and compares what each engine
observed:

    RES  = type tag and rendered value returned by RunTest()
    ERR  = 1 if RunTest() raised a runtime error (caught), else 0
    MSG  = the caught exception's name (BYOND's error text)

OpenDream's own expectations (RUNTIME ERROR / RETURN TRUE flags) are NOT used as truth:
dd.exe is. Tests whose first line says COMPILE ERROR, IGNORE or NOBYOND are skipped,
as are tests that dm.exe refuses to compile.

The test sources are read from the OpenDream checkout; nothing is copied into this repo.
Per-test worlds go to tests/opendream/work/. The oracle's observations are cached in
oracle.tsv and each run's verdicts go to results.tsv. All three are generated output on
each developer's machine and are not committed (.gitignore): everyone has BYOND, and a
test with no cached oracle row runs dd.exe automatically, so a fresh clone just works
(the first run takes a few minutes longer).

    python tests/opendream/run_od.py               # compile + oracle (cached) + ours
    python tests/opendream/run_od.py --refresh     # re-run dd.exe for every test
    python tests/opendream/run_od.py -k List/alist # only tests whose path contains this
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(REPO / "tools" / "scripts"))
from checkout import sibling  # noqa: E402  (also right from a git worktree)

OD_TESTS = sibling("OpenDream") / "Content.Tests" / "DMProject" / "Tests"
BYOND_BIN = Path(os.environ.get("BYOND_BIN", r"C:\Program Files (x86)\BYOND\bin"))
DM_EXE = BYOND_BIN / "dm.exe"
DD_EXE = BYOND_BIN / "dd.exe"
OURS_EXE = REPO / "target" / "release" / "byond-dmb.exe"
WORK = HERE / "work"
ORACLE_TSV = HERE / "oracle.tsv"
RESULTS_TSV = HERE / "results.tsv"

SKIP_MARKERS = ("COMPILE ERROR", "IGNORE", "NOBYOND")

# The wrapper. RunTest() runs inside try/catch; a watchdog records tests that never
# return (sleeping forever, or killed by recursion limits without a catchable error).
WRAPPER = r"""#define DEBUG
#define FILE_DIR .
/proc/_crash_wrapper(X)
	CRASH(X)
	return 0
#define CRASH(X) _crash_wrapper(X)
#include "test.dm"

var/global/_od_done = 0

/proc/_od_fmt(v, depth = 0)
	if(isnull(v))
		return "null"
	if(istext(v))
		return "text:[v]"
	if(isnum(v))
		return "num:[v]"
	if(ispath(v))
		return "path:[v]"
	if(islist(v))
		if(depth > 2)
			return "list:..."
		var/list/L = v
		var/out = "list([L.len]):"
		var/i = 0
		for(var/k in L)
			i++
			if(i > 20)
				out += "..."
				break
			out += _od_fmt(k, depth + 1)
			if(!isnum(k))
				var/a = L[k]
				if(!isnull(a))
					out += "=" + _od_fmt(a, depth + 1)
			out += ","
		return out
	if(istype(v, /datum))
		var/datum/D = v
		return "datum:[D.type]"
	return "other:[v]"

/proc/_od_write(res, err, msg)
	if(_od_done)
		return
	_od_done = 1
	var/line = "RES=[res]\nERR=[err]\nMSG=[msg]\nEND\n"
	// Strip newlines out of values so every field stays on one line.
	text2file(line, "od_out.txt")

/proc/_od_watchdog()
	set waitfor = 0
	sleep(50)
	_od_write("<noreturn>", "?", "")

/world/New()
	_od_watchdog()
	var/res = "<unset>"
	var/err = 0
	var/msg = ""
	try
		res = _od_fmt(RunTest())
	catch(var/exception/e)
		err = 1
		msg = e ? "[e.name]" : "<null exception>"
	_od_write(res, err, msg)
	world.log << "OD_DONE"
	shutdown()
"""


def first_line(p: Path) -> str:
    with p.open("r", encoding="utf-8", errors="replace") as f:
        return f.readline()


def discover(filter_s: str | None) -> list[tuple[str, Path, str | None]]:
    out = []
    for p in sorted(OD_TESTS.rglob("*.dm")):
        rel = p.relative_to(OD_TESTS).as_posix()
        if filter_s and filter_s not in rel:
            continue
        fl = first_line(p)
        skip = next((m for m in SKIP_MARKERS if m in fl), None)
        out.append((rel, p, skip))
    return out


def clean_field(s: str) -> str:
    return s.replace("\t", "\\t").replace("\r", "").replace("\n", "\\n")


def parse_out(path: Path) -> dict | None:
    try:
        txt = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None
    if "\nEND" not in txt and not txt.startswith("END"):
        return None
    d = {}
    # RES/MSG may contain newlines; split on the known field markers.
    body = txt.split("\nEND", 1)[0]
    try:
        res_part, rest = body.split("\nERR=", 1)
        err_part, msg_part = rest.split("\nMSG=", 1)
    except ValueError:
        return None
    d["res"] = clean_field(res_part[len("RES="):] if res_part.startswith("RES=") else res_part)
    d["err"] = err_part.strip()
    d["msg"] = clean_field(msg_part)
    return d


def run_until_out(argv: list[str], cwd: Path, out_file: Path, timeout: float,
                  log: Path) -> tuple[dict | None, str]:
    if out_file.exists():
        out_file.unlink()
    with log.open("wb") as lf:
        proc = subprocess.Popen(argv, cwd=cwd, stdout=lf, stderr=subprocess.STDOUT,
                                stdin=subprocess.DEVNULL,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        deadline = time.monotonic() + timeout
        status = "timeout"
        while time.monotonic() < deadline:
            if out_file.exists():
                r = parse_out(out_file)
                if r is not None:
                    status = "ok"
                    break
            if proc.poll() is not None:
                status = "exited"
                time.sleep(0.1)
                break
            time.sleep(0.1)
        if proc.poll() is None:
            proc.kill()
            try:
                proc.wait(5)
            except subprocess.TimeoutExpired:
                pass
    r = parse_out(out_file) if out_file.exists() else None
    return r, status


def prepare(rel: str, src: Path) -> Path:
    d = WORK / rel.replace("/", "__").removesuffix(".dm")
    d.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, d / "test.dm")
    (d / "od.dme").write_text(WRAPPER, encoding="utf-8")
    return d


def compile_world(d: Path) -> tuple[bool, str]:
    dmb = d / "od.dmb"
    if dmb.exists():
        dmb.unlink()
    p = subprocess.run([str(DM_EXE), "od.dme"], cwd=d, capture_output=True, text=True,
                       errors="replace", timeout=120)
    txt = (p.stdout or "") + (p.stderr or "")
    return dmb.exists(), txt


def last_error_line(log: Path) -> str:
    try:
        lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return ""
    errs = [l for l in lines if l.startswith("runtime error:")]
    return clean_field(errs[0]) if errs else ""


def load_oracle() -> dict[str, dict]:
    m = {}
    if ORACLE_TSV.exists():
        for line in ORACLE_TSV.read_text(encoding="utf-8").splitlines()[1:]:
            parts = line.split("\t")
            if len(parts) >= 5:
                m[parts[0]] = {"status": parts[1], "res": parts[2], "err": parts[3], "msg": parts[4]}
    return m


def run_one(rel: str, src: Path, oracle: dict | None, refresh: bool, exe: Path = OURS_EXE) -> dict:
    d = prepare(rel, src)
    ok, ctext = compile_world(d)
    row = {"test": rel}
    if not ok:
        row.update(verdict="SKIP_COMPILE", detail=clean_field(ctext.strip().splitlines()[-1] if ctext.strip() else ""))
        return row
    if oracle is None or refresh:
        r, st = run_until_out([str(DD_EXE), "od.dmb", "-trusted"], d, d / "od_out.txt", 20, d / "dd_log.txt")
        oracle = {"status": st if r else "none", "res": r["res"] if r else "",
                  "err": r["err"] if r else "", "msg": r["msg"] if r else ""}
    row["oracle"] = oracle
    r, st = run_until_out([str(exe), "od.dmb", "--auto", "--boot", "--serve", "80", "--quiet"],
                          d, d / "od_out.txt", 30, d / "ours_log.txt")
    ours = {"status": st if r else "none", "res": r["res"] if r else "",
            "err": r["err"] if r else "", "msg": r["msg"] if r else ""}
    row["ours"] = ours
    row["ours_error"] = last_error_line(d / "ours_log.txt")
    if oracle["status"] == "none":
        row["verdict"] = "NA_ORACLE"
    elif ours["status"] == "none":
        row["verdict"] = "FAIL_NO_OUTPUT"
    elif oracle["err"] != ours["err"]:
        row["verdict"] = "FAIL_ERR"
    elif oracle["res"] != ours["res"]:
        row["verdict"] = "FAIL_RES"
    elif oracle["msg"] != ours["msg"]:
        row["verdict"] = "FAIL_MSG"
    else:
        row["verdict"] = "PASS"
    return row


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("-k", dest="filter", default=None)
    ap.add_argument("--refresh", action="store_true")
    ap.add_argument("-j", type=int, default=6)
    ap.add_argument("--exe", type=Path, default=OURS_EXE, help="alternate release executable for baseline comparisons")
    a = ap.parse_args()
    exe = a.exe.resolve()

    if not OD_TESTS.is_dir():
        print(f"OpenDream tests not found at {OD_TESTS}", file=sys.stderr)
        return 2
    if not exe.is_file():
        print(f"{exe} missing: run `cargo build --release` first", file=sys.stderr)
        return 2
    # The corpus runs the release binary; one older than the sources measures old code.
    built = exe.stat().st_mtime
    newer = [p for p in (REPO / "src").rglob("*.rs") if p.stat().st_mtime > built]
    if newer:
        print(f"WARNING: {exe.name} is older than {len(newer)} source file(s) "
              f"(e.g. {newer[0].relative_to(REPO)}); run `cargo build --release` first",
              file=sys.stderr, flush=True)
    tests = discover(a.filter)
    oracle = load_oracle()
    rows = []
    todo = []
    for rel, p, skip in tests:
        if skip:
            rows.append({"test": rel, "verdict": "SKIP_FLAG", "detail": skip})
        else:
            todo.append((rel, p))

    with cf.ThreadPoolExecutor(max_workers=a.j) as ex:
        futs = {ex.submit(run_one, rel, p, oracle.get(rel), a.refresh, exe): rel for rel, p in todo}
        for n, f in enumerate(cf.as_completed(futs), 1):
            rel = futs[f]
            try:
                row = f.result()
            except Exception as e:  # harness failure, not a runtime verdict
                row = {"test": rel, "verdict": "HARNESS_ERR", "detail": clean_field(repr(e))}
            rows.append(row)
            if row["verdict"] != "PASS":
                print(f"[{n}/{len(todo)}] {row['verdict']:<14} {rel}", flush=True)

    rows.sort(key=lambda r: r["test"])
    # Merge oracle cache (keep entries for tests not run this time).
    for r in rows:
        if "oracle" in r:
            oracle[r["test"]] = r["oracle"]
    with ORACLE_TSV.open("w", encoding="utf-8", newline="\n") as f:
        f.write("test\tstatus\tres\terr\tmsg\n")
        for k in sorted(oracle):
            o = oracle[k]
            f.write(f"{k}\t{o['status']}\t{o['res']}\t{o['err']}\t{o['msg']}\n")

    if not a.filter:
        with RESULTS_TSV.open("w", encoding="utf-8", newline="\n") as f:
            f.write("test\tverdict\toracle_res\toracle_err\toracle_msg\tours_res\tours_err\tours_msg\tours_first_error\tdetail\n")
            for r in rows:
                o = r.get("oracle", {}); u = r.get("ours", {})
                f.write("\t".join([r["test"], r["verdict"], o.get("res", ""), o.get("err", ""), o.get("msg", ""),
                                   u.get("res", ""), u.get("err", ""), u.get("msg", ""),
                                   r.get("ours_error", ""), r.get("detail", "")]) + "\n")

    counts: dict[str, int] = {}
    for r in rows:
        counts[r["verdict"]] = counts.get(r["verdict"], 0) + 1
    print("\n" + "  ".join(f"{k}={v}" for k, v in sorted(counts.items())))
    return 0


if __name__ == "__main__":
    sys.exit(main())
