//! Each library's Java lives in its own package, in the folder the package
//! names: `whale-remote-config` is `br.com.whalecoderz.remoteconfig`.

use crate::{Files, assert_clean, library_of, planted, repository};

/// The Java package of a library folder.
pub fn package_of(folder: &str) -> String {
    let name = folder.strip_prefix("whale-").unwrap_or(folder);
    format!("br.com.whalecoderz.{}", name.replace('-', ""))
}

pub fn is_java(path: &str) -> bool {
    path.ends_with(".java")
}

/// The `package` line of a Java file, without `package` and `;`.
pub fn package_line(text: &str) -> Option<&str> {
    text.lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("package ")?.strip_suffix(';'))
        .map(str::trim)
}

fn package_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| is_java(path)) {
        let Some(folder) = library_of(path) else {
            continue;
        };
        let package = package_of(folder);
        if package_line(text) != Some(package.as_str()) {
            out.push(format!("{path}: the package must be {package}"));
        }
        let dir = format!(
            "{folder}/android/src/main/java/{}/",
            package.replace('.', "/")
        );
        let file = path.strip_prefix(&dir);
        if !file.is_some_and(|file| !file.contains('/')) {
            out.push(format!("{path}: the Java of {folder} lives in {dir}"));
        }
    }
    out
}

#[test]
fn every_library_java_is_in_its_own_package_and_folder() {
    let path = "whale-ads/android/src/main/java/br/com/whalecoderz/ads/Ads.java";
    let at = |path: &str, text: &str| package_problems(&planted(&[(path, text)])).len();
    assert_eq!(
        at(path, "package br.com.whalecoderz.ads;\nclass Ads {}\n"),
        0
    );
    // Another library's package, or none.
    assert_eq!(
        at(path, "package br.com.whalecoderz.consent;\nclass Ads {}\n"),
        1
    );
    assert_eq!(at(path, "class Ads {}\n"), 1);
    // The right package in the wrong folder.
    let elsewhere = "whale-ads/android/src/main/java/com/example/Ads.java";
    assert_eq!(at(elsewhere, "package br.com.whalecoderz.ads;\n"), 1);
    let deeper = "whale-ads/android/src/main/java/br/com/whalecoderz/ads/inner/Ads.java";
    assert_eq!(at(deeper, "package br.com.whalecoderz.ads;\n"), 1);
    let outside = "whale-ads/src/Ads.java";
    assert_eq!(at(outside, "package br.com.whalecoderz.ads;\n"), 1);
    // A dash is dropped from the package.
    assert_eq!(
        package_of("whale-remote-config"),
        "br.com.whalecoderz.remoteconfig"
    );
    let remote = "whale-remote-config/android/src/main/java/br/com/whalecoderz/remoteconfig/R.java";
    assert_eq!(at(remote, "package br.com.whalecoderz.remoteconfig;\n"), 0);
    assert_clean(package_problems(&repository()));
}
