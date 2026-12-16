# whale-store

In-app purchases for a game on Android, through RevenueCat
(`com.revenuecat.purchases:purchases`, version in the catalog
`gradle/libs.versions.toml`) on top of Google Play Billing: the products
with the price the store writes, the purchase, the restore, the player id
and the whole list of what the player bought, which the game reconciles with
its own ledger.

- **Core** (no Bevy): `Product`, `Transaction`, `Outcome`, `StoreEvent`
  and the `Store` trait; `decode_products` and `decode_ledger`, which read
  the lists from Java.
- **Android**: `revenuecat(api_key, app_user_id, product_ids)`, which configures
  RevenueCat and returns the `Store`; the `android/` module
  (`:whale-store`, package `br.com.whalecoderz.store`).
- **`fake` feature** (the game turns it on in its dev build): `Fake::new(products,
  FakeOutcome)`, no Android: the purchase completes, cancels, stays pending
  or fails after 1 s, each player has their own list, and `refund` removes a
  purchase from the next list.

## Order of use

1. **Once per process**, after the consent answer (any answer: buying is a
   service the player asks for), call `revenuecat(api_key, app_user_id, product_ids)`. With no
   key (`""`), or if the call does not reach Java, nothing starts, `None` is
   returned and the log says `STORE off`. The key is the SDK public key for
   Google (`goog_…`), taken from the build environment; it never goes into a
   repository file or the log.
2. Every frame, `poll()` until `None`. What arrives:
   - `Ledger { user, transactions, fresh }`: the whole list of `user`'s
     purchases that are not subscriptions. **The game credits from it**:
     whatever the list has and the game's ledger does not.
   - `Bought(transaction)`: the purchase completed. Good for the notice and
     the funnel, **never for crediting**; the fresh `Ledger` comes right
     behind it.
   - `Ended { product, outcome }`: the purchase did not complete
     (`Cancelled`, `Pending`, `Failed { code }` with the
     `PurchasesErrorCode` code; `Failed { code: 0 }` when `buy` never even
     reached Java).
3. `products()` gives the products with price; empty until RevenueCat
   answers, and empty when no id exists in the store (before they are
   created, with no error: the log says `STORE products 0`). While empty,
   every time the game comes back to the front it asks for the products
   again (a game that launched without internet). The game does not show a
   purchase without a product.
4. `buy(id)` opens the Play payment sheet; `restore()` asks for the list
   again; `identify(id)` switches the player (`logIn`); `attribution(tenjin_id,
   device_ids)`, with attribution consent, hands over the Tenjin install id
   and tells RevenueCat to collect the device ids; without it, it erases the
   Tenjin id and the device ids from the customer.

### What `fresh` means

