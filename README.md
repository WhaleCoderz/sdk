# WhaleCoderz SDK

Rust libraries for games on Android: the SDKs a free-to-play mobile game
needs (consent, rewarded ads, in-app purchases, analytics and crash
reports, remote config, install attribution), each one a Rust crate and an
Android library module in Java. They run in a Bevy game on Google Play.

This project is not affiliated with or endorsed by Google, RevenueCat or
Tenjin. Google, Google Play, AdMob and Firebase are trademarks of Google
LLC; RevenueCat and Tenjin are trademarks of their respective owners.

> **Pre-1.0.** The API can still change between 0.x versions. A version
> is a git tag of this repository, the same for every library (`v0.1.0`).
> The libraries are not on crates.io: it would carry only their Rust half,
> and a commit or a tag gives both halves at once.

| Library | What it does | SDK underneath |
|---|---|---|
| [`whale-android`](whale-android) | Calls from Rust into Java through the current activity; the base of the others | JNI |
| [`whale-consent`](whale-consent) | The consent form and its signals, with a Bevy layer | Google UMP |
| [`whale-ads`](whale-ads) | Rewarded ads, preloaded per place, with mediation and paid events | Google GMA Next-Gen, AdMob |
| [`whale-store`](whale-store) | In-app purchases, restore and the player's ledger | RevenueCat, Google Play Billing |
| [`whale-telemetry`](whale-telemetry) | Analytics events, crash reports and a panic hook | Firebase Analytics, Crashlytics |
| [`whale-remote-config`](whale-remote-config) | Remote values with fetch and activate | Firebase Remote Config |
| [`whale-attribution`](whale-attribution) | Install attribution and ad revenue | Tenjin |

Each library's README has its order of use, the console steps and the
traps already found on real phones.

## Platforms

Android, on `arm64-v8a` and `armeabi-v7a`, API 31 or later: the
libraries run in a game on Google Play. On a desktop each library builds
with a stand-in for its SDK, so a game runs and is tested without a
phone; the CI builds and tests on Linux, and macOS and Windows have not
been tried. iOS and the web are not supported.

## Compatibility

| whale-* | Bevy (optional layer) | Android | Java | Gradle |
|---------|-----------------------|---------|------|--------|
| 0.1     | 0.19                  | `minSdk 31`, `compileSdk 36` | JDK 17 | 8.11 (Android Gradle plugin 8.7) |

The SDKs underneath, at the versions in
[`gradle/libs.versions.toml`](gradle/libs.versions.toml):

| SDK | Version | Library |
|-----|---------|---------|
| Google User Messaging Platform | 4.0.0 | `whale-consent` |
| Google GMA Next-Gen SDK | 1.7.0 | `whale-ads` |
| RevenueCat | 11.7.0 | `whale-store` |
| Firebase (BOM) | 35.1.0 | `whale-telemetry`, `whale-remote-config` |
| Tenjin | 2.1.0 | `whale-attribution` |

## How they are built

- **A core with no Bevy.** Bevy's API changes a lot between versions, so
  the core of each library is plain Rust; the plugin, resources and
  messages sit behind a `bevy` feature (Bevy 0.19). A game on another Bevy
  uses the same core.
- **A stand-in for the desktop.** The `fake` feature (or a log provider)
  answers as the SDK would, so the game runs and is tested without a phone.
- **The game starts everything.** No library starts itself: no
  `ContentProvider`, nothing in `Application`. The game calls each one, in
  its order, after the consent answer.
- **No keys inside.** Ad unit ids, API keys and app ids come from the game,
  as parameters or as `manifestPlaceholders` its `app` module defines.
- **One dependency.** A library depends only on `whale-android`, never on
  another library.

## Using them in a game

Add the repository as a git submodule (here at `sdk/`) and depend on it by
path. One commit then gives both halves of each library, the Rust and the
Java, which must match: a native method that one side renamed fails only at
run time.

```toml
# Cargo.toml of the game
[workspace]
exclude = ["sdk"]

[dependencies]
whale-android = { path = "sdk/whale-android" }
whale-consent = { path = "sdk/whale-consent", features = ["bevy"] }
whale-ads = { path = "sdk/whale-ads" }
```

Depending through `git` with a `tag` works too. Use the same tag for every
`whale-*` crate: `whale-android` keeps global state, and two revisions
would build two copies of it, only one of them initialized.

```toml
whale-android = { git = "https://github.com/WhaleCoderz/sdk", tag = "v0.1.0" }
whale-ads = { git = "https://github.com/WhaleCoderz/sdk", tag = "v0.1.0" }
```

The Gradle side then needs the same commit on disk, so a submodule at the
tag stays the simpler way to get both halves.

In the game's `android/settings.gradle`, include each library's module and
the catalog with the SDK versions:

```groovy
dependencyResolutionManagement {
    versionCatalogs {
        whale {
            from(files('../sdk/gradle/libs.versions.toml'))
        }
    }
}

file('../sdk').eachDir { dir ->
    if (new File(dir, 'android/build.gradle').exists()) {
        include ":${dir.name}"
        project(":${dir.name}").projectDir = new File(dir, 'android')
    }
}
```

The `app` module then depends on the ones it uses
(`implementation project(':whale-ads')`). A library module applies
`com.android.library` without a version: the game's root build brings the
Android Gradle plugin. A library the game does not include stays out of the
APK and out of the Play Data safety form.

The game hands `whale-android` the JVM and the activity first thing in its
`android_main`. The activity changes when Android recreates it, so the
source reads it again at every call:

```rust
#[cfg(target_os = "android")]
fn android_handles(with: &mut dyn FnMut(whale_android::Handles)) {
    if let Some(app) = bevy::android::ANDROID_APP.get() {
        with(whale_android::Handles {
            vm: app.vm_as_ptr(),
            activity: app.activity_as_ptr(),
        });
    }
}

// First line of `android_main`.
unsafe { whale_android::init(android_handles) };
```

The game must also use each library in its code (a call or a `use`), or the
linker drops it and the `cdylib` no longer exports its `Java_*` functions.

[`examples/rewarded`](examples/rewarded) shows the order on a desktop: the
consent answer first, then a rewarded ad, with the stand-ins and no window.

```sh
cargo run -p rewarded-example
```

## Testing

`cargo test --workspace --all-features` runs each library's tests and the
rules every library keeps, which are tests in [`checks`](checks) over the
repository's own files (`cargo test -p sdk-checks`): a `whale-*` folder
with its manifest and README, no dependency but `whale-android`, one Bevy
without its default features, versions written in each crate, the Java in
its own package, an exported function for every `native` method, no key,
and nothing of a game.

The full list of commands a change must pass, the Android clippy and the
Java included, is in [AGENTS.md](AGENTS.md). The CI runs them on every
pull request, and each library alone, with and without its features.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Participation is governed by the
[Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities as described
in [SECURITY.md](SECURITY.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this repository by you, as defined in the
Apache-2.0 license, shall be dual licensed as above, without any additional
terms or conditions.

The SDKs underneath (Google, Firebase, RevenueCat, Tenjin) are not part of
this repository: Gradle downloads them, under their own terms. See
[NOTICE](NOTICE) for the Gradle wrapper and the trademarks.
