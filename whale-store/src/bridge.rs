//! What Java said, and the store over it. `Store.java` writes into the
//! [`Bridge`] from its callbacks through the natives in `android.rs`, which
//! only set state; the game's `poll` empties it and `products` reads it,
//! with no JNI call. The calls into Java are the game's requests ([`Java`];
//! JNI on Android).

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use log::{info, warn};

use crate::codec::{decode_ledger, decode_products};
use crate::{Outcome, Product, Store, StoreEvent, Transaction};

/// The most news kept for the game: past it the oldest goes. The game
/// polls every frame, so only one that never reads reaches it.
pub(crate) const NEWS_KEPT: usize = 32;

/// `Store.java`'s codes of how a purchase that did not close ended.
pub(crate) const CANCELLED: i32 = 0;
pub(crate) const PENDING: i32 = 1;
pub(crate) const FAILED: i32 = 2;

/// How a purchase that did not close ended, from `Store.java`'s `outcome`
/// and RevenueCat's error `code`.
pub(crate) fn outcome_from_java(outcome: i32, code: i32) -> Option<Outcome> {
    match outcome {
        CANCELLED => Some(Outcome::Cancelled),
        PENDING => Some(Outcome::Pending),
        FAILED => Some(Outcome::Failed { code }),
        _ => None,
    }
}

/// What Java said and the game has not read.
struct State {
    products: Vec<Product>,
    news: VecDeque<StoreEvent>,
}

/// What Java said, written from its callbacks and read by the game. The
/// lock holds only plain data and nothing inside it can panic, so a
/// poisoned lock still holds whole state (`PoisonError::into_inner`).
pub(crate) struct Bridge {
    state: Mutex<State>,
}

impl Bridge {
    pub(crate) const fn new() -> Bridge {
        Bridge {
            state: Mutex::new(State {
                products: Vec::new(),
                news: VecDeque::new(),
            }),
        }
    }

    fn locked(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, event: StoreEvent) {
        let mut state = self.locked();
        if state.news.len() >= NEWS_KEPT {
            warn!("STORE the game reads no news, the oldest dropped");
            state.news.pop_front();
        }
        state.news.push_back(event);
    }

    /// The products RevenueCat found, in `Store.java`'s text.
    pub(crate) fn products(&self, text: &str) {
        let products = decode_products(text);
        info!("STORE products {}", products.len());
        self.locked().products = products;
    }

    /// The whole list of `user`, in `Store.java`'s text. One with a record
    /// that does not read is never fresh: the game would take the purchase
    /// it lost for a refund.
    pub(crate) fn ledger(&self, user: String, text: &str, fresh: bool) {
        let (transactions, complete) = decode_ledger(text);
        if fresh && !complete {
            warn!("STORE a list lost a record: not fresh");
        }
        let fresh = fresh && complete;
        info!(
            "STORE list of {} purchases ({})",
            transactions.len(),
            if fresh { "fresh" } else { "pushed" }
        );
        self.push(StoreEvent::Ledger {
            user,
            transactions,
            fresh,
        });
    }

    /// A purchase closed.
    pub(crate) fn bought(&self, transaction: Transaction) {
        info!("STORE bought {}", transaction.product);
        self.push(StoreEvent::Bought(transaction));
    }

    /// A purchase of `product` did not close: `Store.java`'s `outcome` with
    /// RevenueCat's error `code`. An unknown outcome is dropped.
    pub(crate) fn ended(&self, product: String, outcome: i32, code: i32) {
        let Some(outcome) = outcome_from_java(outcome, code) else {
            warn!("STORE unknown end {outcome} of {product}, dropped");
            return;
        };
        info!("STORE {product} ended: {outcome:?}");
        self.push(StoreEvent::Ended { product, outcome });
    }

    fn listed(&self) -> Vec<Product> {
        self.locked().products.clone()
    }

    fn next(&self) -> Option<StoreEvent> {
        self.locked().news.pop_front()
    }
}

/// The game's requests to `Store.java`. `configure` and `buy` say whether
/// the call reached Java (no activity, no class or a JNI error: `false`).
pub(crate) trait Java: Send + Sync {
    /// `product_ids` one per line.
    fn configure(&self, api_key: &str, app_user_id: &str, product_ids: &str) -> bool;
    fn buy(&self, product: &str) -> bool;
    fn restore(&self);
    fn identify(&self, app_user_id: &str);
    /// `tenjin_id` empty for none.
    fn attribution(&self, tenjin_id: &str, device_ids: bool);
}

/// [`Store`] over RevenueCat: requests go to Java, answers come from the
/// [`Bridge`].
pub(crate) struct RevenueCat {
    java: Box<dyn Java>,
    bridge: &'static Bridge,
}

impl RevenueCat {
    pub(crate) fn new(java: Box<dyn Java>, bridge: &'static Bridge) -> RevenueCat {
        RevenueCat { java, bridge }
    }
}

