//! The watch over a shown ad: every ad the game shows ends in a result,
//! even when the SDK goes silent. Java tells what the ad did (it covered
//! the game, the reward, the close) and whether the game's activity is in
//! front; the watch turns a silence into `NoReward` (or `Rewarded`, if the
//! reward already came): no ad on screen [`SHOW_WAIT`] after the show, or
//! no close [`CLOSE_WAIT`] after the game came back in front of it. While
//! the ad covers the game it waits for as long as the player watches.

use std::time::{Duration, Instant};

use crate::AdResult;

/// How long the SDK may take to cover the game after the show.
pub(crate) const SHOW_WAIT: Duration = Duration::from_secs(10);
/// How long the SDK may take to say the ad closed once the game is back in
/// front of it.
pub(crate) const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// What the ad shown as `id` did so far, and where the game is.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sighting {
    pub(crate) id: u32,
    /// The ad covered the game: the SDK showed it, or the activity paused.
    pub(crate) covered: bool,
    /// The game's activity is in front (resumed).
    pub(crate) front: bool,
    pub(crate) rewarded: bool,
    pub(crate) closed: bool,
}

/// Waits for the shown ad's end, and makes one up when the SDK goes silent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Watch {
    asked: Instant,
    /// When the game came back in front of the ad.
    back: Option<Instant>,
}

impl Watch {
    pub(crate) fn new(asked: Instant) -> Watch {
        Watch { asked, back: None }
    }

    /// The ad's result, once it closed or the SDK stayed silent too long.
    pub(crate) fn step(&mut self, seen: Sighting, now: Instant) -> Option<AdResult> {
        let result = if seen.rewarded {
            AdResult::Rewarded
        } else {
            AdResult::NoReward
        };
        if seen.closed {
            return Some(result);
        }
        if !seen.covered {
            return (now.saturating_duration_since(self.asked) >= SHOW_WAIT).then_some(result);
        }
        if !seen.front {
            self.back = None;
            return None;
        }
        let back = *self.back.get_or_insert(now);
        (now.saturating_duration_since(back) >= CLOSE_WAIT).then_some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(covered: bool, front: bool) -> Sighting {
        Sighting {
            covered,
            front,
            ..Sighting::default()
        }
    }

    #[test]
    fn an_ad_that_never_shows_ends_without_reward_after_the_wait() {
        let t0 = Instant::now();
        let mut watch = Watch::new(t0);
        let silent = seen(false, true);
        assert_eq!(watch.step(silent, t0 + SHOW_WAIT / 2), None);
        assert_eq!(watch.step(silent, t0 + SHOW_WAIT), Some(AdResult::NoReward));
    }

    #[test]
    fn an_ad_on_screen_is_never_cut_short() {
        let t0 = Instant::now();
        let mut watch = Watch::new(t0);
        let hour = Duration::from_secs(3600);
        assert_eq!(watch.step(seen(true, false), t0 + hour), None);
    }

    #[test]
    fn back_in_front_without_a_close_ends_after_the_wait() {
        let t0 = Instant::now();
        let back = t0 + Duration::from_secs(40);
        let mut watch = Watch::new(t0);
        assert_eq!(watch.step(seen(true, true), back), None);
        assert_eq!(watch.step(seen(true, true), back + CLOSE_WAIT / 2), None);
        assert_eq!(
            watch.step(seen(true, true), back + CLOSE_WAIT),
            Some(AdResult::NoReward)
        );
    }

    #[test]
    fn a_reward_earned_before_the_silence_still_pays() {
        let t0 = Instant::now();
        let mut watch = Watch::new(t0);
        let rewarded = Sighting {
            rewarded: true,
            ..seen(true, true)
        };
        watch.step(rewarded, t0);
        assert_eq!(
            watch.step(rewarded, t0 + CLOSE_WAIT),
            Some(AdResult::Rewarded)
        );
    }

    #[test]
    fn covering_again_restarts_the_wait() {
        let t0 = Instant::now();
        let mut watch = Watch::new(t0);
        watch.step(seen(true, true), t0);
        watch.step(seen(true, false), t0 + CLOSE_WAIT / 2);
        let again = t0 + CLOSE_WAIT;
        assert_eq!(watch.step(seen(true, true), again), None);
        assert_eq!(
            watch.step(seen(true, true), again + CLOSE_WAIT),
            Some(AdResult::NoReward)
        );
    }
}
