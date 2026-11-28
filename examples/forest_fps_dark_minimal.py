"""Forest FPS: DARK — night forest hub-capture FPS (KitHost kit).

The sim is Rust (kagra-shared/src/forest_fps_dark.rs); the page is
``scripts/preview_site/play.html?game=forest_fps_dark``. The game is
data: this file only checks the shipped world, there is no Python
module for the kit.

    python examples/forest_fps_dark_minimal.py --check

The Rust test ``the_baked_fixture_matches_the_spec`` keeps the world
equal to the default spec; bake it with
``KAGRA_BAKE=1 cargo test -p kagra-shared --lib forest_fps_dark::``.
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GAME_ID = "forest_fps_dark"
WORLD = ROOT / f"kagra-shared/tests/fixtures/{GAME_ID}_world.json"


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


def main():
    world = json.loads(WORLD.read_text(encoding="utf-8"))
    missing = [p for p in sorted(set(referenced_files(world))) if not (ROOT / p).exists()]
    if missing:
        print("missing files:")
        for p in missing:
            print(" ", p)
        return 1
    print(f"{GAME_ID}: world well formed, all referenced files exist")
    return 0


if __name__ == "__main__":
    sys.exit(main())
