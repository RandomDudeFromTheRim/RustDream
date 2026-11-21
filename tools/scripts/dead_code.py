#!/usr/bin/env python3
"""List compiler warnings, split into code dead everywhere and code only tests use.

    python tools/scripts/dead_code.py [--profile fast]

Builds the binary and the test binary with `--message-format=json` and compares
their warnings. A warning in both builds is dead code: delete it. A warning only
in the normal build means only tests use the item: mark it `#[cfg(test)]` (or
move it into the test module). A warning only in the test build means the item
is dead but sits behind `#[cfg(test)]`. Exit code 1 when any warning remains.
"""

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from winproc import run  # noqa: E402  (no console windows)


def warnings(args):
    out = run(
        ["cargo", *args, "--message-format=json"],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    ).stdout
    found = set()
    for line in out.splitlines():
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        if msg.get("reason") != "compiler-message" or msg["message"]["level"] != "warning":
            continue
        d = msg["message"]
        for span in d["spans"]:
            if span["is_primary"]:
                text = span["text"][0]["text"].strip() if span["text"] else ""
                found.add((span["file_name"], span["line_start"], d["message"], text[:70]))
    return found


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--profile", default="fast")
    a = ap.parse_args()
    normal = warnings(["build", "--profile", a.profile])
    test = warnings(["test", "--profile", a.profile, "--no-run"])
    groups = [
        ("dead everywhere (delete)", normal & test),
        ("used only by tests (#[cfg(test)])", normal - test),
        ("dead behind #[cfg(test)] (delete)", test - normal),
    ]
    for title, items in groups:
        print(f"== {title}: {len(items)}")
        for f, line, message, text in sorted(items):
            print(f"  {f}:{line}: {message}  | {text}")
    return 1 if normal | test else 0


if __name__ == "__main__":
    sys.exit(main())
