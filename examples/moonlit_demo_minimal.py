"""Moonlit Swarm (Demo): the Pages demo entry for the survivor_arena kit.

The demo is the shipped kit (``examples/survivor_arena_minimal.py``) with a
demo world descriptor: the same baked world plus the game's own
``quality_tiers`` overlay pinning the auto ladder to the builtin max tier,
and a demo manifest (``games/moonlit_demo_minimal.json``) whose page
defaults to the high picture. The kit's shipped defaults do not change;
the env cube the demo shows off is declared by the kit itself.

Like the shipped entry, this file only checks the demo world — there is
no Python module for the kit.

    python examples/moonlit_demo_minimal.py --check   # the demo world is well formed, carries the overlay, and the files it names exist
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORLD = ROOT / "kagra-shared/tests/fixtures/moonlit_demo_world.json"
OVERLAY = {"auto": {"start": "max", "ceiling": "max"}}


def referenced_files(node):
    """Every string in the world that looks like a repo asset path."""
    if isinstance(node, dict):
        for value in node.values():
            yield from referenced_files(value)
    elif isinstance(node, list):
        for value in node:
            yield from referenced_files(value)
    elif isinstance(node, str) and node.startswith("assets/") and "." in node.rsplit("/", 1)[-1]:
        yield node


def check() -> list[str]:
    world = json.loads(WORLD.read_text(encoding="utf-8"))
    problems = []
    if world.get("genre") != "survivor_arena":
        problems.append("genre must be survivor_arena")
    game = world.get("game")
    if not isinstance(game, dict) or game.get("id") != "survivor_arena":
        problems.append("world.game.id must be survivor_arena")
    if world.get("quality_tiers") != OVERLAY:
        problems.append(f"quality_tiers must be the demo overlay {OVERLAY}")
    for rel in sorted(set(referenced_files(world))):
        if not (ROOT / rel).is_file():
            problems.append(f"missing file {rel}")
    return problems


def main(argv: list[str]) -> int:
    if argv != ["--check"]:
        print(__doc__)
        return 2
    problems = check()
    for p in problems:
        print("error:", p)
    print("moonlit demo world ok" if not problems else f"{len(problems)} problem(s)")
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:] or ["--check"]))
