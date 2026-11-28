# Blender headless conversion: glTF source -> KAGRA GLB pair
# (MASTER + WEB) with the full PBR texture chains KEPT.
#
# This is the standard asset-conversion route (renderer roadmap R2).
# It replaces the one-off converters that grew per game:
#   - fps-game5-work/dark-assets/convert.py     (stripped normal/ARM)
#   - garden-demo/assets-src/convert_full.py    (kept them, demo only)
#   - fps-game5-work/diet/decimate_hard.py      (iterated collapse)
# Their behaviours are unified here:
#
#   MASTER GLB  the canonical asset. Normal / metallic-roughness /
#               emissive chains kept, textures at (near-)source
#               resolution, geometry at a generous budget. Retained
#               forever; every other form derives from the source
#               through this script, never from another derived GLB.
#   WEB GLB     derived in the same run, from the same import: the
#               game's geometry budget, textures downscaled PER ROLE
#               (albedo / normal / ORM caps). Resolution is cut
#               before any map is dropped — a web GLB produced by
#               this script ALWAYS carries its normal and ORM maps.
#
# Usage:
#   blender -b --python tools/convert_model.py -- <slug> <src_root> \
#       <master_out_dir> <web_out_dir> [key=value ...]
#
#   <src_root>/<slug>/<slug>.gltf is the source (Poly Haven layout).
# Options:
#   web_tris=N       web geometry budget (iterated collapse decimation)
#   master_tris=N    master geometry budget (0 = undecimated, default)
#   web_albedo=N     web base-color cap px (default 1024)
#   web_normal=N     web normal cap px (default 512)
#   web_orm=N        web metallic-roughness cap px (default 256)
#   master_cap=N     master cap px for every role (default 2048)
#   jpeg_normal=1    re-encode web normal images as JPEG (data
#                    channels carry no meaningful alpha; default 1,
#                    0 = keep source format)
#   jpeg_orm=1       same for web ORM images (default 1)
#   web_jpeg_quality=Q  JPEG quality for those re-encodes (default 88)
#   pick1=1          keep only the variant nearest the origin
#                    (multi-variant packs: fir a/b/c, grass rows)
#   out_name=NAME    output file stem (default: the slug)
#   orm_roughness_min=F  WEB-form-only derivation tuning: floor the
#                    roughness (the metallic-roughness texture's G
#                    channel) at F (0..1, default 0 = off) for the
#                    materials named by orm_roughness_min_materials.
#                    The master is never floored — it stays the
#                    source-faithful canonical asset; the floor is a
#                    per-game look decision recorded in the ledger.
#                    Use it when a scan's foliage reads too glossy /
#                    silvery in-engine (needle and leaf cards whose
#                    source ORM sits far below the bark/rock range):
#                    floor the leaf materials only, so the bark and
#                    rock relief the ORM was kept for survives.
#   orm_roughness_min_materials=a,b,c  comma-separated material names
#                    (case-insensitive substring match) the floor
#                    applies to. Each scoped material gets its own
#                    copy of its ORM image, so a texture shared with
#                    an unscoped material is never floored through
#                    the back door. A material whose ORM image node
#                    also feeds a colour input is skipped (logged in
#                    the RESULT line) rather than floored.
#   alpha_materials=a,b,c  comma-separated material names
#                    (case-insensitive substring match) whose base
#                    colour gets its REAL alpha back. Poly Haven
#                    ships a model's alpha as a separate grayscale
#                    map next to the diffuse (`<stem>_diff_1k.jpg`
#                    pairs with `<stem>_alpha_1k.jpg`); the plain
#                    glTF download references the diffuse JPG alone,
#                    so the alpha dies unless it is recombined here.
#                    For each scoped material the converter finds
#                    the alpha file beside the base-colour image,
#                    writes it into a PNG copy of the base colour
#                    (alpha only survives in PNG — a JPEG albedo
#                    would drop it again at export), and re-authors
#                    the material as alpha CLIP at alpha_cutoff.
#                    Use it for cutout foliage (MASK in the source,
#                    or BLEND foliage that is authored for cutout):
#                    without it the cards render and cast shadows
#                    as solid dilated-green quads. Applies to BOTH
#                    forms — the master is the canonical asset and
#                    must carry the alpha too. A scoped material
#                    whose alpha file is missing is logged in the
#                    RESULT line and left untouched.
#   alpha_cutoff=F   the MASK cutoff for alpha_materials
#                    (default 0.5, Poly Haven's own clip value).
#   split_materials=a,b,c  comma-separated material names whose
#                    faces are split into a companion GLB
#                    (<out_name>_foliage.glb) at export, in BOTH
#                    forms. A merged mesh carries ONE alpha_cut —
#                    the first non-zero part wins — so a tree whose
#                    opaque trunk part precedes its leaf cards
#                    shadows as a solid blob no matter what the
#                    cards declare. Splitting gives the foliage
#                    its own mesh entry (and its own sentinel)
#                    while the parent GLB keeps the opaque parts;
#                    the pair shares the joined, recentred vertex
#                    space, so a kit recomposes the scan by placing
#                    both at the same transform.
#   ktx2=1           WEB form only (default 1; 0 disables): after the
#                    export, tools/ktx2_variants.py adds dual-encoded
#                    KTX2 base-colour variants (BC7 + ASTC 4x4, full
#                    mip chains) to the web GLB and declares them in
#                    each material's extras (`kagra_ktx2.variants`).
#                    The raster base colour stays in place as the
#                    RGBA fallback for devices with neither
#                    compression family; the master is never given
#                    variants (it is the canonical raster asset).
#                    Needs toktx + bc7enc on the machine (see
#                    ktx2_variants.py for discovery); when an encoder
#                    is missing the conversion still succeeds and the
#                    RESULT line's `ktx2_variants` field says what
#                    was skipped — check it before shipping a web
#                    form that is supposed to carry variants.
#
# Per-primitive rule: the renderer atlases a multi-primitive model's
# textures side by side (atlas width = first tile width x prim count,
# wgpu cap 8192). The RESULT line prints prims and the widest albedo,
# so the caller can check prims x albedo_width <= 8192 for the web
# form and lower web_albedo when it would overflow.
#
# Ledger: record BOTH outputs in assets/LEDGER.json under the source
# pack (master path + derived path, one line of notes naming this
# script and the budgets), then run tools/asset_ledger.py check.
import bpy, sys, os, json, shutil, subprocess
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:]
slug, src_root, master_dir, web_dir = argv[0], argv[1], argv[2], argv[3]
opts = {}
for a in argv[4:]:
    if "=" in a:
        k, v = a.split("=", 1)
        opts[k] = v


