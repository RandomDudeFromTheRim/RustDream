"""Generate a disposable game DME with DreamDaemon/Rust cadence hooks."""

import argparse
from pathlib import Path


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"expected one occurrence of {old!r}")
    return source.replace(old, new, 1)


def prepare(game, coordinates):
    fixture = Path(__file__).with_name("explosion.dm").read_text(encoding="utf-8")
    source = (game / "tgstation.dme").read_text(encoding="utf-8-sig")
    prefix = "_rustyond_round_audit"
    output = game / f"{prefix}.dme"
    overlay = game / prefix
    if output.exists() or overlay.exists():
        raise FileExistsError(f"disposable build already exists: {output} or {overlay}")

    master = (game / "code/controllers/master.dm").read_text(encoding="utf-8-sig")
    subsystem = (game / "code/controllers/subsystem.dm").read_text(encoding="utf-8-sig")
    master = replace_once(
        master, "\tlog_world(msg)\n\n\n\tif(world.system_type",
        '\tlog_world(msg)\n\tif(rustyond_audit_enabled)\n'
        '\t\trustyond_audit("master_ready")\n\n\n\tif(world.system_type',
    )
    master = replace_once(
        master, "\t\tif (CheckQueue(subsystems_to_check)",
        '\t\tif(rustyond_audit_enabled)\n\t\t\trustyond_audit("check_queue")\n'
        "\t\tif (CheckQueue(subsystems_to_check)",
    )
    master = replace_once(
        master, "/datum/controller/master/proc/RunQueue()\n",
        '/datum/controller/master/proc/RunQueue()\n\tif(rustyond_audit_enabled)\n'
        '\t\trustyond_audit("run_queue")\n',
    )
    master = replace_once(
        master, "\t\t\tvar/state = queue_node.ignite(queue_node_paused)",
        '\t\t\tif(rustyond_audit_enabled)\n\t\t\t\trustyond_audit("queue_dispatch", queue_node.type)\n'
        '\t\t\tvar/state = queue_node.ignite(queue_node_paused)',
    )
    subsystem = replace_once(
        subsystem, "\t. = SS_SLEEPING\n\tfire(resumed)",
        '\t. = SS_SLEEPING\n\tif(rustyond_audit_enabled)\n'
        '\t\trustyond_audit("fire_dispatch", type)\n\tfire(resumed)',
    )
    for filename in ("master.dm", "subsystem.dm"):
        source = replace_once(
            source, f'#include "code\\controllers\\{filename}"',
            f'#include "{prefix}\\{filename}"',
        )

    definitions = "".join(
        f"#define RUSTYOND_SMOKE_{axis} {value}\n"
        for axis, value in zip("XYZ", coordinates)
    )
    overlay.mkdir()
    (overlay / "master.dm").write_text(master, encoding="utf-8")
    (overlay / "subsystem.dm").write_text(subsystem, encoding="utf-8")
    (overlay / "explosion.dm").write_text(definitions + fixture, encoding="utf-8")
    output.write_text(
        source + f'\n#include "{prefix}\\explosion.dm"\n', encoding="utf-8"
    )
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game", type=Path)
    parser.add_argument("coordinates", nargs=3, type=int, metavar="COORD")
    args = parser.parse_args()
    if min(args.coordinates) < 1:
        parser.error("ship coordinates must be positive")
    print(prepare(args.game.resolve(), args.coordinates))


if __name__ == "__main__":
    main()
