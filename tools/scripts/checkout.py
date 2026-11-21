"""Where the sibling repositories (tgstation, OpenDream) are, also from a git worktree.

They sit next to the main rustyond checkout. A worktree under
.claude/worktrees/<name> is not that checkout, so `REPO.parent` is wrong there.
"""

from pathlib import Path

from winproc import run

REPO = Path(__file__).resolve().parents[2]


def main_checkout() -> Path:
    """The main checkout, found through git's common dir; REPO if git can't say."""
    try:
        out = run(["git", "-C", str(REPO), "rev-parse", "--path-format=absolute", "--git-common-dir"],
                  capture_output=True, text=True).stdout.strip()
    except OSError:
        return REPO
    return Path(out).parent if out else REPO


def sibling(name: str) -> Path:
    """A repository next to the main checkout, e.g. sibling("tgstation")."""
    return main_checkout().parent / name
