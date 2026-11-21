#!/usr/bin/env python3
"""Count which BYOND built-ins and engine features DM codebases use.

    python tools/scripts/dm_feature_scan.py ../tgstation ../Monkestation2.0 .corpora/*
    python tools/scripts/dm_feature_scan.py --rustyond src -o out.tsv ../tgstation
    python tools/scripts/dm_feature_scan.py --natives ../tgstation .corpora/Paradise

Each root is a codebase folder, optionally `name=path`. By default only the files the
root's .dme includes (followed recursively) are scanned; `--all-files` scans every .dm.

The feature list comes from the DM reference index (`--ref`, default
../byond-re/docs/byond-516.1667/ref-text): every /proc, /T/proc, /T/var, /T and /operator
entry, the documented constants and text macros, plus a fixed list of syntax and engine
features (call_ext, byond: functions, filter types, ::, ?., set waitfor, ...).

Comments are removed and string text is blanked before identifiers are counted; the
code inside a string's [embedded expressions] still counts. String text is searched
separately for text macros, filter types, byond: functions and native library names.

Output is a TSV: feature, kind, how it was matched, one count column per codebase,
`defined_by` (codebases that #define or declare a global proc of that name, so their
counts are not uses of the built-in), and with `--rustyond` a status column:
  op-unhandled  every opcode it compiles to falls to execute.rs's "unimplemented opcode"
                arm (the proc errors at runtime)
  op-partial    some of its opcodes are unhandled
  stub:OP       its opcode arm is commented "not implemented"/"does nothing"
  diag          a built-in proc in dispatch.rs BUILTIN_PROCS (not NOOP_BUILTINS) that no
                other code in src/ names, so a call is diagnosed "unimplemented built-in"
  absent        (vars) the name never appears in src/
  (empty)       no problem found; not a proof that it is right

Scans are cached per codebase in .corpora/.scan-cache (keyed by file list, sizes and
mtimes); `--no-cache` rescans.

Counts are approximate (word matches): treat them as a ranking, not exact call counts.
Common words (name, loc, len, Add) collide with user code and other types' members.
"""
import argparse
import collections
import concurrent.futures
import os
import pickle
import hashlib
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
DEFAULT_REF = os.path.join(os.path.dirname(REPO), "byond-re", "docs", "byond-516.1667", "ref-text")

# /proc entries that are statements or keywords rather than calls.
KEYWORD_PROCS = {"break", "continue", "do", "for", "goto", "if", "return", "switch", "try",
                 "throw", "while", "var", "set", "new", "del", "spawn", "arguments", "call", "else"}

FILTER_TYPES = ["alpha", "angular_blur", "bloom", "blur", "color", "displace", "drop_shadow",
                "layer", "motion_blur", "outline", "radial_blur", "rays", "ripple", "wave"]

TEXT_MACROS = ["the", "The", "a", "an", "A", "An", "he", "He", "she", "She", "his", "His", "him",
               "himself", "herself", "hers", "proper", "improper", "th", "s", "icon", "ref",
               "roman", "Roman"]

# Syntax tokens counted as substrings of comment- and string-free code.
SYNTAX = [("::", "scope operator a::b / ::x"), ("?.", "null-safe member access"),
          ("?[", "null-safe index"), ("**", "power"), ("%%=", "float modulo assign"),
          ("%%", "float modulo"), ("||=", "or-assign"), ("&&=", "and-assign"),
          (":=", "assign-into operator"), ("<=>", "spaceship"), ("~=", "equivalence"),
          ("~!", "non-equivalence"), (".proc/", "pre-515 proc reference .proc/x"),
          (".verb/", "pre-515 verb reference")]

# Native library signatures: (label, regex on code+strings, interface).
NATIVES = [
    ("rust_g", r"\brust_?g\b|RUST_G\b|rust_g(?:64)?\.dll|librust_g", "call()/call_ext C ABI"),
    ("auxtools", r"\bauxtools\b|AUXTOOLS_|auxtools_", "HOOKS BYOND INTERNALS"),
    ("auxmos", r"\bauxmos\b|AUXMOS\b", "auxtools hooks (older) or byondapi (newer)"),
    ("auxlua", r"\bauxlua\b|AUXLUA\b", "HOOKS BYOND INTERNALS (auxtools)"),
    ("auxcleanup", r"auxcleanup", "HOOKS BYOND INTERNALS (auxtools)"),
    ("extools", r"\bextools\b|EXTOOLS\b|byond-extools", "HOOKS BYOND INTERNALS"),
    ("dreamluau", r"dreamluau|DREAMLUAU", "byondapi"),
    ("byond-tracy", r"byond[-_]tracy|\bprof\.dll|libprof\.so|\btracy\b", "HOOKS BYOND INTERNALS"),
    ("milla", r"\bmilla\b|MILLA\b|rustlibs|RUSTLIBS", "byondapi (Paradise rustlibs)"),
    ("rust_utils", r"rust_utils|RUST_UTILS", "unknown"),
    ("bapi/byondapi", r"\bbapi\b|byondapi|BYONDAPI", "byondapi"),
    ("tgs DMAPI", r"\bTGS_DMAPI|\btgs_api\b|/datum/tgs_", "pure DM (world.Topic/Export)"),
    ("dmjit", r"\bdmjit\b", "HOOKS BYOND INTERNALS"),
    ("memorystats", r"memorystats|MEMORYSTATS", "HOOKS BYOND INTERNALS"),
]


