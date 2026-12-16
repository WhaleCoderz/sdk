# whale-telemetry

Usage analytics and crash reporting for a game on Android, with Firebase
(Analytics and Crashlytics, the Java API from BOM 35.1.0): the game's
events, properties and the player id, Consent Mode, the log and keys of the
next crash, and the Rust panic as a fatal crash.

- **Core** (no Bevy, on every target): the `Telemetry` trait (`event`,
  `user_property`, `user_id`, `consent`, `crash_log`, `crash_key`,
  `panicked`), `Measure` (the four Consent Mode signals), the
  `TelemetryEvent` with Firebase's limits checked by `problems` (name of up
  to 40 characters, 25 parameters, text of up to 100, property name of 24
  and value of 36, reserved names), the `bundle` (the parameters packed into
  one string for the Java side) and the `LogTelemetry`, which only writes
  the `TELEMETRY ...` line of each call (the game uses it on desktop and in
  an APK without Firebase). The lines come from `event_line`,
  `property_line`, `user_id_line`, `consent_line`, `crash_log_line` and
  `crash_key_line`.
- **`install_panic_hook(provider)`:** one hook per process. It sends
  `panic at file:line:column: message` to `crash_log`, calls the hook that
  was already there (Rust's; on Android, logcat) and last the provider's
  `panicked`. Install it before building the app: a panic in a plugin's
  `build` gets a report too.
- **Android:** `firebase()` returns the `Firebase` (`Telemetry`) if the APK
  has Firebase, or `None` with the line `TELEMETRY firebase off` (the game
  stays on `LogTelemetry`). Each call writes the same line as
  `LogTelemetry` and then calls the Java side.
- **Feature `bevy`:** `GpuErrorPlugin`, which replaces Bevy's
  `RenderErrorHandler` with a panic (see *Closing without a crash*). Add it
  after `RenderPlugin`: the plugin replaces Bevy's handler with
  `insert_resource`, and before it Bevy's handler wins.
- **Java** in `android/` (`br.com.whalecoderz.telemetry.Telemetry` and
  `ExitReasons`), Gradle module `:whale-telemetry`. The Java log uses the
  tag `whale_telemetry` and `TELEMETRY ...` messages. Nothing calls Rust
  back.
- There is no `fake`: `LogTelemetry` is the stand-in, and the game records
  the calls in its own tests.

## The order the game follows

1. `whale_android::init` at the top of `android_main`.
2. `install_panic_hook` as early as possible, and `firebase()` once (the
   hook keeps the provider).
3. Analytics **starts off** (the game's manifest sets
   `firebase_analytics_collection_enabled` to `false`). It only turns on when
   the game calls `consent(Measure)` with the consent answer: collection
   follows `analytics_storage`, and the other three signals go to Consent
   Mode. With no answer (first launch with no network, a UMP error) what
   held before keeps holding, because `setConsent` and the collection switch
   persist. Properties and the `user_id` set before it turns on are kept and
   sent again when it does. The game decides the four signals; the library
   only passes them on.
4. Crashlytics is **always** on, with or without consent, and gets the
   `user_id` at once (`setUserId`): a crash report carries the player id and
   can be matched with that player's events.
5. The game's `Application.onCreate` calls
   `br.com.whalecoderz.telemetry.ExitReasons.report(this)`: the library
   never starts itself. The `Activity` calls `Telemetry.lifecycle(activity,
   step)` in `onCreate` and `onDestroy` and `Telemetry.gameClosed(activity)`
   in `finish()`.

## Closing without a crash

An `android_main` that returns on its own closes the Activity and leaves the
process alive, with nothing in Crashlytics. Four measures:

- **A GPU error becomes a panic** (`GpuErrorPlugin`): Bevy's default handler
  answers any wgpu error with `AppExit::error()`, silently. The library's
  panics with the error text, and the panic becomes fatal like the others.
- **The close is counted:** `Telemetry.gameClosed` sends the non-fatal
  `GameClosed` (the game activity's `finish()` calls it, because only
  `GameActivity_finish` goes through there). The lifecycle goes out as
  `ACTIVITY` lines in the log and in Crashlytics' `log`. The non-fatal is
  kept on disk and only uploads on the next process start: reopening with
  the process alive does not send it.
- **The previous exit** (`ExitReasons.report`): on the next launch, each new
  exit of the main process becomes a `PreviousExit` non-fatal with the
  `ApplicationExitInfo`, except what the player asked for or an update.
  `getHistoricalProcessExitReasons` does not see a close with the process
  alive. A crash that Crashlytics caught also shows up as `PreviousExit`:
  accepted, because that copy is what remains when the report does not go
  out.
- **The exit stage** (`ExitReasons.reach`, `reach_stage` in Rust): each
  startup stage goes to `setProcessStateSummary` (up to 128 bytes,
  `[a-z0-9_]`; line `EXIT stage <stage>` in the log) and the system keeps it
  with the process exit. The `PreviousExit` text ends in `stage=<stage>`, the
  last one written; `stage=none` when the process exited before the first.
  So an `EXIT_SELF` without a crash says how far the game got.

## A panic becomes a crash

On Android a panic only unwinds: `android_main` exits, the game closes, the
process stays and Crashlytics sees nothing. `Firebase`'s `panicked` calls
`Telemetry.panic`, which throws a `RuntimeException` (`RustPanic`) on its
own thread, with the panic text and a `rust.panic(file:line)` frame so each
panic site becomes its own issue. The fatal report goes out with the message
and the keys, and the system ends the process. The last `log` may be
missing from it (Crashlytics writes logs on another queue), the message is
not. Every panic counts, even one that a library catches.

## Gradle

The module brings the Firebase BOM (35.1.0), and `firebase-analytics` and
`firebase-crashlytics` from the `whale` catalog
(`gradle/libs.versions.toml`). The app inherits **nothing** beyond that: it
keeps the BOM at the library's version, `firebase-crashlytics-ndk` (native
stacks), the plugins `com.google.gms.google-services` and
`com.google.firebase.crashlytics` (applied only when `google-services.json`
is there) and the upload of symbols and mapping. An APK built without
`google-services.json` compiles and runs: `firebase()` returns `None` and
the game stays on `LogTelemetry`. `consumer-rules.pro` keeps the classes
that Rust and the game call by name.