def oi(key, default):
    return int(opts.get(key, default))


def of(key, default):
    return float(opts.get(key, default))


WEB_TRIS = oi("web_tris", 0)
MASTER_TRIS = oi("master_tris", 0)
WEB_CAPS = {
    "albedo": oi("web_albedo", 1024),
    "normal": oi("web_normal", 512),
    "orm": oi("web_orm", 256),
    "emissive": oi("web_albedo", 1024),
}
MASTER_CAP = oi("master_cap", 2048)
JPEG_ROLES = {r for r, on in (("normal", oi("jpeg_normal", 1)),
                              ("orm", oi("jpeg_orm", 1))) if on}
JPEG_QUALITY = oi("web_jpeg_quality", 88)
PICK1 = opts.get("pick1", "") == "1"
OUT_NAME = opts.get("out_name", slug)
ORM_ROUGHNESS_MIN = of("orm_roughness_min", 0.0)
ORM_MIN_MATS = [t.strip().lower() for t in
                opts.get("orm_roughness_min_materials", "").split(",")
                if t.strip()]
ALPHA_MATS = [t.strip().lower() for t in
              opts.get("alpha_materials", "").split(",") if t.strip()]
ALPHA_CUTOFF = of("alpha_cutoff", 0.5)
SPLIT_MATS = [t.strip().lower() for t in
              opts.get("split_materials", "").split(",") if t.strip()]
