//! In-app purchases for a game, through RevenueCat over Google Play
//! Billing: the products with the prices the store prints, the purchase,
//! the restore, the player's id, and the whole list of what the player
//! bought, which the game reconciles with its own book.
//!
//! The game talks to [`Store`]. It never credits on the purchase's return
//! ([`StoreEvent::Bought`]): it credits what the list ([`StoreEvent::Ledger`])
//! holds and its book does not. The core has no Bevy; a stand-in for a
//! desktop sits behind the feature `fake`. On Android the game starts
//! RevenueCat with `revenuecat`, once per process; Java sends lists as one
//! text each ([`decode_products`], [`decode_ledger`]).

#[cfg(target_os = "android")]
mod android;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod bridge;
mod codec;
#[cfg(feature = "fake")]
mod fake;

#[cfg(target_os = "android")]
pub use android::revenuecat;
pub use codec::{decode_ledger, decode_products};
#[cfg(feature = "fake")]
pub use fake::{Fake, FakeOutcome};

/// A product the store sells, as the store prices it: the game never
/// computes nor writes a price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Product {
    /// The store's product id.
    pub id: String,
    /// The price as the store prints it, in the player's currency
    /// ("R$ 4,99").
    pub price: String,
    /// The price in millionths of `currency` (4 990 000 is 4.99).
    pub micros: i64,
    /// ISO 4217 code of the price.
    pub currency: String,
}

/// One purchase of a product that is not a subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    /// RevenueCat's id of the transaction (`transactionIdentifier`): one per
    /// purchase, never reused.
    pub id: String,
    /// The product bought.
    pub product: String,
    /// When it was bought, in Unix milliseconds.
    pub purchased_at_ms: i64,
}

/// How a purchase that did not close ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The player closed the store's sheet.
    Cancelled,
    /// Paid by a slow method (a bank slip, cash): the list brings it once
    /// the store confirms the payment, maybe days later.
    Pending,
    /// Anything else, with RevenueCat's error code
    /// (`PurchasesErrorCode.getCode()`).
    Failed { code: i32 },
}

/// What the store said, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreEvent {
    /// The whole list of one CustomerInfo. `fresh`: the server sent it in
    /// this session (a fetch, a purchase, a logIn to another player),
    /// never the cache, a list built on the device after a server error
    /// nor one with a record that did not read.
    Ledger {
        /// The player the list belongs to (RevenueCat's original app user
        /// id): one asked before an `identify` may come late.
        user: String,
        transactions: Vec<Transaction>,
        fresh: bool,
    },
    /// A purchase closed: for the screen's notice and the funnel. It never
    /// credits: the `Ledger` that follows does.
    Bought(Transaction),
    /// A purchase that did not close.
    Ended { product: String, outcome: Outcome },
}

/// A store selling products for real money (RevenueCat through JNI, a
/// desktop stand-in, ...). Everything is asynchronous: each call starts
/// something, and its answer comes in `poll`.
pub trait Store: Send + Sync + 'static {
    /// The products on sale with their prices; empty until the store has
    /// loaded them, and empty when none of the game's ids exists in it.
    fn products(&self) -> Vec<Product>;
    /// Starts buying `product` (a real store covers the screen with its
    /// payment sheet). It ends in `Bought` and a fresh `Ledger`, or in
    /// `Ended` (also when the request never reached the store).
    fn buy(&mut self, product: &str);
    /// Sends the store's purchases to the server again: a `Ledger`, then
    /// a fresh one.
    fn restore(&mut self);
    /// The player is now `app_user_id` (RevenueCat's `logIn`): a fresh
    /// `Ledger` of that player. A logIn that fails is tried again; until
    /// it goes through, a `buy` ends `Failed` (it would go to the previous
    /// player). As the current player already, the list is asked again.
    fn identify(&mut self, app_user_id: &str);
    /// With `device_ids` (the player's consent to attribution): the
    /// attribution partner's install id, if the game has one, and the
    /// device's identifiers (the advertising id among them). Without it,
    /// the install id and the identifiers that name the device (the
    /// advertising id, the IP) are erased from the customer, and
    /// `tenjin_id` is not read.
    fn attribution(&mut self, tenjin_id: Option<&str>, device_ids: bool);
    /// The next thing the store said, once each and in order.
    fn poll(&mut self) -> Option<StoreEvent>;
}
