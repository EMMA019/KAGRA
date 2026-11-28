# Collecting glTF for a game

New games use authored `.glb` meshes (cat, obstacles, gates, props) through
the shared glTF PBR loader. A missing file is not a reason to invent the
hero out of boxes. Collect it, check it, then reference the path.

## License

Every committed asset is recorded in `assets/LEDGER.json` (see `docs/asset_ledger.md`: ledger, CI license check,
import checks, and the private-assets design). Only **CC0** and **CC-BY**. Record the source URL, the license, and the
credit line next to the files. CC-BY must keep that credit. Do not download
paid packs, ShareAlike, non-commercial, or "free for personal use" files.

Places that publish those terms and a direct file:

- Kenney — `https://kenney.nl/assets` (CC0 zip on the asset page)
- Quaternius — not a source for this repo: its 2026-08-28 Asset License forbids redistributing the files as stand-alone assets. The earlier packs were removed.
- Poly Pizza — filter to Public Domain (CC0) or CC-BY, and keep the model page URL
- OpenGameArt — CC0 or CC-BY only, from the author's file

## Flow

1. Add a pack entry to a manifest such as `tools/fetch_assets/neon_cat.json`.
   `license` is `CC0-1.0`, `CC-BY-4.0`, or `CC-BY-3.0`. `download_url` is the
   official `https` zip or `.glb`. `files` lists zip paths and the repo path
   under `dest`.
2. Run:

```bash
python tools/fetch_assets.py tools/fetch_assets/neon_cat.json
```

The script downloads, extracts only the named files, writes `CREDITS.md`,
and runs `tools/check_gltf_asset.py` on every `.glb`. `--check` repeats the
checker without downloading.

3. Point the prop or walker `gltf` field at the repo-relative `.glb`.
   Bundle those paths in `games/<game>.json` `bundle_assets` so wasm and
   Android mount them. A missing mount leaves the engine's own fallback
   (capsule for a walker). Do not add a second, game-local mesh.

## Packaging notes the script records

Kenney GLBs often point at `Textures/colormap.png`. The loader reads images
from a buffer view, so `embed_images: true` copies that PNG into the GLB.
The loose PNG stays beside it. Vertices and material factors are unchanged.

Older Kenney exports put the mesh on a translated root node.
`seat_origin: true` sets that translation to zero so a prop at the origin
is the mesh. Vertices are not moved by hand.

Prefer an animated character when the pack has one. The walker plays the
clip named `run` / `jump` / `dance` when `walker.anim` says so, and otherwise
the Walk clip. A rig with no skin (Kenney Cube Pets: separate limb nodes)
is sampled as rigid parts on that same walker path.

Neon Cat uses Kenney Cube Pets `animal-cat.glb` (`run` / `walk` node clips).
That pack has no jump clip, and the Quaternius animal pack that does is a
Drive folder without a stable file URL, so the jump stays a position change
while `run` keeps playing. Do not substitute a paid or non-commercial cat.

## Converting scans: one master, derived web form (R2)

Photoreal scans (Poly Haven and similar) are converted with
`tools/convert_model.py` (Blender headless) — never with a per-game
one-off script. One run produces both forms from the same import:

- **Master GLB** — the canonical asset: normal / metallic-roughness /
  emissive chains kept, textures at (near-)source resolution, geometry
  at a generous budget. Masters live under `assets-masters/<game>/`
  (working-tree stock, never committed) and are retained permanently.
- **Web GLB** — derived in the same run: the game's triangle budget,
  textures downscaled per role (`web_albedo` / `web_normal` /
  `web_orm`). Cut resolution before dropping a map: a web GLB from
  this route always carries its normal and ORM maps. (An earlier
  pipeline stripped them for size; the renderer's PBR inputs then sat
  empty. Do not reintroduce a stripping converter.)

Web GLBs also carry **dual-encoded KTX2 base-colour variants** by
default (`ktx2=0` disables): after the export, `convert_model.py`
runs `tools/ktx2_variants.py`, which encodes each base-colour image
as BC7 and as ASTC 4x4 (full mip chains both) and declares the two
extra images in the material's extras (`kagra_ktx2.variants`). The
raster base colour itself is not touched — it is the RGBA fallback.
At load, `gltf_load` collects the variants (a non-identity
`baseColorFactor` disables them, because block data cannot be
tinted) and the renderer uploads the variant whose compression
family the device exposes — BC on desktop, ASTC on phones — falling
back to the decoded raster when neither exists, so no device
renders a converted mesh textureless. Decoded GPU texture memory
for a converted base colour is the block size (~1/4 of RGBA with
mips). The master never carries variants. The step needs `toktx`
(KTX-Software) and `bc7enc` (bc7enc_rdo) on the conversion machine;
when an encoder is missing the conversion still succeeds and the
RESULT line's `ktx2_variants` field reports the skip — check it
before shipping a web form that is supposed to carry variants.
Normal and ORM maps have no KTX2 slot yet; they still ship raster.

One web-only tuning knob: `orm_roughness_min=F` together with
`orm_roughness_min_materials=a,b,c` floors the roughness (the
metallic-roughness texture's G channel) at `F` for the named
materials in the web form only — the master is never floored. Each
scoped material gets its own copy of its ORM image, so textures
shared with unscoped materials stay untouched. Use it when a scan's
foliage reads too glossy / silvery in-engine (leaf and needle cards
whose source ORM sits far below the bark/rock range): floor the leaf
materials only, so the bark and rock relief the ORM was kept for
survives. Record the floor value and the material list in the
ledger notes of any conversion that uses it.

Two alpha knobs, both applied to master and web alike (the master
is the canonical asset and must carry what the web form carries):

- `alpha_materials=a,b,c` gives the named materials their real
  alpha back. Poly Haven ships a model's alpha as a separate
  grayscale map beside the diffuse (`<stem>_diff_1k.jpg` pairs with
  `<stem>_alpha_1k.jpg` in the source textures folder — download it
  with the rest of the source); the plain glTF references the
  diffuse JPG alone, so without this step the alpha is lost and the
  foliage renders (and shadow-casts) as solid dilated-green cards.
  The converter writes the alpha map into a PNG copy of the base
  colour (JPEG would drop the channel again at export) and
  re-authors the material as alpha clip at `alpha_cutoff`
  (default 0.5). Use it for cutout foliage — source MASK materials
  and BLEND foliage authored for cutout alike.
- `split_materials=a,b,c` splits the named materials' faces into a
  companion GLB (`<out_name>_foliage.glb`). A merged mesh carries
  one `alpha_cut` — the first non-zero part wins — so a tree whose
  opaque trunk precedes its leaf cards can never shadow as cards.
  The companion is its own mesh entry with its own sentinel; the
  pair shares the joined, recentred vertex space, so a kit
  recomposes the scan by placing both GLBs at the same transform
  and flags only the companion's props `shadow_alpha`.

Two loader facts the budgets must respect:

- A multi-primitive model's textures are atlased side by side at load
  (atlas width = first tile width × primitive count, wgpu cap 8192).
  The converter's RESULT line prints the primitive count and image
  inventory — keep `prims × web_albedo ≤ 8192`, lowering `web_albedo`
  for many-material models. Merging keeps each part's normal tile
  (`gltf_load.rs`), so multi-primitive scans are safe to ship as-is.
- The web form's decoded texture memory is the phone budget that
  matters, not the file size: count `width × height × 4` per image
  across the game's set when choosing caps.

Record both outputs in `assets/LEDGER.json` under the source pack
(master path + derived path, notes naming the converter and budgets)
and keep `python3 tools/asset_ledger.py check` at 0 errors.