KTX2 = oi("ktx2", 1)
SRC = os.path.join(src_root, slug, slug + ".gltf")

# Principled inputs whose texture chains survive, with the role each
# chain plays in the renderer's PBR inputs.
ROLE_INPUTS = [
    ("Base Color", "albedo"),
    ("Alpha", "albedo"),
    ("Normal", "normal"),
    ("Metallic", "orm"),
    ("Roughness", "orm"),
    ("Emission Color", "emissive"),
    ("Emission", "emissive"),
]


def image_roles():
    """Map each reachable texture image to the set of roles it feeds.
    Unreachable TEX_IMAGE nodes are pruned (they never export)."""
    roles = {}
    for mat in bpy.data.materials:
        if not mat or not mat.use_nodes:
            continue
        nt = mat.node_tree
        princ = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if not princ:
            continue
        keep = {princ}
        for inp_name, role in ROLE_INPUTS:
            inp = princ.inputs.get(inp_name)
            if not inp or not inp.is_linked:
                continue
            stack = [inp.links[0].from_node]
            while stack:
                n = stack.pop()
                if n in keep and n.type != "TEX_IMAGE":
                    continue
                keep.add(n)
                if n.type == "TEX_IMAGE" and n.image:
                    roles.setdefault(n.image, set()).add(role)
                for i2 in n.inputs:
                    if i2.is_linked:
                        stack.append(i2.links[0].from_node)
        for n in list(nt.nodes):
            if n.type == "TEX_IMAGE" and n not in keep:
                nt.nodes.remove(n)
    return roles


def _upstream_tex_nodes(princ, input_names):
    """TEX_IMAGE nodes reachable upstream of the named Principled
    inputs (through Separate Color / Mix / etc.)."""
    found, stack = [], []
    for name in input_names:
        inp = princ.inputs.get(name)
        if inp and inp.is_linked:
            stack.append(inp.links[0].from_node)
    seen = set()
    while stack:
        n = stack.pop()
        if n in seen:
            continue
        seen.add(n)
        if n.type == "TEX_IMAGE" and n.image and n not in found:
            found.append(n)
        for i2 in n.inputs:
            if i2.is_linked:
                stack.append(i2.links[0].from_node)
    return found


def prepare_orm_floor():
    """Duplicate the ORM image of every material in the
    orm_roughness_min scope so the floor can be applied per material
    without touching shared textures. Returns (images, floored,
    skipped): the dedicated image copies to floor after the scale
    pass, the material names floored, and the names skipped because
    their ORM node also feeds a colour input."""
    images, floored, skipped = [], [], []
    if ORM_ROUGHNESS_MIN <= 0 or not ORM_MIN_MATS:
        return images, floored, skipped
    for mat in bpy.data.materials:
        if not mat or not mat.use_nodes:
            continue
        if not any(t in mat.name.lower() for t in ORM_MIN_MATS):
            continue
        princ = next((n for n in mat.node_tree.nodes
                      if n.type == "BSDF_PRINCIPLED"), None)
        if not princ:
            continue
        orm_nodes = _upstream_tex_nodes(princ, ("Roughness", "Metallic"))
        if not orm_nodes:
            continue
        colour_nodes = _upstream_tex_nodes(
            princ, ("Base Color", "Alpha", "Emission Color", "Emission"))
        if any(n in colour_nodes for n in orm_nodes):
            skipped.append(mat.name)
            continue
        for n in orm_nodes:
            dup = n.image.copy()
            dup.name = n.image.name + "_ormfloor"
            n.image = dup
            if dup not in images:
                images.append(dup)
        floored.append(mat.name)
    return images, floored, skipped


