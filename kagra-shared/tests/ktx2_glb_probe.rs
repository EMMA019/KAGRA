//! Pilot probe for KTX2-converted GLBs (env-gated, like the
//! spike's `glb_ktx2_probe`): point `KAGRA_KTX2_PROBE_DIR` at a
//! directory of `.glb` files — typically the output of
//! `tools/ktx2_variants.py` — and every file must load through the
//! engine's own `mesh_from_glb`, with its declared KTX2 variants
//! and RGBA fallback reported per file. Without the env var the
//! test is a no-op, so CI stays asset-free.
//!
//! Run: `KAGRA_KTX2_PROBE_DIR=/path/to/glbs cargo test -p
//! kagra-shared --test ktx2_glb_probe -- --nocapture`

#[test]
fn converted_glbs_load_with_variants_and_fallback() {
    let Ok(dir) = std::env::var("KAGRA_KTX2_PROBE_DIR") else {
        eprintln!("KAGRA_KTX2_PROBE_DIR unset; skipping pilot probe");
        return;
    };
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .expect("probe dir readable")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "glb"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no .glb files in {dir}");
    let mut with_variants = 0usize;
    for path in &paths {
        let bytes = std::fs::read(path).expect("glb readable");
        let mesh = kagra_shared::gltf_load::mesh_from_glb(&bytes)
            .unwrap_or_else(|e| panic!("{} failed to load: {e}", path.display()));
        let families: Vec<String> = mesh
            .albedo_ktx
            .images
            .iter()
            .map(|i| format!("{:?}/{}lv", i.family(), i.levels.len()))
            .collect();
        if !mesh.albedo_ktx.is_empty() {
            with_variants += 1;
            assert!(
                mesh.albedo.is_some(),
                "{}: variants present but the RGBA fallback is missing",
                path.display()
            );
        }
        eprintln!(
            "{}: variants [{}], fallback {}",
            path.file_name().unwrap().to_string_lossy(),
            families.join(", "),
            if mesh.albedo.is_some() { "yes" } else { "no" },
        );
    }
    eprintln!("{with_variants}/{} files carry KTX2 variants", paths.len());
    assert!(with_variants > 0, "no converted GLB carried variants");
}
