//! How long a loading screen waits for the ad service (#795).
//!
//! With a network, a launch waits until the SDK started and every place's
//! preload began (`Ads.java` says so): before #795 the title opened first
//! and the first ad buttons a player met often had no ad yet. The wait ends
//! at [`WAIT`] anyway, so a slow network or a consent form never keeps the
//! game shut. With no network at launch nothing comes: the game goes on at
//! once.

use std::time::Duration;

/// The longest a loading screen waits for the service.
pub const WAIT: Duration = Duration::from_secs(10);

/// The most one frame adds to the wait. Longer frames are the game held
/// still for a consent form or sent to the background: the player
/// answering a form must not use up the wait.
pub const MAX_STEP: Duration = Duration::from_secs(1);

/// Where the ad service is, as `Ads.java` tells it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    /// The SDK's start still on the way (or not asked for yet).
    #[default]
    Starting,
    /// The SDK started and every place's preload began.
    Up,
    /// No validated network at launch: nothing to wait for.
    Offline,
}

/// Why a loading screen stopped waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    Up,
    Offline,
    TimedOut,
}

/// After `waited` with the service at `service`, whether the loading
/// screen stops waiting, and why.
pub fn leave(service: Service, waited: Duration) -> Option<Leave> {
    match service {
        Service::Up => Some(Leave::Up),
        Service::Offline => Some(Leave::Offline),
        Service::Starting => (waited >= WAIT).then_some(Leave::TimedOut),
    }
}

/// What a frame `delta` long adds to the wait.
pub fn step(delta: Duration) -> Duration {
    delta.min(MAX_STEP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_up_ends_the_wait() {
        assert_eq!(leave(Service::Up, Duration::ZERO), Some(Leave::Up));
        assert_eq!(leave(Service::Up, WAIT * 3), Some(Leave::Up));
    }

    #[test]
    fn offline_the_game_goes_on_at_once() {
        assert_eq!(
            leave(Service::Offline, Duration::ZERO),
            Some(Leave::Offline)
        );
    }

    #[test]
    fn a_service_still_starting_waits_until_the_timeout() {
        assert_eq!(leave(Service::Starting, Duration::ZERO), None);
        assert_eq!(
            leave(Service::Starting, WAIT - Duration::from_millis(1)),
            None
        );
        assert_eq!(leave(Service::Starting, WAIT), Some(Leave::TimedOut));
    }

    #[test]
    fn the_wait_is_about_ten_seconds() {
        assert_eq!(WAIT, Duration::from_secs(10));
    }

    #[test]
    fn a_held_frame_adds_at_most_one_step() {
        let frame = Duration::from_millis(33);
        assert_eq!(step(frame), frame);
        assert_eq!(step(Duration::from_secs(40)), MAX_STEP);
        // A minute on a consent form leaves most of the wait.
        let waited = step(Duration::from_secs(60)) + step(frame);
        assert_eq!(leave(Service::Starting, waited), None);
    }
}
