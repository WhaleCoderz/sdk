//! Java calls Rust only through exported `Java_*` functions: each `native`
//! method of a library has its `#[unsafe(no_mangle)]` function, named as
//! JNI looks it up, and each such function has its `native` method.

use std::collections::BTreeSet;

use crate::packages::{is_java, package_line};
use crate::{Files, assert_clean, is_comment, libraries, library_of, planted, repository};

/// The `fn Java_*` names of `text`, split into `(exported, not exported)`:
/// exported means `extern "system"` on the `fn` line and
/// `#[unsafe(no_mangle)]` on the same line or on an attribute line right
/// before. Comments never count.
fn rust_symbols(text: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut exported, mut hidden) = (Vec::new(), Vec::new());
    let mut mangled = false;
    for line in text.lines().filter(|line| !is_comment(line)) {
        let trimmed = line.trim_start();
        let marked = mangled || trimmed.contains("#[unsafe(no_mangle)]");
        for rest in line.split("fn ").skip(1) {
            let Some(end) = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')) else {
                continue;
            };
            if rest[..end].starts_with("Java_") {
                let callable = marked && line.contains("extern \"system\"");
                if callable { &mut exported } else { &mut hidden }.push(&rest[..end]);
            }
        }
        mangled = trimmed.starts_with("#[") && (marked || trimmed.contains("no_mangle"));
    }
    (exported, hidden)
}

/// `(symbol, path)` of each `native` method of a Java file.
fn native_methods(path: &str, text: &str) -> Vec<(String, String)> {
    let class = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".java");
    let class = match package_line(text) {
        Some(package) => format!("{package}.{class}"),
        None => class.to_string(),
    };
    text.lines()
        .filter(|line| !is_comment(line))
        .filter_map(|line| line.split_once('(').map(|(head, _)| head))
        .filter(|head| head.split_whitespace().any(|word| word == "native"))
        .filter_map(|head| head.split_whitespace().last())
        .map(|method| (whale_android::jni_symbol(&class, method), path.to_string()))
        .collect()
}

fn native_problems(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for folder in libraries(files) {
        let own = |path: &str| library_of(path) == Some(folder);
        let natives: Vec<_> = files
            .iter()
            .filter(|(path, _)| own(path) && is_java(path))
            .flat_map(|(path, text)| native_methods(path, text))
            .collect();
        let found: Vec<_> = files
            .iter()
            .filter(|(path, _)| own(path) && path.ends_with(".rs"))
            .map(|(_, text)| rust_symbols(text))
            .collect();
        let symbols: BTreeSet<&str> = found
            .iter()
            .flat_map(|(exported, _)| exported.clone())
            .collect();
        for symbol in found.iter().flat_map(|(_, hidden)| hidden) {
            out.push(format!(
                "{folder}: `fn {symbol}` without #[unsafe(no_mangle)] extern \"system\": not exported"
            ));
        }
        for (symbol, path) in &natives {
            if !symbols.contains(symbol.as_str()) {
                out.push(format!(
                    "{path}: native method without a Rust `fn {symbol}`"
                ));
            }
        }
        for symbol in &symbols {
            if !natives.iter().any(|(native, _)| native == symbol) {
                out.push(format!(
                    "{folder}: `fn {symbol}` has no native method in Java"
                ));
            }
        }
    }
    out
}

#[test]
fn every_native_method_has_its_rust_symbol() {
    let java = "whale-x/android/src/main/java/br/com/whalecoderz/x/X.java";
    let source =
        "package br.com.whalecoderz.x;\nclass X {\n    static native void nativeX(int a);\n}\n";
    let rust = "whale-x/src/a.rs";
    let symbol =
        "#[unsafe(no_mangle)]\npub extern \"system\" fn Java_br_com_whalecoderz_x_X_nativeX() {}";
    assert_eq!(native_problems(&planted(&[(java, source)])).len(), 1);
    assert_eq!(native_problems(&planted(&[(rust, symbol)])).len(), 1);
    assert_clean(native_problems(&planted(&[(java, source), (rust, symbol)])));
    // A comment or Javadoc mentioning `native` is not a native method, and a
    // commented `fn Java_*` is not a definition.
    let documented = format!(
        "{source}/** Called by the native side (Rust) when ready. */\n// native void nope(int a);\n"
    );
    let commented = format!("// fn Java_br_com_whalecoderz_x_X_nope() {{}}\n{symbol}");
    assert_clean(native_problems(&planted(&[
        (java, &documented),
        (rust, &commented),
    ])));
    // Without #[unsafe(no_mangle)] the function is not exported.
    let hidden = "pub extern \"system\" fn Java_br_com_whalecoderz_x_X_nativeX() {}";
    let problems = native_problems(&planted(&[(java, source), (rust, hidden)]));
    assert_eq!(problems.len(), 2, "{problems:#?}");
    assert!(problems.iter().any(|p| p.contains("not exported")));
    // The Rust ABI behind a JNI name is not callable from Java.
    let rust_abi = "#[unsafe(no_mangle)]\npub fn Java_br_com_whalecoderz_x_X_nativeX() {}";
    let problems = native_problems(&planted(&[(java, source), (rust, rust_abi)]));
    assert_eq!(problems.len(), 2, "{problems:#?}");
    // An attribute line between no_mangle and the fn is allowed.
    let spaced = "#[unsafe(no_mangle)]\n#[allow(non_snake_case)]\npub extern \"system\" fn Java_br_com_whalecoderz_x_X_nativeX() {}";
    assert_clean(native_problems(&planted(&[(java, source), (rust, spaced)])));
    // A symbol in another library does not answer this one's method.
    let other = "whale-y/src/a.rs";
    assert_eq!(
        native_problems(&planted(&[(java, source), (other, symbol)])).len(),
        2
    );
    assert_clean(native_problems(&repository()));
}