def apply_orm_floor(images):
    """Floor the G (roughness) channel of each prepared ORM image
    copy at ORM_ROUGHNESS_MIN. Runs after the scale pass, so it walks
    the final web-resolution pixels."""
    from array import array
    for img in images:
        px = array("f", [0.0]) * (img.size[0] * img.size[1] * 4)
        img.pixels.foreach_get(px)
        floor = ORM_ROUGHNESS_MIN
        for i in range(1, len(px), 4):
            if px[i] < floor:
                px[i] = floor
        img.pixels.foreach_set(px)
        img.update()
        if img.packed_file:
            try:
                img.pack()
            except Exception:
                pass


def _alpha_path_for(image):
    """The Poly Haven alpha map beside a base-colour image file:
    `<stem>_diff_<res>.jpg` pairs with `<stem>_alpha_<res>.jpg`
    in the same directory. None when the naming does not match or
    the file is not there."""
    path = bpy.path.abspath(image.filepath) if image.filepath else ""
    if not path:
        return None
    directory, name = os.path.split(path)
    if "_diff_" not in name:
        return None
    candidate = os.path.join(directory, name.replace("_diff_", "_alpha_"))
    return candidate if os.path.exists(candidate) else None


def _combined_with_alpha(base, alpha_img):
    """A fresh PNG image holding `base`'s colour and `alpha_img`'s
    luminance as its alpha channel. It must be a NEW image, not a
    copy of the base: a copy of a JPEG-loaded image still reports
    3 channels, and the glTF exporter fills exactly `image.channels`
    channels from a texture used whole — the alpha would be
    silently dropped at export. A generated image reports 4.
    Packed from live pixels, so it survives the role pass like any
    other texture."""
    from array import array
    if tuple(alpha_img.size) != tuple(base.size):
        alpha_img.scale(base.size[0], base.size[1])
    combo = bpy.data.images.new(base.name + "_alpha",
                                base.size[0], base.size[1], alpha=True)
    combo.file_format = "PNG"
    combo.alpha_mode = "STRAIGHT"
    try:
        combo.colorspace_settings.name = base.colorspace_settings.name
    except Exception:
        pass
    n = base.size[0] * base.size[1] * 4
    bp = array("f", [0.0]) * n
    base.pixels.foreach_get(bp)
    ap = array("f", [0.0]) * n
    alpha_img.pixels.foreach_get(ap)
    for i in range(0, n, 4):
        bp[i + 3] = ap[i]
    combo.pixels.foreach_set(bp)
    combo.update()
    combo.pack()
    return combo


def _wire_alpha_clip(mat, tex_node):
    """Rebuild the Principled Alpha input as
    tex.Alpha -> [Math clip] -> Principled.Alpha.

    Blender 5.x's glTF exporter derives alphaMode from the NODE
    TREE, not from material blend settings: it recognises a clip
    pattern (a ROUND node, or a GREATER_THAN against a constant)
    between the texture and the Alpha socket and emits MASK with
    that cutoff; a plain texture connection emits BLEND. (The
    importer builds the same pattern for MASK sources, which is
    why Poly Haven's MASK materials round-trip and its BLEND
    ones stay BLEND without this.)"""
    tree = mat.node_tree
    princ = next((n for n in tree.nodes
                  if n.type == "BSDF_PRINCIPLED"), None)
    if princ is None or "Alpha" not in princ.inputs:
        return
    alpha_inp = princ.inputs["Alpha"]
    for link in list(alpha_inp.links):
        tree.links.remove(link)
    clip = tree.nodes.new("ShaderNodeMath")
    if abs(ALPHA_CUTOFF - 0.5) < 1e-9:
        clip.operation = "ROUND"
    else:
        clip.operation = "GREATER_THAN"
        clip.inputs[1].default_value = ALPHA_CUTOFF
    tree.links.new(tex_node.outputs["Alpha"], clip.inputs[0])
    tree.links.new(clip.outputs["Value"], alpha_inp)


