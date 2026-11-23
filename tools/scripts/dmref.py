"""Print DM reference entries as plain text, read from the local BYOND install.

The DM reference ships with BYOND as one HTML page (help/ref/info.html) with an
`<a name=PATH>` anchor per entry. It is a behavioural description of the language, so it
is the first place to look before probing dd.exe. The text stays in the BYOND install;
this script only reads it.

    python tools/scripts/dmref.py /list/proc/Insert      # one entry by anchor
    python tools/scripts/dmref.py -s "associative"       # anchors whose entry mentions a phrase
    python tools/scripts/dmref.py -l /list/proc          # anchors under a prefix

Set BYOND_REF to point at another info.html.
"""

import argparse
import html
import os
import re
import sys

DEFAULT = r"C:\Program Files (x86)\BYOND\help\ref\info.html"
ANCHOR = re.compile(r"<a\s+name=\"?([^\">\s]+)\"?[^>]*>", re.I)


def load(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        page = f.read()
    marks = [(m.group(1), m.start()) for m in ANCHOR.finditer(page)]
    entries = {}
    for i, (name, start) in enumerate(marks):
        end = marks[i + 1][1] if i + 1 < len(marks) else len(page)
        entries.setdefault(name, page[start:end])
    return entries


def text(fragment):
    fragment = re.sub(r"(?is)<(script|style)\b.*?</\1>", "", fragment)
    fragment = re.sub(r"(?i)<br\s*/?>|</(p|dt|dd|li|h\d|pre|tr)>", "\n", fragment)
    fragment = html.unescape(re.sub(r"<[^>]+>", "", fragment))
    lines = [line.rstrip() for line in fragment.splitlines()]
    out = []
    for line in lines:
        if line or (out and out[-1]):
            out.append(line)
    return "\n".join(out).strip()


def anchor(arg):
    """Accept `list/proc/Insert` as well as `/list/proc/Insert`, and undo Git Bash's
    rewrite of a leading `/` into its install path (`C:/Program Files/Git/list/...`)."""
    if arg is None:
        return None
    arg = arg.replace("\\", "/")
    match = re.match(r"^[A-Za-z]:/.*?/Git(/.*)$", arg)
    if match:
        arg = match.group(1)
    return arg if arg.startswith("/") else "/" + arg


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("name", nargs="?", help="anchor, e.g. /list/proc/Insert or /proc/json_encode")
    ap.add_argument("-s", "--search", help="list anchors whose entry text contains this (case-insensitive)")
    ap.add_argument("-l", "--list", metavar="PREFIX", help="list anchors starting with PREFIX")
    args = ap.parse_args()
    args.name, args.list = anchor(args.name), anchor(args.list)
    path = os.environ.get("BYOND_REF", DEFAULT)
    if not os.path.exists(path):
        sys.exit(f"DM reference not found at {path} (set BYOND_REF)")
    entries = load(path)
    if args.list is not None:
        print("\n".join(n for n in entries if n.startswith(args.list)))
    elif args.search:
        needle = args.search.lower()
        print("\n".join(n for n, frag in entries.items() if needle in text(frag).lower()))
    elif args.name:
        frag = entries.get(args.name)
        if frag is None:
            close = [n for n in entries if args.name.lower() in n.lower()]
            sys.exit("no entry " + args.name + ("; did you mean:\n  " + "\n  ".join(close[:20]) if close else ""))
        sys.stdout.reconfigure(encoding="utf-8")
        print(text(frag))
    else:
        ap.print_help()


if __name__ == "__main__":
    main()
