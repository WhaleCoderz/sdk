# whale-consent

Google consent (UMP, `com.google.android.ump:user-messaging-platform`
4.0.0) for a Bevy game on Android: `requestConsentInfoUpdate` on every
launch, the form where one is due, retries, the privacy options, pausing the
game while a form is on screen (`hold`), and showing the form only while
the game is calm (`Calm`). The answer becomes `Signals`, and the game is the
one that passes them on to each SDK.

- **Core** (no Bevy): `Status`, `Signals`, `answer`, `latest`,
  `take_answer`, `form_now`, `retry_wait`, and the failure trail (`Step`,
  `Failure`, `record_failure`, `take_failure`); on Android, `start(Start)`
  and `open_privacy_options()`.
- **Feature `bevy`**: `ConsentPlugin`, the messages
  `ConsentAnswered(Signals)` and `ConsentFailed(Failure)` and the resource
  `Calm(bool)`, plus the loop pause (and the `ConsentHeld(bool)` event).
- **Feature `fake`** (the game turns it on in its dev builds):
  `fake::start(privacy_button)` answers at once, without Android;
  `fake::open_privacy_options()` gives the same answer again.
- **Java** in `android/` (`br.com.whalecoderz.consent.Consent`), Gradle
  module `:whale-consent`.

## The order the game follows

1. `whale_android::init` at the top of `android_main` (the Android core).
2. `ConsentPlugin` in the `App` and, on Android, `whale_consent::start(Start
   { eea_test, reset })` on every launch, in every new activity. The answer
   saved by the previous launch arrives right away; the one from this
   update arrives later. Nothing starts by itself: without `start`, nothing
   happens.
3. On every `ConsentAnswered(signals)` the game passes the signals on
   itself:
   - to Analytics, the Consent Mode signals (`analytics_storage`,
     `ad_storage`, `ad_user_data`, `ad_personalization`) and collection
     (`analytics_storage`);
   - to attribution and remote config, `analytics_storage`;
   - to ads, starting the SDK when `can_request_ads`.

   On every `ConsentFailed(failure)` the game writes the trail to its crash
   report (*The failures*, below).
4. **`UNKNOWN` never arrives** (first launch with no network, UMP failing):
   the Java side sends nothing, and whatever the game turned on before stays
   as it was. Never turn collection on because of a UMP error.
5. The game writes `Calm(true)` on the screens where a form may open by
   itself (loading, menu, end of a match) and `Calm(false)` during a match.
   The resource starts as `false`: the form waits for the game to say so.
6. With `signals.privacy_button` (EEA, United Kingdom, Switzerland) the game
   shows a privacy button that calls `open_privacy_options()`.
7. On desktop, with the `fake` feature, the game reads its own dev variable
   and calls `fake::start(privacy_button)`.

`eea_test` and `reset` are for test builds only: the game reads its own
switch (an intent extra, for example) and passes them in `Start`; the store
build passes `Start::default()`.

## The signals

| UMP status | `analytics_storage` | `ad_storage` | `ad_user_data` | `ad_personalization` |
|---|---|---|---|---|
| `NOT_REQUIRED` (1) | yes | yes | yes | yes |
| `OBTAINED` (3) | purpose 1 | purpose 1 | purposes 1 and 7 | purposes 3 and 4 |
| `REQUIRED` (2) | no | no | no | no |
| `UNKNOWN` (0) | sends nothing | | | |

The purposes come from the `IABTCF_PurposeConsents` that UMP writes to the
app's default preferences, the way Google maps TCF to Consent Mode (Tag
Platform, *Implement TCF strings*). Mapping `analytics_storage` to purpose 1
is this project's choice: Google's table does not map it. An `OBTAINED`
answer without a TCF string (a GPP message, US states) denies everything;
changing that is a decision for the game's owner.

### The failures

What went wrong along the way arrives separately, in the order the Java side
saw it, for the game's crash report: the next time a tester hits a failure,
it shows UMP failing, not just logcat. Each fact is a `Failure`:

- `Error { step, code }`: the UMP call at `step` failed with the
  `FormError` code (1 internal, 2 network, 3 invalid operation, 4 timeout).
  The `step` values: `Update` (`requestConsentInfoUpdate`), `FormLoad`
  (`loadConsentForm`), `FormShow` (`ConsentForm.show`) and `PrivacyOptions`
  (`showPrivacyOptionsForm`). A 2 or a 4 from the update or the form tries
  again (*The retries*).
- `Recovered { step, attempt }`: the update (`Update`) or the form
  (`FormShow`, the end of an attempt) succeeded on attempt `attempt`, after
  the ones that failed. The count restarts on every round: 2 is the first
  retry, and the attempt that the return of the network (or, for the form,
  the game going calm) restarted is 1 again.

The Java side sends through `nativeFailed(step, code)` (on every answer with
an error) and `nativeRecovered(step, attempt)`; the game drains them with
`take_failure()` until `None`, or reads the `ConsentFailed` message, one per
fact. Unlike the answer, no fact is lost between two frames: the queue keeps
up to `FAILURES_KEPT` (16) and, past that, drops the oldest. Only the step,
the code and the attempt number: no personal data, not even the error
message.

## The hold (`hold`) and why

