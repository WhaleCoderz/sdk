//! Google's consent (UMP) for a game: the update at every launch, the form,
//! the retries, the privacy options, the game's stop while a form is on
//! screen (`hold`) and the form only while the game is calm.
//!
//! Java (`Consent.java`) answers with [`Signals`], which land here
//! ([`answer`]) from its thread; the game reads them ([`take_answer`], or
//! the `ConsentAnswered` message of the Bevy layer) and passes them on to
//! each SDK itself. What went wrong on the way (a failed call, a step that
//! got through after failing) lands apart, in order ([`take_failure`], or
//! the `ConsentFailed` message), for the game's crash reports. The core has
//! no Bevy; the plugin, the messages, the `Calm` resource and the stop of
//! the loop sit behind the feature `bevy`, and a stand-in for a desktop
//! behind `fake`.

#[cfg(target_os = "android")]
mod android;
#[cfg(feature = "bevy")]
mod bevy;
mod failure;
#[cfg(feature = "fake")]
pub mod fake;
#[cfg(feature = "bevy")]
mod hold;
mod retry;

use std::sync::{Mutex, MutexGuard, PoisonError};

#[cfg(feature = "bevy")]
pub use self::bevy::{Calm, ConsentAnswered, ConsentFailed, ConsentHeld, ConsentPlugin};
#[cfg(target_os = "android")]
pub use android::{Start, open_privacy_options, start};
pub use failure::{FAILURES_KEPT, Failure, Step, record_failure, take_failure};
pub use retry::retry_wait;

/// Where UMP stands for this player (`ConsentInformation.ConsentStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// No answer yet: the first launch offline, or UMP failing. Java sends
    /// no `Signals` with it: what the game set before stands.
    Unknown,
    /// No rule asks this player anything (outside the EEA, the UK and
    /// Switzerland): everything is granted.
    NotRequired,
    /// A form is due and not answered: nothing is granted.
    Required,
    /// The player answered the form: each signal follows the TCF purposes.
    Obtained,
}

impl Status {
    /// The status of UMP's code: 0 `UNKNOWN`, 1 `NOT_REQUIRED`, 2
    /// `REQUIRED`, 3 `OBTAINED`. `None` for any other.
    pub fn from_ump(code: i32) -> Option<Status> {
        match code {
            0 => Some(Status::Unknown),
            1 => Some(Status::NotRequired),
            2 => Some(Status::Required),
            3 => Some(Status::Obtained),
            _ => None,
        }
    }
}

/// One answer of UMP, as Java reads it: the status, the four Consent Mode
/// signals (from the TCF purposes the player agreed to, as Google maps
/// them), whether ads may be requested and whether the privacy choices
/// need a button in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signals {
    pub status: Status,
    /// Measuring (TCF purpose 1: the project's choice, Google's table does
    /// not map it).
    pub analytics_storage: bool,
    /// TCF purpose 1.
    pub ad_storage: bool,
    /// TCF purposes 1 and 7.
    pub ad_user_data: bool,
    /// TCF purposes 3 and 4.
    pub ad_personalization: bool,
    /// `ConsentInformation.canRequestAds()`.
    pub can_request_ads: bool,
    /// UMP asks for a way back to the privacy choices (the EEA, the UK,
    /// Switzerland): the game shows a button that calls
    /// `open_privacy_options`.
    pub privacy_button: bool,
}

/// The answers Java sent: the newest, and the newest the game has not
/// taken yet.
struct Answers {
    latest: Option<Signals>,
    unread: Option<Signals>,
}

static ANSWERS: Mutex<Answers> = Mutex::new(Answers {
    latest: None,
    unread: None,
});

/// The answers, also after a panic elsewhere: nothing inside the lock can
/// panic, so a poisoned one still holds whole answers.
fn answers() -> MutexGuard<'static, Answers> {
    ANSWERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A new answer from UMP. Java's native writes it; never panics.
