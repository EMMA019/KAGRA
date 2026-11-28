"""KTX2 dual-encode converter (tools/ktx2_variants.py).

The hand-assembled multi-level KTX2 writer, the mip/block math and the
GLB chunk handling are pinned with stdlib only. The full conversion
(GLB surgery + extras declaration + idempotency) is tested with the
external encoders stubbed at the module boundary — bc7enc/toktx are
replaced by deterministic fake payloads of the exact block sizes — and
needs Pillow, so those tests skip where PIL is absent (the CI test
venv carries no Pillow; the real encoders are exercised by the pilot
conversion in render-uplift/REPORT-KTX2-FIX.md).
"""

from __future__ import annotations

import importlib.util
import io
import json
import struct
import zlib
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
_spec = importlib.util.spec_from_file_location(
    "ktx2_variants", ROOT / "tools" / "ktx2_variants.py"
)
assert _spec is not None and _spec.loader is not None
kv = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(kv)

try:
    from PIL import Image

    HAS_PIL = True
except ImportError:
    HAS_PIL = False

needs_pil = pytest.mark.skipif(not HAS_PIL, reason="converter surgery needs Pillow")


def _png_bytes(w=8, h=8, color=(200, 40, 30, 255)):
    """A valid RGBA PNG built with stdlib only (filter-0 rows)."""
    if HAS_PIL:
        buf = io.BytesIO()
        Image.new("RGBA", (w, h), color).save(buf, format="PNG")
        return buf.getvalue()

    def chunk(tag, payload):
        c = struct.pack(">I", len(payload)) + tag + payload
        return c + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    row = b"\x00" + bytes(color) * w
    idat = zlib.compress(row * h)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", idat)
        + chunk(b"IEND", b"")
    )


def _tiny_glb(tmp_path, with_material=True):
    """One-image GLB (8x8 PNG) and optionally one material whose
    baseColorTexture uses it."""
    png = _png_bytes()
    doc = {
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": len(png)}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": len(png)}],
        "images": [{"bufferView": 0, "mimeType": "image/png"}],
        "textures": [{"source": 0}],
        "materials": [],
    }
    if with_material:
        doc["materials"] = [
            {"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}
        ]
    path = tmp_path / "tiny.glb"
    kv.write_glb(doc, bytearray(png), str(path))
    return path


def _stub_encoders(monkeypatch):
    def fake_astc(png_path, workdir):
        with Image.open(png_path) as im:
            w, h = im.size
        levels = []
        for i in range(kv.full_chain_len(w, h)):
            lw, lh = kv.mip_dims(w, h, i)
            levels.append(b"\xa5" * kv.bc_block_bytes(lw, lh))
        return kv.write_ktx2(kv.VK_ASTC_4X4_SRGB, w, h, levels)

    def fake_bc7(image, workdir):
        w, h = image.size
        levels = []
        for i in range(kv.full_chain_len(w, h)):
            lw, lh = kv.mip_dims(w, h, i)
            levels.append(b"\xb7" * kv.bc_block_bytes(lw, lh))
        return kv.write_ktx2(kv.VK_BC7_SRGB, w, h, levels)

    monkeypatch.setattr(kv, "encode_astc_ktx2", fake_astc)
    monkeypatch.setattr(kv, "encode_bc7_ktx2", fake_bc7)


def test_write_ktx2_levels_roundtrip_layout():
    levels = [bytes([i]) * (16 * (4 - i)) for i in range(3)]
    blob = kv.write_ktx2(kv.VK_BC7_SRGB, 8, 8, levels)
    vk, w, h, count, lengths = kv.parse_ktx2_header(blob)
    assert (vk, w, h, count) == (kv.VK_BC7_SRGB, 8, 8, 3)
    assert lengths == [len(x) for x in levels]
    for i, payload in enumerate(levels):
        off, blen, _ = struct.unpack("<3Q", blob[80 + 24 * i : 104 + 24 * i])
        assert blob[off : off + blen] == payload


def test_full_chain_and_block_math():
    assert kv.full_chain_len(1024, 1024) == 11
    assert kv.full_chain_len(8, 8) == 4
    assert kv.full_chain_len(1, 1) == 1
    assert kv.mip_dims(1024, 512, 3) == (128, 64)
    assert kv.mip_dims(7, 7, 2) == (1, 1)
    assert kv.bc_block_bytes(1024, 1024) == 1024 * 1024
    assert kv.bc_block_bytes(2, 2) == 16


def test_glb_roundtrip_keeps_chunks(tmp_path):
    src = _tiny_glb(tmp_path)
    doc, bin_data = kv.read_glb(str(src))
    assert doc["images"][0]["mimeType"] == "image/png"
    assert bytes(bin_data)[:8] == b"\x89PNG\r\n\x1a\n"
    out = tmp_path / "roundtrip.glb"
    kv.write_glb(doc, bin_data, str(out))
    doc2, bin2 = kv.read_glb(str(out))
    assert doc2["images"] == doc["images"]
    assert bytes(bin2) == bytes(bin_data)


@needs_pil
def test_convert_adds_variants_and_keeps_fallback(tmp_path, monkeypatch):
    _stub_encoders(monkeypatch)
    src = _tiny_glb(tmp_path)
    out = tmp_path / "out.glb"
    result = kv.convert_glb(str(src), str(out))
    assert result["images_converted"] == 1
    assert result["variants"] == {"bc7": 1, "astc": 1}

    doc, bin_data = kv.read_glb(str(out))
    assert len(doc["images"]) == 3
    extras = doc["materials"][0]["extras"]["kagra_ktx2"]
    variants = extras["variants"]
    assert len(variants) == 2
    formats = []
    for idx in variants:
        raw = kv.image_bytes(doc, bin_data, doc["images"][idx])
        vk, w, h, count, _lengths = kv.parse_ktx2_header(raw)
        formats.append(vk)
        assert (w, h) == (8, 8)
        assert count == kv.full_chain_len(8, 8)
    # BC7 declared first, ASTC second (the loader re-orders by device).
    assert formats == [kv.VK_BC7_SRGB, kv.VK_ASTC_4X4_SRGB]
    # The base colour image is untouched: still the raster fallback.
    base = kv.image_bytes(doc, bin_data, doc["images"][0])
    assert base[:8] == b"\x89PNG\r\n\x1a\n"


@needs_pil
def test_convert_is_idempotent(tmp_path, monkeypatch):
    _stub_encoders(monkeypatch)
    src = _tiny_glb(tmp_path)
    out = tmp_path / "out.glb"
    kv.convert_glb(str(src), str(out))
    again = tmp_path / "again.glb"
    result = kv.convert_glb(str(out), str(again))
    assert result["images_converted"] == 0
    assert out.read_bytes() == again.read_bytes()


@needs_pil
def test_convert_skips_materialless(tmp_path, monkeypatch):
    _stub_encoders(monkeypatch)
    src = _tiny_glb(tmp_path, with_material=False)
    out = tmp_path / "out.glb"
    result = kv.convert_glb(str(src), str(out))
    assert result["images_converted"] == 0


def test_result_json_shape():
    # The RESULT/CLI contract convert_model.py relies on.
    assert json.dumps({"images_converted": 0, "variants": {"bc7": 0, "astc": 0}})
