//! The `meta` block of `games/hop_beat_minimal.json` against the real HOP-BEAT spec:
//! every unlock and every run modifier must still be a valid game, the daily seed must
//! lay one fixed course, and a patch must only move what the kit allowed.

use kagra_shared::game_core::meta::{apply_patch, daily_seed, pick_modifier};
use kagra_shared::hop_beat::{Course, HopSpec};
use serde_json::Value;

fn read(rel: &str) -> Value {
    let path = format!("{}/../{rel}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")))
        .unwrap()
}

fn setup() -> Option<(Value, Vec<String>, Value)> {
    // hop_beat is an unpublished kit: its manifest is local-only (owner
    // ruling 2026-11-29) and absent from the public tree. Skip there.
    let manifest_path = format!(
        "{}/../games/hop_beat_minimal.json",
        env!("CARGO_MANIFEST_DIR")
    );
    if !std::path::Path::new(&manifest_path).exists() {
        return None;
    }
    let manifest = read("games/hop_beat_minimal.json");
    let world = read("kagra-shared/tests/fixtures/hop_beat_world.json");
    let meta = manifest["meta"].clone();
    let allow = meta["patchable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    Some((meta, allow, world["game"].clone()))
}

fn layout(game: &Value) -> String {
    let spec = HopSpec::from_value(game).unwrap();
    let mut c = Course::new(&spec);
    c.ensure(&spec, 400.0);
    format!("{:?}", c.obst)
}

#[test]
fn every_catalogue_item_and_modifier_is_a_valid_hop_beat_spec() {
    let Some((meta, allow, game)) = setup() else {
        return;
    };
    assert!(HopSpec::from_value(&game).is_ok());
    let mut seen = 0;
    for item in meta["catalog"].as_array().unwrap() {
        let patched = apply_patch(&game, &item["patch"], &allow);
        if item["price"] == 0 && item.get("requires").is_none() {
            // The default of a slot is the shipped game: equipping nothing changes nothing.
            assert_eq!(
                patched, game,
                "{}: a default must equal the shipped spec",
                item["id"]
            );
        } else {
            assert_ne!(patched, game, "{}: the patch must take effect", item["id"]);
        }
        let spec = HopSpec::from_value(&patched).unwrap_or_else(|e| panic!("{}: {e}", item["id"]));
        assert!(spec.course_problems().is_empty(), "{}", item["id"]);
        seen += 1;
    }
    for m in meta["modifiers"].as_array().unwrap() {
        let patched = apply_patch(&game, &m["patch"], &allow);
        assert_ne!(patched, game, "{}: the patch must take effect", m["id"]);
        let spec = HopSpec::from_value(&patched).unwrap_or_else(|e| panic!("{}: {e}", m["id"]));
        assert!(spec.course_problems().is_empty(), "{}", m["id"]);
        seen += 1;
    }
    assert!(seen >= 8);
}

#[test]
fn skins_change_the_look_and_never_the_rules() {
    let Some((meta, allow, game)) = setup() else {
        return;
    };
    let base = layout(&game);
    for item in meta["catalog"].as_array().unwrap() {
        let patched = apply_patch(&game, &item["patch"], &allow);
        assert_eq!(
            layout(&patched),
            base,
            "{}: a skin must not change the course",
            item["id"]
        );
        for key in [
            "audio", "judge", "music", "lives", "play", "revive", "enemies", "fall", "hero",
            "course",
        ] {
            assert_eq!(patched[key], game[key], "{}: {key}", item["id"]);
        }
    }
}

#[test]
fn the_daily_seed_lays_one_fixed_course_and_other_days_differ() {
    let Some((meta, allow, game)) = setup() else {
        return;
    };
    let mods = meta["modifiers"].as_array().unwrap();
    let day = 20751;
    let build = |d: i64| {
        let mut g = game.clone();
        let i = pick_modifier("hop_beat", d, mods.len()).unwrap();
        g = apply_patch(&g, &mods[i]["patch"], &allow);
        g["course"]["seed"] = Value::from(daily_seed("hop_beat", d));
        g
    };
    let a = layout(&build(day));
    assert_eq!(a, layout(&build(day)), "same day, same run");
    let distinct: std::collections::BTreeSet<String> =
        (0..30).map(|d| layout(&build(day + d))).collect();
    assert!(
        distinct.len() >= 25,
        "days should differ, got {} distinct of 30",
        distinct.len()
    );
}

#[test]
fn every_modifier_is_valid_for_every_day_of_a_year() {
    let Some((meta, allow, game)) = setup() else {
        return;
    };
    let mods = meta["modifiers"].as_array().unwrap();
    let mut used = std::collections::BTreeSet::new();
    for d in 20751..20751 + 366 {
        let i = pick_modifier("hop_beat", d, mods.len()).unwrap();
        used.insert(i);
        let mut g = apply_patch(&game, &mods[i]["patch"], &allow);
        g["course"]["seed"] = Value::from(daily_seed("hop_beat", d));
        let spec = HopSpec::from_value(&g).unwrap();
        assert!(spec.course_problems().is_empty());
    }
    assert_eq!(used.len(), mods.len(), "every modifier comes up in a year");
}

#[test]
fn a_patch_outside_the_allow_list_changes_nothing() {
    let Some((_, allow, game)) = setup() else {
        return;
    };
    let evil = serde_json::json!({"audio": {"master": 0}, "lives": {"count": 9}});
    assert_eq!(apply_patch(&game, &evil, &allow), game);
}

#[test]
fn only_cosmetics_scoring_and_pacing_are_patchable() {
    let Some((meta, allow, game)) = setup() else {
        return;
    };
    // Timing, sound, fairness and the enemy roster are never opened up (BPM stays fixed).
    for a in &allow {
        let top = a.split('.').next().unwrap();
        assert!(
            ["skin", "look", "course", "enemies"].contains(&top),
            "{a} must not be patchable"
        );
        assert!(
            !a.starts_with("music") && !a.contains("bpm") && !a.contains("types"),
            "{a}"
        );
    }
    // The enemy twist moves one number and leaves the roster and spacing alone.
    let party = meta["modifiers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "stomp_party")
        .expect("stomp_party");
    let patched = apply_patch(&game, &party["patch"], &allow);
    assert_eq!(patched["enemies"]["types"], game["enemies"]["types"]);
    assert_eq!(
        patched["enemies"]["rest_beats"],
        game["enemies"]["rest_beats"]
    );
    assert_eq!(
        patched["enemies"]["bounce_beats"],
        game["enemies"]["bounce_beats"]
    );
    assert!(patched["enemies"]["stomp_score"].as_u64() > game["enemies"]["stomp_score"].as_u64());
    assert_eq!(layout(&patched), layout(&game));
}

#[test]
fn every_hero_and_look_item_names_a_real_runtime_id() {
    use kagra_shared::hop_beat::{LOOK_PRESETS, SKINS};
    let Some((meta, _, _)) = setup() else { return };
    for item in meta["catalog"].as_array().unwrap() {
        let patch = &item["patch"];
        match item["slot"].as_str().unwrap() {
            "hero" => {
                let id = patch["skin"].as_str().expect("a hero item sets `skin`");
                assert!(SKINS.iter().any(|(n, _)| *n == id), "{id}");
            }
            "look" => {
                let id = patch["look"]["preset"]
                    .as_str()
                    .expect("a look item sets `look.preset`");
                assert!(LOOK_PRESETS.contains(&id), "{id}");
            }
            _ => {}
        }
    }
}
