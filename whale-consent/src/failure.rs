//! What went wrong with UMP, for the game's crash reports: every call that
//! failed, and every step that got through after failing. Java's natives
//! write them; the game takes them in order ([`take_failure`], or the
//! `ConsentFailed` message of the Bevy layer) and writes its own trail. Only
//! steps, error codes and try numbers: no personal data.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The UMP call a failure comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// `requestConsentInfoUpdate`: the launch's update, or the fresh one
    /// the privacy button asks for.
    Update,
    /// `loadConsentForm`.
    FormLoad,
    /// `ConsentForm.show`.
    FormShow,
    /// `showPrivacyOptionsForm`.
    PrivacyOptions,
}

impl Step {
    /// The step of Java's number (`Consent.java`): 0 update, 1 form load,
    /// 2 form show, 3 privacy options. `None` for any other.
    pub fn from_java(code: i32) -> Option<Step> {
        match code {
            0 => Some(Step::Update),
            1 => Some(Step::FormLoad),
            2 => Some(Step::FormShow),
            3 => Some(Step::PrivacyOptions),
            _ => None,
        }
    }
}

/// One fact of UMP's trail, in the order Java saw them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// UMP's call at `step` failed with `code` (`FormError.getErrorCode()`:
    /// 1 internal, 2 internet, 3 invalid operation, 4 time out). A 2 or a 4
    /// of the update or of the form is tried again (`retry_wait`).
    Error { step: Step, code: i32 },
    /// `step` got through on try `attempt` after the ones before it
    /// failed: the update, or the form (`FormShow`, the end of a form's
    /// try). The tries count from the last start over: 2 is the first
    /// retry, and a try that the network's return (or, for the form, the
    /// game's calm) started over is 1 again.
    Recovered { step: Step, attempt: u32 },
}

/// The most failures kept for the game between two reads. Past it the
/// oldest goes: the newest says where UMP stands now.
pub const FAILURES_KEPT: usize = 16;

static FAILURES: Mutex<VecDeque<Failure>> = Mutex::new(VecDeque::new());

/// The failures, also after a panic elsewhere: nothing inside the lock can
/// panic, so a poisoned one still holds whole failures.
fn failures() -> MutexGuard<'static, VecDeque<Failure>> {
    FAILURES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A new fact of the trail. Java's natives write it; never panics.
pub fn record_failure(failure: Failure) {
    let mut failures = failures();
    if failures.len() >= FAILURES_KEPT {
        failures.pop_front();
    }
    failures.push_back(failure);
}

/// The oldest fact the game has not taken yet, once. Take until `None`:
/// several can land between two frames.
pub fn take_failure() -> Option<Failure> {
    failures().pop_front()
}

/// Forgets every fact not taken (a test's fresh start).
#[cfg(test)]
pub(crate) fn clear() {
    failures().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial;

    fn error(code: i32) -> Failure {
        Failure::Error {
            step: Step::FormLoad,
            code,
        }
    }

    #[test]
    fn the_steps_are_javas_numbers() {
        assert_eq!(Step::from_java(0), Some(Step::Update));
        assert_eq!(Step::from_java(1), Some(Step::FormLoad));
        assert_eq!(Step::from_java(2), Some(Step::FormShow));
        assert_eq!(Step::from_java(3), Some(Step::PrivacyOptions));
        assert_eq!(Step::from_java(4), None);
        assert_eq!(Step::from_java(-1), None);
    }

    #[test]
    fn each_failure_is_taken_once_and_in_order() {
        let _serial = serial();
        record_failure(error(4));
        record_failure(Failure::Error {
            step: Step::Update,
            code: 2,
        });
        assert_eq!(take_failure(), Some(error(4)));
        assert_eq!(
            take_failure(),
            Some(Failure::Error {
                step: Step::Update,
                code: 2
            })
        );
        assert_eq!(take_failure(), None);
    }

    #[test]
    fn past_the_bound_the_oldest_failures_go() {
        let _serial = serial();
        let extra = 3;
        for code in 0..(FAILURES_KEPT + extra) as i32 {
            record_failure(error(code));
        }
        let kept: Vec<Failure> = std::iter::from_fn(take_failure).collect();
        assert_eq!(kept.len(), FAILURES_KEPT);
        assert_eq!(kept.first(), Some(&error(extra as i32)));
        assert_eq!(
            kept.last(),
            Some(&error((FAILURES_KEPT + extra - 1) as i32))
        );
    }

    #[test]
    fn a_step_that_got_through_keeps_its_try() {
        let _serial = serial();
        record_failure(error(4));
        record_failure(Failure::Recovered {
            step: Step::FormShow,
            attempt: 2,
        });
        assert_eq!(take_failure(), Some(error(4)));
        assert_eq!(
            take_failure(),
            Some(Failure::Recovered {
                step: Step::FormShow,
                attempt: 2
            })
        );
    }
}
