//! KAGRA shared library — desktop / Wasm / Android / iOS 共通コア。
//!
//! - 入力: PointerEvent / VirtualPad / DriveInput（`docs/schemas/input_events.json` と同期）
//! - セッション: 画面サイズ・ポーズ・フレームカウンタ
//! - シーン: 描画内容の記述（2D も 3D も GPU 非依存なのでテストできる）
//! - 車両: 自転車モデルの運動と追従カメラ（純関数）
//! - 描画: wgpu 3D + 2D HUD（feature = "render"）
//! - FFI: C ABI（`ffi`）と任意の wasm-bindgen（feature = "wasm"）

pub mod action;
pub mod action2d;
pub mod anim_mixer;
pub mod assets;
pub mod atmosphere;
pub mod audio;
pub mod audio_plan;
pub mod card;
pub mod city_action;
pub mod collectathon;
pub mod collide;
pub mod constraint;
pub mod cook;
pub mod crate_tower;
pub mod creature_tamer;
pub mod diamond_days;
pub mod driving;
pub mod engine_lab;
pub mod ffi;
pub mod fight;
pub mod first_person;
pub mod fish;
pub mod fishcook;
pub mod flow;
pub mod font;
pub mod forest_fps;
pub mod forest_fps_dark;
pub mod forest_obby;
pub mod fps;
pub mod game;
pub mod game_core;
pub mod game_spec;
pub mod garden_demo;
pub mod genre_session;
pub mod gesture;
pub mod gltf_load;
pub mod glyph_symbols;
pub mod grade;
pub mod hop_anim;
pub mod hop_beat;
pub mod hop_beat_measure;
pub mod hot;
pub mod hud_art;
pub mod hud_kit;
pub mod hud_lint;
pub mod image2d;
pub mod input;
pub mod juice;
pub mod kit_host;
pub mod ktx_image;
pub mod lantern_watch;
pub mod lookat;
pub mod map;
pub mod mission;
pub mod mixamo;
pub mod mixer;
pub mod moonlit_tactics;
pub mod morph;
pub mod neon_cat;
pub mod neon_fx_spec;
pub mod neon_missions;
pub mod neon_run;
pub mod netplay;
pub mod novel;
#[cfg(feature = "physics")]
pub mod physics;
pub mod platformer;
pub mod playback;
pub mod playtest;
pub mod profile;
pub mod puzzle;
pub mod puzzle_board;
pub mod quality;
pub mod race;
pub mod raster2d;
pub mod rhythm;
pub mod rhythm_chart;
pub mod road;
pub mod rpg;
pub mod save;
pub mod scene;
pub mod scene3d;
pub mod session;
pub mod sfx;
pub mod shop;
pub mod sim;
pub mod sleeve;
pub mod sports;
pub mod spring;
pub mod sprite;
pub mod starter;
pub mod stealth;
pub mod strokes;
pub mod survival;
pub mod survivor_arena;
pub mod survivor_content;
pub mod td;
pub mod text;
pub mod traffic;
pub mod ui;
pub mod vector;
pub mod vehicle;
pub mod world;
pub mod world_doc;
pub mod world_play;
pub mod world_survivor;

#[cfg(feature = "render")]
pub mod render;

#[cfg(feature = "python")]
pub mod py;
pub mod sky_vista;
pub mod station_escape;
pub mod synty_cast;

#[cfg(feature = "wasm")]
pub mod wasm;

pub use assets::{resolve_alias, AssetKind};
pub use audio::AudioLevels;
pub use collectathon::{
    CollectathonScene, IsleGame, WalkInput, GAME_ID as ISLE_GAME_ID, GAME_TITLE as ISLE_GAME_TITLE,
};
pub use collide::Obb2;
pub use driving::{DrivingScene, MeshIds, MeshSet};
pub use font::TextRaster;
pub use game::{DemoGame, GamePhase, GAME_ID, GAME_TITLE};
pub use genre_session::{
    ActionSession, CardSession, FightSession, FishCookSession, FpsSession, GenreSession,
    GenreSessionError, NovelSession, PlatformerSession, PuzzlePadSession, RaceSession,
    RhythmSession, RpgSession, ShopSession, SportsSession, StealthSession, SurvivalSession,
    TdSession,
};
pub use gltf_load::{
    mesh_from_embedded_gltf, mesh_from_glb, mesh_from_gltf_json, sample_skinned,
    skinned_from_embedded_gltf, skinned_from_glb, walk_skinned_gltf, walk_skinned_vrm,
};
pub use input::{KeyEvent, PointerEvent, PointerPhase, VirtualPad};
pub use map::{MapBuilding, MapEdge, RoadNetwork, DEMO_CITY_JSON, SHIBUYA_DEMO_JSON};
pub use mission::{Mission, MissionPhase};
pub use netplay::{fixed_dt, Lockstep, NetMessage, WireInput, PROTO_VERSION};
pub use profile::{splice_profile, watch_paths, FrameProfile};
pub use road::{LodLevel, RoadChunk, RoadFrame, RoadPath, RoadStreamer};
pub use save::{SaveGame, Settings};
pub use scene::{DemoScene, DrawList, Quad, TextAlign, TextQuad};
pub use scene3d::{
    screen_basis, screen_left, screen_left_xyz, screen_right, screen_right_xyz, wish_world_xz,
    Aabb, AlbedoRgba, Camera, Frustum, Instance, LocalLight, Material, MeshData, MeshId,
    RenderStats, Scene3D, Vertex3,
};
pub use session::{FrameStats, SharedSession};
pub use traffic::{TrafficCar, TrafficSystem};
pub use ui::{PauseMenu, UiAction, UiMode};
pub use vehicle::{ChaseCamera, DriveInput, Truck, TruckSpec};
pub use world_doc::{
    compile_meshes, WorldCamera, WorldDoc, WorldHeightfield, WorldLight, WorldProp,
    WorldTerrainTile, WorldWalker, WORLD_DUMP_VERSION,
};
pub use world_play::WorldPlay;

#[cfg(feature = "render")]
pub use render::{render_world_doc, render_world_doc_with_hud, Renderer, SurfaceSource};

/// セマンティックバージョン（ネイティブ／Wasm 双方で照会可能）。
pub const KAGRA_SHARED_VERSION: &str = env!("CARGO_PKG_VERSION");