# Legacy Dantom.DB built-ins (old /DBConnection code) -> the opcode each compiles to.
DM_DB = {"DbNewConnection": "new_con", "DbConnect": "connect", "DbIsConnected": "is_connected",
         "DbClose": "close", "DbNewQuery": "new_query", "DbExecute": "execute",
         "DbNextRow": "next_row", "DbErrorMsg": "error_msg", "DbRowsAffected": "rows_affected",
         "DbRowCount": "row_count", "DbQuote": "quote", "DbColumns": "columns"}

# ---------------------------------------------------------------- reference index

def load_reference(ref_dir):
    index = os.path.join(ref_dir, "INDEX.tsv")
    if not os.path.exists(index):
        sys.exit(f"DM reference index not found: {index} (pass --ref)")
    entries = []
    with open(index, encoding="utf-8") as fh:
        for line in fh:
            parts = line.rstrip("\n").split("\t")
            if parts and parts[0].startswith("/"):
                entries.append(parts[0])
    text = []
    for name in os.listdir(ref_dir):
        if name.endswith(".txt"):
            with open(os.path.join(ref_dir, name), encoding="utf-8", errors="replace") as fh:
                text.append(fh.read())
    consts = sorted(set(re.findall(r"\b[A-Z][A-Z0-9]*_[A-Z0-9_]*[A-Z0-9]\b", "\n".join(text))))
    return entries, consts


def unquote(seg):
    return re.sub(r"%([0-9a-fA-F]{2})", lambda m: chr(int(m.group(1), 16)), seg)


