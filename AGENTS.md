# AGENTS.md

## Purpose

Open-source Rust and Java libraries that bring the SDKs a free-to-play
mobile game needs (consent, rewarded ads, in-app purchases, analytics and
crash reports, remote config, install attribution) to Bevy games on
Android. Each library is a Rust crate and an Android library module in
Java. How a game uses them is in [README.md](README.md).

## Layout

- `whale-android/`: JNI calls from Rust into Java through the current
  activity. The base of the other libraries.
- `whale-consent/`, `whale-ads/`, `whale-store/`, `whale-telemetry/`,
  `whale-remote-config/`, `whale-attribution/`: one library each, with its
  Rust in `src/`, its Java module in `android/` and a README with its order
  of use, the console steps and the traps found on real phones.
- `checks/`: the rules below, as tests over the repository's own files
  (`sdk-checks`). Its planted cases break the rules on purpose, so it is
  never walked.
- `examples/rewarded/`: the consent answer, then a rewarded ad, on a
  desktop with the stand-ins and no window.
- `gradle/libs.versions.toml`: the versions of the SDKs underneath, read
  by a game's build as the `whale` catalog.
- `build.gradle`, `settings.gradle`, `gradlew`: the SDK's own Gradle
  build, which compiles the Java of every module.

## Commands

Run from the repository root.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features   # unit tests and the rules (sdk-checks)
cargo run -p rewarded-example
```

Each library alone, with and without its features, so none leans on a
feature another crate of the workspace turns on:

```sh
for dir in whale-*/; do
  name=$(basename "$dir")
  cargo clippy -p "$name" --all-targets -- -D warnings
  cargo clippy -p "$name" --all-targets --all-features -- -D warnings
  cargo test -p "$name"
  cargo test -p "$name" --all-features
done
```

The Android code needs `cargo-ndk` and the Android NDK. Bevy for Android
needs an activity, which a game always turns on: the example stays out,
and a library with a Bevy layer gets one.

```sh
cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace --exclude rewarded-example --all-targets -- -D warnings
cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy -p whale-consent --all-targets --all-features --features bevy/android-game-activity -- -D warnings
cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy -p whale-telemetry --all-targets --all-features --features bevy/android-game-activity -- -D warnings
```

The other libraries take the same command without the extra feature. The
Java needs JDK 17 (Gradle 8.11 refuses a newer one) and the Android SDK:

```sh
./gradlew compileReleaseJavaWithJavac
```

## Rules

The rules marked (checked) are tests in `checks/`.

- Everything public is in English: code, comments, docs, commits, pull
  request and issue text.
- Conventional commits: `feat|fix|refactor|docs|test|chore|perf|ci:
  <description>`.
- `edition = "2024"`, license `MIT OR Apache-2.0`. Java, not Kotlin:
  JDK 17 source and target, `compileSdk 36`, `minSdk 31`.
- A `whale-*` folder holds its manifest, named as the folder, and its
  README (checked).
- A library depends only on `whale-android`: never on another library, a
  git dependency or a path outside the repository (checked).
- One Bevy, `0.19`, taken as `bevy` with `default-features = false`
  behind a `bevy` feature (checked). The core of each library has no Bevy.
- Versions are written in each crate, never `workspace = true`, so a game
  can take one library by `git` (checked).
- The Java of `whale-<name>` lives in the package `br.com.whalecoderz.<name>`
  (without `whale-` and without `-`: `whale-remote-config` is
  `remoteconfig`), in the matching folder. Every `native` method has an
  exported `extern "system"` function (checked).
- No key inside: ad unit ids, API keys and app ids come from the game, as
  parameters or as `manifestPlaceholders` (checked).
- Nothing of a game: say "the game". No Java package but the SDK's own, no
  environment variable read by a library (the game reads it and passes the
  value), no issue number in any file and no path of a game's repository
  in a README (checked).
- The game starts everything: no `ContentProvider`, nothing in
  `Application`. What the SDK needs from the activity's lifecycle, the
  library registers when the game starts it.
- A `fake` feature (or a log provider) answers as the SDK would, so a game
  runs and is tested on a desktop.
- The Rust and the Java of a library change together: a native method
  renamed on one side fails only at run time.
- Files: 200-400 lines typical, 800 max. Functions under 50 lines.

A failing check is fixed in the library, not loosened. If the checker is
what is wrong (a false alarm on correct code), fix the checker and plant
the case that fooled it.

## Definition of done

Every command in Commands passes, and the CI's `Library rules`, `Rust`,
`Android Rust` and `Java` jobs pass on the branch head. A change to how a
game uses a library, a console step or a trap updates that library's
README.

## Boundaries

- Never commit keys, tokens, ids of a real app, receipts or a
  `google-services.json`.
- `main` changes only through pull requests, merged as merge commits.
- Never publish to crates.io or push a tag without the maintainer's
  explicit go-ahead.
- Security-sensitive findings stay private until the maintainer decides
  how to disclose them (see [SECURITY.md](SECURITY.md)): never in code,
  comments, commits, pull requests or issues. A public fix describes what
  it changes, not how the problem could be exploited.
