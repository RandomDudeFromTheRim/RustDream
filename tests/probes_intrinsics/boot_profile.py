#!/usr/bin/env python3
"""Per-proc AM/opcode profile for selected tgstation procs (boot path).

Usage: python boot_profile.py <dmb> <opcodes.rs> <out.txt>
"""
import importlib.util
import sys
import re
from collections import Counter, defaultdict

HERE = __file__.rsplit("\\", 1)[0].rsplit("/", 1)[0]
spec = importlib.util.spec_from_file_location("st", HERE + "/scan_tg.py")
st = importlib.util.module_from_spec(spec)
spec.loader.exec_module(st)

TARGETS = [
    "/world/proc/Genesis", "/world/Genesis", "/datum/controller/master/proc/Initialize",
    "/world/New",
    "/datum/controller/master/New",
    "/datum/controller/master/Initialize",
    "/datum/controller/global_vars/New",
    "/datum/controller/global_vars/proc/Initialize",
    "/world/proc/SetupLogs",
    "/world/Reboot",
    "/datum/controller/subsystem/Initialize",
    "/datum/controller/subsystem/New",
    "/world/proc/ConfigLoaded",
    "/world/proc/InitTgs",
]


def main():
    dmb_path, opcodes_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
    opcodes = st.load_opcodes(opcodes_path)
    d = st.Dmb(dmb_path)
    for f in ("parse_grid", "parse_classes", "parse_mobtypes", "parse_strings", "parse_lists", "parse_procs"):
        getattr(d, f)()
    names = {}
    for pi in range(d.proc_count):
        names.setdefault(d.proc_name(pi), pi)

    def profile(pi):
        words = d.lists[d.procs[pi][1]]
        ops = Counter()
        ams = Counter()
        samples = defaultdict(list)
        i = 0
        while i < len(words):
            op = words[i]
            i += 1
            ent = opcodes.get(op)
            if ent is None:
                ops["UNKNOWN:0x%x" % op] += 1
                return words, ops, ams, samples, i
            name, kinds = ent
            ops["0x%03X %s" % (op, name)] += 1
            if op == st.KEYVALUE_ITER:
                try:
                    i = st.decode_variable(words, i, ams, samples, name)
                except Exception:
                    return words, ops, ams, samples, i
                continue
            try:
                for k in kinds:
                    if k in ("U32", "I32", "F32", "Label", "Proc", "DmString"):
                        i += 1
                    elif k == "Value":
                        tag = words[i] & 0xFF
                        i += 2
                        if tag == 0x2A:
                            i += 1
                    elif k == "Variable":
                        i = st.decode_variable(words, i, ams, samples, name)
                    elif k == "Opaque":
                        ow = st.OPAQUE_WORDS.get(op)
                        i = (i + ow) if ow is not None else st.decode_opaque(op, words, i)
                        break
            except Exception:
                return words, ops, ams, samples, i
        return words, ops, ams, samples, i

    L = ["file=" + dmb_path]
    for tgt in TARGETS:
        if tgt not in names:
            L.append("\n### %s -- NOT FOUND" % tgt)
            continue
        pi = names[tgt]
        words, ops, ams, samples, endpos = profile(pi)
        L.append("\n### %s (proc %d) code_words=%d decoded_to=%d" % (tgt, pi, len(words), endpos))
        L.append("  AM: " + ", ".join("%s=%d" % (st.AM_NAMES.get(w, hex(w)), c) for w, c in ams.most_common()))
        L.append("  ops: " + ", ".join("%s=%d" % (k, v) for k, v in ops.most_common(28)))
    open(out_path, "w", encoding="utf-8").write("\n".join(L) + "\n")
    print("\n".join(L))


if __name__ == "__main__":
    main()