def build_features(entries, consts):
    """[(feature, kind, how, matcher)] where matcher(counters) -> int."""
    feats = []
    seen = set()

    def add(feature, kind, how, fn):
        if feature not in seen:
            seen.add(feature)
            feats.append((feature, kind, how, fn))

    for e in entries:
        parts = e.strip("/").split("/")
        if not parts or parts[0].startswith(("{", "DM")):
            continue
        if parts[0] == "operator":
            if len(parts) >= 2 and parts[1] not in ("path", "in"):
                op = unquote("/".join(parts[1:]).split("/")[0])
                add(e, "operator-overload", f"proc/operator{op}(", lambda c, op=op: c["opdef"][op])
            continue
        if parts[0] == "proc" and len(parts) == 2:
            name = parts[1]
            if name in KEYWORD_PROCS:
                add(e, "keyword", f"\\b{name}\\b", lambda c, n=name: c["word"][n])
            else:
                add(e, "global-proc", f"{name}( not after . or /",
                    lambda c, n=name: c["call"][n])
            continue
        if parts[0] in ("proc", "verb") and len(parts) == 3 and parts[1] == "set":
            add(e, "set", f"set {parts[2]}", lambda c, n=parts[2]: c["set"][n])
            continue
        if parts[0] == "proc" and len(parts) >= 3 and parts[1] == "var":
            add(e, "proc-var", f"\\b{parts[2]}\\b", lambda c, n=parts[2]: c["word"][n])
            continue
        if len(parts) >= 3 and parts[-2] == "proc":
            owner, name = "/".join(parts[:-2]), parts[-1]
            if owner == "world":
                add(e, "world-proc", f"world.{name}( or world/{name}(",
                    lambda c, n=name: c["worldcall"][n] + c["worlddef"][n])
            elif owner in ("datum", "atom", "atom/movable", "mob", "client", "area", "turf", "obj"):
                add(e, "hook-proc", f"{name}( anywhere", lambda c, n=name: c["anycall"][n])
            else:
                add(e, "method", f".{name}( (any type)", lambda c, n=name: c["dotcall"][n])
            continue
        if len(parts) >= 3 and parts[-2] == "var":
            owner, name = "/".join(parts[:-2]), parts[-1]
            if owner == "world":
                add(e, "world-var", f"world.{name}", lambda c, n=name: c["worldvar"][n])
            elif owner in ("proc", "verb"):
                add(e, "proc-var", f"\\b{name}\\b", lambda c, n=name: c["word"][n])
            else:
                add(e, "var", f"\\b{name}\\b (any type)", lambda c, n=name: c["word"][n])
            continue
        if len(parts) == 1 and parts[0] not in ("proc", "var", "verb"):
            name = parts[0]
            add(e, "type", f"{name}/ or /{name} or {name}(",
                lambda c, n=name: c["path"][n] + c["call"][n])
            continue
    for name in ("particles", "generator", "alist", "filter", "callee", "exception", "dm_filter"):
        add("/" + name, "type", f"{name}/ or /{name}", lambda c, n=name: c["path"][n])
    for k in consts:
        add(k, "constant", "\\bNAME\\b", lambda c, n=k: c["word"][n])
    for k in ("__PROC__", "__TYPE__", "__IMPLIED_TYPE__", "__MAIN__", "__FILE__", "__LINE__",
              "DM_VERSION", "DM_BUILD"):
        add(k, "preprocessor", "\\bNAME\\b", lambda c, n=k: c["word"][n])
    for m in TEXT_MACROS:
        add("\\" + m, "text-macro", "in string text", lambda c, n=m: c["macro"][n])
    for t in FILTER_TYPES:
        add(f'filter type "{t}"', "filter-type", f'type = "{t}"', lambda c, n=t: c["filtertype"][n])
    for tok, desc in SYNTAX:
        add(f"syntax {tok}", "syntax", desc, lambda c, n=tok: c["syntax"][n])
    extras = [
        ("call_ext(", "engine", "call_ext(", lambda c: c["call"]["call_ext"]),
        ("call() (legacy DLL or proc call)", "engine", "call(", lambda c: c["call"]["call"]),
        ('"byond:" function (byondapi)', "engine", 'string starting with byond:',
         lambda c: c["misc"]["byondapi"]),
        ("load_ext() / call_ext loaded", "engine", "load_ext(", lambda c: c["call"]["load_ext"]),
        ("proc/operator overloads (any)", "engine", "proc/operator...(", lambda c: sum(c["opdef"].values())),
        ("istype(x, non-path)", "engine", "istype(a, b) with b not a /path",
         lambda c: c["misc"]["istype_var"]),
        ("for (... as anything in ...)", "engine", "as anything", lambda c: c["misc"]["as_anything"]),
        ("for (x in a to b [step c])", "engine", "in ... to", lambda c: c["misc"]["for_to"]),
        ("try/catch", "engine", "\\btry\\b", lambda c: c["word"]["try"]),
        ("#pragma", "engine", "#pragma lines", lambda c: c["misc"]["pragma"]),
        ("new /typepath", "engine", "new /", lambda c: c["misc"]["new_path"]),
        ("savefile << / >>", "engine", "S[...] << / >> x or S << x",
         lambda c: c["misc"]["savefile_io"]),
        ("vis_contents +=", "engine", "vis_contents +=/-=", lambda c: c["misc"]["vis_add"]),
        ("world.Export(", "engine", "world.Export(", lambda c: c["worldcall"]["Export"]),
        ("world.Topic", "engine", "world/Topic(", lambda c: c["worlddef"]["Topic"]),
    ]
    for f in extras:
        add(*f)
    for op, name in DM_DB.items():
        add(f"_dm_db_{name}()", "legacy-db", "Dantom.DB built-in (MySQL via libmysql)",
            lambda c, n="_dm_db_" + name: c["call"][n])
    return feats


# ---------------------------------------------------------------- source stripping