pub fn answer(signals: Signals) {
    let mut answers = answers();
    answers.latest = Some(signals);
    answers.unread = Some(signals);
}

/// The newest answer of this process, read or not.
pub fn latest() -> Option<Signals> {
    answers().latest
}

/// The newest answer the game has not taken yet, once: two answers before
/// a read give only the second.
pub fn take_answer() -> Option<Signals> {
    answers().unread.take()
}

/// Whether a consent form may open now: while the game is `calm` (the
/// game says where: a form over a fight covers it), or anywhere when the
/// player asked for it (`tapped`, the privacy button).
pub fn form_now(calm: bool, tapped: bool) -> bool {
    tapped || calm
}

/// What Java's thread and the game share about the game itself: Java's ask
/// for a still game, the stop, and the calm. Only an Android build with the
/// Bevy layer uses every part: without the layer nothing writes `HELD` or
/// `CALM`, so Java waits its longest for the stop and opens a form only on
/// the player's tap.
#[cfg(any(target_os = "android", feature = "bevy"))]
#[cfg_attr(not(all(target_os = "android", feature = "bevy")), allow(dead_code))]
mod shared {
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Java wants the game still: a form is about to show, or shows.
    pub(crate) static WANTED: AtomicBool = AtomicBool::new(false);
    /// The game ran its last update before the form: no new frame starts.
    pub(crate) static HELD: AtomicBool = AtomicBool::new(false);
    /// The game is calm: a form may open on its own. Not until the game
    /// says so (the `Calm` resource starts `false` too).
    pub(crate) static CALM: AtomicBool = AtomicBool::new(false);

    /// Java asks the game to stop (`true`) or to go on (`false`, which
    /// wakes the loop). Never panics: Java's thread calls it.
    pub(crate) fn want(still: bool) {
        WANTED.store(still, Ordering::Release);
        #[cfg(feature = "bevy")]
        if !still {
            crate::hold::wake();
        }
    }

    /// The game stopped for the form.
    pub(crate) fn held() -> bool {
        HELD.load(Ordering::Acquire)
    }

    /// [`crate::form_now`] with the game's calm of the moment.
    pub(crate) fn form_now_here(tapped: bool) -> bool {
        crate::form_now(CALM.load(Ordering::Acquire), tapped)
    }
}

/// One test at a time on the shared state, each from scratch.
#[cfg(test)]
pub(crate) fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    let guard = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    *answers() = Answers {
        latest: None,
        unread: None,
    };
    failure::clear();
    #[cfg(any(target_os = "android", feature = "bevy"))]
    for flag in [&shared::WANTED, &shared::HELD, &shared::CALM] {
        flag.store(false, std::sync::atomic::Ordering::Release);
    }
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    fn granted() -> Signals {
        Signals {
            status: Status::Obtained,
            analytics_storage: true,
            ad_storage: true,
            ad_user_data: true,
            ad_personalization: true,
            can_request_ads: true,
            privacy_button: true,
        }
    }

    #[test]
    fn the_status_codes_are_umps() {
        assert_eq!(Status::from_ump(0), Some(Status::Unknown));
        assert_eq!(Status::from_ump(1), Some(Status::NotRequired));
        assert_eq!(Status::from_ump(2), Some(Status::Required));
        assert_eq!(Status::from_ump(3), Some(Status::Obtained));
        assert_eq!(Status::from_ump(9), None);
    }

    #[test]
    fn the_form_waits_while_the_game_is_not_calm() {
        assert!(!form_now(false, false));
        assert!(form_now(false, true)); // the player's tap opens it anywhere
        assert!(form_now(true, false));
    }

    #[test]
    fn an_answer_before_the_game_reads_it_is_kept() {
        let _serial = serial();
        answer(granted());
        assert_eq!(take_answer(), Some(granted()));
        assert_eq!(take_answer(), None);
        assert_eq!(latest(), Some(granted()));
    }
}
