"""Check the positive explosion marker and the simulated round's error window."""

import json
from pathlib import Path
import re
import sys


def main():
    text = Path(sys.argv[1]).read_text(encoding="utf-8-sig")
    playing = re.search(r"^ROUND playing tick=(\d+)", text, re.MULTILINE)
    completed = re.search(r"^ROUND simulated_ticks=(\d+) final_tick=(\d+)", text, re.MULTILINE)
    if not playing or not completed or int(completed[1]) == 0:
        raise SystemExit("Missing a completed headless simulation window")
    damage = re.search(
        r"^RUSTYOND_SMOKE PASS coordinates=([0-9]+,[0-9]+,[0-9]+) "
        r"tick=([\d.]+) before=([\d.]+) after=([\d.]+) deleted=([01])$",
        text,
        re.MULTILINE,
    )
    if not damage:
        raise SystemExit("Missing the explosion damage success marker with measured integrity")
    if float(damage[3]) <= 0 or float(damage[4]) >= float(damage[3]):
        raise SystemExit("The target did not lose integrity")
    errors = [
        json.loads(line.removeprefix("AUDIT-ROUND-ERROR "))
        for line in text.splitlines()
        if line.startswith("AUDIT-ROUND-ERROR ")
    ]
    count = sum(row["count"] for row in errors if int(playing[1]) <= row["tick"] <= int(completed[2]))
    if count:
        raise SystemExit(f"{count} runtime error events during the simulated round")
    print("Explosion damage observed with a clean simulation audit")


if __name__ == "__main__":
    main()