def strip_dm(src):
    """(code, strings): comments removed; string text blanked to spaces in `code` (the
    quotes kept, embedded [expressions] kept as code); `strings` is the string texts."""
    out = []
    strings = []
    i, n = 0, len(src)
    depth_stack = []  # for [ ] embedded expressions: each entry is the string kind to resume

    def read_string(i, multiline):
        """Read from just after the opening quote; returns (index after close, text)."""
        buf = []
        while i < n:
            ch = src[i]
            if ch == "\\" and i + 1 < n:
                buf.append(src[i:i + 2])
                i += 2
                continue
            if multiline:
                if ch == '"' and i + 1 < n and src[i + 1] == "}":
                    return i + 2, "".join(buf), None
            else:
                if ch == '"':
                    return i + 1, "".join(buf), None
                if ch == "\n":
                    return i, "".join(buf), None
            if ch == "[":
                return i + 1, "".join(buf), "["
            buf.append(ch)
            i += 1
        return i, "".join(buf), None

    def emit_string(i, multiline):
        """Process a string body starting after its opening quote; returns index after."""
        nonlocal out
        while True:
            j, text, stop = read_string(i, multiline)
            strings.append(text)
            out.append(" " * min(len(text), 1))
            if stop == "[":
                out.append("[")
                i = code_until(j, "]")
                out.append("]")
                continue
            out.append('"}' if multiline else '"')
            return j

    def code_until(i, closer):
        """Copy code until the matching closer (for embedded expressions); returns index
        after the closer, or n."""
        depth = 0
        while i < n:
            ch = src[i]
            if ch == "/" and i + 1 < n and src[i + 1] == "/":
                while i < n and src[i] != "\n":
                    i += 1
                continue
            if ch == "/" and i + 1 < n and src[i + 1] == "*":
                i = skip_block(i)
                continue
            if ch == '"':
                out.append('"')
                i = emit_string(i + 1, False)
                continue
            if ch == "{" and i + 1 < n and src[i + 1] == '"':
                out.append('{"')
                i = emit_string(i + 2, True)
                continue
            if ch == "'":
                j = src.find("'", i + 1)
                if j < 0 or "\n" in src[i:j]:
                    out.append(ch)
                    i += 1
                    continue
                out.append("''")
                i = j + 1
                continue
            if ch == "@" and i + 1 < n and src[i + 1] in "\"{([<'":
                i = raw_string(i + 1)
                continue
            if closer:
                if ch == "[":
                    depth += 1
                elif ch == closer:
                    if depth == 0:
                        return i + 1
                    depth -= 1
                elif ch == "\n" and closer == "]":
                    return i
            out.append(ch)
            i += 1
        return i

    def skip_block(i):
        depth = 0
        while i < n:
            if src.startswith("/*", i):
                depth += 1
                i += 2
            elif src.startswith("*/", i):
                depth -= 1
                i += 2
                if depth == 0:
                    return i
            else:
                if src[i] == "\n":
                    out.append("\n")
                i += 1
        return i

    def raw_string(i):
        opener = src[i]
        if opener == "{" and i + 1 < n and src[i + 1] == '"':
            end = src.find('"}', i + 2)
            text = src[i + 2:end if end >= 0 else n]
            i = end + 2 if end >= 0 else n
        else:
            closer = {"(": ")", "[": "]", "<": ">"}.get(opener, opener)
            end = src.find(closer, i + 1)
            text = src[i + 1:end if end >= 0 else n]
            i = end + 1 if end >= 0 else n
        strings.append(text)
        out.append('""' + "\n" * text.count("\n"))
        return i

    code_until(0, None)
    return "".join(out), strings


IDENT = re.compile(r"[A-Za-z_]\w*")
OPDEF = re.compile(r"\boperator\s*(\[\]=|\[\]|\(\)|[-+*/%<>=!~&|^]+|\"\"|\w+)\s*\(")
DEFINE = re.compile(r"^\s*#\s*define\s+(\w+)", re.M)
PROCDEF = re.compile(r"(?:^|[\s/])proc/(\w+)\s*\(", re.M)
FILTER_T = re.compile(r'\btype\s*=\s*"(\w+)"')
ISTYPE_VAR = re.compile(r"\bistype\s*\(\s*[^,()]+(?:\([^()]*\))?[^,()]*,\s*(?!/)[A-Za-z_][\w.]*\s*\)")
MACRO = re.compile(r"\\(" + "|".join(sorted(TEXT_MACROS, key=len, reverse=True)) + r")(?![A-Za-z])")


