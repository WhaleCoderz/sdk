# whale-ads

Rewarded ads on Google's GMA Next-Gen SDK
(`com.google.android.libraries.ads.mobile.sdk:ads-mobile-sdk` 1.7.0), with
AdMob mediation, for a game on Android: one ad unit per place, preloaded; the
watchdog that ends every ad that was shown; failed loads and retries; the
service the loading screen waits for; and what each impression paid. Privacy
and consent are not here: they belong to `whale-consent`, and the game only
starts the ads when its answer allows it.

- **Core** (no Bevy): `Place`, `AdResult`, `LoadFailure`, `Precision`,
  `AdPaid` and the `RewardedAds` trait; the service wait (`Service`,
  `Leave`, `leave`, `step`, `WAIT`, `MAX_STEP`) and `RETRY_GAP`. On
  Android, `start(app_id, places, buffer)`, which returns the `AdMob`
  (`RewardedAds`).
- **`fake` feature** (the game turns it on in its dev build): `Fake::new(FakeOutcome)`,
  a 2 s ad that rewards (`Rewarded`), does not reward (`NoReward`) or never
  loads (`NeverReady`), with no Android needed.
- **Java** in `android/` (`br.com.whalecoderz.ads.Ads`), Gradle module
  `:whale-ads`.

## The order the game follows

