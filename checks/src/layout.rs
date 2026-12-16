//! Each folder at the root, the non-libraries aside, is a `whale-*` crate:
//! its manifest, named as the folder, and its README.

use crate::manifests::Manifest;
use crate::{Files, assert_clean, libraries, planted, repository};

fn folder_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for folder in libraries(files) {
        let at = |name: &str| {
            let wanted = format!("{folder}/{name}");
            files.iter().find(|(path, _)| *path == wanted)
        };
        if !folder.starts_with("whale-") {
            out.push(format!("{folder}: a library folder starts with whale-"));
        }
        match at("Cargo.toml") {
            None => out.push(format!("{folder}: no Cargo.toml")),
            Some((path, text)) => match Manifest::parse(path, text) {
                Err(problem) => out.push(problem),
                Ok(manifest) if manifest.package_name() != Some(folder) => out.push(format!(
                    "{path}: the package name must be \"{folder}\", the folder's"
                )),
                Ok(_) => {}
            },
        }
        if at("README.md").is_none() {
            out.push(format!("{folder}: no README.md"));
        }
    }
    out
}

#[test]
fn every_library_folder_is_a_whale_crate() {
    let good = planted(&[
        ("whale-x/Cargo.toml", "[package]\nname = \"whale-x\"\n"),
        ("whale-x/README.md", "x"),
        // The root and the folders that are not libraries.
        ("Cargo.toml", "[workspace]\n"),
        ("README.md", "x"),
        ("gradle/libs.versions.toml", ""),
        ("examples/demo/Cargo.toml", "[package]\nname = \"demo\"\n"),
        (".github/workflows/ci.yml", ""),
    ]);
    assert_clean(folder_problems(&good));
    // Not whale-, named otherwise, no README.
    let bad = planted(&[("x/Cargo.toml", "[package]\nname = \"y\"\n")]);
    let problems = folder_problems(&bad);
    assert_eq!(problems.len(), 3, "{problems:#?}");
    // No manifest at all.
    let bare = planted(&[("whale-x/README.md", "x")]);
    assert_eq!(folder_problems(&bare).len(), 1);
    assert_clean(folder_problems(&repository()));
}
