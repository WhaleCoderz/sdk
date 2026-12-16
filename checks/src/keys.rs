//! No key in the SDK: a game's ids and keys come in as parameters or as
//! `manifestPlaceholders` its `app` module defines.

use crate::{Files, assert_clean, planted, repository};

/// Google's own test publisher, in its sample ad unit ids.
const GOOGLE_TEST_PUBLISHER: &str = "3940256099942544";

/// Is `word` shaped like a Tenjin SDK key: exactly 32 uppercase ASCII
/// letters and digits, both kinds present?
fn is_tenjin_key(word: &str) -> bool {
    word.len() == 32
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_digit())
}

/// A real AdMob id, a Google API key, a Tenjin SDK key or a RevenueCat
/// public Google key (`goog_` and letters and digits).
fn key_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files {
        for part in text.split("ca-app-pub-").skip(1) {
            let id: String = part.chars().take_while(char::is_ascii_digit).collect();
            if id.len() == 16 && id != GOOGLE_TEST_PUBLISHER {
                out.push(format!("{path}: an AdMob id (ca-app-pub-{id}) is a key"));
            }
        }
        for _ in text.matches("AIza") {
            out.push(format!("{path}: a Google API key (AIza...) is a key"));
        }
        for part in text.split("goog_").skip(1) {
            if part.starts_with(|c: char| c.is_ascii_alphanumeric()) {
                out.push(format!("{path}: a RevenueCat SDK key (goog_...) is a key"));
            }
        }
        // A run of ASCII letters and digits ends at any other character.
        for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
            if is_tenjin_key(word) {
                out.push(format!(
                    "{path}: a Tenjin SDK key (32 capitals and digits) is a key"
                ));
            }
        }
    }
    out
}

#[test]
fn no_file_holds_a_key() {
    let at = |text: &str| key_problems(&planted(&[("whale-x/src/a.rs", text)])).len();
    assert_eq!(at("ca-app-pub-1234567890123456~1"), 1);
    assert_eq!(
        at("ca-app-pub-3940256099942544/5224354917"),
        0,
        "Google's sample"
    );
    assert_eq!(at("AIzaSy"), 1);
    // A Tenjin SDK key: exactly 32 capitals and digits, both kinds, alone.
    assert_eq!(at("key = \"ABCDEFGH12345678ABCDEFGH12345678\""), 1);
    assert_eq!(at("ABCDEFGH12345678ABCDEFGH1234567"), 0, "31 characters");
    assert_eq!(at("ABCDEFGH12345678ABCDEFGH123456789"), 0, "33 characters");
    assert_eq!(at("ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP"), 0, "letters only");
    assert_eq!(at("12345678123456781234567812345678"), 0, "digits only");
    assert_eq!(at("abcdefgh12345678abcdefgh12345678"), 0, "lowercase");
    // A RevenueCat public Google key: goog_ and letters and digits.
    assert_eq!(at("key = \"goog_AbCdEf1234567890xYz\""), 1);
    assert_eq!(
        at("the goog_ prefix, as in goog_..."),
        0,
        "the prefix alone"
    );
    // Anywhere in the SDK, not only in a library.
    let root = planted(&[("gradle/libs.versions.toml", "key = \"AIzaSyX\"")]);
    assert_eq!(key_problems(&root).len(), 1);
    assert_clean(key_problems(&repository()));
}
