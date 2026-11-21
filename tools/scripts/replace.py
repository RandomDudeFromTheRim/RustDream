#!/usr/bin/env python3
"""Apply exact-text replacements across files, all or nothing.

The spec is a JSON list of edits (a file path, or `-` for stdin):

    [
      {"file": "src/runtime/mod.rs", "old": "mod pure;\n", "new": "mod profile;\nmod pure;\n"},
      {"file": "src/a.rs", "old": "x", "new": "y", "count": 3},
      {"file": "src/b.rs", "after": "fn main() {\n", "new": "    init();\n"},
      {"file": "src/b.rs", "before": "}\n// end", "new": "    done();\n"},
      {"file": "docs/x.md", "append": "\nA new last line.\n"}
    ]

`old` must occur exactly `count` times (default 1), and `after`/`before`
anchors exactly once. Every edit is checked first; if any doesn't match,
nothing is written and each problem is listed. Files are read and written as
bytes, so line endings and encodings are kept (no CRLF from Python text mode).
Edits to the same file apply in order. Paths are relative to the current
directory unless absolute.

Write the spec to a file (with an editor or the Write tool). Typed into a
Bash tool command instead, every doubled backslash reaches the shell as one,
so JSON escapes in Windows paths come out wrong.
"""

import json
import sys
from pathlib import Path


def load(spec_arg):
    text = sys.stdin.read() if spec_arg == "-" else Path(spec_arg).read_text(encoding="utf-8")
    edits = json.loads(text)
    if not isinstance(edits, list):
        raise SystemExit("spec must be a JSON list of edits")
    return edits


def apply(content, edit):
    """Return (new_content, problem)."""
    def b(key):
        return edit[key].encode("utf-8")

    if "append" in edit:
        return content + b("append"), None
    new = b("new") if "new" in edit else b""
    if "old" in edit:
        old = b("old")
        want = int(edit.get("count", 1))
        found = content.count(old)
        if found != want:
            return content, f"`old` found {found} times, expected {want}: {edit['old'][:70]!r}"
        return content.replace(old, new), None
    for anchor_key in ("after", "before"):
        if anchor_key in edit:
            anchor = b(anchor_key)
            found = content.count(anchor)
            if found != 1:
                return content, f"`{anchor_key}` anchor found {found} times, expected 1: {edit[anchor_key][:70]!r}"
            i = content.index(anchor)
            if anchor_key == "after":
                i += len(anchor)
            return content[:i] + new + content[i:], None
    return content, "edit needs one of: old, after, before, append"


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    edits = load(sys.argv[1])
    contents, problems = {}, []
    for n, edit in enumerate(edits, 1):
        path = Path(edit["file"])
        if path not in contents:
            if not path.exists():
                problems.append(f"edit {n}: {path}: no such file")
                continue
            contents[path] = path.read_bytes()
        updated, problem = apply(contents[path], edit)
        if problem:
            problems.append(f"edit {n}: {path}: {problem}")
        else:
            contents[path] = updated
    if problems:
        print("nothing written:", *problems, sep="\n  ", file=sys.stderr)
        raise SystemExit(1)
    for path, data in contents.items():
        path.write_bytes(data)
    print(f"applied {len(edits)} edit(s) to {len(contents)} file(s)")


if __name__ == "__main__":
    main()
