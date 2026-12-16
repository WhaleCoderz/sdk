//! A stand-in for the store on a desktop (feature `fake`): the products the
//! game gives it, with its made-up prices; a payment sheet that stays up
//! [`PAYMENT_TIME`] of wall clock and ends as the game asked; each player's
//! list kept apart; and a refund, which takes a purchase out of the next
//! list. The game picks the outcome from its own dev setting.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::info;

use crate::{Outcome, Product, Store, StoreEvent, Transaction};

/// How long the pretend payment sheet stays up.
pub(crate) const PAYMENT_TIME: Duration = Duration::from_secs(1);

/// RevenueCat's `StoreProblemError`: the code a failed pretend purchase
/// ends with.
const STORE_PROBLEM: i32 = 2;
/// RevenueCat's `ProductNotAvailableForPurchaseError`: a product the fake
/// does not sell.
const NOT_AVAILABLE: i32 = 5;

/// How every pretend purchase goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeOutcome {
    /// Paid: `Bought`, then a fresh `Ledger` with it.
    Complete,
    /// The player closed the sheet.
    Cancel,
    /// Paid by a slow method that never confirms here.
    Pending,
    /// The store failed (RevenueCat's `StoreProblemError`).
    Fail,
}

/// [`Store`] with no SDK.
#[derive(Debug)]
pub struct Fake {
    products: Vec<Product>,
    outcome: FakeOutcome,
    /// The player of the last `identify`.
    user: String,
    /// What each player bought and was not refunded, by player.
    bought: BTreeMap<String, Vec<Transaction>>,
    /// The product on the sheet and when the sheet opened.
    paying: Option<(String, Instant)>,
    /// What the fake said and the game has not read yet.
    news: VecDeque<StoreEvent>,
    /// Purchases made, to number the next one.
    count: u32,
}

impl Fake {
    /// Sells `products`, each `(id, printed price, price in micros)` in
    /// Brazilian reais, every purchase ending as `outcome` says. The player
    /// is nobody (`""`) until the first `identify`.
    pub fn new(products: &[(&str, &str, i64)], outcome: FakeOutcome) -> Fake {
        Fake {
            products: products
                .iter()
                .map(|&(id, price, micros)| Product {
                    id: id.to_string(),
                    price: price.to_string(),
                    micros,
                    currency: "BRL".to_string(),
                })
                .collect(),
            outcome,
            user: String::new(),
            bought: BTreeMap::new(),
            paying: None,
            news: VecDeque::new(),
            count: 0,
        }
    }

    /// The store refunds the purchase `id`: the next list leaves it out.
    pub fn refund(&mut self, id: &str) {
        info!("STORE fake refunds {id}");
        for transactions in self.bought.values_mut() {
            transactions.retain(|t| t.id != id);
        }
    }

    /// The player's whole list, as the server sends it.
    fn ledger(&self) -> StoreEvent {
        StoreEvent::Ledger {
            user: self.user.clone(),
            transactions: self.bought.get(&self.user).cloned().unwrap_or_default(),
            fresh: true,
        }
    }

    /// The purchase on the sheet, once the sheet's time passed at `now`.
    fn pay(&mut self, now: Instant) -> Option<StoreEvent> {
        let (_, opened) = self.paying.as_ref()?;
        if now.saturating_duration_since(*opened) < PAYMENT_TIME {
            return None;
        }
        let (product, _) = self.paying.take()?;
        let ended = |outcome| StoreEvent::Ended {
            product: product.clone(),
            outcome,
        };
        if !self.products.iter().any(|p| p.id == product) {
            return Some(ended(Outcome::Failed {
                code: NOT_AVAILABLE,
            }));
        }
        match self.outcome {
            FakeOutcome::Complete => {}
            FakeOutcome::Cancel => return Some(ended(Outcome::Cancelled)),
            FakeOutcome::Pending => return Some(ended(Outcome::Pending)),
            FakeOutcome::Fail => {
                return Some(ended(Outcome::Failed {
                    code: STORE_PROBLEM,
                }));
            }
        }
        self.count += 1;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
        // The clock tells this run's ids from an earlier run's, which the
        // game's book may still hold.
        let transaction = Transaction {
            id: format!("FAKE.{at}.{}", self.count),
            product,
            purchased_at_ms: at,
        };
        self.bought
            .entry(self.user.clone())
            .or_default()
            .push(transaction.clone());
        self.news.push_back(self.ledger());
        Some(StoreEvent::Bought(transaction))
    }

    /// `poll` at `now`: what the fake said first, then the purchase.
    fn poll_at(&mut self, now: Instant) -> Option<StoreEvent> {
        self.news.pop_front().or_else(|| self.pay(now))
    }
}

impl Store for Fake {
    fn products(&self) -> Vec<Product> {
        self.products.clone()
    }

    fn buy(&mut self, product: &str) {
        info!("STORE fake sheet for {product} ({:?})", self.outcome);
        self.paying = Some((product.to_string(), Instant::now()));
    }

    fn restore(&mut self) {
        self.news.push_back(self.ledger());
    }

    fn identify(&mut self, app_user_id: &str) {
        self.user = app_user_id.to_string();
        self.news.push_back(self.ledger());
    }

