"""Compare a local scripted session with two DreamDaemon captures.

Run under machine_slot.py live. Use --captures DD1 DD2 OURS to compare
existing captures from the same fixture without launching a process.
"""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import struct
import tempfile

import check_vision as live
from check_animation_sequences import appearance_info, sequences
from check_view_bounds import capture_session, grid_end
from appearance_summary import Reader


def appearance_head(body):
    reader = Reader(body)
    appid, name = reader.num("I"), reader.text()
    reader.text()
    reader.num("I")
    state = reader.text()
    reader.text()
    reader.text()
    reader.at += 13  # maptext rectangle, direction and appearance word
    pointers = []
    for _ in range(3):
        kind = reader.num("B")
        pointers.append(("look", reader.num("I")) if kind == 2 else kind)
    reader.at += 4  # icon reference
    verbs = reader.num("H")
    reader.at += 2 * verbs
    over = tuple(reader.num("I") for _ in range(reader.num("H")))
    under = tuple(reader.num("I") for _ in range(reader.num("H")))
    return appid, (name.decode("utf-8", "backslashreplace"),
                   state.decode("utf-8", "backslashreplace"), appearance_info(body),
                   pointers, over, under)


def picture(appid, looks, visited=()):
    if appid in visited:
        return "<appearance cycle>"
    if appid not in looks:
        return "<missing appearance>"
    name, state, info, pointers, over, under = looks[appid]
    visited = (*visited, appid)
    return (name, state, info, tuple(
        picture(pointer[1], looks, visited) if isinstance(pointer, tuple) else pointer
        for pointer in pointers
    ), tuple(picture(child, looks, visited) for child in over),
        tuple(picture(child, looks, visited) for child in under))


def hud_operations(body):
    at = 0
    while at < len(body):
        op, end = struct.unpack_from("<BH", body, at)
        at += 3
        if op == 1:
            position, count = struct.unpack_from("<IH", body, at)
            at += 6
            yield ("remove", position, count, None)
        elif op in (2, 3):
            kind, reference, key, look = struct.unpack_from("<BIHI", body, at)
            at += 11
            yield ("add" if op == 2 else "change", kind, look, (reference, key))
        else:
            raise ValueError(f"unknown HUD op {op}")
        if end != at:
            raise ValueError(f"HUD op {op} ends at {end}, decoded through {at}")


def inview_pixels(body):
    reader = Reader(body)
    flags = reader.num("B")
    for mask in (2, 4):
        if flags & mask:
            reader.num("H")
    # new, position, bind, direction and appearance. Every record has
    # a four-byte reference and two-byte incarnation key.
    for size in (6, 12, 10, 7, 10):
        count = reader.num("B")
        reader.at += count * size
    for _ in range(reader.num("B")):
        identity = reader.num("I"), reader.num("H")
        yield identity, tuple(reader.num("h") for _ in range(4))


def vis_records(body):
    reader = Reader(body)
    for _ in range(reader.num("H")):
        kind = reader.num("B")
        if kind == 1:
            target = tuple(reader.num("H") for _ in range(3))
            look = reader.num("I")
        elif kind in (2, 3):
            target = reader.num("I")
            look = None
        else:
            raise ValueError(f"unknown vis holder kind {kind}")
        items = tuple((reader.num("B"), reader.num("I")) for _ in range(reader.num("H")))
        yield kind, target, look, items
    if reader.at != len(body):
        raise ValueError("trailing bytes in vis records")


