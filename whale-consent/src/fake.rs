//! A stand-in for UMP on a desktop (feature `fake`): no form, and the
//! answer comes at once, as Java would send it. The game picks the player
//! it plays from its own dev setting and passes it here.

use log::info;

use crate::{Signals, Status, answer, latest};

/// The answer for a player no consent rule asks anything (outside the EEA:
/// everything granted, no privacy button), or, with `privacy_button`, one
/// in the EEA who agreed to everything and gets a way back to the choices.
pub fn signals(privacy_button: bool) -> Signals {
    Signals {
        status: if privacy_button {
            Status::Obtained
        } else {
            Status::NotRequired
        },
        analytics_storage: true,
        ad_storage: true,
        ad_user_data: true,
        ad_personalization: true,
        can_request_ads: true,
        privacy_button,
    }
}

/// Answers at once for that player; the game reads it like any answer
/// (`take_answer`, or `ConsentAnswered` with the Bevy layer).
pub fn start(privacy_button: bool) {
    info!("CONSENT fake answers (privacy button {privacy_button})");
    answer(signals(privacy_button));
}

/// The player's tap on the privacy button: no form on a desktop, and the
/// same answer comes again, as the privacy form answers when it closes.
pub fn open_privacy_options() {
    info!("CONSENT fake privacy options opened");
    if let Some(signals) = latest() {
        answer(signals);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{serial, take_answer};

    #[test]
    fn the_fake_answers_at_once_as_a_player_ump_asks_nothing() {
        let _serial = serial();
        start(false);
        let answer = take_answer().expect("an answer at once");
        assert_eq!(answer.status, Status::NotRequired);
        assert!(answer.can_request_ads && answer.analytics_storage);
        assert!(!answer.privacy_button);
    }

    #[test]
    fn the_fake_plays_a_player_with_the_privacy_button() {
        let _serial = serial();
        start(true);
        let answer = take_answer().expect("an answer at once");
        assert_eq!(answer.status, Status::Obtained);
        assert!(answer.privacy_button);
        // The privacy form closing answers again, the same.
        open_privacy_options();
        assert_eq!(take_answer(), Some(answer));
        assert_eq!(latest(), Some(answer));
    }
}
