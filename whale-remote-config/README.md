# whale-remote-config

Remote values for an Android game, with Firebase Remote Config (the Java API
of BOM 35.1.0): the server keeps a template of keys and texts, the game
fetches it in the background and, when it wants, activates it and reads the
pairs. The library does not know which keys exist or which limits apply: that
is up to the game.

- **Core** (no Bevy, on every target): the `RemoteConfig` trait (`fetch`,
  `activate`, `take_activated`), the `Snapshot` (`changed` and `values`, a
  map from key to text) and `parse`, which undoes the text the Java code
  delivers (`key\u{1f}value\u{1e}...`, the same separators as the `bundle` of
  `whale-telemetry`; a pair without a separator is ignored).
- **`FakeRemote::new(values)`:** the stand-in on desktop and in tests, always
  compiled. It follows the SDK's order: `fetch` sets the `values` (the
  server's template) aside, `activate` makes them active and leaves the
  `Snapshot` ready when it returns, with `changed` true if the active set
  changed. An `activate` without a `fetch` delivers the active set as it is
  (empty at the start), with `changed` false.
- **Android:** `firebase()` returns the `FirebaseRemote` (`RemoteConfig`).
  An APK built without `google-services.json` has no Firebase app: the Java
  code writes one line per call and delivers nothing, and the game carries on
  with its own numbers.
- **Java** in `android/` (`br.com.whalecoderz.remoteconfig.RemoteConfig`),
  Gradle module `:whale-remote-config`. The Java log uses the tag
  `whale_remote_config` and `REMOTE ...` messages. The game sets no default
  values in the SDK (its own live in the game's config), so the active set
  holds only what came from the server.
- **Log lines** (the same on Android and desktop, so that a check in logcat
  looks for the same text): `REMOTE fetch`, `REMOTE activated
  changed=<b> keys=<n>` (the counts, never the values) and, in Java,
  `REMOTE fetch failed: <exception class>`.

## Fetch and activate

1. `fetch(interval)` asks the server for the template in the background and
   changes nothing that is active. A fetch that fails writes one line
   (`REMOTE fetch failed: ...`) and changes nothing.
2. `activate()` makes what was fetched active. It is asynchronous on
   Android: the result comes through `take_activated`, once. If two
   activations finish before the game reads, the last one stays, with
   `changed` true if either of them changed something: a change the game has
   not read is still news.
3. **Every activation delivers a `Snapshot`, with `changed` or without.** In
   a new process the template activated last time is already active and the
   SDK's `activate` says `false`, and the game still needs to apply it. An
   activation that fails delivers the active set with `changed` false.
4. The template version does not reach the client: `FirebaseRemoteConfigInfo`
   only has the time and status of the fetch. If the game needs a version, it
   travels as a parameter of the template itself, read from `values`.

## The interval

`fetch(None)` uses the SDK's default interval (12 hours between fetches that
reach the server; in Java it is `-1`). `fetch(Some(0))` asks the server on
every call, for a playtest. The game chooses: production builds use `None`
and a playtest uses `0`. Asking too often without waiting for the interval
makes the server refuse with a rate limit.

## The condition by property

The template can give a different value per **condition**, and a condition
can look at an Analytics **user property** (the one from `whale-telemetry`,
`user_property`): the game writes the property, the server picks the value
for whoever has it. The condition is evaluated at activation, with the
property that Analytics already had at fetch time; the library only delivers
the value that is left. Since Analytics only runs after consent, without it
the fetch brings the template's default value.

## Who deploys

Only the game's owner publishes the template (in the Firebase console or
with their own Firebase CLI). Neither the library, nor the game, nor an
agent publishes: the library only reads.

## What the fetch sends

The library adds nothing: the fetch sends what the SDK builds. Checked in
the code of `firebase-config` 24.0.1, the version that BOM 35.1.0 pins (the
file has not changed since commit `b5dbd0a`, from 2025-01-08, before
24.0.1):
[`ConfigFetchHttpClient.java`](https://github.com/firebase/firebase-android-sdk/blob/b5dbd0ad2b226d51ef6619984fb750265c48a3ab/firebase-config/src/main/java/com/google/firebase/remoteconfig/internal/ConfigFetchHttpClient.java)
(`createFetchRequestBody` and `setCommonRequestHeaders`); the properties and
the first open time come from `ConfigFetchHandler`, in the same package.

- **Body (JSON):** the Firebase installation id (FID, `appInstanceId`) and
  its token (`appInstanceIdToken`); the Firebase app id (`appId`); the
  device's country and language (`countryCode`, `languageCode`); the time
  zone (`timeZone`); the Android version (`platformVersion`, the API level);
  the app version and build (`appVersion`, `appBuild`); the package
  (`packageName`); the SDK version (`sdkVersion`); **all** the user
  properties the app set in Analytics (`analyticsUserProperties`, not only
  the ones the conditions ask for); the first open time that Analytics
  stored (`firstOpenTime`, when there is one); and custom signals
  (`customSignals`), only if the app defines them (this library does not).
- **Headers:** the app's API key (`X-Goog-Api-Key`); the package and the
  SHA-1 of the certificate that signed the app (`X-Android-Package`,
  `X-Android-Cert`, for the key restrictions); the installation token
  (`X-Goog-Firebase-Installations-Auth`); and the ETag of the last fetch
  (`If-None-Match`).

The FID is the same one that Crashlytics and Firebase Sessions already send;
the app's instance id in Analytics is a different one.

## The order the game follows

1. `whale_android::init` at the start of `android_main` and consent
   answered (Analytics is what knows the condition's property).
2. `fetch` once, on the first answer with `analytics_storage`.
3. `activate` when the game accepts changing numbers (the home screen), and
   `take_activated` right after and on every frame while it waits.
   Activation does not use the network and runs with or without consent.
4. Whoever has not given consent to measure stays out of A/B tests: the game
   keeps the `values` of the last `Snapshot` and uses them only while the
   latest consent answer allows measuring; without it, it plays with its own
   numbers. An answer that changes only takes effect when the game accepts
   changing numbers again.
