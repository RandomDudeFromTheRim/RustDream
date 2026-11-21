"""Which tool calls failed across Claude Code sessions, and why?

    python tools/scripts/session_friction.py [transcript dir]

Groups errored tool results by tool and an error signature (Edit refusals,
permission denials, shell quoting, PowerShell stderr, ...) so recurring
friction stands out, with one example each. The default directory is this
project's transcript folder under ~/.claude/projects.
"""
import glob
import json
import os
import re
import sys
from collections import Counter, defaultdict

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.expanduser("~"), ".claude", "projects", "C--Users-viher-Documents-GitHub-SS13-rustyond")

SIGS = [
    ("Edit: file not read first", r"has not been read yet"),
    ("Edit: string not found", r"String to replace not found|old_string.*not found"),
    ("Edit: not unique", r"matches of the string|not unique"),
    ("permission denied (classifier/user)", r"Permission for this action was denied|denied by|was blocked"),
    ("PowerShell: && / || parser error", r"token '&&'|token '\|\|'|is not a valid statement separator"),
    ("PowerShell: [ref] / variable", r"\[ref\] cannot be applied"),
    ("PowerShell: -File arg / not recognized", r"is not recognized as the name of a cmdlet|-File parameter does not exist"),
    ("PowerShell: NativeCommandError (stderr)", r"NativeCommandError"),
    ("bash: command not found", r"command not found"),
    ("python: SyntaxError / escape", r"SyntaxError|unicodeescape|invalid escape sequence"),
    ("bash: quoting / unexpected EOF", r"unexpected EOF|unexpected token|syntax error near"),
    ("cargo compile error", r"error\[E\d+\]|could not compile"),
    ("timeout", r"timed out|Command timed out|exit code 124"),
    ("assert in edit script", r"AssertionError"),
    ("file not found", r"No such file|cannot find the path|does not exist|not found"),
    ("git error", r"^fatal:|error: pathspec|CONFLICT"),
]


def sig(text):
    for name, rx in SIGS:
        if re.search(rx, text, re.M | re.I):
            return name
    first = text.strip().splitlines()[0][:80] if text.strip() else "(empty)"
    return "other: " + first


def text_of(c):
    v = c.get("content")
    if isinstance(v, list):
        return "\n".join(x.get("text", "") for x in v if isinstance(x, dict))
    return str(v or "")


counts = Counter()
by_tool = defaultdict(Counter)
examples = defaultdict(list)
calls = Counter()
files = glob.glob(os.path.join(ROOT, "*.jsonl")) + glob.glob(os.path.join(ROOT, "*", "subagents", "agent-*.jsonl"))
for p in files:
    uses = {}
    with open(p, encoding="utf-8") as f:
        for line in f:
            try:
                e = json.loads(line)
            except json.JSONDecodeError:
                continue
            content = (e.get("message") or {}).get("content")
            if not isinstance(content, list):
                continue
            for c in content:
                if c.get("type") == "tool_use":
                    uses[c["id"]] = (c["name"], c.get("input") or {})
                    calls[c["name"]] += 1
                elif c.get("type") == "tool_result" and c.get("tool_use_id") in uses:
                    name, inp = uses[c["tool_use_id"]]
                    t = text_of(c)
                    err = c.get("is_error") or re.match(r"^\s*(<error>|Exit code [1-9])", t)
                    if not err:
                        continue
                    s = sig(t)
                    counts[s] += 1
                    by_tool[name][s] += 1
                    if len(examples[s]) < 2:
                        examples[s].append((name, (inp.get("command") or inp.get("description") or inp.get("file_path") or "")[:90], t.strip()[:160].replace("\n", " | ")))

total_err = sum(counts.values())
print(f"{len(files)} transcripts, {sum(calls.values())} tool calls, {total_err} errored")
for tool in sorted(by_tool, key=lambda k: -sum(by_tool[k].values())):
    n = sum(by_tool[tool].values())
    print(f"\n{tool}: {n} errors / {calls[tool]} calls ({100*n/max(1,calls[tool]):.0f}%)")
    for s, k in by_tool[tool].most_common(8):
        print(f"   {k:4d}  {s}")
print("\nExamples:")
for s, _ in counts.most_common(14):
    for tool, cmd, out in examples[s][:1]:
        print(f"- [{s}] {tool}: {cmd}\n    -> {out}")
