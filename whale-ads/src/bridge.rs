//! What Java said, and the provider over it. `Ads.java` writes into the
//! [`Bridge`] from its threads (the SDK's callbacks, the activity's, the
//! network's) through the natives in `android.rs`, which only set state:
//! the game asks `is_ready` for each place every frame without a JNI call.
//! The only calls into Java are `show` and `retry` ([`Java`]; JNI on
//! Android). The [`Watch`] turns the SDK's silence into a result, so every
//! ad shown ends in `poll`.
//!
//! A failed load (#710) is reported once per place until an ad loads there
//! again. The SDK retries on its own, ever slower; a place that failed asks
//! for a fresh load when a screen offers it or the game comes back in
//! front, at most every `RETRY_GAP`. When the network comes back (#793:
//! Android validated a connection again), every failing place asks at
//! once, gap or not: the retry on resume fires before Wi-Fi is up, and the
//! gap then held the ads back ~20 s.
//!
//! Java also says where the service is at launch (#795): up once the SDK
//! started, or offline when the launch found no network. Each launch counts
//! on its own (#806): a new game in the process starts from `Starting`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use log::warn;

use crate::watch::{Sighting, Watch};
use crate::{AdPaid, AdResult, LoadFailure, Place, RETRY_GAP, RewardedAds, Service};

/// The most impressions kept for the game: past it the oldest goes. One
/// comes per ad watched, so only a game that never reads them reaches it.
pub(crate) const PAID_KEPT: usize = 16;

/// What happened to a shown ad, as `Ads.java` numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AdEvent {
    /// The ad covers the game.
    Shown,
    /// The player earned the reward.
    Rewarded,
    /// The ad closed, or could not show.
    Closed,
}

impl AdEvent {
    pub(crate) fn from_java(code: i32) -> Option<AdEvent> {
        match code {
            0 => Some(AdEvent::Shown),
            1 => Some(AdEvent::Rewarded),
            2 => Some(AdEvent::Closed),
            _ => None,
        }
    }
}

/// Where the service is, as `Ads.java` numbers it (0 is starting).
pub(crate) fn service_from_java(code: i32) -> Option<Service> {
    match code {
        0 => Some(Service::Starting),
        1 => Some(Service::Up),
        2 => Some(Service::Offline),
        _ => None,
    }
}

/// The code `service_from_java` reads back.
fn service_code(service: Service) -> u8 {
    match service {
        Service::Starting => 0,
        Service::Up => 1,
        Service::Offline => 2,
    }
}

/// The places' keys, or their units, one per line, as `Ads.start` reads
/// them.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn java_lines(places: &[Place], field: fn(&Place) -> &'static str) -> String {
    places.iter().map(field).collect::<Vec<_>>().join("\n")
}

/// One place's loads.
#[derive(Debug, Default, Clone, Copy)]
struct Slot {
    ready: bool,
    /// The last load failed and none loaded since (#710).
    failing: bool,
    /// The code of the failure that started the streak, until the game
    /// reads it.
    unreported: Option<u32>,
}

/// What Java said, written from its threads and read by the game. Every
/// lock holds only plain data and nothing inside one can panic, so a
/// poisoned lock still holds whole state (`PoisonError::into_inner`).
pub(crate) struct Bridge {
    slots: Mutex<Vec<Slot>>,
    /// The game's activity came back in front since the last `retry`.
    resumed: AtomicBool,
    /// The network came back since the last `retry` (#793).
    online: AtomicBool,
    /// Where the service is (`service_code`, #795).
    service: AtomicU8,
    sighting: Mutex<Sighting>,
    paid: Mutex<VecDeque<AdPaid>>,
}

