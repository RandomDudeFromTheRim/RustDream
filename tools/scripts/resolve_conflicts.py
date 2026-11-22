"""Resolve a file's merge-conflict hunks by choosing a side per hunk, in order.

python -I tools/scripts/resolve_conflicts.py <file> ours,theirs,both,...

For a merge whose hunks need different sides; read each hunk first. `both`
keeps ours then theirs. A diff3 base section (`|||||||`) is dropped. Nothing is
written unless every hunk is terminated and has exactly one valid pick.
"""
import sys

if len(sys.argv) != 3:
    raise SystemExit(__doc__)
path, picks = sys.argv[1], sys.argv[2].split(",")
bad = [p for p in picks if p not in ("ours", "theirs", "both")]
if bad:
    raise SystemExit(f"picks must be ours/theirs/both, not {bad}")
with open(path, "r", encoding="utf-8", newline="") as f:
    lines = f.readlines()
out, side, hunks = [], None, []
for line in lines:
    if side is None and line.startswith("<<<<<<< "):
        side, ours, theirs = "ours", [], []
    elif side == "ours" and line.startswith("||||||| "):
        side = "base"
    elif side in ("ours", "base") and line.rstrip("\r\n") == "=======":
        side = "theirs"
    elif side == "theirs" and line.startswith(">>>>>>> "):
        hunks.append((len(out), ours, theirs))
        out.append(None)
        side = None
    elif side == "ours":
        ours.append(line)
    elif side == "theirs":
        theirs.append(line)
    elif side is None:
        out.append(line)
if side is not None:
    raise SystemExit("unterminated conflict hunk; nothing written")
if len(hunks) != len(picks):
    raise SystemExit(f"{len(hunks)} hunks but {len(picks)} picks; nothing written")
result = []
chosen = {at: (o if p == "ours" else t if p == "theirs" else o + t) for (at, o, t), p in zip(hunks, picks)}
for i, line in enumerate(out):
    result.extend(chosen[i] if line is None else [line])
with open(path, "w", encoding="utf-8", newline="") as f:
    f.writelines(result)
print(f"resolved {len(hunks)} hunks")
