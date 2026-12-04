"""Compare tile walkers with DreamDaemon using test-only host CRT seed control."""

import json
import argparse
import os
from pathlib import Path
import shutil
import socket
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc


def checked(command, **kwargs):
    result = winproc.run(command, capture_output=True, text=True, errors="replace", **kwargs)
    if result.returncode:
        raise RuntimeError(f"command failed: {(result.stdout + result.stderr)[-2500:]}")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", help="Only kind:mode:maximum:seed")
    parser.add_argument("--path-only", action="store_true", help="Compare rectangle walk_to paths")
    parser.add_argument("--small-world", action="store_true")
    parser.add_argument("--view", choices=("1", "19x3"))
    args = parser.parse_args()
    if args.path_only and (args.case or args.small_world):
        parser.error("--path-only cannot be combined with --case or --small-world")
    if (args.small_world or args.view) and not args.case and not args.path_only:
        args.case = "away:plain:0:42"
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    crate = ROOT / "tests/tools/walk_selection_seed"
    cargo = Path.home() / ".cargo/bin/cargo.exe"
    for arch in ("i686", "x86_64"):
        print(f"Building {arch} CRT seed fixture", flush=True)
        checked([str(cargo), "build", "--manifest-path", str(crate / "Cargo.toml"),
                 "--release", "--locked", "--target", f"{arch}-pc-windows-msvc"], timeout=90)
    with tempfile.TemporaryDirectory(prefix="rustdream-walk-selection-") as temporary:
        work = Path(temporary)
        shutil.copyfile(ROOT / "tests/tools/walk_selection/walk_selection.dme", work / "walk_selection.dme")
        if args.view:
            fixture = work / "walk_selection.dme"
            value = json.dumps(args.view) if "x" in args.view else args.view
            fixture.write_text("#define TEST_VIEW " + value + "\n" + fixture.read_text(encoding="utf-8"), encoding="utf-8")
        if args.small_world:
            fixture = work / "walk_selection.dme"
            fixture.write_text("#define SMALL_TEST\n" + fixture.read_text(encoding="utf-8"), encoding="utf-8")
        checked([str(byond / "dm.exe"), "walk_selection.dme"], cwd=work, timeout=30)
        results = {}
        for engine, arch, executable in (("dd", "i686", byond / "dd.exe"),
                                         ("rustdream", "x86_64", ROOT / "target/release/byond-dmb.exe")):
            directory = work / engine
            directory.mkdir()
            shutil.copyfile(work / "walk_selection.dmb", directory / "walk_selection.dmb")
            shutil.copyfile(crate / f"target/{arch}-pc-windows-msvc/release/walk_selection_seed.dll", directory / "walkseed.dll")
            with socket.socket() as reservation:
                reservation.bind(("127.0.0.1", 0))
                port = reservation.getsockname()[1]
            command = [str(executable), "walk_selection.dmb"]
            if engine == "dd":
                command += [str(port), "-ip", "127.0.0.1", "-trusted", "-invisible", "-nowebclient"]
            else:
                command += ["--auto", "--quiet", "--listen", f"127.0.0.1:{port}"]
            if args.path_only:
                command += ["-params" if engine == "dd" else "--params", "path_only=1"]
            elif args.case:
                command += ["-params" if engine == "dd" else "--params", "case=" + args.case]
            env = os.environ.copy()
            env.pop("RUSTDREAM_DD_AUTH", None)
            if engine != "dd":
                env["RUSTYOND_REFCOUNT_AUDIT"] = "1"
            print(f"Checking {engine} seeded tile walkers", flush=True)
            result = checked(command, cwd=directory, env=env, timeout=40)
            output = directory / "selection.json"
            if not output.exists() or "[refcount-audit]" in result.stderr:
                raise RuntimeError(f"{engine} fixture/audit failed: {result.stderr[-2000:]}")
            results[engine] = json.loads(output.read_text(encoding="utf-8-sig"))
            if any("seed_error" in row for row in results[engine].values()):
                raise RuntimeError(f"{engine}: CRT seed control failed")
        differences = [name for name, row in results["dd"].items() if results["rustdream"].get(name) != row]
        if differences:
            artifacts = ROOT / "logs" / ("walk-path" if args.path_only else "walk-selection")
            artifacts.mkdir(parents=True, exist_ok=True)
            for engine, rows in results.items():
                (artifacts / f"{engine}.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")
            name = differences[0]
            raise RuntimeError(f"mismatches={differences}; first {name}: DD={results['dd'][name]!r}; RustDream={results['rustdream'].get(name)!r}")
        if args.path_only:
            print(f"PASS: {len(results['dd'])} seeded rectangle walk_to cases")
            return
        print(f"PASS: {len(results['dd'])} seeded away/random walker cases, including independent DM random state")


if __name__ == "__main__":
    main()
