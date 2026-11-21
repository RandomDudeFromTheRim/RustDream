#!/usr/bin/env python3
"""Build any revision once and print its binary, for before/after comparisons.

    python tools/scripts/at_rev.py main~3                 # prints the exe path
    python tools/scripts/at_rev.py 6f4918a --build fast
    python tools/scripts/at_rev.py HEAD~1 -- powershell.exe -File tests/probes_diff/run_diff.ps1 -RuntimePath {exe} -Probe arith

The revision is checked out (detached) into `.worktrees/<sha>` inside this repo
(gitignored) and built into its own target dir there, so repeating a
comparison costs nothing after the first build. With a command after `--`,
`{exe}` in it is replaced by the binary path and the command runs from the
repo root. `--clean` removes every cached worktree.
"""

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from winproc import run  # noqa: E402  (no console windows)

REPO = Path(__file__).resolve().parents[2]
CACHE = REPO / ".worktrees"


def git(*args, cwd=REPO):
    return run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("rev", nargs="?")
    ap.add_argument("--build", default="release")
    ap.add_argument("--clean", action="store_true")
    argv = sys.argv[1:]
    command = argv[argv.index("--") + 1:] if "--" in argv else []
    args = ap.parse_args(argv[:argv.index("--")] if "--" in argv else argv)
    if args.clean:
        for wt in CACHE.glob("*"):
            run(["git", "worktree", "remove", "--force", str(wt)], cwd=REPO, capture_output=True)
            shutil.rmtree(wt, ignore_errors=True)
        run(["git", "worktree", "prune"], cwd=REPO)
        print("removed cached worktrees")
        return
    if not args.rev:
        raise SystemExit("give a revision")
    sha = git("rev-parse", "--verify", args.rev + "^{commit}")[:12]
    wt = CACHE / sha
    if not wt.exists():
        CACHE.mkdir(exist_ok=True)
        git("worktree", "add", "--detach", str(wt), sha)
    profile = "--release" if args.build == "release" else f"--profile={args.build}"
    built = run(["cargo", "build", profile], cwd=wt, capture_output=True, text=True)
    if built.returncode != 0:
        sys.stderr.write(built.stderr[-3000:])
        raise SystemExit(f"build of {args.rev} ({sha}) failed")
    exe = wt / "target" / args.build / "byond-dmb.exe"
    if not exe.exists():
        raise SystemExit(f"{exe} missing: does {args.rev} have the '{args.build}' profile? (fast exists from ea0c4ba on)")
    if not command:
        print(exe)
        return
    command = [part.replace("{exe}", str(exe)) for part in command]
    sys.exit(run(command, cwd=REPO).returncode)


if __name__ == "__main__":
    main()
