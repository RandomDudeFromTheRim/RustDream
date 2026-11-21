"""Resolve conflict hunks in a file by choosing a side per hunk, in order.

python -I tools/scripts/resolve_conflicts.py <file> ours,ours,theirs,...

For a merge whose hunks need different sides; read each hunk first.
"""
import sys

path, picks = sys.argv[1], sys.argv[2].split(",")
with open(path, "r", encoding="utf-8", newline="") as f:
    lines = f.readlines()
out, side, hunk, ours, theirs = [], None, 0, [], []
for line in lines:
    if line.startswith("<<<<<<< "):
        side, ours, theirs = "ours", [], []
    elif line.startswith("=======") and side == "ours":
        side = "theirs"
    elif line.startswith(">>>>>>> ") and side == "theirs":
        out.extend(ours if picks[hunk] == "ours" else theirs)
        hunk += 1
        side = None
    elif side == "ours":
        ours.append(line)
    elif side == "theirs":
        theirs.append(line)
    else:
        out.append(line)
assert hunk == len(picks), f"{hunk} hunks, {len(picks)} picks"
with open(path, "w", encoding="utf-8", newline="") as f:
    f.writelines(out)
print(f"resolved {hunk} hunks")
