//! The rules every library of the SDK keeps, as tests over the repository's
//! own files: `cargo test -p sdk-checks`.
//!
//! Each checker is a pure function over the text files, as `(path from the
//! root of the repository, text)` pairs, that returns one line per problem.
//! Each has planted cases that break its rule and must be caught, and the
//! real tree, which must pass. A failing check is fixed in the library, not
//! loosened. If the checker is what is wrong (a false alarm on correct
//! code), fix the checker and plant the case that fooled it.
//!
//! This folder is not walked: its planted cases break the rules on purpose.

#![cfg(test)]

mod bevy;
mod jni;
mod keys;
mod layout;
mod leaks;
mod manifests;
mod packages;

use std::path::Path;

/// The text files of the repository, by path from its root with `/`.
type Files = [(String, String)];

/// The folders at the root that are not libraries: the shared Gradle build,
/// the examples, these checks and the CI.
const NOT_LIBRARIES: [&str; 4] = ["gradle", "examples", "checks", ".github"];

fn is_library(folder: &str) -> bool {
    !NOT_LIBRARIES.contains(&folder)
}

/// The folder at the root a file sits in: `whale-ads` for
/// `whale-ads/src/lib.rs`, none for a file at the root.
fn folder_of(path: &str) -> Option<&str> {
    path.split_once('/')
        .map(|(folder, _)| folder)
        .filter(|folder| !folder.is_empty())
}

/// The library a file belongs to, if any.
fn library_of(path: &str) -> Option<&str> {
    folder_of(path).filter(|folder| is_library(folder))
}

/// Every library folder that holds a file.
fn libraries(files: &Files) -> std::collections::BTreeSet<&str> {
    files
        .iter()
        .filter_map(|(path, _)| library_of(path))
        .collect()
}

/// Folders never walked: build output anywhere (`target`, `.gradle`), the
/// root's `build` and a module's `android/build`, the root's hidden
/// folders (git's, an editor's, an agent's worktrees) but the CI's and
/// Cargo's, and these checks.
fn is_skipped(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    let hidden = |name: &str| name.starts_with('.') && ![".github", ".cargo"].contains(&name);
    parts
        .iter()
        .any(|part| matches!(*part, "target" | ".gradle"))
        || matches!(
            parts.as_slice(),
            ["build" | "checks"] | [_, "android", "build"]
        )
        || matches!(parts.as_slice(), [name] if hidden(name))
}

/// The root of the repository: the folder above this crate.
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the checks live in a folder of the repository")
}

/// The repository's text files; a file that is not UTF-8 (a picture, a jar)
/// is not text and is left out.
fn repository() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let entries =
            std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
        for entry in entries.flatten() {
            let path = entry.path();
            let rel: Vec<_> = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .iter()
                .map(|part| part.to_string_lossy().into_owned())
                .collect();
            let rel = rel.join("/");
            // A link is not followed: it could loop or leave the repository.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if !is_skipped(&rel) {
                    walk(&path, root, out);
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((rel, text));
            }
        }
    }
    let mut out = Vec::new();
    walk(root(), root(), &mut out);
    out.sort();
    assert!(
        out.iter()
            .any(|(path, _)| path == "whale-android/Cargo.toml"),
        "the walk found no library: the checks read nothing"
    );
    out
}

/// Files for a planted case.
fn planted(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

fn assert_clean(problems: Vec<String>) {
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Is this line only a comment (`//`, `///`, `//!`, `/*`, or `*` and a
/// space inside a block comment)? `*slot = x` is code.
fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    let starred = line
        .strip_prefix('*')
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '/']));
    starred || line.starts_with("//") || line.starts_with("/*")
}

#[test]
fn only_build_output_and_these_checks_are_skipped() {
    assert!(is_skipped(".git"));
    assert!(is_skipped("target"));
    assert!(is_skipped("build"));
    assert!(is_skipped(".gradle"));
    assert!(is_skipped("checks"));
    assert!(is_skipped("whale-x/target"));
    assert!(is_skipped("whale-x/android/build"));
    assert!(is_skipped("whale-x/android/.gradle"));
    assert!(!is_skipped("gradle"));
    assert!(!is_skipped("whale-x/build"));
    assert!(!is_skipped("whale-x/src/build"));
    assert!(!is_skipped("whale-x/checks"));
    // Build output deeper down, and the root's hidden folders.
    assert!(is_skipped("examples/demo/target"));
    assert!(is_skipped(".claude/worktrees/x/target"));
    assert!(is_skipped(".claude"));
    assert!(is_skipped(".idea"));
    assert!(!is_skipped(".github"));
    assert!(!is_skipped(".cargo"));
    assert!(!is_skipped("whale-x/.hidden"));
}

#[test]
fn a_comment_is_told_from_code() {
    assert!(is_comment("    // x"));
    assert!(is_comment("/// x"));
    assert!(is_comment("/* x"));
    assert!(is_comment("     * x"));
    assert!(is_comment("     */"));
    assert!(is_comment("     *"));
    assert!(!is_comment("    *slot = std::env::var(\"X\");"));
    assert!(!is_comment("    let x = 1; // y"));
}

#[test]
fn a_file_belongs_to_the_folder_at_the_root() {
    assert_eq!(folder_of("whale-ads/src/lib.rs"), Some("whale-ads"));
    assert_eq!(folder_of("Cargo.toml"), None);
    assert_eq!(library_of("whale-ads/Cargo.toml"), Some("whale-ads"));
    assert_eq!(library_of("examples/demo/Cargo.toml"), None);
    assert_eq!(library_of("gradle/libs.versions.toml"), None);
}
