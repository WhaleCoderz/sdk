//! The Cargo manifests: what a library depends on, one Bevy without its
//! default features, versions written in each crate and the metadata.

use toml::{Table, Value};

use crate::{Files, assert_clean, library_of, planted, repository};

/// A parsed `Cargo.toml`.
pub struct Manifest<'p> {
    pub path: &'p str,
    table: Table,
}

/// One entry of a dependency table.
struct Dependency<'t> {
    /// The table it sits in, such as `dependencies` or
    /// `target.cfg(target_os = "android").dependencies`.
    table: String,
    key: &'t str,
    spec: &'t Value,
}

const DEPENDENCY_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

impl<'p> Manifest<'p> {
    pub fn parse(path: &'p str, text: &str) -> Result<Self, String> {
        text.parse::<Table>()
            .map(|table| Self { path, table })
            .map_err(|err| format!("{path}: not a valid manifest: {err}"))
    }

    fn get(&self, table: &str, key: &str) -> Option<&Value> {
        self.table.get(table)?.as_table()?.get(key)
    }

    pub fn package_name(&self) -> Option<&str> {
        self.get("package", "name")?.as_str()
    }

    /// Every dependency, the target-specific ones included.
    fn dependencies(&self) -> Vec<Dependency<'_>> {
        fn take<'t>(prefix: &str, owner: &'t Table, out: &mut Vec<Dependency<'t>>) {
            for name in DEPENDENCY_TABLES {
                let Some(entries) = owner.get(name).and_then(Value::as_table) else {
                    continue;
                };
                for (key, spec) in entries {
                    let table = format!("{prefix}{name}");
                    out.push(Dependency { table, key, spec });
                }
            }
        }
        let mut out = Vec::new();
        take("", &self.table, &mut out);
        if let Some(targets) = self.table.get("target").and_then(Value::as_table) {
            for (cfg, owner) in targets {
                if let Some(owner) = owner.as_table() {
                    take(&format!("target.{cfg}."), owner, &mut out);
                }
            }
        }
        out
    }

    /// The folder of the manifest, from the root (empty at the root).
    fn dir(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(dir, _)| dir)
    }
}

impl<'t> Dependency<'t> {
    fn field(&self, name: &str) -> Option<&'t Value> {
        self.spec.as_table()?.get(name)
    }

    /// The crate it names: its `package` when renamed, else its key.
    fn name(&self) -> &'t str {
        self.field("package")
            .and_then(Value::as_str)
            .unwrap_or(self.key)
    }

    fn version(&self) -> Option<&'t str> {
        match self.spec {
            Value::String(version) => Some(version),
            _ => self.field("version")?.as_str(),
        }
    }

    fn path(&self) -> Option<&'t str> {
        self.field("path")?.as_str()
    }

    fn at(&self, manifest: &Manifest) -> String {
        format!("{}: [{}] {}", manifest.path, self.table, self.key)
    }
}

/// Every manifest of the files, parsed; one that does not parse is a
/// problem of its own.
fn manifests(files: &Files) -> (Vec<Manifest<'_>>, Vec<String>) {
    let (mut parsed, mut problems) = (Vec::new(), Vec::new());
    for (path, text) in files {
        if path == "Cargo.toml" || path.ends_with("/Cargo.toml") {
            match Manifest::parse(path, text) {
                Ok(manifest) => parsed.push(manifest),
                Err(problem) => problems.push(problem),
            }
        }
    }
    (parsed, problems)
}