`fresh` is `true` only when the server sent the list in this session: the
fetch at configure time, the game coming back to the front (each `onResume`
of the game's activity asks for `CustomerInfo` with `FETCH_CURRENT`), the
purchase and the `logIn` to another player. It is `false`:

- when RevenueCat pushed it by itself (`UpdatedCustomerInfoListener`),
  which may be the cache;
- in the `restorePurchases` response: with no purchase to resend, SDK 11.7.0
  answers with `CacheFetchPolicy.default()`, the cache. `restore()` sends
  that one as `false` and immediately asks for a `FETCH_CURRENT`, which
  comes back fresh;
- when the server failed (5xx) with no cache and the SDK built the list on
  the device (`OfflineCustomerInfoCalculator`, verification
  `VERIFIED_ON_DEVICE`): that list has no purchase that is not a
  subscription;
- when a record in the list cannot be read (`decode_ledger` says the list
  came incomplete; the log says `STORE a list lost a record`): the lost
  purchase would look like a refund.

`identify` with the id that is already configured does not call `logIn`
(the SDK would answer from the cache): it asks for the list with
`FETCH_CURRENT`. Only a fresh list shows that a purchase **left** (a
refund): a cached one may be stale.

### The player RevenueCat is serving

Java keeps the last id asked for (the one from `revenuecat` or from
`identify`). A `logIn` that fails (no internet) is retried every time the
game comes back to the front and on every `buy`; while RevenueCat is
another player, `buy` does not open the sheet and ends `Failed` with code 15
(`OperationAlreadyInProgressError`): the purchase would go to the previous
player's customer, whose lists the game ignores. The game also holds its
purchase buttons until a list for the new player arrives.

The list's `user` is the `CustomerInfo`'s `getOriginalAppUserId()`. It
only differs from the id asked for in a customer with aliases, which
RevenueCat creates from an anonymous id or with the old restore behavior
*Share between App User IDs (legacy)*, which a new project does not have.
With own ids from `configure` on (the game never passes an empty id), there
is no alias and the two are equal. The dashboard stays on *Transfer to new
App User ID* (the default; steps below): *Keep with original App User ID*
would make the purchase fail on a Google account already used by another
game id.

RevenueCat consumes a consumable product by itself; a product the player
buys only once is marked **non-consumable** in the dashboard.

## The device ids

RevenueCat is configured with
`DeviceIdentifierCollectionMode.MANUAL_ONLY`: the default sends the device
ids (the advertising id among them) as soon as an attribution id is set.
Here they only go with `attribution(_, true)`, which the game calls with
consent.

`attribution(_, false)` erases `$tenjinId`, `$gpsAdId` and `$ip` from the
customer (Java's `ERASED`, set as `null`; RevenueCat's documentation,
*Deleting Attributes*: `null` or an empty string erase any attribute, and a
reserved one is written by its key with the `$`). These are the ids that
`collectDeviceIdentifiers` in 11.7.0 sets, except `$deviceVersion` (model
and system version, which do not identify the person); it does not set
`$androidId`. The same page says a device id does not change once set; if
the server kept `$gpsAdId` or `$ip` anyway, only the customer's view in the
dashboard (or deleting the customer) removes it.

Attribution ids are customer attributes, and `logIn` only copies them from
an anonymous customer (11.7.0,
`copySubscriberAttributesToNewUserIfOldIsAnonymous`). The player here is
never anonymous, so Java keeps the last ids from `attribution` and sets them
again on the new customer when `logIn` returns.

## RevenueCat dashboard steps (the app owner, once)

1. **Account and project** in RevenueCat; in the project, the **Android
   app** with the game's package.
2. **A Google Cloud service account** with access to the Play Console (the
   permissions RevenueCat's guide lists), and its JSON in the RevenueCat
   app. The credential can take up to 36 h to take effect.
3. The app's **public SDK key** (`goog_…`, under *API keys*) in the CI
   secret and in the local build environment, never in the repository.
4. The **products** created in the Play Console and **imported** into
   RevenueCat; whatever is bought only once marked **non-consumable**.
5. Play's **real-time developer notifications** (RTDN) turned on in
   RevenueCat, to see refunds. The Pub/Sub topic may require billing on the
   Google Cloud project.
6. The **Tenjin integration** turned on in RevenueCat (with whatever it asks
   of Tenjin); the **Firebase** one turned off (the game sends the purchase
   event itself).
7. **Restore behavior** on *Transfer to new App User ID* (Project settings →
   General → *Handling multiple app user IDs*, the default), with no
   separate one for the sandbox.

## Android

- The game includes the module (`implementation project(':whale-store')`);
  RevenueCat brings Billing and the `com.android.vending.BILLING`
  permission: an app that removes it in its manifest cannot sell (Billing
  answers `BILLING_UNAVAILABLE`).
- Java only answers through the `native*` methods, which write to the
  library's state and never panic. `consumer-rules.pro` keeps the class for
  R8.
- Log: the `whale_store` tag (Java) and the `STORE` lines (Rust).
- After changing the Android Rust or the Java: both Android clippy runs
  and `:whale-store:compileReleaseJavaWithJavac`.