/// `mutex`'s data, also after a panic elsewhere.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Bridge {
    pub(crate) const fn new() -> Bridge {
        Bridge {
            slots: Mutex::new(Vec::new()),
            resumed: AtomicBool::new(false),
            online: AtomicBool::new(false),
            service: AtomicU8::new(0),
            sighting: Mutex::new(Sighting {
                id: 0,
                covered: false,
                front: true,
                rewarded: false,
                closed: false,
            }),
            paid: Mutex::new(VecDeque::new()),
        }
    }

    /// A game starts in the process with `places` places (#806): the
    /// service of the one before (an activity that closed) says nothing
    /// about this launch, and Java tells this one's right after. What the
    /// places loaded stays: the SDK's preloads live with the process.
    pub(crate) fn open(&self, places: usize) {
        locked(&self.slots).resize(places, Slot::default());
        self.service
            .store(service_code(Service::Starting), Ordering::Relaxed);
    }

    /// `change` on `place`'s loads; news of a place the game never started
    /// changes nothing.
    fn with_slot(&self, place: usize, change: impl FnOnce(&mut Slot)) {
        if let Some(slot) = locked(&self.slots).get_mut(place) {
            change(slot);
        }
    }

    fn slot(&self, place: usize) -> Slot {
        locked(&self.slots).get(place).copied().unwrap_or_default()
    }

    /// The SDK loaded an ad for `place` (`true`) or has none (`false`).
    pub(crate) fn loaded(&self, place: usize, ready: bool) {
        self.with_slot(place, |slot| {
            slot.ready = ready;
            slot.failing &= !ready;
        });
    }

    /// The SDK failed to load an ad for `place` with error `code`: the
    /// first failure of a streak waits to be reported.
    pub(crate) fn failed(&self, place: usize, code: i32) {
        self.with_slot(place, |slot| {
            if !slot.failing {
                slot.failing = true;
                slot.unreported = Some(code.max(0).unsigned_abs());
            }
        });
    }

    fn is_failing(&self, place: usize) -> bool {
        self.slot(place).failing
    }

    fn is_ready(&self, place: usize) -> bool {
        self.slot(place).ready
    }

    /// The next failure not yet reported, once each, the lowest place
    /// first.
    fn take_failure(&self) -> Option<LoadFailure> {
        locked(&self.slots)
            .iter_mut()
            .enumerate()
            .find_map(|(place, slot)| {
                let code = slot.unreported.take()?;
                Some(LoadFailure { place, code })
            })
    }

    /// The game came back in front since the last call, once.
    fn take_resumed(&self) -> bool {
        self.resumed.swap(false, Ordering::Relaxed)
    }

    /// The network came back since the last call, once.
    fn take_online(&self) -> bool {
        self.online.swap(false, Ordering::Relaxed)
    }

    /// Android validated a connection again (#793).
    pub(crate) fn back_online(&self) {
        self.online.store(true, Ordering::Relaxed);
    }

    /// `place`'s ad is about to show as `id`: it is spent, and the news of
    /// older ads no longer counts.
    fn begin(&self, place: usize, id: u32) {
        self.with_slot(place, |slot| slot.ready = false);
        *locked(&self.sighting) = Sighting {
            id,
            front: true,
            ..Sighting::default()
        };
    }

    /// The SDK's news about the ad shown as `id`.
    pub(crate) fn ad_event(&self, id: u32, event: AdEvent) {
        let mut seen = locked(&self.sighting);
        if seen.id != id {
            return;
        }
        match event {
            AdEvent::Shown => seen.covered = true,
            AdEvent::Rewarded => seen.rewarded = true,
            AdEvent::Closed => seen.closed = true,
        }
    }

    /// The game's activity resumed (`true`) or paused (`false`).
    pub(crate) fn front(&self, front: bool) {
        if front {
            self.resumed.store(true, Ordering::Relaxed);
        }
        let mut seen = locked(&self.sighting);
        seen.front = front;
        seen.covered |= !front;
    }

    fn sighting(&self) -> Sighting {
        *locked(&self.sighting)
    }

    /// Java's news of the service (#795); an unknown code changes nothing.
    pub(crate) fn set_service(&self, code: i32) {
        if let Some(service) = service_from_java(code) {
            self.service.store(service_code(service), Ordering::Relaxed);
        }
    }

    fn service(&self) -> Service {
        service_from_java(i32::from(self.service.load(Ordering::Relaxed)))
            .unwrap_or(Service::Starting)
    }

    /// An impression paid: kept until the game reads it.
    pub(crate) fn paid(&self, paid: AdPaid) {
        let mut queue = locked(&self.paid);
        if queue.len() == PAID_KEPT {
            queue.pop_front();
        }
        queue.push_back(paid);
    }

    fn take_paid(&self) -> Option<AdPaid> {
        locked(&self.paid).pop_front()
    }
}

