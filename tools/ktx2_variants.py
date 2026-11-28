#!/usr/bin/env python3
"""Add dual-encoded KTX2 base-colour variants to a GLB (BC7 + ASTC 4x4,
full mip chains), keeping the raster base colour as the RGBA fallback.

Why: kagra-shared uploads a pre-encoded KTX2 base colour when the
device exposes the matching TEXTURE_COMPRESSION_* feature (decoded GPU
texture memory drops ~4x versus RGBA), but a raw block encoding only
uploads on devices with that exact feature family. Shipping BOTH
encodings plus the original raster covers the whole device matrix:

  PC WebGPU / desktop WebGL2 .... BC7 variant
  phones (Pixel 10 class) ....... ASTC variant
  anything else .................. the raster baseColorTexture itself,
                                   decoded to RGBA by the loader

For every material whose baseColorTexture image is an embedded raster
(PNG/JPEG/WebP), this tool encodes the two variants and declares them
in the material's extras:

    "extras": {"kagra_ktx2": {"variants": [<image>, <image>]}}

(image indices into the GLB's images array). The baseColorTexture is
NOT touched: it stays the fallback. The loader side is
kagra-shared/src/gltf_load.rs (load_base_color_ktx_variants); the
upload-side pick is render::upload_albedo (BC, then ASTC, then ETC2,
then the RGBA fallback). A non-identity baseColorFactor disables the
variants loader-side, because block data cannot be tinted.

Encoders (external tools, used — never vendored):
  ASTC  toktx (KTX-Software, Apache-2.0 except lib/etcdec.cxx):
        `toktx --t2 --encode astc --astc_blk_d 4x4 --genmipmap`
  BC7   bc7enc (bc7enc_rdo, MIT) per mip level; the DDS payloads are
        stripped and re-assembled into one multi-level KTX2 here,
        because bc7enc writes no mip chain.
Discovery order: $KAGRA_TOKTX / $KAGRA_BC7ENC, then PATH, then the
known workspace tool dirs. A missing encoder skips that family with a
warning; the GLB is written only when at least the requested work is
consistent (a family that fails mid-encode aborts the whole run —
no half-dual-encoded files).

Usage:
  python3 tools/ktx2_variants.py <in.glb> [out.glb] [--families bc7,astc]

Without out.glb the file is rewritten in place (via a temp file +
rename, so a crash never leaves a torn GLB).
"""
import io
import json
import os
import struct
import subprocess
import sys
import tempfile

KTX2_MAGIC = b"\xabKTX 20\xbb\r\n\x1a\x0a"
VK_BC7_SRGB = 146
VK_ASTC_4X4_SRGB = 158

TOOL_DIRS = [
    os.path.expanduser("~/workspace/kagra-work/ktx2-tools/KTX-Software/build/Release"),
    os.path.expanduser("~/workspace/kagra-work/ktx2-tools/bc7enc_rdo/build"),
    os.path.expanduser("~/workspace/hakoniwa-pc/tools-bin"),
]


def find_tool(env_var, name):
    p = os.environ.get(env_var)
    if p and os.path.isfile(p):
        return p
    from shutil import which

    p = which(name)
    if p:
        return p
    for d in TOOL_DIRS:
        p = os.path.join(d, name)
        if os.path.isfile(p):
            return p
    return None


# ---------------------------------------------------------------- KTX2 write

def mip_dims(w, h, level):
    return max(1, w >> level), max(1, h >> level)


