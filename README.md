# WhaleCoderz SDK

Rust libraries for games on Android: the SDKs a free-to-play mobile game
needs (consent, rewarded ads, in-app purchases, analytics and crash
reports, remote config, install attribution), each one a Rust crate and an
Android library module in Java. They run in a Bevy game on Google Play.

The libraries are 0.x: their API can still change between versions.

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

## Checking a change

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
# The Android code (cargo-ndk and the Android NDK). Bevy for Android needs
# an activity, which a game always turns on: the example stays out, and a
# library with a Bevy layer gets one.
cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace --exclude rewarded-example -- -D warnings
cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy -p whale-consent --all-features --features bevy/android-game-activity -- -D warnings
cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy -p whale-telemetry --all-features --features bevy/android-game-activity -- -D warnings
# The Java (JDK 17 and the Android SDK):
./gradlew compileReleaseJavaWithJavac
```

The CI runs the same, and each library alone, with and without its
features, so none depends on a feature of another by accident.

The rules every library keeps are tests in [`checks`](checks), over the
repository's own files (`cargo test -p sdk-checks`, also part of the tests
above): a `whale-*` folder with its manifest and README, the metadata, no
dependency but `whale-android` and none from git or from outside the
repository, one Bevy taken as `bevy` without its default features, versions
written in each crate (no `workspace = true`, so a game can take one
library by `git`), the Java in its own package and folder, an exported
`extern "system"` function for every `native` method, no key, and nothing
of a game (no other Java package, no environment variable read by a
library, no issue number in any file, no game path in a README). A failing
check is fixed in the library. If the check is what is wrong, fix it and
plant the case that fooled it.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this repository by you, as defined in the
Apache-2.0 license, shall be dual licensed as above, without any additional
terms or conditions.

The SDKs underneath (Google, Firebase, RevenueCat, Tenjin) are not part of
this repository: Gradle downloads them, under their own terms.
