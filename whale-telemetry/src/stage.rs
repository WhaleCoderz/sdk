//! How far a process's start got (#987): the game names each stage it
//! reaches, the system keeps the newest with the process's exit, and the
//! next start writes it in the `PreviousExit` (`ExitReasons.java`). Not
//! Firebase's: an APK without it keeps its stages too.

/// The longest stage the system keeps (`setProcessStateSummary`): it
/// refuses more.
pub const MAX_STAGE: usize = 128;

/// A stage the record can carry: 1 to [`MAX_STAGE`] bytes of lowercase
/// letters, digits and `_`, so `stage=...` stays one word in the text.
pub fn valid_stage(stage: &str) -> bool {
    !stage.is_empty()
        && stage.len() <= MAX_STAGE
        && stage
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The log line of a stage reached, as `ExitReasons.reach` writes it.
pub fn stage_line(stage: &str) -> String {
    format!("EXIT stage {stage}")
}

/// The process reached `stage`: on Android the system keeps it with this
/// process's exit (`ExitReasons.reach`, which writes the line); elsewhere
/// only the line. An invalid stage is dropped with a warning. Never panics;
/// one binder call, so call it on a change, not every frame.
pub fn reach_stage(stage: &str) {
    if !valid_stage(stage) {
        log::warn!("EXIT stage refused: {stage:?}");
        return;
    }
    #[cfg(target_os = "android")]
    crate::android::reach(stage);
    #[cfg(not(target_os = "android"))]
    log::info!("{}", stage_line(stage));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_is_one_short_word() {
        assert!(valid_stage("app_created"));
        assert!(valid_stage("consent_form"));
        assert!(valid_stage(&"a".repeat(MAX_STAGE)));
        assert!(!valid_stage(""));
        assert!(!valid_stage(&"a".repeat(MAX_STAGE + 1)));
        assert!(!valid_stage("title screen"));
        assert!(!valid_stage("Title"));
        assert!(!valid_stage("título"));
    }

    #[test]
    fn the_line_names_the_stage() {
        assert_eq!(stage_line("title"), "EXIT stage title");
    }
}