1. `whale_android::init` at the start of `android_main` (the Android core).
2. The game's places in a fixed list, `&'static [Place]`: a place is its
   index in that list, and each one has its own AdMob unit
   (`ca-app-pub-…/…`), so the network numbers come out separated. The `key`
   names the place in the SDK preload and in the log; neither accepts line
   breaks. A place with `unit: ""` never loads.
3. When consent allows requesting ads, `start(app_id, places, buffer)` with
   the AdMob App ID (`ca-app-pub-…~…`), on every new activity of the game.
   The SDK starts once per process; the service goes back to `Starting` and
   Java counts the one for this launch again. Nothing starts by itself:
   without `start`, nothing happens.
4. The loading screen asks `service()` every frame and adds `step(delta)` to
   the wait; `leave(service, waited)` says when to leave: the SDK started and
   the preloads began (`Up`), there was no network at launch (`Offline`) or
   `WAIT` (10 s) has passed. A frame counts for at most `MAX_STEP` (1 s): a
   player sitting in a consent form does not use up the wait.
5. On the screen that offers an ad, `is_ready(place)` (no JNI call: Java
   signals when an ad loads) shows the button; the tap calls `show(place)`,
   and `poll()` gives the `AdResult` when the ad closes. Every ad that was
   shown ends there, even one the SDK never reports on again (*The watchdog*).
6. Every frame, `retry(&places)` with the places a screen offered without a
   ready ad since the previous frame (almost always none).
7. Every frame, `load_failure()` and `paid()` until `None`, for the game's
   telemetry and attribution.
8. On desktop, with the `fake` feature, the game reads its own dev variable
   and uses the `Fake`.

## The watchdog

Java counts what the ad did (covered the game, granted the reward, closed)
and whether the game's activity is in front (the
`ActivityLifecycleCallbacks` that `start` registers: paused, an ad covers
it). A silence becomes a result:

- nothing on screen 10 s after `show`: `NoReward`;
- the game back in front without the close for 5 s: the result of what
  already arrived (`Rewarded` if the reward came, `NoReward` otherwise);
- while the ad covers the game, it waits as long as the player watches.

Each `show` has its own id: news of an older ad does not count. The place
stays without a ready ad until the SDK announces the next one; with a
`buffer` of 2, the second one is already there.

## Failed loads

- The SDK retries by itself, slower each time. The 1st failure of a
  sequence comes out once in `load_failure()`, with the `LoadAdError` code
  (2 network, 3 no ad…), until a load succeeds there.
- A place that failed restarts its preload when a screen offers it or the
  game comes back to the front, at most every `RETRY_GAP` (30 s).
- A synchronous `RuntimeException` from the SDK (start, `destroy`, preload
  `start`) does not bring the app down: the start becomes `Offline` (the
  loading screen leaves, no ads in the session) and the place stays not
  ready, and the retry goes on (`ADS SDK start failed`, `ADS <key> preload
  failed`).
- When the network comes back (the `ConnectivityManager` validates a
  connection), every place that failed restarts immediately, without
  waiting for the interval.

## Preloading and memory

Each place has a `RewardedAdPreloader` with `buffer` loaded ads (Google
recommends 2; 0 lets the SDK choose). The SDK has a cap for the whole app (6
by default), which can leave the total below places × buffer. Each loaded ad
is a video in memory: on a device with little heap (the LG K41S has 128 MB
of Java heap) the sum weighs, and an app was seen closing with
`OutOfMemoryError` on GMA threads. Choose the `buffer` and the number of
places by measuring the memory of the weakest device (`dumpsys meminfo` over
a whole session).

## What each impression paid

The SDK's `onAdPaid` becomes an `AdPaid`, in this order: the place, the
value in millionths of `currency` (ISO 4217), the `Precision` (`key()`:
`unknown`, `estimated`, `publisher_provided`, `precise`), the unit, the
response id and the source that filled the ad in the mediation
(`AdSourceResponseInfo`: name, id and the adapter class; empty when the SDK
has none). The queue keeps up to 16; past that, the oldest goes out.

The SDK only calls `onAdPaid` with **Impression-level ad revenue** turned on
in the AdMob interface, a console step for the app owner. Without it,
`paid()` is always `None`.

## Testing

- **Never click a real ad** in your own app: AdMob suspends the account. The
  game's test build passes in `Place::unit` the rewarded test unit from the
  GMA Next-Gen *Test ads* page (Google publishes it), or registers the
  device as a test device in AdMob; the store build passes the real units.
  The game chooses: there is no unit here.
- The Ad Inspector is not in the library.

## Gradle

- The game's `android/settings.gradle` includes the `:whale-ads` module and
  the `whale` catalog (`gradle/libs.versions.toml`, where
  `ads-mobile-sdk` is); the game's `app` module depends on it with
  `implementation project(':whale-ads')`.
- `build.gradle` uses `id 'com.android.library'` without a version: the
  game's build already brings the Android plugin.
- **The old SDK is out.** Next-Gen replaces `play-services-ads` (and
  `-lite`): both together are duplicate classes. The library's
  `build.gradle` excludes them from `configurations.configureEach`, but a
  module exclusion does not pass on to the consumer: **the `app` module must
  also exclude them** in its own configuration. A mediation adapter that
  brings in `play-services-ads` does not work.
- `consumer-rules.pro` keeps `br.com.whalecoderz.ads.**`: Rust calls
  `start`, `show` and `retry` by name.
- The library manifest asks for `ACCESS_NETWORK_STATE` (the network
  watcher). The App ID arrives through `start`; the `APPLICATION_ID` in the
  `app` manifest is what the UMP reads (`whale-consent`).

## What GMA collects (Data safety)

The source is Google's disclosure page for GMA Next-Gen
(`developers.google.com/admob/android/next-gen/privacy/play-data-disclosure`),
which describes only the newest version of the SDK: check it on every
update. Today it collects and shares on its own, for advertising,
analytics and fraud prevention, with TLS in transit:

- the IP address (gives the approximate location);
- product interactions (app launch, taps, videos watched);
- diagnostics (launch time, crashes, power use);
- device and account identifiers (Android advertising ID, App set ID and,
  if any, those of connected accounts).

Each mediation network collects its own data: the networks the game
installs go into the form.

## Logcat

Java writes with the tag `whale_ads` and Rust writes `ADS` lines: `ADS SDK
started, preloading N places`, `ADS network up|down at launch`, `ADS <key>
ready`, `ADS <key> used, loading the next`, `ADS <key> failed to load:
<code> <message>`, `ADS <key> preload restarted`, `ADS no ad to show for
place N`, `ADS <key> failed to show: …` and, in Rust, `ADS the SDK went
silent: the ad ends as …` when the watchdog ends an ad.

## Before pushing

`cargo test -p whale-ads` and `cargo clippy -p whale-ads --all-targets -- -D
warnings`, without and with `--all-features`. CI does not compile Android:
after a change, `cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy
--workspace -- -D warnings`, with and without the game's features, and the
Java with `./gradlew :whale-ads:compileReleaseJavaWithJavac` (a JDK 17:
Gradle 8.11 refuses 25).
