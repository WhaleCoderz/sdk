//! The SDK builds on one Bevy, written with its version; a library takes it
//! as `bevy` alone, without its default features, so the game picks them.

use std::collections::BTreeMap;

use toml::Value;

use crate::manifests::manifests;
use crate::{Files, assert_clean, library_of, planted, repository};

/// The feature items that turn Bevy's default features back on.
const DEFAULTS: [&str; 2] = ["bevy/default", "bevy?/default"];

fn bevy_problems(files: &Files) -> Vec<String> {
    let (manifests, mut out) = manifests(files);
    let mut versions = BTreeMap::<&str, Vec<String>>::new();
    for manifest in &manifests {
        let in_library = library_of(manifest.path).is_some();
        for dependency in manifest.dependencies() {
            let name = dependency.name();
            let at = dependency.at(manifest);
            if in_library && name.starts_with("bevy_") {
                out.push(format!(
                    "{at}: a library takes Bevy only as `bevy`, so one version and the game's features hold"
                ));
            }
            if name != "bevy" {
                continue;
            }
            match dependency.version() {
                Some(version) => versions.entry(version).or_default().push(at.clone()),
                None => out.push(format!("{at}: bevy needs a version")),
            }
            let defaults_off = dependency.field("default-features") == Some(&Value::Boolean(false));
            let asks_defaults = dependency
                .field("features")
                .and_then(Value::as_array)
                .is_some_and(|features| features.iter().any(|f| f.as_str() == Some("default")));
            if in_library && (!defaults_off || asks_defaults) {
                out.push(format!(
                    "{at}: a library takes bevy with default-features = false"
                ));
            }
        }
        let features = manifest.section("features").into_iter().flatten();
        for (feature, items) in features {
            let items = items.as_array().into_iter().flatten();
            if in_library
                && items
                    .filter_map(Value::as_str)
                    .any(|i| DEFAULTS.contains(&i))
            {
                out.push(format!(
                    "{}: feature `{feature}` turns on Bevy's defaults; the game picks them",
                    manifest.path
                ));
            }
        }
    }
    if versions.len() > 1 {
        let all: Vec<_> = versions.keys().collect();
        for (version, places) in &versions {
            for place in places {
                out.push(format!(
                    "{place}: bevy \"{version}\", while the SDK uses {all:?}: one Bevy for all"
                ));
            }
        }
    }
    out
}

#[test]
fn the_sdk_builds_on_one_bevy_without_its_default_features() {
    let lib = |deps: &str| {
        (
            "whale-x/Cargo.toml".to_string(),
            format!("[package]\nname = \"whale-x\"\n{deps}"),
        )
    };
    let example = |bevy: &str| {
        (
            "examples/demo/Cargo.toml".to_string(),
            format!("[package]\nname = \"demo\"\n[dependencies]\nbevy = {bevy}\n"),
        )
    };
    let good = "[dependencies]\nbevy = { version = \"0.19.1\", default-features = false, optional = true }\n[features]\nbevy = [\"dep:bevy\"]\n";
    assert_clean(bevy_problems(&[lib(good), example("\"0.19.1\"")]));
    // The library's default features on, three ways.
    assert_eq!(
        bevy_problems(&[lib("[dependencies]\nbevy = { version = \"0.19.1\" }\n")]).len(),
        1
    );
    assert_eq!(
        bevy_problems(&[lib("[dependencies]\nbevy = \"0.19.1\"\n")]).len(),
        1
    );
    let asked = "[dependencies]\nbevy = { version = \"0.19.1\", default-features = false, features = [\"default\"] }\n";
    assert_eq!(bevy_problems(&[lib(asked)]).len(), 1);
    let feature = format!("{good}full = [\"bevy?/default\"]\n");
    assert_eq!(bevy_problems(&[lib(&feature)]).len(), 1);
    // A Bevy crate taken apart from `bevy`.
    let part = "[dependencies]\nbevy_ecs = { version = \"0.18\", default-features = false }\n";
    assert_eq!(bevy_problems(&[lib(part)]).len(), 1);
    // Two Bevys: each place is named.
    assert_eq!(bevy_problems(&[lib(good), example("\"0.18\"")]).len(), 2);
    // No version.
    let git =
        "[dependencies]\nbevy = { git = \"https://example.com/bevy\", default-features = false }\n";
    assert_eq!(bevy_problems(&[lib(git)]).len(), 1);
    // An example is a game: it may take Bevy as it likes, in the one version.
    let crate_part = planted(&[(
        "examples/demo/Cargo.toml",
        "[dependencies]\nbevy_ecs = \"0.19.1\"\n",
    )]);
    assert_clean(bevy_problems(&crate_part));
    assert_clean(bevy_problems(&repository()));
}