def inview_objects(body):
    reader = Reader(body)
    flags = reader.num("B")
    for mask in (2, 4):
        if flags & mask:
            reader.num("H")

    def identity():
        return reader.num("I"), reader.num("H")

    retired = [identity() for _ in range(reader.num("B"))]
    positions = {}
    for _ in range(reader.num("B")):
        ref = identity()
        positions[ref] = tuple(reader.num("H") for _ in range(3))
    for width in (10, 7):
        count = reader.num("B")
        reader.at += count * width
    names = {}
    for _ in range(reader.num("B")):
        ref = identity()
        names[ref] = reader.num("I")
    for width in (14, 14, 14):
        if reader.at == len(body):
            break
        count = reader.num("B")
        reader.at += count * width
    vis = {}
    if reader.at < len(body):
        for _ in range(reader.num("B")):
            ref = identity()
            vis[ref] = tuple((reader.num("B"), reader.num("I")) for _ in range(reader.num("H")))
    return retired, positions, names, vis


def phases(capture, include_vis=False):
    active = None
    phases = {}
    looks = {}
    manifest = []
    wire_counts = Counter()
    hud_slots = []
    hud_pixels = {}
    object_names = {}
    for kind, body in live.s2c_frames(capture, strict=True):
        wire_counts[f"{kind:04x}"] += 1
        if kind == 0x26:
            appid, record = appearance_head(body)
            looks[appid] = record
        elif kind == 0x0e:
            manifest.extend(struct.iter_unpack("<IB", body))
        elif include_vis and kind == 0x08:
            retired, positions, appearances, vis = inview_objects(body)
            for identity, appid in appearances.items():
                object_names[identity] = looks.get(appid, ("", ""))[0]
            if active is not None:
                for identity, position in positions.items():
                    if object_names.get(identity) == "projected child":
                        phases[active]["events"].append(("vis-object", position))
                for identity in retired:
                    if object_names.get(identity) == "projected child":
                        phases[active]["events"].append(("vis-object-retired",))
                for identity, items in vis.items():
                    if object_names.get(identity) == "projector":
                        phases[active]["events"].append(("vis-projector", items))
        elif kind == 0x27 and body.startswith(b"WIRE: "):
            active = body[6:].rstrip(b"\0\n").decode("ascii")
            if active in phases:
                raise ValueError(f"duplicate phase {active}")
            phases[active] = {"events": [], "frames": Counter()}
        if active is None:
            continue
        phase = phases[active]
        phase["frames"][f"{kind:04x}"] += 1
        events = phase["events"]
        if kind == 0x3e:
            events.append(("bounds", struct.unpack("<12H", body)))
        elif kind in (0x12, 0x14, 0x61):
            cells, end = grid_end(body, 6, float("inf"))
            if end != len(body):
                raise ValueError("partial map grid")
            events.append((f"grid-{kind:04x}", struct.unpack_from("<3H", body), cells))
        elif active.startswith("grow_") and kind == 0xF1:
            count, = struct.unpack_from("<H", body)
            cells = struct.unpack_from(f"<{count}I", body, 2)
            events.append(("growth-00f1", tuple(sorted(cells))))
        elif active.startswith("grow_") and kind == 0xCD:
            events.append(("growth-00cd",))
        elif include_vis and kind == 0xf1:
            count, = struct.unpack_from("<H", body)
            cells = struct.unpack_from(f"<{count}I", body, 2)
            events.append(("vis-cells", cells))
        elif include_vis and kind == 0xd8:
            for record_kind, target, appid, items in vis_records(body):
                if record_kind == 1:
                    look = "<clear>" if appid == 0xffff else looks.get(appid, ("", "<missing>"))[0]
                    events.append(("vis-turf", target, look, items))
                elif record_kind == 2 and any(ref == target and name == "projector"
                                               for (ref, _), name in object_names.items()):
                    events.append(("vis-projector", items))
        elif kind == 0x76:
            for op, first, second, identity in hud_operations(body):
                events.append(("hud", op, first,
                               second if op == "remove" else picture(second, looks)))
                if op == "remove":
                    for removed, _ in hud_slots[first:first + second]:
                        hud_pixels.pop(removed, None)
                    del hud_slots[first:first + second]
                elif first == 2 and op == "add":
                    hud_slots.append((identity, looks[second][0]))
        elif kind == 0x08 and hud_slots:
            for identity, pixel in inview_pixels(body):
                position = next((name for ref, name in hud_slots if ref == identity), None)
                if position is not None and pixel != hud_pixels.get(identity, (0,) * 4):
                    events.append(("hud-pixel", position, pixel))
                    hud_pixels[identity] = pixel
        elif kind in (0x33, 0x35):
            _, look, loc_kind = struct.unpack_from("<IIB", body)
            events.append(("image", kind, loc_kind, picture(look, looks)))
        elif kind == 0xf0:
            events.append(("animate", tuple((duration, flags, picture(start, looks), picture(end, looks))
                                            for duration, flags, _, start, end in sequences(body))))
        elif kind == 0xfe:
            at = 0
            while at < len(body):
                ordinal, = struct.unpack_from("<I", body, at)
                end = body.index(0, at + 4)
                resource = manifest[ordinal] if ordinal < len(manifest) else "<undeclared>"
                events.append(("browse-rsc", body[at + 4:end].decode("utf-8", "backslashreplace"), resource))
                at = end + 1
    if list(phases)[0:1] != ["begin"] or list(phases)[-1:] != ["end"]:
        raise ValueError(f"missing phase markers in {capture.name}: {list(phases)}")
    return {"phases": phases, "frames": wire_counts}