def prepare_alpha():
    """Recombine the real alpha into the scoped materials' base
    colour and re-author them as alpha CLIP. Returns (combined,
    missing): material names whose alpha was recombined, and
    scoped materials left untouched because no alpha file was
    found beside their base colour."""
    combined, missing = [], []
    if not ALPHA_MATS:
        return combined, missing
    combo_by_image = {}
    for mat in bpy.data.materials:
        if not mat or not mat.use_nodes:
            continue
        if not any(t in mat.name.lower() for t in ALPHA_MATS):
            continue
        princ = next((n for n in mat.node_tree.nodes
                      if n.type == "BSDF_PRINCIPLED"), None)
        if not princ:
            continue
        nodes = _upstream_tex_nodes(princ, ("Base Color",))
        done = False
        for n in nodes:
            img = n.image
            if img in combo_by_image:
                n.image = combo_by_image[img]
                done = True
                continue
            alpha_path = _alpha_path_for(img)
            if not alpha_path:
                continue
            alpha_img = bpy.data.images.load(alpha_path)
            alpha_img.colorspace_settings.name = "Non-Color"
            combo = _combined_with_alpha(img, alpha_img)
            combo_by_image[img] = combo
            n.image = combo
            done = True
        if not done:
            missing.append(mat.name)
            continue
        # Re-author as alpha clip at the cutoff (the source MASK
        # value; BLEND foliage from these scans is authored for
        # cutout). The exporter reads the clip from the node
        # pattern, so wire one; DITHERED keeps Blender's own
        # viewport/render on the same hashed-clip behaviour.
        if hasattr(mat, "surface_render_method"):
            mat.surface_render_method = "DITHERED"
        _wire_alpha_clip(mat, nodes[0])
        combined.append(mat.name)
    return combined, missing


def split_companion(ob):
    """Separate the SPLIT_MATS faces of the joined object into a
    companion object. Runs after the recentre, so both objects
    share the baked vertex space and a kit recomposes the scan by
    placing the pair at one transform. Returns the companion
    object, or None when nothing (or everything) matched."""
    if not SPLIT_MATS or ob is None or ob.data is None:
        return None
    idxs = [i for i, m in enumerate(ob.data.materials)
            if m and any(t in m.name.lower() for t in SPLIT_MATS)]
    if not idxs:
        return None
    # Guard: never split away the whole mesh (a single-material
    # model belongs in one GLB) or an empty share.
    ob.data.calc_loop_triangles()
    total = len(ob.data.loop_triangles)
    slot_tris = sum(1 for tri in ob.data.loop_triangles
                    if tri.material_index in idxs)
    if slot_tris == 0 or slot_tris >= total:
        return None
    bpy.context.view_layer.objects.active = ob
    ob.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="DESELECT")
    for i in idxs:
        ob.active_material_index = i
        bpy.ops.object.material_slot_select()
    bpy.ops.mesh.separate(type="SELECTED")
    bpy.ops.object.mode_set(mode="OBJECT")
    others = [o for o in bpy.context.selected_objects if o != ob]
    return others[0] if others else None


def apply_ktx2_variants(paths):
    """Post-process exported WEB GLBs with tools/ktx2_variants.py
    (dual-encoded KTX2 base-colour variants; the raster stays as the
    fallback). Runs under the system Python — Blender's own Python
    has no Pillow and no encoder tooling contract. Returns a summary
    dict for the RESULT line; never raises, because a missing
    encoder must not kill a conversion that otherwise succeeded —
    but the summary says plainly when variants were skipped."""
    tool = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                        "ktx2_variants.py")
    py = os.environ.get("KAGRA_PYTHON") or shutil.which("python3") \
        or shutil.which("python")
    if not py:
        return {"skipped": "no system python found"}
    summary = {}
    for path in paths:
        try:
            proc = subprocess.run([py, tool, path], capture_output=True,
                                  text=True, timeout=3600)
            line = next((l for l in proc.stdout.splitlines()
                         if l.startswith("KTX2_VARIANTS ")), None)
            if proc.returncode != 0 or line is None:
                summary[os.path.basename(path)] = {
                    "error": (proc.stderr or proc.stdout).strip()[-300:]}
            else:
                summary[os.path.basename(path)] = json.loads(
                    line[len("KTX2_VARIANTS "):])
        except Exception as e:  # timeout, spawn failure, ...
            summary[os.path.basename(path)] = {"error": str(e)[-300:]}
    return summary