/// The store over `java` once it configured RevenueCat with the game's
/// public SDK key `api_key` as the player `app_user_id`, selling
/// `product_ids`. `None`, and a `STORE off` line, with an empty key (a
/// build without it) or when the call did not reach Java. The key never
/// goes to the log.
pub(crate) fn connect(
    java: Box<dyn Java>,
    bridge: &'static Bridge,
    api_key: &str,
    app_user_id: &str,
    product_ids: &[String],
) -> Option<RevenueCat> {
    if api_key.is_empty() {
        info!("STORE off: built without the SDK key");
        return None;
    }
    info!("STORE configure: {} products", product_ids.len());
    if !java.configure(api_key, app_user_id, &product_ids.join("\n")) {
        warn!("STORE off: the configure did not reach Java");
        return None;
    }
    Some(RevenueCat::new(java, bridge))
}

impl Store for RevenueCat {
    fn products(&self) -> Vec<Product> {
        self.bridge.listed()
    }

    fn buy(&mut self, product: &str) {
        info!("STORE buy {product}");
        if !self.java.buy(product) {
            // No sheet will close: the game's pending pack ends here.
            self.bridge.ended(product.to_string(), FAILED, 0);
        }
    }

    fn restore(&mut self) {
        self.java.restore();
    }

    fn identify(&mut self, app_user_id: &str) {
        self.java.identify(app_user_id);
    }

    fn attribution(&mut self, tenjin_id: Option<&str>, device_ids: bool) {
        self.java.attribution(tenjin_id.unwrap_or(""), device_ids);
    }

    fn poll(&mut self) -> Option<StoreEvent> {
        self.bridge.next()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::codec::{FIELD, RECORD};

    const JAVA: &str = include_str!("../android/src/main/java/br/com/whalecoderz/store/Store.java");

    /// The text after `static final <kind> NAME = ` up to the `;`.
    fn java_value(kind: &str, name: &str) -> &'static str {
        let (_, after) = JAVA
            .split_once(&format!("static final {kind} {name} = "))
            .unwrap_or_else(|| panic!("Store.java declares {name}"));
        after.split(';').next().unwrap()
    }

    /// The `n` of `static final int NAME = n;` in `Store.java`.
    fn java_code(name: &str) -> i32 {
        java_value("int", name).parse().unwrap()
    }

    #[test]
    fn the_outcome_codes_match_the_java() {
        assert_eq!(java_code("CANCELLED"), CANCELLED);
        assert_eq!(java_code("PENDING"), PENDING);
        assert_eq!(java_code("FAILED"), FAILED);
        assert_eq!(
            outcome_from_java(java_code("CANCELLED"), 1),
            Some(Outcome::Cancelled)
        );
        assert_eq!(
            outcome_from_java(java_code("PENDING"), 20),
            Some(Outcome::Pending)
        );
        assert_eq!(
            outcome_from_java(java_code("FAILED"), 10),
            Some(Outcome::Failed { code: 10 })
        );
        assert_eq!(outcome_from_java(3, 0), None);
    }

    #[test]
    fn the_separators_match_the_java() {
        let escaped = |c: char| format!("'\\u{:04x}'", u32::from(c));
        assert_eq!(java_value("char", "RECORD"), escaped(RECORD));
        assert_eq!(java_value("char", "FIELD"), escaped(FIELD));
    }

    /// A refusal erases Tenjin's install id and the device's identifiers
    /// RevenueCat's `collectDeviceIdentifiers` sets in 11.7.0 (the
    /// advertising id and the IP; it sets no Android ID). The device's
    /// model and system (`$deviceVersion`) name no one and stay.
    #[test]
    fn a_refusal_erases_the_install_id_the_ad_id_and_the_ip() {
        let erased: Vec<&str> = java_value("String", "ERASED")
            .trim_matches('"')
            .split(',')
            .collect();
        assert_eq!(erased, ["$tenjinId", "$gpsAdId", "$ip"]);
    }

    /// The requests Java got, in order.
    #[derive(Default)]
    struct Calls(Mutex<Vec<String>>);

    /// Java's side in the tests: `reaches` false is a call that never got
    /// there (no activity, no class, a JNI error).
    struct Recorder {
        calls: Arc<Calls>,
        reaches: bool,
    }

    impl Recorder {
        fn note(&self, call: String) {
            self.calls.0.lock().unwrap().push(call);
        }
    }

    impl Java for Recorder {
        fn configure(&self, api_key: &str, app_user_id: &str, product_ids: &str) -> bool {
            self.note(format!("configure {api_key} {app_user_id} {product_ids:?}"));
            self.reaches
        }
        fn buy(&self, product: &str) -> bool {
            self.note(format!("buy {product}"));
            self.reaches
        }
        fn restore(&self) {
            self.note("restore".into());
        }
        fn identify(&self, app_user_id: &str) {
            self.note(format!("identify {app_user_id}"));
        }
        fn attribution(&self, tenjin_id: &str, device_ids: bool) {
            self.note(format!("attribution '{tenjin_id}' {device_ids}"));
        }
    }

    fn recorder(reaches: bool) -> (Box<dyn Java>, Arc<Calls>) {
        let calls = Arc::new(Calls::default());
        let java = Recorder {
            calls: Arc::clone(&calls),
            reaches,
        };
        (Box::new(java), calls)
    }

