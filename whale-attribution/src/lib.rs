//! Install attribution and ad-revenue reporting for a game, on Tenjin's SDK.
//!
//! The game talks to the [`Attribution`] trait. On Android, [`tenjin`]
//! starts the SDK through `Attribution.java` and returns the real one;
//! [`LogAttribution`] is the stand-in on every target (and before the SDK
//! starts): it only writes the `ATTRIBUTION ...` line each call would send.
//! The SDK's key is never written anywhere.

#[cfg(target_os = "android")]
mod android;
mod json;

#[cfg(target_os = "android")]
pub use android::{Tenjin, tenjin};
pub use json::impression_json;

/// What one impression paid, in the shape Tenjin's AdMob path reads. The
/// game builds it from its ad library's own type (a library depends on
/// nothing but `whale-android`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdRevenue {
    /// The AdMob ad unit id.
    pub unit: String,
    /// ISO 4217 code of the currency of `value_micros`.
    pub currency: String,
    /// The ad response's id.
    pub response_id: String,
    /// The value, in millionths of `currency`.
    pub value_micros: i64,
    /// The mediation adapter's class name.
    pub adapter: String,
    /// The SDK's precision code: 0 unknown, 1 estimated, 2 publisher
    /// provided, 3 precise (anything else is sent as 0).
    pub precision: i32,
}

/// Where the game's attribution events go.
pub trait Attribution: Send + Sync + 'static {
    /// A named event with no value.
    fn event(&self, name: &str);
    /// A named event with a whole-number value.
    fn event_with_value(&self, name: &str, value: i64);
    /// What one ad impression paid.
    fn ad_impression(&self, revenue: &AdRevenue);
    /// The player's id for Tenjin's customer user id.
    fn customer_user_id(&self, id: &str);
    /// The player's answer: `true` lets the SDK measure (opt in), `false`
    /// stops it (opt out).
    fn consent(&self, measure: bool);
    /// Tenjin's install id (its analytics installation id), for a store
    /// that reports purchases to Tenjin. The SDK is created at the first
    /// opt-in, so there is none before it; the stand-in never has one.
    fn installation_id(&self) -> Option<String> {
        None
    }
}

/// The line an event writes: `ATTRIBUTION event <name>` and, with a value,
/// ` value=<n>`.
pub fn event_line(name: &str, value: Option<i64>) -> String {
    match value {
        Some(value) => format!("ATTRIBUTION event {name} value={value}"),
        None => format!("ATTRIBUTION event {name}"),
    }
}

/// The line an impression writes (no JSON dump).
pub fn impression_line(revenue: &AdRevenue) -> String {
    format!(
        "ATTRIBUTION impression unit={} value_micros={} currency={}",
        revenue.unit, revenue.value_micros, revenue.currency
    )
}

/// The line a customer user id writes.
pub fn customer_line(id: &str) -> String {
    format!("ATTRIBUTION customer user id {id}")
}

/// The line a consent answer writes.
pub fn consent_line(measure: bool) -> String {
    format!("ATTRIBUTION consent measure={measure}")
}

/// Writes one `ATTRIBUTION ...` line per call and sends nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct LogAttribution;

impl Attribution for LogAttribution {
    fn event(&self, name: &str) {
        log::info!("{}", event_line(name, None));
    }

    fn event_with_value(&self, name: &str, value: i64) {
        log::info!("{}", event_line(name, Some(value)));
    }

    fn ad_impression(&self, revenue: &AdRevenue) {
        log::info!("{}", impression_line(revenue));
    }

    fn customer_user_id(&self, id: &str) {
        log::info!("{}", customer_line(id));
    }

    fn consent(&self, measure: bool) {
        log::info!("{}", consent_line(measure));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_line_says_what_went_out() {
        assert_eq!(
            event_line("level_achieved", Some(5)),
            "ATTRIBUTION event level_achieved value=5"
        );
        assert_eq!(event_line("first_win", None), "ATTRIBUTION event first_win");
    }

    #[test]
    fn the_other_lines_say_what_went_out() {
        let revenue = AdRevenue {
            unit: "unit".into(),
            currency: "USD".into(),
            response_id: "r".into(),
            value_micros: 1234,
            adapter: "a".into(),
            precision: 3,
        };
        assert_eq!(
            impression_line(&revenue),
            "ATTRIBUTION impression unit=unit value_micros=1234 currency=USD"
        );
        assert_eq!(customer_line("abc"), "ATTRIBUTION customer user id abc");
        assert_eq!(consent_line(true), "ATTRIBUTION consent measure=true");
        assert_eq!(consent_line(false), "ATTRIBUTION consent measure=false");
    }

    #[test]
    fn the_log_stand_in_takes_every_call_without_panicking() {
        // A smoke test: the lines themselves are asserted above.
        let log: &dyn Attribution = &LogAttribution;
        log.event("a");
        log.event_with_value("b", 2);
        log.ad_impression(&AdRevenue {
            unit: "u".into(),
            currency: "USD".into(),
            response_id: "r".into(),
            value_micros: 1,
            adapter: "a".into(),
            precision: 9,
        });
        log.customer_user_id("id");
        log.consent(false);
    }

    #[test]
    fn the_log_attribution_has_no_installation_id() {
        let log: &dyn Attribution = &LogAttribution;
        log.consent(true);
        assert_eq!(log.installation_id(), None);
    }
}