def tri_count(ob):
    ob.data.calc_loop_triangles()
    return len(ob.data.loop_triangles)


def collapse_to(ob, target):
    """Stepwise collapse decimation. Each pass removes at most
    ~45% of the current mesh (ratio >= 0.55): a single aggressive
    collapse (ratio 0.02-0.1) overshoots badly on scan foliage —
    the fir and island trees landed at a fraction of their budgets
    that way — while small steps track the budget, which is also
    why the FPS diet's fir rescue walked the ratio down gradually.
    Ends at the budget, at the mesh's non-manifold stall floor
    (some shells stop collapsing entirely), or after 24 passes."""
    total = tri_count(ob)
    if not target or total <= target:
        return total
    stalls = 0
    for _ in range(24):
        if total <= target:
            break
        ratio = max(0.55, (target / total) * 0.98)
        mod = ob.modifiers.new("dec", "DECIMATE")
        mod.ratio = ratio
        mod.use_collapse_triangulate = True
        bpy.context.view_layer.objects.active = ob
        ob.select_set(True)
        bpy.ops.object.modifier_apply(modifier=mod.name)
        new_total = tri_count(ob)
        if new_total >= total:
            stalls += 1
            if stalls >= 2:
                total = new_total
                break
        else:
            stalls = 0
        total = new_total
    return total


