//! Nothing of a game inside: a library says "the game" and never names
//! one. These are the rules that need no game's name: no Java package but
//! the SDK's own, no environment variable read by a library (the game reads
//! it and passes the value), and READMEs that cite no issue number and no
//! path of a game's repository. A game that wants its own name kept out
//! checks that in its own repository, so this one publishes nothing of it.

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
/// passes the value.
fn environment_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| library_of(path).is_some()) {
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

/// The issue numbers of a text: `#` and a digit, not inside a word or an
/// HTML entity (`&#38;`).
fn issue_numbers(text: &str) -> Vec<&str> {
    text.match_indices('#')
        .filter(|(at, _)| {
            let before = text[..*at].chars().next_back();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '&')
        })
        .map(|(at, _)| {
            let rest = &text[at + 1..];
            &rest[..rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len())]
        })
        .filter(|number| !number.is_empty())
        .collect()
}

/// A README is read here, without a game's tracker or repository.
fn readme_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    let is_readme = |path: &str| path == "README.md" || path.ends_with("/README.md");
    for (path, text) in files.iter().filter(|(path, _)| is_readme(path)) {
        for number in issue_numbers(text) {
            out.push(format!(
                "{path}: #{number}: a README cites no issue; say what it holds"
            ));
        }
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
    // An example is a game: it may read one.
    assert_eq!(at("examples/demo/src/main.rs", "std::env::var(\"X\")"), 0);
    assert_clean(environment_problems(&repository()));
}

#[test]
fn a_readme_cites_no_issue_and_no_game_path() {
    let at = |path: &str, text: &str| readme_problems(&planted(&[(path, text)])).len();
    assert_eq!(
        at("whale-x/README.md", "The form waits for the calm (#801)."),
        1
    );
    assert_eq!(at("README.md", "#12 and #13"), 2);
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
    // A heading, an anchor, a colour, an entity and a non-README are not issues.
    assert_eq!(
        at(
            "whale-x/README.md",
            "# whale-x\n## 2. Setup\n[x](#setup) `#fff` a&#38;b"
        ),
        0
    );
    assert_eq!(at("whale-x/src/a.rs", "// The form waits (#801)."), 0);
    assert_eq!(issue_numbers("(#801), x#2, #3."), vec!["801", "3"]);
    assert_clean(readme_problems(&repository()));
}
