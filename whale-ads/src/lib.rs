//! Rewarded ads from Google's GMA Next-Gen SDK, with AdMob's mediation, for
//! a game: one ad unit per place, preloaded; the watch that ends every shown
//! ad; the failed loads and their retries; the service a loading screen
//! waits for; and what each impression paid.
//!
//! The game knows a place by its index in the `places` it starts with
//! (`start`, Android only) and talks to [`RewardedAds`]. Java (`Ads.java`)
//! answers from its threads into the library's state (`bridge.rs`): the game
//! asks [`RewardedAds::is_ready`] every frame without a JNI call, and Java is
//! only called to show an ad and to retry a place. Privacy and consent are
//! not here: the game starts the ads once its consent answer lets it. The
//! core has no Bevy; a stand-in for a desktop sits behind the feature `fake`.

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "android", test))]
mod bridge;
#[cfg(feature = "fake")]
mod fake;
mod wait;
#[cfg(any(target_os = "android", test))]
mod watch;

use std::time::Duration;

#[cfg(target_os = "android")]
pub use android::start;
#[cfg(target_os = "android")]
pub use bridge::AdMob;
#[cfg(feature = "fake")]
pub use fake::{Fake, FakeOutcome};
pub use wait::{Leave, MAX_STEP, Service, WAIT, leave, step};

/// The least time between two loads one place asks for (#710, #793): a
/// place whose load failed asks again when a screen offers it or the game
/// comes back in front, at most this often. The network coming back skips
/// it.
pub const RETRY_GAP: Duration = Duration::from_secs(30);

/// A place in the game that shows rewarded ads, with its own AdMob unit, so
/// the network's numbers come apart. `key` names the place in the SDK's
/// preloads and the logs (each place's is its own); `unit` is the AdMob ad
/// unit id (`ca-app-pub-…/…`) or `""` for a place with no unit, which never
/// loads. Neither holds a line break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub key: &'static str,
    pub unit: &'static str,
}

/// How a shown ad ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdResult {
    /// Watched to the end: grant the reward.
    Rewarded,
    /// Failed to show or closed early: no reward.
    NoReward,
}

/// A place's ad failed to load (#710), with the SDK's error code
/// (`LoadAdError.ErrorCode`'s value: 2 network, 3 no fill...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadFailure {
    pub place: usize,
    pub code: u32,
}

/// How sure the SDK is of an impression's value (`AdValue.PrecisionType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    /// No value known (no data yet, or a code the library does not know).
    Unknown,
    /// Estimated from aggregated data.
    Estimated,
    /// The publisher's own value, such as a manual CPM in a mediation group.
    PublisherProvided,
    /// The exact value paid for this ad.
    Precise,
}

impl Precision {
    /// The precision of `Ads.java`'s code: 0 unknown, 1 estimated, 2
    /// publisher provided, 3 precise; any other is unknown.
    pub fn from_sdk(code: i32) -> Precision {
        match code {
            1 => Precision::Estimated,
            2 => Precision::PublisherProvided,
            3 => Precision::Precise,
            _ => Precision::Unknown,
        }
    }

    /// The code `Ads.java` sends for it.
    pub const fn code(self) -> i32 {
        match self {
            Precision::Unknown => 0,
            Precision::Estimated => 1,
            Precision::PublisherProvided => 2,
            Precision::Precise => 3,
        }
    }

    /// Its name for the analytics: `unknown`, `estimated`,
    /// `publisher_provided` or `precise`.
    pub const fn key(self) -> &'static str {
        match self {
            Precision::Unknown => "unknown",
            Precision::Estimated => "estimated",
            Precision::PublisherProvided => "publisher_provided",
            Precision::Precise => "precise",
        }
    }
}