/// `dir` joined with `relative`, from the root, or `None` when it leaves
/// the repository.
fn resolve(dir: &str, relative: &str) -> Option<String> {
    if relative.starts_with('/') || relative.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// A path dependency never leaves the SDK: nothing of a game comes in.
/// In a library, the only path dependency and the only `whale-*` one is
/// `whale-android`; an example may use several libraries.
fn dependency_problems(files: &Files) -> Vec<String> {
    let (manifests, mut out) = manifests(files);
    for manifest in &manifests {
        let in_library = library_of(manifest.path).is_some();
        for dependency in manifest.dependencies() {
            let target = dependency.path().map(|p| (p, resolve(manifest.dir(), p)));
            if let Some((path, None)) = target {
                out.push(format!(
                    "{}: comes from {path}, outside the SDK; a library never depends on a game",
                    dependency.at(manifest)
                ));
            }
            if !in_library {
                continue;
            }
            let name = dependency.name().replace('_', "-");
            let sibling = name.starts_with("whale-") && name != "whale-android";
            let elsewhere = matches!(&target, Some((_, Some(to))) if to != "whale-android");
            if sibling || elsewhere {
                out.push(format!(
                    "{}: a library depends only on whale-android, never on another library",
                    dependency.at(manifest)
                ));
            }
        }
    }
    out
}

/// The SDK builds on one Bevy, with an explicit version; a library takes
/// it with `default-features = false`, so the game picks the features.
fn bevy_problems(files: &Files) -> Vec<String> {
    let (manifests, mut out) = manifests(files);
    let mut versions = std::collections::BTreeMap::<&str, Vec<String>>::new();
    for manifest in &manifests {
        for dependency in manifest.dependencies() {
            if dependency.name() != "bevy" {
                continue;
            }
            match dependency.version() {
                Some(version) => versions
                    .entry(version)
                    .or_default()
                    .push(dependency.at(manifest)),
                None => out.push(format!("{}: bevy needs a version", dependency.at(manifest))),
            }
            let defaults_off = dependency.field("default-features") == Some(&Value::Boolean(false));
            if library_of(manifest.path).is_some() && !defaults_off {
                out.push(format!(
                    "{}: a library takes bevy with default-features = false",
                    dependency.at(manifest)
                ));
            }
        }
    }
    if versions.len() > 1 {
        for (version, places) in &versions {
            for place in places {
                out.push(format!(
                    "{place}: bevy \"{version}\", while the SDK uses {:?}: one Bevy for all",
                    versions.keys().collect::<Vec<_>>()
                ));
            }
        }
    }
    out
}

/// Each table under `table` that inherits from the workspace
/// (`workspace = true`), by its dotted key.
fn inherited(table: &Table, at: &str, out: &mut Vec<String>) {
    if table.get("workspace") == Some(&Value::Boolean(true)) {
        out.push(at.to_string());
    }
    for (key, child) in table {
        if let Some(child) = child.as_table() {
            let at = if at.is_empty() {
                key.clone()
            } else {
                format!("{at}.{key}")
            };
            inherited(child, &at, out);
        }
    }
}

/// Every crate writes its own versions and fields: a game that takes one
/// library by `git` gets no workspace to inherit from.
fn inheritance_problems(files: &Files) -> Vec<String> {
    let (manifests, mut out) = manifests(files);
    for manifest in &manifests {
        let mut found = Vec::new();
        inherited(&manifest.table, "", &mut found);
        for at in found {
            out.push(format!(
                "{}: {at} inherits from the workspace; write it in the crate",
                manifest.path
            ));
        }
        if let Some(workspace) = manifest.table.get("workspace").and_then(Value::as_table) {
            for shared in ["dependencies", "package", "lints"] {
                if workspace.contains_key(shared) {
                    out.push(format!(
                        "{}: [workspace.{shared}] is for inheriting; each crate writes its own",
                        manifest.path
                    ));
                }
            }
        }
    }
    out
}

/// What a library's manifest says about it.
const LICENSE: &str = "MIT OR Apache-2.0";

fn metadata_problems(files: &Files) -> Vec<String> {
    let (manifests, mut out) = manifests(files);
    for manifest in &manifests {
        let Some(folder) = library_of(manifest.path) else {
            continue;
        };
        if manifest.path != format!("{folder}/Cargo.toml") {
            continue;
        }
        let package = |key: &str| manifest.get("package", key);
        let text = |key: &str| {
            package(key)
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
        };
        let mut lacks = |what: String| out.push(format!("{}: {what}", manifest.path));
        for key in ["description", "repository"] {
            if text(key).is_none() {
                lacks(format!("no {key}"));
            }
        }
        if text("license") != Some(LICENSE) {
            lacks(format!("license = \"{LICENSE}\", the SDK's"));
        }
        if text("readme") != Some("README.md") {
            lacks("readme = \"README.md\"".to_string());
        }
        if package("publish") != Some(&Value::Boolean(false)) {
            lacks("publish = false: the libraries are not on crates.io".to_string());
        }
        let lib = folder.replace('-', "_");
        if manifest
            .get("lib", "name")
            .is_some_and(|name| name.as_str() != Some(lib.as_str()))
        {
            lacks(format!("the lib is named {lib}, after the crate"));
        }
    }
    out
}

#[test]
fn a_path_resolves_inside_the_repository_or_not_at_all() {
    assert_eq!(
        resolve("whale-x", "../whale-android").as_deref(),
        Some("whale-android")
    );
    assert_eq!(
        resolve("examples/demo", "../../whale-ads").as_deref(),
        Some("whale-ads")
    );
    assert_eq!(
        resolve("whale-x", "./src/../vendor").as_deref(),
        Some("whale-x/vendor")
    );
    assert_eq!(resolve("whale-x", "../.."), None);
    assert_eq!(resolve("whale-x", "../../game"), None);
    assert_eq!(resolve("whale-x", "/home/game"), None);
    assert_eq!(resolve("whale-x", "C:/game"), None);
}

#[test]
fn a_library_depends_on_no_game_and_only_on_whale_android() {
    let at = |path: &str, deps: &str| {
        let text = format!("[package]\nname = \"x\"\n{deps}");
        dependency_problems(&planted(&[(path, &text)])).len()
    };
    let lib = "whale-x/Cargo.toml";
    // A game, from above the SDK: a library's or an example's.
    assert_eq!(at(lib, "[dependencies]\ngame = { path = \"../..\" }\n"), 1);
    assert_eq!(
        at(
            "examples/demo/Cargo.toml",
            "[dependencies]\ngame = { path = \"../../..\" }\n"
        ),
        1
    );
    // Another library, as a dependency of any kind or a renamed one.
    assert_eq!(
        at(
            lib,
            "[dependencies]\nwhale-ads = { path = \"../whale-ads\" }\n"
        ),
        1
    );
    assert_eq!(at(lib, "[dev-dependencies]\nwhale_ads = \"0.1\"\n"), 1);
    assert_eq!(
        at(
            lib,
            "[dependencies]\nads = { package = \"whale-ads\", version = \"0.1\" }\n"
        ),
        1
    );
    assert_eq!(
        at(
            lib,
            "[target.'cfg(unix)'.dependencies]\nwhale-consent = { path = \"../whale-consent\" }\n"
        ),
        1
    );
    // A path into the SDK that is not whale-android.
    assert_eq!(
        at(
            lib,
            "[dependencies]\nhelper = { path = \"../examples/demo\" }\n"
        ),
        1
    );
    // whale-android, on Android only, and an example with several libraries.
    assert_eq!(
        at(
            lib,
            "[target.'cfg(target_os = \"android\")'.dependencies]\nwhale-android = { path = \"../whale-android\" }\nlog = \"0.4\"\n"
        ),
        0
    );
    assert_eq!(
        at(
            "examples/demo/Cargo.toml",
            "[dependencies]\nwhale-ads = { path = \"../../whale-ads\" }\nwhale-consent = { path = \"../../whale-consent\" }\n"
        ),
        0
    );
    assert_clean(dependency_problems(&repository()));
}

#[test]
fn the_sdk_builds_on_one_bevy_without_its_default_features() {
    let lib = |bevy: &str| {
        (
            "whale-x/Cargo.toml".to_string(),
            format!("[package]\nname = \"whale-x\"\n[dependencies]\nbevy = {bevy}\n"),
        )
    };
    let example = |bevy: &str| {
        (
            "examples/demo/Cargo.toml".to_string(),
            format!("[package]\nname = \"demo\"\n[dependencies]\nbevy = {bevy}\n"),
        )
    };
    let good = "{ version = \"0.19.1\", default-features = false, optional = true }";
    assert_clean(bevy_problems(&[lib(good), example("\"0.19.1\"")]));
    // The library's default features on.
    assert_eq!(bevy_problems(&[lib("{ version = \"0.19.1\" }")]).len(), 1);
    assert_eq!(bevy_problems(&[lib("\"0.19.1\"")]).len(), 1);
    // Two Bevys: each place is named.
    assert_eq!(bevy_problems(&[lib(good), example("\"0.18\"")]).len(), 2);
    // No version.
    assert_eq!(
        bevy_problems(&[lib(
            "{ git = \"https://example.com/bevy\", default-features = false }"
        )])
        .len(),
        1
    );
    assert_clean(bevy_problems(&repository()));
}

#[test]
fn every_crate_writes_its_own_versions() {
    let at = |path: &str, text: &str| inheritance_problems(&planted(&[(path, text)])).len();
    let lib = "whale-x/Cargo.toml";
    assert_eq!(
        at(
            lib,
            "[package]\nname = \"whale-x\"\nversion.workspace = true\n"
        ),
        1
    );
    assert_eq!(at(lib, "[package]\nedition = { workspace = true }\n"), 1);
    assert_eq!(at(lib, "[dependencies]\nlog = { workspace = true }\n"), 1);
    assert_eq!(
        at(
            lib,
            "[target.'cfg(unix)'.dependencies]\nlog.workspace = true\n"
        ),
        1
    );
    assert_eq!(at(lib, "[lints]\nworkspace = true\n"), 1);
    assert_eq!(
        at(
            "Cargo.toml",
            "[workspace]\nmembers = [\"whale-*\"]\n[workspace.dependencies]\nlog = \"0.4\"\n"
        ),
        1
    );
    assert_eq!(
        at("Cargo.toml", "[workspace.package]\nversion = \"0.1.0\"\n"),
        1
    );
    assert_eq!(
        at(
            "Cargo.toml",
            "[workspace]\nmembers = [\"whale-*\"]\nresolver = \"3\"\n"
        ),
        0
    );
    // A feature or a key named `workspace` that is not `true` is not inheriting.
    assert_eq!(at(lib, "[features]\nworkspace = []\n"), 0);
    assert_clean(inheritance_problems(&repository()));
}

#[test]
fn every_library_manifest_has_its_metadata() {
    let full = "[package]\nname = \"whale-x\"\npublish = false\ndescription = \"X\"\nlicense = \"MIT OR Apache-2.0\"\nrepository = \"https://example.com/sdk\"\nreadme = \"README.md\"\n[lib]\nname = \"whale_x\"\n";
    let at = |text: &str| metadata_problems(&planted(&[("whale-x/Cargo.toml", text)])).len();
    assert_eq!(at(full), 0);
    assert_eq!(at(&full.replace("description = \"X\"\n", "")), 1);
    assert_eq!(
        at(&full.replace("description = \"X\"", "description = \" \"")),
        1
    );
    assert_eq!(
        at(&full.replace("repository = \"https://example.com/sdk\"\n", "")),
        1
    );
    assert_eq!(at(&full.replace("MIT OR Apache-2.0", "MIT")), 1);
    assert_eq!(at(&full.replace("readme = \"README.md\"\n", "")), 1);
    assert_eq!(at(&full.replace("publish = false\n", "")), 1);
    assert_eq!(at(&full.replace("publish = false", "publish = true")), 1);
    assert_eq!(at(&full.replace("name = \"whale_x\"", "name = \"x\"")), 1);
    // Without a [lib] section the name comes from the crate.
    assert_eq!(at(&full.replace("[lib]\nname = \"whale_x\"\n", "")), 0);
    // An example or the root is not a library.
    let example = planted(&[("examples/demo/Cargo.toml", "[package]\nname = \"demo\"\n")]);
    assert_clean(metadata_problems(&example));
    assert_clean(metadata_problems(&repository()));
}

#[test]
fn a_manifest_that_does_not_parse_is_a_problem() {
    let broken = planted(&[("whale-x/Cargo.toml", "[package\nname = \"whale-x\"\n")]);
    assert_eq!(dependency_problems(&broken).len(), 1);
}
