"""The Moonlit Swarm Pages demo: a data-only variant of the shipped game.

The demo manifest/entry/world live next to the shipped ones and must stay
equal to them except for the demo deltas (title, entry, world path,
``page.default_quality`` and the world's ``quality_tiers`` overlay), so a
kit rebake can never silently drift the demo away from the shipped game.
"""
from __future__ import annotations

import importlib.util
import json
from pathlib import Path

from tests.conftest import ROOT, load_kagra_submodule

dist = load_kagra_submodule("distribute")

SHIPPED_MANIFEST = ROOT / "games/survivor_arena_minimal.json"
DEMO_MANIFEST = ROOT / "games/moonlit_demo_minimal.json"
SHIPPED_WORLD = ROOT / "kagra-shared/tests/fixtures/survivor_arena_world.json"
DEMO_WORLD = ROOT / "kagra-shared/tests/fixtures/moonlit_demo_world.json"
OVERLAY = {"auto": {"start": "max", "ceiling": "max"}}


def _json(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def test_demo_manifest_loads_with_demo_deltas():
    manifest = dist.load_manifest(DEMO_MANIFEST, ROOT)
    assert manifest.slug == "moonlit_demo"
    assert manifest.entry == "examples/moonlit_demo_minimal.py"
    assert manifest.world == "kagra-shared/tests/fixtures/moonlit_demo_world.json"
    assert manifest.page.get("default_quality") == "high"


def test_demo_manifest_is_the_shipped_manifest_plus_deltas():
    shipped = _json(SHIPPED_MANIFEST)
    demo = _json(DEMO_MANIFEST)
    assert demo.pop("title") == "Moonlit Swarm (Demo)"
    assert demo.pop("entry") == "examples/moonlit_demo_minimal.py"
    assert demo.pop("world") == "kagra-shared/tests/fixtures/moonlit_demo_world.json"
    assert demo["page"].pop("default_quality") == "high"
    shipped.pop("title")
    shipped.pop("entry")
    shipped.pop("world")
    assert demo == shipped


def test_demo_world_is_the_shipped_world_plus_the_overlay():
    shipped = _json(SHIPPED_WORLD)
    demo = _json(DEMO_WORLD)
    assert demo.pop("quality_tiers") == OVERLAY
    assert "quality_tiers" not in shipped
    assert demo == shipped


def test_demo_entry_check_passes():
    path = ROOT / "examples/moonlit_demo_minimal.py"
    spec = importlib.util.spec_from_file_location("moonlit_demo_minimal", path)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    assert module.check() == []
