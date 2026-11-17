"""Build an isolated entry point for the game's own parsed_map loader."""

import argparse
from pathlib import Path


def prepare(game):
    source = Path(__file__).parent
    prefix = "_rustyond_map_audit"
    dme = game / f"{prefix}.dme"
    overlay = game / prefix
    if dme.exists() or overlay.exists():
        raise FileExistsError(f"{dme} or {overlay} already exists")
    project = (game / "tgstation.dme").read_text(encoding="utf-8-sig")
    anchor = '#include "code\\modules\\mapping\\reader.dm"'
    if project.count(anchor) != 1:
        raise ValueError("expected one game reader include")
    reader = (game / "code/modules/mapping/reader.dm").read_text(encoding="utf-8-sig")
    cache = "\tvar/list/modelCache = build_cache(no_changeturf)"
    if reader.count(cache) != 2:
        raise ValueError("expected the two format-specific cache loads")
    reader = reader.replace(cache, cache + "\n\trustyond_map_cache(modelCache)")
    project = project.replace(anchor, f'#include "{prefix}\\reader.dm"')
    overlay.mkdir()
    (overlay / "reader.dm").write_text(reader, encoding="utf-8")
    for name in ("audit.dm", "tiny.dmm"):
        (overlay / name).write_bytes((source / name).read_bytes())
    dme.write_text(project + f'\n#include "{prefix}\\audit.dm"\n', encoding="utf-8")
    return dme


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game", type=Path)
    print(prepare(parser.parse_args().game.resolve()))