def scan_text(src):
    code, strings = strip_dm(src)
    c = {k: collections.Counter() for k in (
        "word", "call", "dotcall", "anycall", "worldcall", "worlddef", "worldvar", "path",
        "set", "opdef", "syntax", "macro", "filtertype", "misc")}
    word, call, dotcall, anycall, path = c["word"], c["call"], c["dotcall"], c["anycall"], c["path"]
    n = len(code)
    for m in IDENT.finditer(code):
        name = m.group()
        s, e = m.start(), m.end()
        prev = code[s - 1] if s else "\n"
        if prev.isdigit():
            continue
        word[name] += 1
        k = e
        while k < n and code[k] in " \t":
            k += 1
        nxt = code[k] if k < n else ""
        if nxt == "(":
            anycall[name] += 1
            if prev == ".":
                dotcall[name] += 1
                if code[max(0, s - 6):s] == "world.":
                    c["worldcall"][name] += 1
            elif prev == "/":
                if code[max(0, s - 6):s] == "world/" or code[max(0, s - 11):s] == "world/proc/":
                    c["worlddef"][name] += 1
            elif prev != ":":
                call[name] += 1
        elif prev == "." and code[max(0, s - 6):s] == "world.":
            c["worldvar"][name] += 1
        if prev == "/" or (e < n and code[e] == "/" and not code.startswith("//", e)):
            path[name] += 1
    for m in re.finditer(r"\bset\s+(\w+)", code):
        c["set"][m.group(1)] += 1
    for m in OPDEF.finditer(code):
        c["opdef"][m.group(1)] += 1
    for tok, _ in SYNTAX:
        c["syntax"][tok] += code.count(tok)
    c["syntax"]["%%"] -= c["syntax"]["%%="]
    misc = c["misc"]
    misc["istype_var"] = len(ISTYPE_VAR.findall(code))
    misc["as_anything"] = len(re.findall(r"\bas\s+anything\b", code))
    misc["for_to"] = len(re.findall(r"\bfor\s*\([^;\n]*\bin\b[^;\n]*\bto\b", code))
    misc["pragma"] = len(re.findall(r"^\s*#\s*pragma\b", code, re.M))
    misc["new_path"] = len(re.findall(r"\bnew\s*/", code))
    misc["savefile_io"] = len(re.findall(r"\]\s*(<<|>>)\s*\w|\b[Ss]\w*\s*>>\s*\w", code))
    misc["vis_add"] = len(re.findall(r"\bvis_contents\s*[-+|]=", code))
    for s in strings:
        if re.match(r"@?byond:(?!//)", s):
            misc["byondapi"] += 1
        for m in MACRO.finditer(s):
            c["macro"][m.group(1)] += 1
    for m in FILTER_T.finditer(src):
        c["filtertype"][m.group(1)] += 1
    defs = set(DEFINE.findall(code)) | set(PROCDEF.findall(code))
    natives = collections.Counter()
    hay = code + "\n" + "\n".join(strings)
    for label, rx, _ in NATIVES:
        hits = len(re.findall(rx, hay))
        if hits:
            natives[label] += hits
    dlls = collections.Counter(m.lower() for s in strings for m in re.findall(r"[\w.\-]+\.(?:dll|so)\b", s))
    return c, defs, natives, dlls