def full_chain_len(w, h):
    n = 1
    while w > 1 or h > 1:
        w = max(1, w // 2)
        h = max(1, h // 2)
        n += 1
    return n


def bc_block_bytes(w, h, block=4, block_bytes=16):
    return ((w + block - 1) // block) * ((h + block - 1) // block) * block_bytes


def write_ktx2(vk_format, width, height, levels):
    """Assemble a KTX2 around pre-encoded level payloads (level 0 first
    in `levels`). Layout mirrors kagra-shared's
    ktx_image::write_uncompressed_ktx2: header, level index, a 4-byte
    DFD (total-size word only), then the level data. Level data is laid
    out smallest-first, as the KTX2 spec orders it; every level offset
    is 8-byte aligned."""
    n = len(levels)
    # Layout: [magic+header 80][level index 24*n][DFD 4][level data...]
    dfd_offset = 80 + 24 * n
    data_start = dfd_offset + 4
    offsets = []
    cursor = data_start
    for payload in reversed(levels):  # smallest level first in the file
        cursor = (cursor + 7) & ~7
        offsets.append(cursor)
        cursor += len(payload)
    offsets.reverse()  # back to level order
    hdr = struct.pack(
        "<13I2Q",
        vk_format,
        1,  # typeSize
        width,
        height,
        0,  # pixelDepth
        0,  # layerCount
        1,  # faceCount
        n,  # levelCount
        0,  # supercompressionScheme
        dfd_offset,
        4,  # dfdByteLength
        0,
        0,  # kvd
        0,
        0,  # sgd
    )
    assert len(hdr) == 68, len(hdr)
    out = bytearray()
    out += KTX2_MAGIC
    out += hdr
    for payload, off in zip(levels, offsets):
        out += struct.pack("<3Q", off, len(payload), len(payload))
    out += struct.pack("<I", 4)
    for payload, off in zip(reversed(levels), reversed(offsets)):
        out += b"\x00" * (off - len(out))
        out += payload
    return bytes(out)


def parse_ktx2_header(data):
    """(vk_format, width, height, level_count, [level byte lengths]) —
    enough for tests and sanity checks without a full KTX2 reader."""
    assert data[:12] == KTX2_MAGIC, "not ktx2"
    fields = struct.unpack("<13I2Q", data[12:80])
    vk, _ts, w, h = fields[0], fields[1], fields[2], fields[3]
    level_count = fields[7]
    lengths = []
    for i in range(level_count):
        _off, blen, _ulen = struct.unpack("<3Q", data[80 + 24 * i : 104 + 24 * i])
        lengths.append(blen)
    return vk, w, h, level_count, lengths


# ---------------------------------------------------------------- encoders

def encode_astc_ktx2(png_path, workdir):
    """One-shot ASTC 4x4 KTX2 with a full mip chain, via toktx."""
    toktx = find_tool("KAGRA_TOKTX", "toktx")
    if not toktx:
        return None
    out = os.path.join(workdir, "astc.ktx2")
    subprocess.run(
        [
            toktx,
            "--t2",
            "--encode",
            "astc",
            "--astc_blk_d",
            "4x4",
            "--genmipmap",
            "--assign_oetf",
            "srgb",
            out,
            png_path,
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    with open(out, "rb") as f:
        return f.read()


def _bc7_blocks_for_level(png_path, w, h, workdir, tag):
    bc7enc = find_tool("KAGRA_BC7ENC", "bc7enc")
    if not bc7enc:
        return None
    dds = os.path.join(workdir, f"bc7_{tag}.dds")
    subprocess.run(
        [bc7enc, "-g", "-q", png_path, dds],
        check=True,
        capture_output=True,
        text=True,
        cwd=workdir,
    )
    with open(dds, "rb") as f:
        data = f.read()
    need = bc_block_bytes(w, h)
    if len(data) < need:
        raise ValueError(f"bc7enc output too small for {w}x{h}: {len(data)} < {need}")
    return data[-need:]


def encode_bc7_ktx2(image, workdir):
    """BC7 SRGB KTX2 with a full mip chain. `image` is a PIL Image.
    bc7enc encodes one level per run and writes no mips, so each level
    is encoded separately and assembled by write_ktx2."""
    from PIL import Image

    w, h = image.size
    levels = []
    for i in range(full_chain_len(w, h)):
        lw, lh = mip_dims(w, h, i)
        lvl = image if (lw, lh) == (w, h) else image.resize((lw, lh), Image.LANCZOS)
        p = os.path.join(workdir, f"bc7_{i}.png")
        lvl.save(p)
        blocks = _bc7_blocks_for_level(p, lw, lh, workdir, str(i))
        if blocks is None:
            return None
        levels.append(blocks)
    return write_ktx2(VK_BC7_SRGB, w, h, levels)


# ---------------------------------------------------------------- GLB surgery

def read_glb(path):
    with open(path, "rb") as f:
        data = f.read()
    assert data[:4] == b"glTF", "not a GLB"
    jlen, jtype = struct.unpack("<I4s", data[12:20])
    assert jtype == b"JSON", "first GLB chunk is not JSON"
    doc = json.loads(data[20 : 20 + jlen])
    bin_pos = 20 + jlen
    bin_len, bin_type = struct.unpack("<I4s", data[bin_pos : bin_pos + 8])
    assert bin_type == b"BIN\x00", "second GLB chunk is not BIN"
    return doc, bytearray(data[bin_pos + 8 : bin_pos + 8 + bin_len])


def write_glb(doc, bin_data, path):
    js = json.dumps(doc, separators=(",", ":")).encode()
    js += b" " * ((4 - len(js) % 4) % 4)
    bin_data = bytes(bin_data)
    bin_data += b"\x00" * ((4 - len(bin_data) % 4) % 4)
    total = 12 + 8 + len(js) + 8 + len(bin_data)
    with open(path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, total))
        f.write(struct.pack("<I4s", len(js), b"JSON"))
        f.write(js)
        f.write(struct.pack("<I4s", len(bin_data), b"BIN\x00"))
        f.write(bin_data)


def image_bytes(doc, bin_data, image):
    bv = doc["bufferViews"][image["bufferView"]]
    off = bv.get("byteOffset", 0)
    return bytes(bin_data[off : off + bv["byteLength"]])


def append_image(doc, bin_data, payload, mime="image/ktx2"):
    off = (len(bin_data) + 3) & ~3
    bin_data += b"\x00" * (off - len(bin_data))
    bin_data += payload
    doc.setdefault("bufferViews", []).append(
        {"buffer": 0, "byteOffset": off, "byteLength": len(payload)}
    )
    doc.setdefault("images", []).append(
        {"bufferView": len(doc["bufferViews"]) - 1, "mimeType": mime}
    )
    return len(doc["images"]) - 1


def base_color_image_index(doc, material):
    pbr = material.get("pbrMetallicRoughness") or {}
    tex = pbr.get("baseColorTexture")
    if not tex:
        return None
    texture = doc.get("textures", [])[tex["index"]]
    return texture.get("source")


def convert_glb(in_path, out_path, families=("bc7", "astc")):
    """Returns a result dict: per-family variant counts, skipped
    materials, and the byte delta. Raises on encoder failure."""
    from PIL import Image

    doc, bin_data = read_glb(in_path)
    materials = doc.get("materials", [])
    # Unique raster base-colour images, in first-use order.
    todo = {}
    for mi, mat in enumerate(materials):
        extras = (mat.get("extras") or {}).get("kagra_ktx2") or {}
        if extras.get("variants"):
            continue  # already converted; idempotent
        src = base_color_image_index(doc, mat)
        if src is None:
            continue
        todo.setdefault(src, []).append(mi)
    encoded = {}  # image index -> {family: new image index}
    skipped = []
    with tempfile.TemporaryDirectory() as td:
        for src, users in todo.items():
            image = doc["images"][src]
            if "bufferView" not in image:
                skipped.append((src, "external image (uri), not embedded"))
                continue
            raw = image_bytes(doc, bin_data, image)
            if raw[:12] == KTX2_MAGIC:
                skipped.append((src, "base colour already KTX2"))
                continue
            try:
                pil = Image.open(io.BytesIO(raw))
                pil.load()
            except Exception as e:  # undecodable raster: leave it alone
                skipped.append((src, f"raster decode failed: {e}"))
                continue
            if pil.mode not in ("RGB", "RGBA"):
                pil = pil.convert("RGBA")
            png0 = os.path.join(td, f"src{src}.png")
            pil.save(png0)
            variants = {}
            if "astc" in families:
                blob = encode_astc_ktx2(png0, td)
                if blob:
                    variants["astc"] = blob
            if "bc7" in families:
                blob = encode_bc7_ktx2(pil, td)
                if blob:
                    variants["bc7"] = blob
            if not variants:
                skipped.append((src, "no encoder available"))
                continue
            encoded[src] = {
                fam: append_image(doc, bin_data, blob) for fam, blob in variants.items()
            }
    for src, by_family in encoded.items():
        for mi in todo[src]:
            mat = materials[mi]
            extras = mat.setdefault("extras", {})
            ktx = extras.setdefault("kagra_ktx2", {})
            # BC7 first, ASTC second: declaration order is the loader's
            # collection order; the upload pick re-orders by device.
            ktx["variants"] = [
                by_family[f] for f in ("bc7", "astc") if f in by_family
            ]
    doc["buffers"][0]["byteLength"] = len(bin_data)
    write_glb(doc, bin_data, out_path)
    return {
        "images_converted": len(encoded),
        "variants": {
            fam: sum(1 for v in encoded.values() if fam in v) for fam in families
        },
        "skipped": skipped,
        "bytes_in": os.path.getsize(in_path),
        "bytes_out": os.path.getsize(out_path),
    }


def main(argv):
    args = [a for a in argv[1:] if not a.startswith("--")]
    families = ("bc7", "astc")
    for a in argv[1:]:
        if a.startswith("--families="):
            families = tuple(a.split("=", 1)[1].split(","))
    if not args:
        print(__doc__)
        return 2
    in_path = args[0]
    out_path = args[1] if len(args) > 1 else in_path
    if out_path == in_path:
        fd, tmp = tempfile.mkstemp(suffix=".glb", dir=os.path.dirname(in_path) or ".")
        os.close(fd)
        try:
            result = convert_glb(in_path, tmp, families)
            os.replace(tmp, in_path)
        except BaseException:
            os.unlink(tmp)
            raise
    else:
        result = convert_glb(in_path, out_path, families)
    print("KTX2_VARIANTS " + json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
