# whale-attribution

Install and ad-revenue attribution for an Android game, using the Tenjin SDK
(`com.tenjin:android-sdk` 2.1.0): which campaign an install came from, the
player's events, and what each ad impression paid. Privacy and consent are
not handled here: they belong to `whale-consent`, and the game starts the SDK
only when its answer allows it.

- **Core** (no Bevy, on every target): the `Attribution` trait (`event`,
  `event_with_value`, `ad_impression`, `customer_user_id`, `consent` and
  `installation_id`, which is `None` by default), `AdRevenue`,
  `impression_json` and `LogAttribution`, which only writes the
  `ATTRIBUTION ...` line of each call (the game uses it on desktop and before
  the SDK starts). The lines come from `event_line`, `impression_line`,
  `customer_line` and `consent_line`.
- **Android:** `tenjin(sdk_key)`, which returns the `Tenjin` (`Attribution`).
  With an empty key (a build made without it) it writes `ATTRIBUTION off:
  built without the SDK key` and returns `None`; the game carries on with
  `LogAttribution`. The key is never written anywhere: not to the log, not
  in the test.
- **Java** in `android/` (`br.com.whalecoderz.attribution.Attribution`),
  Gradle module `:whale-attribution`. Nothing calls back into Rust; only
  `installationId` returns a value.
- There is no `fake`: `LogAttribution` is the stand-in, and the game records
  the calls in its own tests.

## The order the game follows

1. `whale_android::init` at the start of `android_main`.
2. After the **first consent answer**, once per app (an activity recreation
   repeats it, with no effect): `tenjin(key)`, and on the returned `Tenjin`
   `customer_user_id(id)` and `consent(measure)`. Later answers call only
   `consent`. Before that the SDK is not even created (`tenjin` only stores
   the key; the SDK reads the advertising id and the referrer when it is
   created, so it is created on the first `consent(true)`, and a
   `consent(false)` before it touches nothing in the SDK; a repeated
   `consent(true)` does not connect again; the player id set before that,
   or during a `consent(false)`, is kept in memory only (the last one) and
   goes to the SDK on the next `consent(true)`, nothing is sent before). An
   event, an impression or a consent call made before `tenjin`, or an event
   and an impression after `consent(false)`, is dropped, and each one writes
   its own line:
   `ATTRIBUTION event <name> dropped: not started`,
   `ATTRIBUTION impression dropped: not started`,
   `ATTRIBUTION customer user id dropped: not started` (before `tenjin`) and
   `ATTRIBUTION consent optIn dropped: not started` or
   `ATTRIBUTION consent optOut dropped: not started`.
3. One event per action: `event`, `event_with_value` (the value becomes
   Java's `int`, clamped to its largest and smallest values).
4. On every paid impression, `ad_impression(&AdRevenue)`. The game converts
   the ads library's type into `AdRevenue` (one library does not depend on
   another). `precision` is the SDK's code, 0 to 3 (unknown, estimated,
   publisher-provided, precise); any other value becomes 0.
5. So that the store library can send purchases to Tenjin (RevenueCat's
   `$tenjinId`), call `installation_id()`: the SDK's installation id
   (`getAnalyticsInstallationId`), which the Java code stores on the first
   `consent(true)`, because the SDK is created there. Before that, without
   the key, and on `LogAttribution`, it is `None`. `optIn` runs later, on the
   main thread: ask again until the id arrives. The call writes no line.

## `connect`

The Tenjin SDK only counts the session if `connect()` runs every time the
game comes back to the foreground. The Java code registers an
`ActivityLifecycleCallbacks` on the `Application` when the game calls
`tenjin`, and `onActivityResumed` calls `connect()` only after an `optIn`.
`optIn` itself connects once right away, because the activity is already
resumed when the first answer arrives. After an `optOut` nothing connects
until a new `optIn`.

## Consent through our own signals

`consent(true)` calls `optIn()` and `consent(false)` calls `optOut()`. The
game decides from the `whale-consent` Signals (the UMP answer and the Play
policy), and the Java code **never** calls `optInOutUsingCMP()`: that method
would make the SDK decide on its own, by reading the CMP on the device, what
the game has already decided from its signals. One single source of consent.

## In the dashboards (the game's owner sets these)

- **Test Devices** (Tenjin): register the ad id of the test device, or the
  test events land in the production account.
- **Impression-level ad revenue** (AdMob, under Settings > Account): turn it
  on, or the impression arrives without a value.
- **Doubled revenue:** the AdMob channel in Tenjin also pulls revenue through
  its API. Check in *Ad Monetization* that the same revenue does not arrive
  twice (the SDK's, through `ad_impression`, and the channel's API).

## Gradle

The module brings the Tenjin SDK, `installreferrer`,
`play-services-ads-identifier` and `play-services-appset` from the `whale`
catalog (`gradle/libs.versions.toml`). The library's manifest declares the
`com.google.android.gms.permission.AD_ID` permission and the
`TENJIN_APP_STORE` `<meta-data>`, whose value is the placeholder
`${tenjinAppStore}`: the app sets it in `manifestPlaceholders`
(`googleplay`), or the manifest merge fails. `consumer-rules.pro` keeps the
class that Rust calls by name and the packages that Tenjin's guide asks for.

## What the SDK collects

After `optIn`: the advertising id (Google Advertising ID, which the `AD_ID`
permission allows), the App Set ID, the Play install referrer, the Firebase
app instance id (when Firebase is in the app) and device data (model,
Android version, language, country, app version, network). The game must
declare this in its Play Data safety form and in its privacy policy.