On some GLES drivers (the PowerVR of the LG K41S, 32-bit) the game's
rendering thread and the form's WebView lock each other up: the driver waits
for a free buffer from the game's surface inside `eglMakeCurrent`, holding
libEGL's display lock, while the window drawing (which would free the
buffer) waits for the WebView, which waits for the lock. `main` waits for
the drawing: ANR, and the form never appears.

So the form loads while the game runs (`loadConsentForm`, the WebView off
screen) and is only shown with the game paused:

1. the Java side asks for the hold (`nativeHold(true)`);
2. it waits for `nativeHeld` (up to 2 s) and 250 ms more, for the last
   frame;
3. it shows the form; on close, it releases (`nativeHold(false)`, which
   wakes the loop).

The hold is winit's own waiting (`WinitSettings` set to `Reactive` with no
deadline, woken only by the user event): no thread is blocked, and the
activity lifecycle keeps reaching the native thread. It needs
`WinitSettings` in the world (Bevy's `WinitPlugin`); without the `bevy`
layer, nothing pauses and the Java side shows the form after the 2 s. Never
replace this with `loadAndShowConsentFormIfRequired`: it creates the WebView
and shows it without the hold.

On every hold the library fires the `ConsentHeld(true)` event, in the frame
of the hold and before the loop waits, and `ConsentHeld(false)` when the
game comes back. A game observer can react to it.

Only the activity that owns the form releases the game. If it goes away
with the form open or loading (a recreation), the
`ActivityLifecycleCallbacks` that `start` registers carries the form over to
the game's new activity.

## Calm

The form never opens by itself over a match: the Java side asks
`nativeFormNow` before the load, after it, and with the game paused, right
before showing. What cannot wait waits; when the game writes `Calm(true)`,
the `bevy` layer calls `Consent.calm` and the form opens. Tapping the
privacy button opens it on any screen.

## The retries

UMP gives the form's WebView ~10 s, with no setting, and does not retry. On
errors 2 (network) and 4 (timeout), from the form and from the update, the
Java side asks Rust (`nativeRetry`, rule `retry_wait`): it tries again after
3 s and after 10 s, and then stops. The return of the network (the
`ConnectivityManager` validates a connection) and the privacy button try
once more.

If the options form fails (UMP preloads it at launch, and a WebView that
timed out gives `3 Privacy options form is being loading` for the whole
session), the button asks for a new update and shows the consent form with
the same choices.

## Gradle

- The game's `android/settings.gradle` includes the `:whale-consent` module
  and the `whale` catalog (`gradle/libs.versions.toml`, where `ump` is);
  the game's `app` module depends on it with
  `implementation project(':whale-consent')`.
- The `build.gradle` uses `id 'com.android.library'` without a version: the
  game's build already brings the Android plugin.
- `consumer-rules.pro` keeps the `Consent` class, which Rust calls by name
  (`start`, `openPrivacyOptions`, `calm`).
- The library manifest requests `ACCESS_NETWORK_STATE` (the network
  watcher). The AdMob App ID (`com.google.android.gms.ads.APPLICATION_ID`),
  which UMP reads, is the game's value: it stays in the `app` manifest.

## Console steps (game owner)

1. In AdMob, *Privacy & messaging*: create the GDPR message for the app
   (EEA, United Kingdom and Switzerland) and **publish** it. Without it, the
   update answers `3 Publisher misconfiguration ... no form(s) configured`,
   the status stays `UNKNOWN` in every country and nothing is granted.
2. Check on a device with the app data cleared: outside Europe, logcat shows
   `CONSENT status 1` (`NOT_REQUIRED`).
3. To see the message outside Europe: a test build with `eea_test` (and
   `reset` to redo it). The `CONSENT test` line shows the device hash;
   accepting writes the purposes `11111111111` and gives `CONSENT status 3`.
   Declining is under *Manage options* › *Confirm choices* (the first screen
   has no decline button).

## What UMP collects (Play Data safety)

- It writes the IAB TCF and GPP strings (`IABTCF_*`, `IABGPP_*`) to the
  app's default preferences; the ad SDKs read them on their own.
- It asks Google's server whether the message is due; the region comes from
  that request.
- In the EEA test (test builds only), the MD5 hash of `ANDROID_ID` is sent
  as the test device id.

We found no disclosure page of its own for UMP: it is part of the AdMob flow
and collects no type beyond those of the ads SDK.

## Logcat

The Java side writes with the tag `whale_consent` and Rust writes `CONSENT`
lines: `CONSENT status N, can request ads …, privacy options …` on every
answer, `CONSENT strings: tcf …, gpp …, purposes '…'` on `OBTAINED`,
`CONSENT <step> failed: <code> <message>` on every failure (`update`,
`form load`, `form show`, `privacy options`), `CONSENT form try N in W ms`
and `... gave up` on the retries, `CONSENT ... done on try N` when one
succeeds, and `CONSENT game held for a form` and `CONSENT game still after …
ms` for the hold.

## Before pushing

`cargo test -p whale-consent` and `cargo clippy -p whale-consent
--all-targets -- -D warnings`, without and with `--all-features`. CI does
not compile Android: after a change, `cargo ndk -t arm64-v8a -t armeabi-v7a
-P 31 clippy --workspace -- -D warnings`, with and without the game's
features, and the Java with `./gradlew
:whale-consent:compileReleaseJavaWithJavac` (use a JDK 17: Gradle 8.11
refuses 25).
