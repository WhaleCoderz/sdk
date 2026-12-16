//! Analytics and crash reports for a game, on Firebase (Analytics and
//! Crashlytics).
//!
//! The game talks to the [`Telemetry`] trait. On Android, [`firebase`]
//! returns the real one when the APK was built with Firebase; [`LogTelemetry`]
//! is the stand-in on every target: it only writes the `TELEMETRY ...` line
//! each call would send. [`install_panic_hook`] makes a panic reach the crash
//! report, and the `bevy` feature adds the GPU error as a panic.

#[cfg(target_os = "android")]
mod android;
#[cfg(feature = "bevy")]
mod bevy;
mod bundle;
mod event;
#[cfg(test)]
mod java_checks;
mod panic;
mod stage;
#[cfg(test)]
mod testing;

use std::panic::Location;

#[cfg(target_os = "android")]
pub use android::{Firebase, firebase};
#[cfg(feature = "bevy")]
pub use bevy::GpuErrorPlugin;
pub use bundle::bundle;
pub use event::{
    MAX_NAME, MAX_PARAMS, MAX_PROPERTY_NAME, MAX_PROPERTY_VALUE, MAX_TEXT, RESERVED_EVENTS,
    RESERVED_NAMES, TelemetryEvent, Value, consent_line, crash_key_line, crash_log_line,
    event_line, fit, property_line, user_id_line, valid_name,
};
pub use panic::install_panic_hook;
pub use stage::{MAX_STAGE, reach_stage, stage_line, valid_stage};

/// The four signals Consent Mode takes, as the player's answer set them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measure {
    /// Analytics collection itself (`analytics_storage`).
    pub analytics_storage: bool,
    pub ad_storage: bool,
    pub ad_user_data: bool,
    pub ad_personalization: bool,
}

/// An analytics and crash-report service (Firebase through JNI, the log).
/// Calls come from any thread (the panic hook too) and never wait.
pub trait Telemetry: Send + Sync + 'static {
    /// One analytics event; `params` are launched names.
    fn event(&self, name: &str, params: &[(&'static str, Value)]);
    /// A property of the player that groups the events (no personal data).
    fn user_property(&self, name: &str, value: &str);
    /// The player's id, which every later event and crash report carries
    /// (Analytics' and Crashlytics' user id).
    fn user_id(&self, id: &str);
    /// The player's answer: what Analytics may collect and tell the ad
    /// services. Before any answer nothing is collected.
    fn consent(&self, measure: Measure);
    /// A line kept with the next crash report.
    fn crash_log(&self, text: &str);
    /// A key the next crash report carries (screen, map, run minute).
    fn crash_key(&self, name: &str, value: &str);
    /// The panic hook's last word, after `crash_log`: a provider with crash
    /// reports ends the app here with one and never returns. Without it the
    /// panic unwinds as before (on Android the game closes with no report).
    fn panicked(&self, _text: &str, _at: Option<&Location<'_>>) {}
}

/// The stand-in on every target (and an APK built without Firebase): one
/// `TELEMETRY` line in the log for each call.
pub struct LogTelemetry;

impl Telemetry for LogTelemetry {
    fn event(&self, name: &str, params: &[(&'static str, Value)]) {
        log::info!("{}", event_line(name, params));
    }

    fn user_property(&self, name: &str, value: &str) {
        log::info!("{}", property_line(name, value));
    }

    fn user_id(&self, id: &str) {
        log::info!("{}", user_id_line(id));
    }

    fn consent(&self, measure: Measure) {
        log::info!("{}", consent_line(measure));
    }

    fn crash_log(&self, text: &str) {
        log::error!("{}", crash_log_line(text));
    }

    fn crash_key(&self, name: &str, value: &str) {
        log::info!("{}", crash_key_line(name, value));
    }
}
