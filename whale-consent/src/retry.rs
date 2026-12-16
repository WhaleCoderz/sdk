//! When the consent form, or the consent update, gets another try (#724,
//! #793).
//!
//! UMP gives the form's web view about 10 s and has no setting for it (the
//! `ConsentRequestParameters` only take debug settings, a sync id and the
//! under-age tag). On a slow phone or network the form fails with
//! `TIME_OUT` a moment before it would have loaded, and without consent no
//! ad loads in the EEA. The only documented way on is to load the form
//! again (`loadConsentForm`); `Consent.java` asks this rule (through
//! `nativeRetry`) whether to, and after how long.
//!
//! The consent update (`requestConsentInfoUpdate`) takes the same tries:
//! offline it fails with `2`, and on a first launch without an answer
//! stored no ad loads until it gets through. After the last try, Java asks
//! again when Android validates a connection.

use std::time::Duration;

/// `FormError.ErrorCode.INTERNET_ERROR`: the network failed to load data.
pub const INTERNET_ERROR: i32 = 2;
/// `FormError.ErrorCode.TIME_OUT`: the form's web view took too long.
pub const TIME_OUT: i32 = 4;

/// The wait before each new try, by how many tries already failed: the
/// first failure waits 3 s, the second 10 s, and the third gives up. Each
/// try costs up to ~10 s of its own, so the last one ends within about a
/// minute of the launch; after that only the network coming back or the
/// player's privacy button tries again.
pub const RETRY_WAITS: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(10)];

/// How long to wait before trying the consent form (or update) again,
/// after `failed` tries in a row (1 = the first try just failed) ended with
/// UMP error `code`; `None` to stop. Only a slow or failed network is worth
/// another try: an internal error or a wrong call fails the same way again.
pub fn retry_wait(failed: u32, code: i32) -> Option<Duration> {
    if !matches!(code, INTERNET_ERROR | TIME_OUT) {
        return None;
    }
    let index = usize::try_from(failed.checked_sub(1)?).ok()?;
    RETRY_WAITS.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeout_waits_longer_each_time_then_gives_up() {
        assert_eq!(retry_wait(1, TIME_OUT), Some(Duration::from_secs(3)));
        assert_eq!(retry_wait(2, TIME_OUT), Some(Duration::from_secs(10)));
        assert_eq!(retry_wait(3, TIME_OUT), None);
        assert_eq!(retry_wait(40, TIME_OUT), None);
    }

    #[test]
    fn a_network_failure_gets_the_same_tries() {
        assert_eq!(retry_wait(1, INTERNET_ERROR), Some(Duration::from_secs(3)));
        assert_eq!(retry_wait(2, INTERNET_ERROR), Some(Duration::from_secs(10)));
        assert_eq!(retry_wait(3, INTERNET_ERROR), None);
    }

    #[test]
    fn other_errors_are_not_retried() {
        // INTERNAL_ERROR (1), INVALID_OPERATION (3), and anything unknown.
        for code in [0, 1, 3, 5, -1] {
            assert_eq!(retry_wait(1, code), None, "code {code}");
        }
    }

    #[test]
    fn no_failure_yet_means_no_retry() {
        assert_eq!(retry_wait(0, TIME_OUT), None);
    }

    #[test]
    fn the_waits_grow() {
        assert!(RETRY_WAITS.windows(2).all(|w| w[0] < w[1]));
    }
}