/// The calls into Java: JNI on Android, a stand-in in the tests.
pub(crate) trait Java: Send + Sync + 'static {
    /// Shows `place`'s preloaded ad, its news tagged `ad`.
    fn show(&self, place: usize, ad: u32);
    /// Starts `place`'s preload over: its load failed.
    fn retry(&self, place: usize);
}

/// [`RewardedAds`] over the bridge: AdMob's rewarded ads through `Ads.java`.
pub struct AdMob {
    java: Box<dyn Java>,
    bridge: &'static Bridge,
    /// The id of the last ad shown.
    shown: u32,
    watch: Option<Watch>,
    /// When each place last asked for a load.
    retried: Vec<Option<Instant>>,
}

impl AdMob {
    pub(crate) fn new(java: Box<dyn Java>, bridge: &'static Bridge, places: usize) -> AdMob {
        AdMob {
            java,
            bridge,
            shown: 0,
            watch: None,
            retried: vec![None; places],
        }
    }

    /// The ad's result at `now` (`poll` reads the clock).
    fn poll_at(&mut self, now: Instant) -> Option<AdResult> {
        let seen = self.bridge.sighting();
        let result = self.watch.as_mut()?.step(seen, now)?;
        self.watch = None;
        if !seen.closed {
            warn!("ADS the SDK went silent: the ad ends as {result:?}");
        }
        Some(result)
    }

    /// `retry` at `now`: each failing place a screen wants, or every one
    /// when the game came back in front, starts over unless it did less
    /// than `RETRY_GAP` ago. When the network came back, every failing
    /// place starts over at once, gap or not (#793).
    fn retry_at(&mut self, wanted: &[usize], now: Instant) {
        let online = self.bridge.take_online();
        let resumed = self.bridge.take_resumed();
        if wanted.is_empty() && !resumed && !online {
            return;
        }
        for (place, last) in self.retried.iter_mut().enumerate() {
            let asked = online || resumed || wanted.contains(&place);
            if !asked || !self.bridge.is_failing(place) {
                continue;
            }
            if !online && last.is_some_and(|at| now.saturating_duration_since(at) < RETRY_GAP) {
                continue;
            }
            *last = Some(now);
            self.java.retry(place);
        }
    }
}

impl RewardedAds for AdMob {
    fn is_ready(&self, place: usize) -> bool {
        self.bridge.is_ready(place)
    }

    fn show(&mut self, place: usize) {
        self.shown = self.shown.wrapping_add(1);
        self.bridge.begin(place, self.shown);
        self.watch = Some(Watch::new(Instant::now()));
        self.java.show(place, self.shown);
    }

    fn poll(&mut self) -> Option<AdResult> {
        self.poll_at(Instant::now())
    }

    fn retry(&mut self, wanted: &[usize]) {
        self.retry_at(wanted, Instant::now());
    }

    fn load_failure(&mut self) -> Option<LoadFailure> {
        self.bridge.take_failure()
    }

    fn paid(&mut self) -> Option<AdPaid> {
        self.bridge.take_paid()
    }