    fn bridge() -> &'static Bridge {
        Box::leak(Box::new(Bridge::new()))
    }

    /// A store whose calls reach Java or, with `reaches` false, do not.
    fn store_reaching(reaches: bool) -> (RevenueCat, &'static Bridge, Arc<Calls>) {
        let bridge = bridge();
        let (java, calls) = recorder(reaches);
        (RevenueCat::new(java, bridge), bridge, calls)
    }

    fn store() -> (RevenueCat, &'static Bridge, Arc<Calls>) {
        store_reaching(true)
    }

    #[test]
    fn the_store_starts_once_the_configure_reached_java() {
        let ids = ["pack_a".to_string(), "pack_b".to_string()];
        let (java, calls) = recorder(true);
        assert!(connect(java, bridge(), "public-key", "player-a", &ids).is_some());
        assert_eq!(
            *calls.0.lock().unwrap(),
            ["configure public-key player-a \"pack_a\\npack_b\""]
        );
        let (java, _) = recorder(false);
        assert!(
            connect(java, bridge(), "public-key", "player-a", &ids).is_none(),
            "the configure never reached Java: no store"
        );
        let (java, calls) = recorder(true);
        assert!(
            connect(java, bridge(), "", "player-a", &ids).is_none(),
            "a build without the key"
        );
        assert!(calls.0.lock().unwrap().is_empty(), "nothing starts");
    }

    /// A sheet that never opens would leave the game's pending pack, and
    /// every pack button with it, waiting for an answer that never comes.
    #[test]
    fn a_purchase_that_never_reaches_java_ends_failed() {
        let (mut lost, _, _) = store_reaching(false);
        lost.buy("pack_a");
        assert_eq!(
            lost.poll(),
            Some(StoreEvent::Ended {
                product: "pack_a".into(),
                outcome: Outcome::Failed { code: 0 },
            })
        );
        assert_eq!(lost.poll(), None);
        let (mut store, _, _) = store();
        store.buy("pack_a");
        assert_eq!(store.poll(), None, "Java answers when the sheet closes");
    }

    #[test]
    fn the_requests_go_to_java_as_the_game_made_them() {
        let (mut store, _, calls) = store();
        store.buy("pack_a");
        store.restore();
        store.identify("player-b");
        store.attribution(None, false);
        store.attribution(Some("tenjin-1"), true);
        assert_eq!(
            *calls.0.lock().unwrap(),
            [
                "buy pack_a",
                "restore",
                "identify player-b",
                "attribution '' false",
                "attribution 'tenjin-1' true",
            ]
        );
    }

    #[test]
    fn the_products_are_the_last_java_found() {
        let (store, bridge, _) = store();
        assert!(
            store.products().is_empty(),
            "none before RevenueCat answers"
        );
        bridge.products(&format!("a{FIELD}R$ 1,00{FIELD}1000000{FIELD}BRL"));
        assert_eq!(store.products()[0].price, "R$ 1,00");
        bridge.products("");
        assert!(store.products().is_empty(), "a failed load leaves none");
    }

    #[test]
    fn the_news_comes_once_each_and_in_order() {
        let (mut store, bridge, _) = store();
        let bought = Transaction {
            id: "t1".into(),
            product: "a".into(),
            purchased_at_ms: 5,
        };
        bridge.bought(bought.clone());
        bridge.ledger("p".into(), &format!("t1{FIELD}a{FIELD}5"), true);
        bridge.ended("b".into(), 0, 1);
        bridge.ended("c".into(), 7, 0);
        assert_eq!(store.poll(), Some(StoreEvent::Bought(bought.clone())));
        assert_eq!(
            store.poll(),
            Some(StoreEvent::Ledger {
                user: "p".into(),
                transactions: vec![bought],
                fresh: true,
            })
        );
        assert_eq!(
            store.poll(),
            Some(StoreEvent::Ended {
                product: "b".into(),
                outcome: Outcome::Cancelled,
            })
        );
        assert_eq!(store.poll(), None, "an unknown end is dropped");
    }

    /// A purchase missing from a fresh list is a refund: a list that lost
    /// a record never says it was fresh.
    #[test]
    fn a_list_with_a_record_that_does_not_read_is_not_fresh() {
        let (mut store, bridge, _) = store();
        let text = format!("t1{FIELD}a{FIELD}5{RECORD}t2{FIELD}a");
        bridge.ledger("p".into(), &text, true);
        match store.poll() {
            Some(StoreEvent::Ledger {
                transactions,
                fresh,
                ..
            }) => {
                assert_eq!(transactions.len(), 1);
                assert!(!fresh);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn news_the_game_never_reads_keeps_only_the_latest() {
        let (mut store, bridge, _) = store();
        for at in 0..=NEWS_KEPT {
            bridge.ledger(format!("p{at}"), "", false);
        }
        let users: Vec<String> = std::iter::from_fn(|| store.poll())
            .map(|event| match event {
                StoreEvent::Ledger { user, .. } => user,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(users.len(), NEWS_KEPT);
        assert_eq!(users[0], "p1", "the oldest went");
    }
}
