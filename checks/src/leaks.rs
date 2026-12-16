//! Nothing of a game inside: a library says "the game" and never names
//! one. These are the rules that need no game's name: no Java package but
//! the SDK's own, no environment variable read by a library (the game reads
//! it and passes the value), no issue number in any file (its reader cannot
//! see the tracker it points to) and READMEs that name no path of a game's
//! repository. A game that wants its own name kept out checks that in its
//! own repository, so this one publishes nothing of it.

use std::collections::BTreeSet;

use crate::packages::{is_java, package_of};
use crate::{Files, assert_clean, is_comment, libraries, library_of, planted, repository};

/// The three spellings of a package: Java's, its folder's and JNI's.
const PACKAGE_ROOTS: [&str; 3] = [
    "br.com.whalecoderz.",
    "br/com/whalecoderz/",
    "br_com_whalecoderz_",
];

/// Paths into a game's repository: its agent notes and its app module.
/// Only a README is checked for them: code spells `android/app/` in every
/// JNI signature that takes an `Activity`.
const GAME_PATHS: [&str; 2] = [".claude/", "android/app/"];

/// The packages a file names, by their last part (`ads` for
/// `br.com.whalecoderz.ads.Ads`).
fn named_packages(text: &str) -> Vec<&str> {
    PACKAGE_ROOTS
        .iter()
        .flat_map(|root| text.split(root).skip(1))
        .map(|rest| {
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(rest.len());
            &rest[..end]
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// A file names only the SDK's own packages.
fn package_problems(files: &Files) -> Vec<String> {
    let known: BTreeSet<String> = libraries(files)
        .into_iter()
        .map(|folder| {
            package_of(folder)
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    let mut out = Vec::new();
    for (path, text) in files {
        let foreign: BTreeSet<&str> = named_packages(text)
            .into_iter()
            .filter(|name| !known.contains(*name))
            .collect();
        for name in foreign {
            out.push(format!(
                "{path}: names br.com.whalecoderz.{name}, not a package of the SDK; say \"the game\""
            ));
        }
    }
    out
}

/// A library reads no environment variable: the game reads its own and
/// passes the value. A build script may.
fn environment_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    // A build script is run by Cargo, which hands it its variables.
    let is_build_script = |path: &str| path.ends_with("/build.rs");
    for (path, text) in files
        .iter()
        .filter(|(path, _)| library_of(path).is_some() && !is_build_script(path))
    {
        let read = if path.ends_with(".rs") {
            "env::var"
        } else if is_java(path) {
            "getenv("
        } else {
            continue;
        };
        if text
            .lines()
            .any(|line| !is_comment(line) && line.contains(read))
        {
            out.push(format!(
                "{path}: reads an environment variable; the game reads it and passes the value"
            ));
        }
    }
    out
}

/// The issue numbers of a text: `#` and a run of digits (`#801`,
/// `owner/repo#801`), and the number of an `/issues/` or `/pull/` link. A
/// run with a letter (a colour such as `#1e90ff`, a format such as
/// `{:#04x}`), a leading `0` (`#000`) or an HTML entity (`&#38;`) is no issue.
fn issue_numbers(text: &str) -> Vec<&str> {
    let after_hash = text
        .match_indices('#')
        .filter(|(at, _)| !text[..*at].ends_with('&'))
        .map(|(at, _)| &text[at + 1..]);
    let after_link = ["/issues/", "/pull/"]
        .iter()
        .flat_map(|link| text.split(link).skip(1));
    after_hash
        .chain(after_link)
        .map(|rest| {
            &rest[..rest
                .find(|c: char| !c.is_alphanumeric())
                .unwrap_or(rest.len())]
        })
        .filter(|run| run.chars().all(|c| c.is_ascii_digit()))
        .filter(|run| !run.is_empty() && !run.starts_with('0'))
        .collect()
}

/// The SDK is read without the tracker an issue number points to: a
/// README, a comment or a string says what the issue held.
fn issue_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files {
        for number in issue_numbers(text) {
            out.push(format!(
                "{path}: #{number}: the SDK cites no issue; say what it holds"
            ));
        }
    }
    out
}

/// A README is read here, without a game's repository.
fn readme_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    let is_readme = |path: &str| path == "README.md" || path.ends_with("/README.md");
    for (path, text) in files.iter().filter(|(path, _)| is_readme(path)) {
        for game in GAME_PATHS.iter().filter(|game| text.contains(**game)) {
            out.push(format!(
                "{path}: names {game}, a path of a game's repository"
            ));
        }
    }
    out
}

#[test]
fn a_file_names_only_the_sdks_own_packages() {
    let library = ("whale-ads/Cargo.toml", "[package]\nname = \"whale-ads\"\n");
    let at = |path: &str, text: &str| package_problems(&planted(&[library, (path, text)])).len();
    // A game's package, in each spelling, anywhere in the SDK.
    assert_eq!(
        at(
            "whale-ads/src/a.rs",
            "with_class(\"br.com.whalecoderz.mygame.MainActivity\")"
        ),
        1
    );
    assert_eq!(
        at(
            "whale-ads/android/b.pro",
            "-keep class br.com.whalecoderz.mygame.** { *; }"
        ),
        1
    );
    assert_eq!(
        at(
            "whale-ads/src/a.rs",
            "fn Java_br_com_whalecoderz_mygame_Main_x() {}"
        ),
        1
    );
    assert_eq!(
        at("README.md", "see br/com/whalecoderz/mygame/Main.java"),
        1
    );
    // The same game named twice in a file is one problem.
    assert_eq!(
        at(
            "whale-ads/src/a.rs",
            "br.com.whalecoderz.mygame.A br.com.whalecoderz.mygame.B"
        ),
        1
    );
    // The SDK's own packages, and the root alone in prose.
    assert_eq!(
        at(
            "whale-ads/src/a.rs",
            "br.com.whalecoderz.ads.Ads br_com_whalecoderz_ads_Ads_nativePaid"
        ),
        0
    );
    assert_eq!(at("README.md", "the package br.com.whalecoderz.<name>"), 0);
    assert_clean(package_problems(&repository()));
}

#[test]
fn a_library_reads_no_environment_variable() {
    let at = |path: &str, text: &str| environment_problems(&planted(&[(path, text)])).len();
    assert_eq!(
        at(
            "whale-x/src/a.rs",
            "let on = std::env::var(\"MY_GAME_DEBUG\").is_ok();"
        ),
        1
    );
    assert_eq!(at("whale-x/src/a.rs", "std::env::var_os(\"X\")"), 1);
    assert_eq!(
        at(
            "whale-x/android/src/main/java/A.java",
            "String x = System.getenv(\"X\");"
        ),
        1
    );
    assert_eq!(
        at(
            "whale-x/src/a.rs",
            "// the game reads std::env::var and passes it"
        ),
        0
    );
    // A build script is handed its variables by Cargo.
    assert_eq!(at("whale-x/build.rs", "std::env::var(\"OUT_DIR\")"), 0);
    // A deref assignment is code, not a block comment's line.
    assert_eq!(
        at("whale-x/src/a.rs", "    *slot = std::env::var(\"X\").ok();"),
        1
    );
    // An example is a game: it may read one.
    assert_eq!(at("examples/demo/src/main.rs", "std::env::var(\"X\")"), 0);
    assert_clean(environment_problems(&repository()));
}

#[test]
fn no_file_cites_an_issue() {
    let at = |path: &str, text: &str| issue_problems(&planted(&[(path, text)])).len();
    assert_eq!(
        at("whale-x/README.md", "The ad waits for the answer (#42)."),
        1
    );
    assert_eq!(at("README.md", "#12 and #13"), 2);
    // A comment in code, in each language of a library.
    assert_eq!(at("whale-x/src/a.rs", "// The ad waits (#42)."), 1);
    assert_eq!(at("whale-x/src/a.rs", "/// Where it is (#42): up."), 1);
    assert_eq!(
        at(
            "whale-x/android/src/main/java/A.java",
            "    /** The form waits for the calm (#801, #804). */"
        ),
        2
    );
    assert_eq!(
        at(
            "whale-x/android/src/main/AndroidManifest.xml",
            "<!-- Validates a connection again (#793). -->"
        ),
        1
    );
    assert_eq!(at("gradle/libs.versions.toml", "# The store (#932)."), 1);
    // Another repository's issue, by reference or by link.
    assert_eq!(at("whale-x/README.md", "Fixed in someone/game#42."), 1);
    assert_eq!(
        at(
            "whale-x/src/a.rs",
            "// See https://github.com/someone/game/issues/42."
        ),
        1
    );
    // A heading, an anchor, colours, an entity, attributes, raw strings,
    // a debug format and a doc link are not issues.
    assert_eq!(
        at(
            "whale-x/README.md",
            "# whale-x\n## 2. Setup\n[x](#setup) `#fff` `#000` a&#38;b"
        ),
        0
    );
    assert_eq!(
        at(
            "whale-x/src/a.rs",
            "#![cfg(test)]\n#[derive(Debug)]\nlet s = r#\"x\"#;\nprintln!(\"{x:#?}\");"
        ),
        0
    );
    assert_eq!(
        at(
            "whale-x/android/src/main/java/A.java",
            "/** Like {@link Ads#show}. */"
        ),
        0
    );
    assert_eq!(
        issue_numbers("(#42), x#2, #3. #000 #1e90ff {:#04x} /pull/7"),
        vec!["42", "2", "3", "7"]
    );
    assert_clean(issue_problems(&repository()));
}

#[test]
fn a_readme_names_no_game_path() {
    let at = |path: &str, text: &str| readme_problems(&planted(&[(path, text)])).len();
    assert_eq!(
        at(
            "whale-x/README.md",
            "The game's `.claude/rules/x.md` says so."
        ),
        1
    );
    assert_eq!(
        at("whale-x/README.md", "Add it to `android/app/build.gradle`."),
        1
    );
    // Code spells the package of `Activity` in its JNI signatures.
    assert_eq!(
        at(
            "whale-x/src/a.rs",
            "jni_sig!(\"(Landroid/app/Activity;)V\")"
        ),
        0
    );
    assert_clean(readme_problems(&repository()));
}
