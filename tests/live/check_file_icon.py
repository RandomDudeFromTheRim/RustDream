"""Compare compiled and disk-backed icon publication on a tiny DM world.

Run from the repo root:
    python tools/scripts/machine_slot.py live -- python -B tests/live/check_file_icon.py

Uses the hidden stock client and no sound.
"""

import argparse
import os
from pathlib import Path
import shutil
import struct
import tempfile

import check_vision as live
from appearance_summary import Reader
from check_view_bounds import capture_session


def read_looks(capture):
    manifest, looks, paths = [], {}, None
    for kind, body in live.s2c_frames(capture, strict=True):
        if kind == 0x0E:
            manifest.extend(struct.iter_unpack("<IB", body))
        if kind == 0x27 and body.startswith(b"FILE ICON paths: "):
            paths = body.removeprefix(b"FILE ICON paths: ").rstrip(b"\0\n").decode("utf-8").split("|")
        if kind != 0x26:
            continue
        r = Reader(body)
        r.num("I")
        name = r.text().decode("utf-8", "replace")
        if not name.startswith("file icon "):
            continue
        r.text()
        ordinal = r.num("I")
        state = r.text().decode("ascii")
        looks[name.removeprefix("file icon ")] = (
            state, manifest[ordinal] if ordinal < len(manifest) else None,
        )
    return looks, paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", default="release")
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    live.TITLE = "File Icon Regression"
    live.DESKTOP = "rustdream-file-icon"
    with tempfile.TemporaryDirectory(prefix="rustdream-file-icon-") as directory:
        work = Path(directory)
        shutil.copyfile(here / "file_icon.dme", work / "file_icon.dme")
        shutil.copyfile(here / "runtimeicon_mask.dmi", work / "compiled.dmi")
        live.winproc.run([str(byond / "dm.exe"), str(work / "file_icon.dme")],
                         capture_output=True, check=True)
        # Keep this asset out of the DMB/RSC; only the loose-file path can find it.
        (work / "icons").mkdir()
        shutil.copyfile(here.parent / "probes_diff/iconproc/dirs.dmi", work / "icons/loose.dmi")
        results = []
        for engine in ("dd", "ours"):
            capture = capture_session(engine, work / "file_icon.dmb", work, args.build,
                                      finished="FILE ICON: finished")
            looks, paths = read_looks(capture)
            expected_states = {"control": "right_leg", "preloader": "right_leg",
                               "loose direct": "d", "loose preloader": "e"}
            assert {name: state for name, (state, _) in looks.items()} == expected_states, looks
            assert all(resource is not None for _, resource in looks.values()), looks
            assert looks["control"] == looks["preloader"], looks
            assert looks["loose direct"][1] == looks["loose preloader"][1], looks
            assert looks["loose direct"][1] != looks["control"][1], looks
            print(f"{engine}: {looks}, paths={paths}", flush=True)
            loose = str(work / "icons/loose.dmi")
            assert paths == ["compiled.dmi", loose, loose], paths
            results.append((looks, paths))
        assert results[0] == results[1], results
    print("PASS: file-backed icons reused the compiled resource or declared the loose DMI")


if __name__ == "__main__":
    main()