def build(profile, caps, tris_budget, out_dir, jpeg):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=SRC)
    for ob in list(bpy.data.objects):
        if ob.type != "MESH":
            bpy.data.objects.remove(ob, do_unlink=True)

    if PICK1:
        def centre_xz(ob):
            cs = [ob.matrix_world @ Vector(c) for c in ob.bound_box]
            cx = sum(c.x for c in cs) / len(cs)
            cz = sum(c.z for c in cs) / len(cs)
            return cx * cx + cz * cz

        meshes_now = [ob for ob in bpy.data.objects if ob.type == "MESH"]
        if len(meshes_now) > 1:
            keep = min(meshes_now, key=centre_xz)
            for ob in meshes_now:
                if ob is not keep:
                    bpy.data.objects.remove(ob, do_unlink=True)

    # Both forms: recombine the scoped materials' real alpha
    # BEFORE the role pass, so the combined PNG is scaled /
    # packed like any other albedo. The master carries the alpha
    # too — it is the canonical asset, not a stripped one.
    alpha_combined, alpha_missing = prepare_alpha()

    # Web form only: give the roughness-floored materials their own
    # ORM image copies BEFORE the role pass, so the copies are
    # scaled / re-encoded / packed like any other texture. The
    # master build never floors (canonical, source-faithful).
    floor_images, floored_mats, floor_skipped = [], [], []
    if profile == "web":
        floor_images, floored_mats, floor_skipped = prepare_orm_floor()

    roles = image_roles()
    inventory = []
    for img, rset in roles.items():
        cap = max(caps[r] for r in rset)
        w, h = img.size
        if max(w, h) > cap and max(w, h) > 0:
            k = cap / max(w, h)
            img.scale(max(1, int(w * k)), max(1, int(h * k)))
            w, h = img.size
        # JPEG re-encode only when every role the image plays is a
        # data channel (normals / ORM carry no meaningful alpha).
        if jpeg and rset and rset <= jpeg:
            img.file_format = "JPEG"
        img.pack()
        inventory.append({
            "roles": sorted(rset), "size": [int(w), int(h)],
            "format": img.file_format,
        })

    if floor_images:
        apply_orm_floor(floor_images)

    meshes = [ob for ob in bpy.data.objects if ob.type == "MESH"]
    native_h = 0.0
    if meshes:
        mins = Vector((1e18,) * 3)
        maxs = Vector((-1e18,) * 3)
        for ob in meshes:
            for c in ob.bound_box:
                w = ob.matrix_world @ Vector(c)
                mins = Vector(map(min, mins, w))
                maxs = Vector(map(max, maxs, w))
        native_h = maxs.z - mins.z

    bpy.ops.object.select_all(action="SELECT")
    if meshes:
        bpy.context.view_layer.objects.active = meshes[0]
        if len(meshes) > 1:
            bpy.ops.object.join()
    ob = bpy.context.view_layer.objects.active

    total = collapse_to(ob, tris_budget) if ob else 0

    if ob:
        mins = Vector((1e18,) * 3)
        maxs = Vector((-1e18,) * 3)
        for c in ob.bound_box:
            w = ob.matrix_world @ Vector(c)
            mins = Vector(map(min, mins, w))
            maxs = Vector(map(max, maxs, w))
        centre = (mins + maxs) / 2
        ob.location.x -= centre.x
        ob.location.y -= centre.y
        ob.location.z -= mins.z
        bpy.ops.object.transform_apply(location=True, rotation=False, scale=False)

    # Material slots after a join map 1:1 to glTF primitives for
    # these sources; count the non-empty slots.
    prims = 1
    if ob and ob.data:
        prims = max(1, sum(1 for m in ob.data.materials if m is not None))
    os.makedirs(out_dir, exist_ok=True)
    out = os.path.join(out_dir, OUT_NAME + ".glb")
    # The split runs after the recentre: the companion object
    # shares the joined object's baked vertex space.
    companion = split_companion(ob) if ob else None
    if companion is not None:
        def export_only(target, out_path):
            bpy.ops.object.select_all(action="DESELECT")
            target.select_set(True)
            bpy.context.view_layer.objects.active = target
            bpy.ops.export_scene.gltf(
                filepath=out_path, export_format="GLB",
                export_apply=True, export_yup=True,
                export_image_format="AUTO",
                export_image_quality=JPEG_QUALITY,
                use_selection=True)

        export_only(ob, out)
        comp_out = os.path.join(out_dir, OUT_NAME + "_foliage.glb")
        export_only(companion, comp_out)
    else:
        comp_out = None
        bpy.ops.export_scene.gltf(filepath=out, export_format="GLB",
                                  export_apply=True, export_yup=True,
                                  export_image_format="AUTO",
                                  export_image_quality=JPEG_QUALITY)
    ktx2_summary = None
    if profile == "web" and KTX2:
        targets = [out] + ([comp_out] if comp_out else [])
        ktx2_summary = apply_ktx2_variants(targets)
    result = {
        "slug": slug, "profile": profile, "native_h": round(native_h, 3),
        "tris": total, "prims": prims,
        "out_mb": round(os.path.getsize(out) / 1e6, 2),
        "images": inventory,
    }
    if ktx2_summary is not None:
        result["ktx2_variants"] = ktx2_summary
    if floored_mats or floor_skipped:
        result["orm_floor"] = ORM_ROUGHNESS_MIN
        result["orm_floored"] = floored_mats
        result["orm_floor_skipped"] = floor_skipped
    if alpha_combined or alpha_missing:
        result["alpha_combined"] = alpha_combined
        result["alpha_missing"] = alpha_missing
    if companion is not None:
        result["split_companion"] = {
            "file": os.path.basename(comp_out),
            "tris": tri_count(companion),
            "prims": max(1, sum(1 for m in companion.data.materials
                                if m is not None)),
            "out_mb": round(os.path.getsize(comp_out) / 1e6, 2),
        }
    print("RESULT " + json.dumps(result))


build("master", {r: MASTER_CAP for r in ("albedo", "normal", "orm", "emissive")},
      MASTER_TRIS, master_dir, None)
build("web", WEB_CAPS, WEB_TRIS, web_dir, JPEG_ROLES)
print("CONVERT_MODEL_DONE " + slug)