/// What one impression paid (the SDK's `onAdPaid`), for the game's
/// analytics and attribution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdPaid {
    /// The place whose ad played.
    pub place: usize,
    /// The value in millionths of `currency` (5 000 is 0.005).
    pub value_micros: i64,
    /// ISO 4217 code of the value.
    pub currency: String,
    pub precision: Precision,
    /// The place's AdMob unit.
    pub unit: String,
    /// The SDK's id for the ad response.
    pub response_id: String,
    /// The ad source that filled it (`AdSourceResponseInfo`): its name, its
    /// id and the mediation adapter's class. Empty when the SDK has none.
    pub network: String,
    pub network_id: String,
    pub adapter: String,
}

/// A rewarded-ad network (AdMob through JNI, a desktop stand-in, ...), by
/// the place's index. Ads are asynchronous: `show` starts one and `poll`
/// reports once it closed.
pub trait RewardedAds: Send + Sync + 'static {
    /// An ad for `place` is loaded and can play right now.
    fn is_ready(&self, place: usize) -> bool;
    /// Starts the loaded ad for `place` (a real SDK covers the screen).
    fn show(&mut self, place: usize);
    /// The result of the ad started by `show`, once it closed. Every ad
    /// started ends here, even one the network never answers for.
    fn poll(&mut self) -> Option<AdResult>;
    /// Once a frame, with the places a screen offered with no ad ready
    /// since the last one (most frames none): a network whose loads failed
    /// may ask again for them, at its own pace (#710).
    fn retry(&mut self, _wanted: &[usize]) {}
    /// The next failed load to report (#710): once per place, until an ad
    /// loads there again.
    fn load_failure(&mut self) -> Option<LoadFailure> {
        None
    }
    /// The next impression's revenue, each once and in order.
    fn paid(&mut self) -> Option<AdPaid> {
        None
    }
    /// Where the service is at launch, for a loading screen's wait (#795):
    /// a network without a start of its own is up at once.
    fn service(&self) -> Service {
        Service::Up
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{AdEvent, service_from_java};

    /// The `n` of `static final int NAME = n;` in `Ads.java`.
    fn java_code(name: &str) -> i32 {
        let java = include_str!("../android/src/main/java/br/com/whalecoderz/ads/Ads.java");
        let (_, after) = java
            .split_once(&format!("static final int {name} = "))
            .unwrap_or_else(|| panic!("Ads.java declares {name}"));
        after.split(';').next().unwrap().parse().unwrap()
    }

    #[test]
    fn the_codes_match_the_java() {
        for (name, event) in [
            ("SHOWN", AdEvent::Shown),
            ("REWARDED", AdEvent::Rewarded),
            ("CLOSED", AdEvent::Closed),
        ] {
            assert_eq!(AdEvent::from_java(java_code(name)), Some(event), "{name}");
        }
        for (name, service) in [
            ("SERVICE_UP", Service::Up),
            ("SERVICE_OFFLINE", Service::Offline),
        ] {
            assert_eq!(service_from_java(java_code(name)), Some(service), "{name}");
        }
        for (name, precision) in [
            ("PRECISION_UNKNOWN", Precision::Unknown),
            ("PRECISION_ESTIMATED", Precision::Estimated),
            ("PRECISION_PUBLISHER_PROVIDED", Precision::PublisherProvided),
            ("PRECISION_PRECISE", Precision::Precise),
        ] {
            assert_eq!(java_code(name), precision.code(), "{name}");
            assert_eq!(Precision::from_sdk(java_code(name)), precision, "{name}");
        }
        assert_eq!(AdEvent::from_java(3), None);
    }

    #[test]
    fn a_precision_code_the_library_does_not_know_is_unknown() {
        assert_eq!(Precision::from_sdk(4), Precision::Unknown);
        assert_eq!(Precision::from_sdk(-1), Precision::Unknown);
    }

    #[test]
    fn each_precision_has_its_analytics_name() {
        let keys = [
            Precision::Unknown,
            Precision::Estimated,
            Precision::PublisherProvided,
            Precision::Precise,
        ]
        .map(Precision::key);
        assert_eq!(
            keys,
            ["unknown", "estimated", "publisher_provided", "precise"]
        );
    }

    #[test]
    fn the_retry_gap_is_thirty_seconds() {
        assert_eq!(RETRY_GAP, Duration::from_secs(30));
    }
}
