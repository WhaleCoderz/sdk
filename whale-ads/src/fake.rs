//! A stand-in for the ad SDK on a desktop (feature `fake`), the same for
//! every place: an ad is always loaded, "plays" for [`AD_LENGTH`] of wall
//! clock and ends as the game asked. The game picks the outcome from its
//! own dev setting and passes it here; a build with no ads at all is the
//! game's (no provider).

use std::time::{Duration, Instant};

use log::info;

use crate::{AdResult, RewardedAds};

/// How long the pretend ad plays.
const AD_LENGTH: Duration = Duration::from_secs(2);

/// How every pretend ad goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeOutcome {
    /// Watched to the end: the reward is earned.
    Rewarded,
    /// No ad ever loads (a "not ready" screen); one shown anyway ends
    /// without a reward, as the SDK closes a show with no ad.
    NeverReady,
    /// Closed early: no reward.
    NoReward,
}

/// [`RewardedAds`] with no SDK.
#[derive(Debug, Clone, Copy)]
pub struct Fake {
    outcome: FakeOutcome,
    /// When the ad playing now started.
    started: Option<Instant>,
}

impl Fake {
    pub fn new(outcome: FakeOutcome) -> Fake {
        Fake {
            outcome,
            started: None,
        }
    }

    /// The ad's result at `now` (`poll` reads the clock).
    fn poll_at(&mut self, now: Instant) -> Option<AdResult> {
        let started = self.started?;
        if now.saturating_duration_since(started) < AD_LENGTH {
            return None;
        }
        self.started = None;
        Some(match self.outcome {
            FakeOutcome::Rewarded => AdResult::Rewarded,
            FakeOutcome::NeverReady | FakeOutcome::NoReward => AdResult::NoReward,
        })
    }
}

impl RewardedAds for Fake {
    fn is_ready(&self, _: usize) -> bool {
        self.outcome != FakeOutcome::NeverReady && self.started.is_none()
    }

    fn show(&mut self, place: usize) {
        info!("ADS fake ad plays at place {place} ({:?})", self.outcome);
        self.started = Some(Instant::now());
    }

    fn poll(&mut self) -> Option<AdResult> {
        self.poll_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Service;

    /// Shows an ad at `place` and says when it started.
    fn shown(fake: &mut Fake, place: usize) -> Instant {
        fake.show(place);
        fake.started.expect("the ad started")
    }

    #[test]
    fn the_fake_rewards_once_the_ad_played() {
        let mut fake = Fake::new(FakeOutcome::Rewarded);
        assert!(fake.is_ready(0) && fake.is_ready(5), "every place");
        let t0 = shown(&mut fake, 3);
        assert!(!fake.is_ready(3), "one ad at a time");
        assert_eq!(fake.poll_at(t0 + AD_LENGTH / 2), None);
        assert_eq!(fake.poll_at(t0 + AD_LENGTH), Some(AdResult::Rewarded));
        assert_eq!(fake.poll_at(t0 + AD_LENGTH * 2), None, "only once");
        assert!(fake.is_ready(3), "the next ad");
    }

    #[test]
    fn the_fake_that_fails_ends_without_a_reward() {
        let mut fake = Fake::new(FakeOutcome::NoReward);
        assert!(fake.is_ready(1));
        let t0 = shown(&mut fake, 1);
        assert_eq!(fake.poll_at(t0 + AD_LENGTH), Some(AdResult::NoReward));
    }

    #[test]
    fn the_fake_that_never_loads_is_never_ready() {
        let mut fake = Fake::new(FakeOutcome::NeverReady);
        assert!(!fake.is_ready(0));
        let t0 = shown(&mut fake, 0);
        assert_eq!(fake.poll_at(t0 + AD_LENGTH), Some(AdResult::NoReward));
        assert!(!fake.is_ready(0));
    }

    #[test]
    fn the_fake_has_no_start_to_wait_for() {
        let mut fake = Fake::new(FakeOutcome::Rewarded);
        assert_eq!(fake.service(), Service::Up);
        assert_eq!(fake.load_failure(), None);
        assert_eq!(fake.paid(), None);
    }
}