    fn attribution(&mut self, tenjin_id: Option<&str>, device_ids: bool) {
        info!(
            "STORE fake attribution: tenjin id {}, device ids {device_ids}",
            if tenjin_id.is_some() { "set" } else { "none" }
        );
    }

    fn poll(&mut self) -> Option<StoreEvent> {
        self.poll_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Outcome, Transaction};

    const PACKS: [(&str, &str, i64); 2] = [
        ("pack_a", "R$ 4,99", 4_990_000),
        ("pack_b", "R$ 9,99", 9_990_000),
    ];

    fn fake(outcome: FakeOutcome) -> Fake {
        let mut fake = Fake::new(&PACKS, outcome);
        fake.identify("player-a");
        assert!(
            matches!(fake.poll(), Some(StoreEvent::Ledger { fresh: true, .. })),
            "identify answers with the player's list"
        );
        fake
    }

    /// Buys `product` and lets the sheet's time pass.
    fn bought(fake: &mut Fake, product: &str) -> Vec<StoreEvent> {
        fake.buy(product);
        let later = Instant::now() + PAYMENT_TIME;
        std::iter::from_fn(|| fake.poll_at(later)).collect()
    }

    fn ledger(event: &StoreEvent) -> (&str, Vec<&str>, bool) {
        let StoreEvent::Ledger {
            user,
            transactions,
            fresh,
        } = event
        else {
            panic!("a ledger: {event:?}");
        };
        let ids = transactions.iter().map(|t| t.id.as_str()).collect();
        (user, ids, *fresh)
    }

    #[test]
    fn the_fake_sells_the_products_it_was_given() {
        let fake = Fake::new(&PACKS, FakeOutcome::Complete);
        assert_eq!(
            fake.products()[0],
            Product {
                id: "pack_a".into(),
                price: "R$ 4,99".into(),
                micros: 4_990_000,
                currency: "BRL".into(),
            }
        );
        assert_eq!(fake.products().len(), 2);
    }

    #[test]
    fn the_fake_completes_with_bought_then_a_fresh_ledger() {
        let mut fake = fake(FakeOutcome::Complete);
        fake.buy("pack_a");
        assert_eq!(fake.poll(), None, "the sheet is still up");
        let events = bought(&mut fake, "pack_b");
        assert_eq!(events.len(), 2, "{events:?}");
        let StoreEvent::Bought(Transaction { id, product, .. }) = &events[0] else {
            panic!("bought first: {events:?}");
        };
        assert_eq!(product, "pack_b");
        let (user, ids, fresh) = ledger(&events[1]);
        assert_eq!((user, ids, fresh), ("player-a", vec![id.as_str()], true));
        let again = bought(&mut fake, "pack_a");
        let (_, ids, _) = ledger(&again[1]);
        assert_eq!(ids.len(), 2, "the list holds every purchase");
        assert_ne!(ids[0], ids[1], "one id per purchase");
    }

    #[test]
    fn the_fake_cancel_pending_and_fail_end_without_a_ledger() {
        for (outcome, ended) in [
            (FakeOutcome::Cancel, Outcome::Cancelled),
            (FakeOutcome::Pending, Outcome::Pending),
            (FakeOutcome::Fail, Outcome::Failed { code: 2 }),
        ] {
            let mut fake = fake(outcome);
            assert_eq!(
                bought(&mut fake, "pack_a"),
                [StoreEvent::Ended {
                    product: "pack_a".into(),
                    outcome: ended,
                }],
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn a_product_the_fake_does_not_sell_fails() {
        let mut fake = fake(FakeOutcome::Complete);
        assert_eq!(
            bought(&mut fake, "unlock_a"),
            [StoreEvent::Ended {
                product: "unlock_a".into(),
                outcome: Outcome::Failed { code: 5 },
            }],
            "ProductNotAvailableForPurchaseError"
        );
    }

    #[test]
    fn a_refunded_purchase_leaves_the_next_fresh_ledger() {
        let mut fake = fake(FakeOutcome::Complete);
        let first = bought(&mut fake, "pack_a");
        let StoreEvent::Bought(refunded) = &first[0] else {
            panic!("{first:?}");
        };
        bought(&mut fake, "pack_b");
        fake.refund(&refunded.id);
        fake.restore();
        let restored = fake.poll().expect("the restore's list");
        let (_, ids, fresh) = ledger(&restored);
        assert!(fresh);
        assert_eq!(ids.len(), 1);
        assert!(!ids.contains(&refunded.id.as_str()));
    }

    #[test]
    fn the_fake_answers_identify_with_that_players_ledger() {
        let mut fake = fake(FakeOutcome::Complete);
        bought(&mut fake, "pack_a");
        fake.identify("player-b");
        assert_eq!(
            ledger(&fake.poll().expect("b's list")),
            ("player-b", vec![], true)
        );
        fake.identify("player-a");
        let back = fake.poll().expect("a's list");
        let (user, ids, _) = ledger(&back);
        assert_eq!((user, ids.len()), ("player-a", 1), "each player's own");
    }

    #[test]
    fn the_fake_takes_the_attribution_and_says_nothing() {
        let mut fake = fake(FakeOutcome::Complete);
        fake.attribution(Some("tenjin"), true);
        assert_eq!(fake.poll(), None);
    }
}
