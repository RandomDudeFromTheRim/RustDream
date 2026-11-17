import re, os, json
import sys
path = sys.argv[1]  # usage: parse_dmm.py <map.dmm>
text = open(path, encoding="utf-8", errors="replace").read()

# dictionary: "key" = ( ... )
entries = {}
for m in re.finditer(r'"([^"]+)"\s*=\s*\(', text):
    key = m.group(1)
    start = m.end() - 1  # at '('
    depth = 0
    i = start
    while i < len(text):
        c = text[i]
        if c == '(':
            depth += 1
        elif c == ')':
            depth -= 1
            if depth == 0:
                break
        i += 1
    body = text[start+1:i]
    # split top-level commas, ignoring braces
    parts = []
    cur = []
    d = 0
    for c in body:
        if c == '{':
            d += 1
        elif c == '}':
            d -= 1
        if c == ',' and d == 0:
            parts.append(''.join(cur).strip())
            cur = []
        else:
            cur.append(c)
    if ''.join(cur).strip():
        parts.append(''.join(cur).strip())
    entries[key] = parts

print("dictionary entries:")
for k, v in entries.items():
    print(" ", k, "->", [p.split('{')[0].strip() for p in v])

# grid blocks
blocks = {}
for m in re.finditer(r'\((\d+),(\d+),(\d+)\)\s*=\s*\{\s*"', text):
    x, y, z = int(m.group(1)), int(m.group(2)), int(m.group(3))
    rest = text[m.end():]
    end = rest.index('"}')
    rows = rest[:end].split('\n')
    rows = [r for r in rows if r.strip() != '']
    blocks[(x, y, z)] = [list(r.strip()) for r in rows]

print("\nblocks:", sorted(blocks.keys()))
letters = {}
cells = 0
for pos, rows in blocks.items():
    for row in rows:
        for ch in row:
            if ch.strip() == '':
                continue
            cells += 1
            letters[ch] = letters.get(ch, 0) + 1
print("cells:", cells, "letters:", letters)

turf_counts = {}
obj_counts = {}
area_counts = {}
for ch, n in letters.items():
    parts = entries[ch]
    for p in parts:
        tp = p.split('{')[0].strip()
        if tp.startswith('/turf/'):
            turf_counts[tp] = turf_counts.get(tp, 0) + n
        elif tp.startswith('/area/'):
            area_counts[tp] = area_counts.get(tp, 0) + n
        elif tp.startswith('/obj/') or tp.startswith('/mob/'):
            obj_counts[tp] = obj_counts.get(tp, 0) + n
print("\nexpected turfs:", turf_counts)
print("expected objs:", obj_counts)
print("expected areas:", area_counts)
print("totals: turfs", sum(turf_counts.values()), "areas", sum(area_counts.values()), "extras", sum(obj_counts.values()))

# vars used per type
vars_by_type = {}
for k, v in entries.items():
    for p in v:
        if '{' in p:
            tp = p.split('{')[0].strip()
            names = re.findall(r'(\w+)\s*=', p.split('{', 1)[1])
            vars_by_type.setdefault(tp, set()).update(names)
print("\nvars by type:", {k: sorted(v) for k, v in vars_by_type.items()})
json.dump({'entries': {k: v for k, v in entries.items()}, 'turf': turf_counts, 'obj': obj_counts}, open(os.path.join(os.path.dirname(path), '_expected.json'), 'w'))