## In the console (the game owner sets this up)

**Analytics**
1. In the Firebase console, create the project and the Android app (the
   game's package name, SHA-1 if there is a sign-in) and download
   `google-services.json`: it goes in the game's `app` module and **never
   goes into git**.
2. Under *Analytics*, check the app's data stream and turn on *Google
   signals* only if the privacy policy says so. Events that are conversions
   are marked under *Events › Mark as key event*.
3. Parameters and properties only become dimensions once registered under
   *Custom definitions* (same name as in the event, event or user scope).
   Register each one the day its event ships: earlier history is not
   backfilled.

**Crashlytics**
1. Under *Crashlytics*, enable the service for the app. The first crash (or
   a `RustPanic`) opens the dashboard; the app already sends the symbols and
   the R8 mapping when the release uses `-PcrashlyticsUpload`.
2. The non-fatals (`GameClosed`, `PreviousExit`) show up on the *Non-fatals*
   tab, and the keys and logs on each report's page.

**DebugView** (watching a test device in real time)
1. `adb shell setprop debug.firebase.analytics.app <package>` on the test
   device (and `adb shell setprop debug.firebase.analytics.app .none.` to
   turn it off). Analytics only collects after the consent answer.
2. Under *Analytics › DebugView* pick the device: each event arrives within
   seconds, with its parameters. The `TELEMETRY event ...` line in logcat
   shows the same thing, before it is sent.

## What Firebase collects

- **Analytics** (after `consent` with `analytics_storage`): the app instance
  id, the advertising id (when the game allows it, with the ad signals),
  device data (model, Android version, language, country, app version),
  sessions, and the events and properties the game sends. Nothing personal:
  the game only sends ids and counts.
- **Crashlytics** (always): the error stack, the app state, device metadata,
  an installation UUID, and the session's logs and keys. `ExitReasons` sends
  the `ApplicationExitInfo` text of the previous process.
- The game declares this in its Play Data safety form and its privacy
  policy.
