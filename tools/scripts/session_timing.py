"""Where did a Claude Code session's wall time go?

    python tools/scripts/session_timing.py <session-id>          # + its subagents
    python tools/scripts/session_timing.py <session-id> --root <transcript dir>

For each transcript: tool-call time (tool_use -> tool_result), model time
(tool_result -> next assistant message), grouped by a category derived from the
tool and its command (cargo build, suite runs, TG boots, live client, ...), plus
the longest single calls. The default root is this project's transcript folder
under ~/.claude/projects.
"""
import glob
import json
import os
import re
import sys
from collections import defaultdict
from datetime import datetime

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
DEFAULT_ROOT = os.path.join(os.path.expanduser("~"), ".claude", "projects", "C--Users-viher-Documents-GitHub-SS13-rustyond")


def ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


CATS = [
    ("cargo build", r"cargo build"),
    ("cargo test", r"cargo test"),
    ("diff suite (full)", r"run_diff\.ps1(?![^\n]*-Probe)"),
    ("diff suite (single probes)", r"run_diff\.ps1[^\n]*-Probe"),
    ("TG headless boot", r"tgstation\.dmb[^\n]*--boot"),
    ("TG served/live", r"tgstation\.dmb[^\n]*--listen"),
    ("OpenDream corpus", r"run_od\.py"),
    ("live client / seeker", r"seeker\.ps1|dreamseeker|live\.dmb|place[A-E]?\.dm|run_ours\.ps1|run\.ps1"),
    ("dd.exe direct", r"dd\.exe"),
    ("dm.exe compile", r"dm\.exe"),
    ("git", r"^\s*(cd [^&]*&& )?git |git (log|diff|show|merge|commit|status|fetch|push)"),
    ("grep/read code", r"\bgrep\b|\bsed -n\b|\bawk\b|\bcat\b|\bls\b"),
]


def categorize(name, inp):
    if name in ("Read", "Grep", "Glob"):
        return "read/search (tools)"
    if name in ("Edit", "Write"):
        return "edit/write"
    if name in ("Agent",):
        return "spawn agent"
    if name in ("SendMessage",):
        return "message agent"
    if name.startswith("mcp__ccd_turn") or name.startswith("mcp__ccd_session"):
        return "app bookkeeping"
    text = (inp.get("command") or "") + "\n" + (inp.get("description") or "")
    for cat, rx in CATS:
        if re.search(rx, text, re.M):
            return cat
    return f"other {name}"


def analyze(path):
    uses = {}
    tool_time = defaultdict(float)
    tool_count = defaultdict(int)
    model_time = 0.0
    bg = defaultdict(int)
    last_result_ts = None
    first = last = None
    longest = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            try:
                e = json.loads(line)
            except json.JSONDecodeError:
                continue
            t = e.get("timestamp")
            if not t:
                continue
            t = ts(t)
            first = t if first is None else min(first, t)
            last = t if last is None else max(last, t)
            msg = e.get("message") or {}
            content = msg.get("content")
            if not isinstance(content, list):
                if e.get("type") == "user":
                    last_result_ts = t
                continue
            if e.get("type") == "assistant":
                if last_result_ts is not None:
                    model_time += max(0.0, t - last_result_ts)
                    last_result_ts = None
                for c in content:
                    if c.get("type") == "tool_use":
                        inp = c.get("input") or {}
                        uses[c["id"]] = (t, c["name"], inp)
                        if inp.get("run_in_background"):
                            bg[categorize(c["name"], inp)] += 1
            elif e.get("type") == "user":
                for c in content:
                    if c.get("type") == "tool_result" and c.get("tool_use_id") in uses:
                        t0, name, inp = uses.pop(c["tool_use_id"])
                        cat = categorize(name, inp)
                        d = t - t0
                        tool_time[cat] += d
                        tool_count[cat] += 1
                        longest.append((d, cat, (inp.get("description") or inp.get("command") or "")[:70]))
                last_result_ts = t
    return first, last, model_time, tool_time, tool_count, bg, sorted(longest, reverse=True)[:8]


def report(label, path):
    first, last, model, tt, tc, bg, longest = analyze(path)
    wall = (last - first) if first else 0
    tool_total = sum(tt.values())
    print(f"\n=== {label}: wall {wall/60:.1f} min | model {model/60:.1f} min | tools {tool_total/60:.1f} min (foreground)")
    for cat, v in sorted(tt.items(), key=lambda kv: -kv[1])[:12]:
        print(f"   {v/60:6.1f} min  {tc[cat]:4d}x  {cat}")
    if bg:
        print("   background launches:", dict(bg))
    print("   longest single calls:")
    for d, cat, desc in longest[:6]:
        print(f"     {d/60:5.1f} min  [{cat}] {desc}")


import argparse
ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("session")
ap.add_argument("--root", default=DEFAULT_ROOT)
opts = ap.parse_args()
ROOT, sess = opts.root, opts.session
report("MAIN SESSION", os.path.join(ROOT, sess + ".jsonl"))
sub = os.path.join(ROOT, sess, "subagents")
for p in sorted(glob.glob(os.path.join(sub, "agent-*.jsonl"))):
    meta = p.replace(".jsonl", ".meta.json")
    desc = ""
    try:
        desc = json.load(open(meta, encoding="utf-8")).get("description", "")
    except Exception:
        pass
    report(f"agent {os.path.basename(p)[6:15]} {desc}", p)