def compare(first, repeat, ours):
    stable_differences = []
    oracle_variation = []
    for phase in dict.fromkeys((*first["phases"], *repeat["phases"], *ours["phases"])):
        if any(phase not in run["phases"] for run in (first, repeat, ours)):
            stable_differences.append(phase)
            continue
        a = first["phases"][phase]["events"]
        b = repeat["phases"][phase]["events"]
        c = ours["phases"][phase]["events"]
        if a != b:
            oracle_variation.append(phase)
        if c != a and c != b:
            stable_differences.append(phase)
    return stable_differences, oracle_variation


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--captures", nargs=3, type=Path, metavar=("DD1", "DD2", "OURS"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--build", default="release")
    parser.add_argument("--fixture", choices=("wire_session", "image_composition", "remote_vis"), default="wire_session")
    args = parser.parse_args()
    include_vis = args.fixture == "remote_vis"
    if args.captures:
        runs = [phases(file, include_vis) for file in args.captures]
    else:
        live.TITLE = {"wire_session": "Wire Session", "image_composition": "Image Composition",
                      "remote_vis": "Remote Visibility"}[args.fixture]
        live.DESKTOP = "rustdream-wire-session"
        byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
        with tempfile.TemporaryDirectory(prefix="rustdream-wire-") as directory:
            work = Path(directory)
            dme = work / (args.fixture + ".dme")
            dme.write_bytes(Path(__file__).with_name(dme.name).read_bytes())
            live.winproc.run([str(byond / "dm.exe"), str(dme)], capture_output=True, check=True)
            runs = []
            for engine, label in (("dd", "dd1"), ("dd", "dd2"), ("ours", "ours")):
                print(f"Capturing {label}", flush=True)
                capture = capture_session(engine, dme.with_suffix(".dmb"), work, args.build,
                                          label=label, finished="WIRE: finished")
                runs.append(phases(capture, include_vis))
    differences, variation = compare(*runs)
    if not args.captures:
        expected = {"wire_session": "hud", "image_composition": "image", "remote_vis": "vis-turf"}[args.fixture]
        for stock in runs[:2]:
            if not any(event[0] == expected for phase in stock["phases"].values() for event in phase["events"]):
                raise ValueError(f"{args.fixture} emitted no {expected} event on DreamDaemon")
    report = {"different_phases": differences, "stock_variation": variation,
              "dd1": runs[0], "dd2": runs[1], "ours": runs[2]}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Different phases {differences}, stock variation {variation}")
    return 1 if differences else (2 if variation else 0)


if __name__ == "__main__":
    raise SystemExit(main())