    fn service(&self) -> Service {
        self.bridge.service()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::Precision;
    use crate::watch::CLOSE_WAIT;

    const REVIVE: usize = 0;
    const REROLL: usize = 3;
    const BANISH: usize = 4;
    const STORE: usize = 5;
    const PLACES: usize = 6;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Call {
        Show(usize, u32),
        Retry(usize),
    }

    /// Records every call into Java.
    #[derive(Default, Clone)]
    struct Calls(Arc<Mutex<Vec<Call>>>);

    impl Calls {
        fn taken(&self) -> Vec<Call> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    impl Java for Calls {
        fn show(&self, place: usize, ad: u32) {
            self.0.lock().unwrap().push(Call::Show(place, ad));
        }

        fn retry(&self, place: usize) {
            self.0.lock().unwrap().push(Call::Retry(place));
        }
    }

    fn admob() -> (AdMob, &'static Bridge, Calls) {
        let bridge: &'static Bridge = Box::leak(Box::new(Bridge::new()));
        bridge.open(PLACES);
        let calls = Calls::default();
        (
            AdMob::new(Box::new(calls.clone()), bridge, PLACES),
            bridge,
            calls,
        )
    }

    fn sample_paid(place: usize) -> AdPaid {
        AdPaid {
            place,
            value_micros: 1_234,
            currency: "USD".into(),
            precision: Precision::Estimated,
            unit: "unit-2".into(),
            response_id: "response".into(),
            network: "AdMob Network".into(),
            network_id: "5450213213286189855".into(),
            adapter: "com.google.ads.mediation.admob.AdMobAdapter".into(),
        }
    }

    #[test]
    fn the_places_go_to_java_one_per_line() {
        let places = [
            Place {
                key: "revive",
                unit: "unit-a",
            },
            Place {
                key: "store",
                unit: "",
            },
        ];
        assert_eq!(java_lines(&places, |p| p.key), "revive\nstore");
        assert_eq!(java_lines(&places, |p| p.unit), "unit-a\n");
    }

    #[test]
    fn the_service_starts_starting_and_follows_java() {
        let (ads, bridge, _) = admob();
        assert_eq!(ads.service(), Service::Starting);
        bridge.set_service(2);
        assert_eq!(ads.service(), Service::Offline);
        bridge.set_service(1);
        assert_eq!(ads.service(), Service::Up);
        bridge.set_service(9);
        assert_eq!(
            ads.service(),
            Service::Up,
            "an unknown code changes nothing"
        );
    }

    #[test]
    fn a_reopened_game_waits_for_its_own_service() {
        // #806: the first activity opened offline; the process lives on,
        // and the game that opens next must not inherit that "offline".
        let (ads, bridge, _) = admob();
        bridge.set_service(2);
        bridge.open(PLACES);
        assert_eq!(ads.service(), Service::Starting);
        bridge.set_service(1);
        assert_eq!(ads.service(), Service::Up);
    }

    #[test]
    fn a_reopened_game_keeps_what_the_places_loaded() {
        let (ads, bridge, _) = admob();
        bridge.loaded(STORE, true);
        bridge.open(PLACES);
        assert!(ads.is_ready(STORE), "the preloads live with the process");
    }

    #[test]
    fn is_ready_reads_the_load_flag_without_calling_java() {
        let (ads, bridge, calls) = admob();
        assert!(!ads.is_ready(REROLL));
        bridge.loaded(REROLL, true);
        assert!(ads.is_ready(REROLL));
        assert!(!ads.is_ready(BANISH), "one flag per place");
        bridge.loaded(REROLL, false);
        assert!(!ads.is_ready(REROLL));
        assert!(calls.taken().is_empty());
    }

    #[test]
    fn a_place_the_game_never_started_is_never_ready() {
        let (ads, bridge, _) = admob();
        bridge.loaded(PLACES, true);
        bridge.failed(PLACES, 3);
        assert!(!ads.is_ready(PLACES));
        assert!(!ads.is_ready(usize::MAX));
        let mut ads = ads;
        assert_eq!(ads.load_failure(), None);
    }

    #[test]
    fn showing_spends_the_place_ad_until_the_next_one_loads() {
        let (mut ads, bridge, calls) = admob();
        bridge.loaded(REVIVE, true);
        bridge.loaded(STORE, true);
        ads.show(REVIVE);
        assert_eq!(calls.taken(), [Call::Show(REVIVE, 1)]);
        assert!(!ads.is_ready(REVIVE));
        assert!(ads.is_ready(STORE));
        bridge.loaded(REVIVE, true);
        assert!(ads.is_ready(REVIVE));
    }

    #[test]
    fn the_ad_ends_as_the_sdk_says() {
        let (mut ads, bridge, _) = admob();
        ads.show(REROLL);
        bridge.ad_event(1, AdEvent::Shown);
        bridge.front(false);
        assert_eq!(ads.poll(), None, "still on screen");
        bridge.ad_event(1, AdEvent::Rewarded);
        bridge.ad_event(1, AdEvent::Closed);
        assert_eq!(ads.poll(), Some(AdResult::Rewarded));
        assert_eq!(ads.poll(), None, "only once");

        ads.show(BANISH);
        bridge.ad_event(2, AdEvent::Closed);
        assert_eq!(ads.poll(), Some(AdResult::NoReward), "failed to show");
    }

    #[test]
    fn news_of_an_older_ad_is_ignored() {
        let (mut ads, bridge, _) = admob();
        ads.show(REROLL);
        ads.show(BANISH);
        bridge.ad_event(1, AdEvent::Rewarded);
        bridge.ad_event(1, AdEvent::Closed);
        assert_eq!(ads.poll(), None);
        bridge.ad_event(2, AdEvent::Closed);
        assert_eq!(ads.poll(), Some(AdResult::NoReward));
    }

    #[test]
    fn a_paused_activity_counts_as_covered() {
        let (mut ads, bridge, _) = admob();
        ads.show(REROLL);
        bridge.front(false);
        assert!(bridge.sighting().covered);
        assert_eq!(ads.poll(), None);
    }

    #[test]
    fn a_failure_streak_is_reported_once_until_an_ad_loads() {
        let (mut ads, bridge, _) = admob();
        assert_eq!(ads.load_failure(), None);
        bridge.failed(STORE, 2);
        bridge.failed(STORE, 3);
        bridge.failed(REVIVE, 3);
        let mut reported = vec![];
        while let Some(failure) = ads.load_failure() {
            reported.push(failure);
        }
        assert_eq!(
            reported,
            [
                LoadFailure {
                    place: REVIVE,
                    code: 3
                },
                LoadFailure {
                    place: STORE,
                    code: 2
                },
            ],
            "the streak's first code, once per place"
        );
        bridge.failed(STORE, 2);
        assert_eq!(ads.load_failure(), None, "still the same streak");
        bridge.loaded(STORE, true);
        bridge.failed(STORE, 4);
        assert_eq!(
            ads.load_failure(),
            Some(LoadFailure {
                place: STORE,
                code: 4
            }),
            "a new streak after an ad loaded"
        );
    }

    #[test]
    fn a_wanted_place_that_failed_starts_over_at_most_every_gap() {
        let (mut ads, bridge, calls) = admob();
        let t0 = Instant::now();
        ads.retry_at(&[STORE], t0);
        assert!(calls.taken().is_empty(), "no failure, nothing to retry");
        bridge.failed(STORE, 2);
        bridge.failed(REVIVE, 2);
        ads.retry_at(&[STORE], t0);
        assert_eq!(calls.taken(), [Call::Retry(STORE)]);
        ads.retry_at(&[STORE], t0 + RETRY_GAP / 2);
        assert!(calls.taken().is_empty(), "too soon");
        ads.retry_at(&[STORE], t0 + RETRY_GAP);
        assert_eq!(calls.taken(), [Call::Retry(STORE)]);
        bridge.loaded(STORE, true);
        ads.retry_at(&[STORE], t0 + RETRY_GAP * 3);
        assert!(calls.taken().is_empty(), "loaded: nothing to retry");
    }

    #[test]
    fn coming_back_in_front_retries_every_failing_place_once() {
        let (mut ads, bridge, calls) = admob();
        let t0 = Instant::now();
        bridge.failed(REVIVE, 2);
        bridge.failed(BANISH, 3);
        bridge.front(false);
        bridge.front(true);
        ads.retry_at(&[], t0);
        assert_eq!(calls.taken(), [Call::Retry(REVIVE), Call::Retry(BANISH)]);
        ads.retry_at(&[], t0 + RETRY_GAP);
        assert!(calls.taken().is_empty(), "one resume, one retry");
        bridge.front(true);
        ads.retry_at(&[], t0 + RETRY_GAP / 2);
        assert!(calls.taken().is_empty(), "the gap holds on resume too");
    }

    #[test]
    fn the_network_coming_back_retries_every_failing_place_gap_or_not() {
        // #793 on the LG: airplane mode at launch, every place failed
        // with 2; the retry on resume ran before Wi-Fi was up and failed
        // again, and the gap held the next one back.
        let (mut ads, bridge, calls) = admob();
        let t0 = Instant::now();
        bridge.failed(REVIVE, 2);
        bridge.failed(STORE, 2);
        bridge.front(true);
        ads.retry_at(&[], t0);
        assert_eq!(calls.taken().len(), 2, "the retry on resume");
        bridge.back_online();
        let up = t0 + Duration::from_secs(2);
        ads.retry_at(&[], up);
        assert_eq!(
            calls.taken(),
            [Call::Retry(REVIVE), Call::Retry(STORE)],
            "the gap does not hold a reconnect back"
        );
        ads.retry_at(&[], up + Duration::from_secs(1));
        assert!(calls.taken().is_empty(), "one reconnect, one retry");
        ads.retry_at(&[STORE], up + RETRY_GAP / 2);
        assert!(
            calls.taken().is_empty(),
            "the gap still counts from the reconnect"
        );
        bridge.loaded(REVIVE, true);
        bridge.back_online();
        ads.retry_at(&[], up + RETRY_GAP / 2);
        assert_eq!(
            calls.taken(),
            [Call::Retry(STORE)],
            "only the places still failing"
        );
    }

    #[test]
    fn coming_back_online_with_nothing_failing_retries_nothing() {
        let (mut ads, bridge, calls) = admob();
        bridge.back_online();
        ads.retry_at(&[], Instant::now());
        assert!(calls.taken().is_empty());
    }

    #[test]
    fn an_ad_the_sdk_never_closes_frees_the_place_after_the_wait() {
        // #710, hypothesis 3: the game's "an ad plays" stays set only while
        // the provider's `poll` is `None`. Shown, the game paused and back
        // in front with no close: the ad ends `CLOSE_WAIT` later, and the
        // next ad that loads is offered again.
        let (mut ads, bridge, _) = admob();
        bridge.loaded(STORE, true);
        ads.show(STORE);
        bridge.ad_event(1, AdEvent::Shown);
        bridge.front(false);
        let t0 = Instant::now();
        assert_eq!(ads.poll_at(t0 + Duration::from_secs(3600)), None);
        bridge.front(true);
        let back = t0 + Duration::from_secs(3601);
        assert_eq!(ads.poll_at(back), None);
        assert_eq!(ads.poll_at(back + CLOSE_WAIT), Some(AdResult::NoReward));
        assert_eq!(ads.poll_at(back + CLOSE_WAIT * 2), None, "only once");
        bridge.loaded(STORE, true);
        assert!(ads.is_ready(STORE));
    }

    #[test]
    fn a_paid_impression_before_the_game_reads_it_is_kept() {
        let (mut ads, bridge, _) = admob();
        bridge.paid(sample_paid(2));
        assert_eq!(ads.paid().map(|p| p.place), Some(2));
        assert_eq!(ads.paid(), None);
    }

    #[test]
    fn impressions_come_in_order_and_the_oldest_go_past_the_cap() {
        let (mut ads, bridge, _) = admob();
        for micros in 0..=PAID_KEPT as i64 {
            bridge.paid(AdPaid {
                value_micros: micros,
                ..sample_paid(STORE)
            });
        }
        let kept: Vec<i64> = std::iter::from_fn(|| ads.paid())
            .map(|p| p.value_micros)
            .collect();
        assert_eq!(kept, (1..=PAID_KEPT as i64).collect::<Vec<_>>());
    }
}