def scan_file(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as fh:
            src = fh.read()
    except OSError:
        return None
    return scan_text(src)


# ---------------------------------------------------------------- file sets

INCLUDE = re.compile(r'^\s*#\s*include\s+"([^"]+)"', re.M)


def dme_files(root, dme):
    files, seen = [], set()
    stack = [os.path.normpath(dme)]
    while stack:
        p = stack.pop()
        key = os.path.normcase(p)
        if key in seen or not os.path.isfile(p):
            continue
        seen.add(key)
        if p.lower().endswith((".dm", ".dme")):
            files.append(p)
            with open(p, encoding="utf-8", errors="replace") as fh:
                text = fh.read()
            code, _ = strip_dm(text)
            # strip_dm blanks the include path string; read paths from the raw text
            # but only on lines the stripped code still has a #include on.
            live = {ln for ln, line in enumerate(code.split("\n")) if re.match(r"\s*#\s*include", line)}
            for ln, line in enumerate(text.split("\n")):
                if ln in live:
                    m = INCLUDE.match(line)
                    if m:
                        inc = m.group(1).replace("\\", "/")
                        for base in (os.path.dirname(p), root):
                            cand = os.path.normpath(os.path.join(base, inc))
                            if os.path.isfile(cand):
                                stack.append(cand)
                                break
        elif p.lower().endswith(".dmf"):
            files.append(p)
    return files


def pick_dme(root):
    dmes = [os.path.join(root, f) for f in os.listdir(root) if f.lower().endswith(".dme")]
    if not dmes:
        return None
    return max(dmes, key=lambda d: len(INCLUDE.findall(open(d, encoding="utf-8", errors="replace").read())))


def all_files(root):
    out = []
    for dp, dns, fns in os.walk(root):
        dns[:] = [d for d in dns if d not in (".git", "node_modules", ".corpora")]
        out += [os.path.join(dp, f) for f in fns if f.lower().endswith((".dm", ".dme", ".dmf"))]
    return out


CACHE_DIR = os.path.join(REPO, ".corpora", ".scan-cache")
CACHE_VERSION = 2


def scan_codebase(root, use_all, pool, use_cache=True):
    dme = None if use_all else pick_dme(root)
    files = dme_files(root, dme) if dme else all_files(root)
    dm = [f for f in files if not f.lower().endswith(".dmf")]
    h = hashlib.sha1(f"{CACHE_VERSION}|{root}|{use_all}".encode())
    with open(__file__, "rb") as fh:
        h.update(fh.read())
    for f in files:
        st = os.stat(f)
        h.update(f"{f}|{st.st_size}|{st.st_mtime_ns}".encode())
    cache = os.path.join(CACHE_DIR, h.hexdigest() + ".pickle")
    if use_cache and os.path.exists(cache):
        with open(cache, "rb") as fh:
            return pickle.load(fh)
    res = scan_files(root, files, dm, dme, pool)
    if use_cache:
        os.makedirs(CACHE_DIR, exist_ok=True)
        with open(cache, "wb") as fh:
            pickle.dump(res, fh)
    return res


def scan_files(root, files, dm, dme, pool):
    total = {k: collections.Counter() for k in (
        "word", "call", "dotcall", "anycall", "worldcall", "worlddef", "worldvar", "path",
        "set", "opdef", "syntax", "macro", "filtertype", "misc")}
    defs, natives, dlls = set(), collections.Counter(), collections.Counter()
    for res in pool.map(scan_file, dm, chunksize=32):
        if res is None:
            continue
        c, d, nat, dl = res
        for k in total:
            total[k].update(c[k])
        defs |= d
        natives.update(nat)
        dlls.update(dl)
    skin = collections.Counter()
    for f in files:
        if f.lower().endswith(".dmf"):
            with open(f, encoding="utf-8", errors="replace") as fh:
                skin.update(re.findall(r"^\s*type\s*=\s*(\w+)", fh.read(), re.M))
    root_bins = sorted(f for f in os.listdir(root) if f.lower().endswith((".dll", ".so")))
    return dict(counts=total, defs=defs, natives=natives, dlls=dlls, skin=skin,
                files=len(dm), dme=dme, root_bins=root_bins)


# ---------------------------------------------------------------- rustyond status

def rustyond_status(src_dir):
    """Facts about rustyond's src/ used by status_for()."""
    texts = {}
    for dp, _, fns in os.walk(src_dir):
        for f in fns:
            if f.endswith(".rs"):
                with open(os.path.join(dp, f), encoding="utf-8", errors="replace") as fh:
                    texts[os.path.relpath(os.path.join(dp, f), src_dir)] = fh.read()
    ops = {}
    for m in re.finditer(r"0x([0-9a-f]+) => Some\(\(\"(\w+)\"", texts.get("opcodes.rs", "")):
        ops[int(m.group(1), 16)] = m.group(2)
    handled, stubbed = set(), set()
    lines = texts.get(os.path.join("runtime", "execute.rs"), "").split("\n")
    end = next((i for i, l in enumerate(lines) if "unimplemented opcode" in l), len(lines))
    start = next((i for i, l in enumerate(lines) if re.match(r"^ {16}0x0+ =>", l)), 0)
    for i in range(start, end):
        m = re.match(r"^ {16}((?:0x[0-9a-fA-F]+(?:\s*\.\.=\s*0x[0-9a-fA-F]+)?\s*\|?\s*)+)(?:=>|if)", lines[i])
        if not m:
            continue
        arm = set()
        for a, b in re.findall(r"0x([0-9a-fA-F]+)(?:\s*\.\.=\s*0x([0-9a-fA-F]+))?", m.group(1)):
            arm.update(range(int(a, 16), (int(b, 16) if b else int(a, 16)) + 1))
        handled |= arm
        if re.search(r"not implemented|does nothing|do nothing", "\n".join(lines[i:i + 3])):
            stubbed |= arm
    disp = texts.get(os.path.join("runtime", "dispatch.rs"), "")

    def table(name):
        body = disp.split(f"const {name}")[1].split("];")[0] if f"const {name}" in disp else ""
        out = collections.defaultdict(set)
        for owner, names in re.findall(r'\("(/[\w/]+)",\s*&\[(.*?)\]\)', body, re.S):
            out[owner] |= set(re.findall(r'"(\w+)"', names))
        return out

    builtin, noop = table("BUILTIN_PROCS"), table("NOOP_BUILTINS")
    rest = disp.split("fn table_has")[-1] + "\n".join(t for f, t in texts.items() if not f.endswith("dispatch.rs"))
    quoted = set(re.findall(r'"(\w+)"', rest))
    return dict(ops=ops, unhandled={ops[o] for o in ops if o not in handled},
                stubbed={ops[o] for o in ops if o in stubbed}, builtin=builtin, noop=noop,
                quoted=quoted, text="\n".join(texts.values()))


def norm(s):
    return re.sub(r"[^a-z0-9]", "", s.lower())


# Built-in methods that compile to an opcode of another name.
METHOD_OPS = {"/icon/proc/Flip": ["TurnOrFlipIcon"], "/icon/proc/Turn": ["TurnOrFlipIcon"],
              "/icon/proc/SetIntensity": ["IconIntensity"], "/icon/proc/SwapColor": ["IconSwapColor"],
              "/icon/proc/DrawBox": ["IconDrawBox"], "/icon/proc/GetPixel": ["IconGetPixel"],
              "/icon/proc/Blend": ["IconBlend", "IconBlendSimple"], "/icon/proc/Shift": ["ShiftIcon"],
              "/icon/proc/Scale": ["IconScale"], "/icon/proc/Crop": ["IconCrop"],
              "/icon/proc/Insert": ["IconInsert"], "/icon/proc/MapColors": ["IconMapColors"],
              "/icon/proc/IconStates": ["IconStates"], "/savefile/proc/ExportText": ["DmsExportText"],
              "/savefile/proc/ImportText": ["DmsParse"], "/database": ["Database"],
              "syntax <=>": ["Spaceship"], "syntax :=": ["AssignInto"], "/proc/stat": ["Stat"],
              "/proc/text2ascii": ["Text2Ascii", "Text2AsciiChar"]}


def op_status(names, rs):
    names = [n for n in names if n in rs["ops"].values()]
    if not names:
        return None
    if all(n in rs["unhandled"] for n in names):
        return "op-unhandled:" + ",".join(sorted(names))
    if any(n in rs["stubbed"] for n in names):
        return "stub:" + ",".join(sorted(n for n in names if n in rs["stubbed"]))
    if any(n in rs["unhandled"] for n in names):
        return "op-partial:" + ",".join(sorted(n for n in names if n in rs["unhandled"]))
    return ""


DIAG_OWNERS = ("/datum", "/atom", "/atom/movable", "/mob", "/client", "/world", "/list", "/generator")
for _op, _n in DM_DB.items():
    METHOD_OPS[f"_dm_db_{_n}()"] = [_op]
for _m, _op in (("NextRow", "DbNextRow"), ("Execute", "DbExecute"), ("ErrorMsg", "DbErrorMsg"),
                ("Close", "DbClose"), ("Columns", "DbColumns"), ("RowsAffected", "DbRowsAffected"),
                ("New", "DbNewQuery")):
    METHOD_OPS[f"/database/query/proc/{_m}"] = [_op]
for _m, _op in (("Open", "DbConnect"), ("Close", "DbClose"), ("ErrorMsg", "DbErrorMsg"), ("New", "Database")):
    METHOD_OPS[f"/database/proc/{_m}"] = [_op]


def status_for(feature, kind, rs):
    if feature in METHOD_OPS:
        st = op_status(METHOD_OPS[feature], rs)
        if st is not None and st:
            return st
    name = feature.rsplit("/", 1)[-1] if feature.startswith("/") else feature
    if kind in ("global-proc", "type", "keyword"):
        key = norm(name)
        cands = [o for o in rs["ops"].values()
                 if norm(o) in (key, "new" + key, "make" + key, key + "args", key + "speed", key + "target")]
        st = op_status(cands, rs)
        if st is not None:
            return st
        if kind == "global-proc":
            return ""  # compiled to an opcode of another name, or plain DM: unknown here
    if kind in ("method", "hook-proc", "world-proc") and "/proc/" in feature:
        owner = feature.split("/proc/")[0]
        # Other built-in types' methods have DM bodies in BYOND's stddef that compile
        # to opcodes (METHOD_OPS above); only these owners are native-only.
        if owner in DIAG_OWNERS and name in rs["builtin"].get(owner, ()) and name not in rs["noop"].get(owner, ()) \
                and name not in rs["quoted"]:
            return "diag"
        return ""
    if kind in ("var", "world-var") and not re.search(r"\b" + re.escape(name) + r"\b", rs["text"]):
        return "absent"
    return ""


# ---------------------------------------------------------------- main

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("roots", nargs="+", help="codebase folders, optionally name=path")
    ap.add_argument("--ref", default=DEFAULT_REF, help="DM reference ref-text folder (INDEX.tsv)")
    ap.add_argument("--rustyond", metavar="SRC", help="rustyond src/ folder: add a status column")
    ap.add_argument("--all-files", action="store_true", help="scan every .dm, not just the .dme's includes")
    ap.add_argument("--natives", action="store_true", help="print native-library report instead of the TSV")
    ap.add_argument("--used-only", action="store_true", help="drop features no codebase uses")
    ap.add_argument("--rank", type=int, metavar="N", help="also print (stderr) the top N features "
                    "used outside the baseline, and the top N flagged by --rustyond")
    ap.add_argument("--baseline", help="comma list of codebase names for --rank (default: the first root)")
    ap.add_argument("-o", "--out", help="write the TSV here instead of stdout")
    ap.add_argument("--no-cache", action="store_true", help="rescan even if a cached scan matches")
    ap.add_argument("-j", "--jobs", type=int, default=os.cpu_count())
    args = ap.parse_args()

    roots = []
    for r in args.roots:
        name, _, path = r.partition("=") if "=" in r and not os.path.isdir(r) else (None, None, r)
        path = os.path.abspath(path)
        if not os.path.isdir(path):
            print(f"skip {r}: not a folder", file=sys.stderr)
            continue
        roots.append((name or os.path.basename(path.rstrip("\\/")), path))

    results = {}
    with concurrent.futures.ProcessPoolExecutor(max_workers=args.jobs) as pool:
        for name, path in roots:
            res = scan_codebase(path, args.all_files, pool, not args.no_cache)
            results[name] = res
            print(f"scanned {name}: {res['files']} files ({os.path.basename(res['dme'] or 'all .dm')})",
                  file=sys.stderr)

    if args.natives:
        for name, res in results.items():
            print(f"== {name}")
            for label, _, iface in NATIVES:
                if res["natives"][label]:
                    print(f"  {label}\t{res['natives'][label]} refs\t{iface}")
            if res["dlls"]:
                print("  library strings: " + ", ".join(f"{d}({n})" for d, n in res["dlls"].most_common(12)))
            if res["root_bins"]:
                print("  binaries at root: " + ", ".join(res["root_bins"]))
            print(f"  call_ext: {res['counts']['call']['call_ext']}, call(): {res['counts']['call']['call']}, "
                  f"byond: functions: {res['counts']['misc']['byondapi']}, load_ext: {res['counts']['call']['load_ext']}")
            if res["skin"]:
                print("  skin controls: " + ", ".join(f"{k}({v})" for k, v in res["skin"].most_common()))
        return

    entries, consts = load_reference(args.ref)
    feats = build_features(entries, consts)
    rs = rustyond_status(args.rustyond) if args.rustyond else None
    names = list(results)
    out = open(args.out, "w", encoding="utf-8", newline="\n") if args.out else sys.stdout
    ranked = []
    header = ["feature", "kind", "match"] + names + ["defined_by"] + (["rustyond"] if rs else [])
    out.write("\t".join(header) + "\n")
    for feature, kind, how, fn in feats:
        counts = [fn(results[n]["counts"]) for n in names]
        if args.used_only and not any(counts):
            continue
        bare = feature.rsplit("/", 1)[-1]
        definers = [n for n in names if kind in ("global-proc", "constant", "preprocessor", "method")
                    and bare in results[n]["defs"]]
        row = [feature, kind, how] + [str(x) for x in counts] + [",".join(definers)]
        if rs:
            row.append(status_for(feature, kind, rs))
        out.write("\t".join(row) + "\n")
        eff = {n: (0 if n in definers else x) for n, x in zip(names, counts)}
        ranked.append((feature, kind, row[-1] if rs else "", eff))
    if args.out:
        out.close()
    if args.rank:
        print_rank(ranked, names, args.rank, (args.baseline or names[0]).split(","))


def print_rank(ranked, names, top, baseline):
    """Two ranked lists on stderr. Counts from a codebase that defines the name are 0."""
    def fmt(eff):
        return " ".join(f"{n}:{v}" for n, v in eff.items() if v)
    others = [n for n in names if n not in baseline]
    risk = [(sum(1 for n in others if e[n]), sum(e[n] for n in others), f, k, st, e)
            for f, k, st, e in ranked if not any(e[n] for n in baseline) and any(e[n] for n in others)]
    print(f"== used outside {','.join(baseline)} only (codebases, uses)", file=sys.stderr)
    for ncb, tot, f, k, st, e in sorted(risk, key=lambda r: (-r[0], -r[1]))[:top]:
        print(f"{ncb}\t{tot}\t{f}\t{k}\t{st}\t{fmt(e)}", file=sys.stderr)
    flagged = [(sum(e.values()), f, k, st, e) for f, k, st, e in ranked if st and sum(e.values())]
    if flagged:
        print("== flagged by --rustyond (total uses)", file=sys.stderr)
        for tot, f, k, st, e in sorted(flagged, key=lambda r: -r[0])[:top]:
            print(f"{tot}\t{f}\t{k}\t{st}\t{fmt(e)}", file=sys.stderr)


if __name__ == "__main__":
    main()
