//! One analytics event as Firebase takes it (#416): a name and its
//! parameters, each a launched id of letters, digits and `_`; text or
//! numbers as values; and the limits past which the SDK drops the event
//! or cuts the value. Pure, so every event the game sends is tested.

use std::fmt;

use crate::Measure;

/// Parameters an event carries at most.
pub const MAX_PARAMS: usize = 25;
/// Characters in an event or parameter name.
pub const MAX_NAME: usize = 40;
/// Characters in a text parameter.
pub const MAX_TEXT: usize = 100;
/// Characters in a user property's name and in its value.
pub const MAX_PROPERTY_NAME: usize = 24;
pub const MAX_PROPERTY_VALUE: usize = 36;

/// Names the SDK drops (logging an error event instead) or Analytics
/// keeps for itself: the Android reference's list and the help page's
/// (links in the README). `ad_reward` is the
/// one the spec had picked: the ad event is `rewarded_ad`.
pub const RESERVED_EVENTS: [&str; 42] = [
    "ad_activeview",
    "ad_click",
    "ad_exposure",
    "ad_query",
    "ad_reward",
    "adunit_exposure",
    "app_background",
    "app_clear_data",
    "app_exception",
    "app_remove",
    "app_store_refund",
    "app_store_subscription_cancel",
    "app_store_subscription_convert",
    "app_store_subscription_renew",
    "app_update",
    "app_upgrade",
    "click",
    "dynamic_link_app_open",
    "dynamic_link_app_update",
    "dynamic_link_first_open",
    "error",
    "file_download",
    "first_open",
    "first_visit",
    "form_start",
    "form_submit",
    "in_app_purchase",
    "notification_dismiss",
    "notification_foreground",
    "notification_open",
    "notification_receive",
    "os_update",
    "page_view",
    "scroll",
    "session_start",
    "session_start_with_rollout",
    "user_engagement",
    "video_complete",
    "video_progress",
    "video_start",
    "view_complete",
    "view_search_results",
];

/// Parameter and user property names Analytics keeps for itself.
pub const RESERVED_NAMES: [&str; 13] = [
    "cid",
    "customer_id",
    "customerid",
    "dclid",
    "gclid",
    "session_id",
    "sessionid",
    "sfmc_id",
    "sid",
    "srsltid",
    "uid",
    "user_id",
    "userid",
];

/// Prefixes no name may start with.
const RESERVED_PREFIXES: [&str; 4] = ["firebase_", "google_", "ga_", "gtag."];

/// A parameter's value: Firebase takes text, whole numbers and decimals.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Int(i64),
    Real(f64),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::Text(text.to_string())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::Text(text)
    }
}

impl From<u8> for Value {
    fn from(n: u8) -> Self {
        Value::Int(n.into())
    }
}

impl From<u32> for Value {
    fn from(n: u32) -> Self {
        Value::Int(n.into())
    }
}

impl From<u64> for Value {
    fn from(n: u64) -> Self {
        Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
    }
}

impl From<usize> for Value {
    fn from(n: usize) -> Self {
        Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
    }
}

/// Decimals go with one place: a frame rate, a duration.
impl From<f32> for Value {
    fn from(x: f32) -> Self {
        Value::Real((f64::from(x) * 10.0).round() / 10.0)
    }
}

/// As the log line writes it: text quoted only when it has a space, an
/// `=` or nothing.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Text(t) if t.is_empty() || t.contains([' ', '=']) => write!(f, "{t:?}"),
            Value::Text(t) => f.write_str(t),
            Value::Int(n) => write!(f, "{n}"),
            Value::Real(x) => write!(f, "{x:.1}"),
        }
    }
}

/// One analytics event: a launched name and its launched parameters, in
/// the order they were added.
#[derive(Debug, Clone, PartialEq)]
pub struct TelemetryEvent {
    pub name: &'static str,
    pub params: Vec<(&'static str, Value)>,
}

impl TelemetryEvent {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            params: Vec::new(),
        }
    }

    /// The event with one more parameter.
    pub fn with(mut self, key: &'static str, value: impl Into<Value>) -> Self {
        self.params.push((key, value.into()));
        self
    }

    /// The value of `key`, if the event has it.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.params.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    /// What Firebase would refuse or cut in it; empty when it goes as is.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !valid_name(self.name, MAX_NAME) {
            problems.push(format!("event name `{}` is not a valid name", self.name));
        }
        if RESERVED_EVENTS.contains(&self.name) {
            problems.push(format!("event name `{}` is reserved", self.name));
        }
        if self.params.len() > MAX_PARAMS {
            problems.push(format!(
                "{} parameters (at most {MAX_PARAMS})",
                self.params.len()
            ));
        }
        for (i, (key, value)) in self.params.iter().enumerate() {
            if !valid_name(key, MAX_NAME) {
                problems.push(format!("parameter `{key}` is not a valid name"));
            }
            if RESERVED_NAMES.contains(key) {
                problems.push(format!("parameter `{key}` is reserved"));
            }
            if let Value::Text(text) = value
                && text.chars().count() > MAX_TEXT
            {
                problems.push(format!(
                    "parameter `{key}` has {} characters (at most {MAX_TEXT})",
                    text.chars().count()
                ));
            }
            let first = self.params.iter().position(|(k, _)| k == key) == Some(i);
            if first && self.params[i + 1..].iter().any(|(k, _)| k == key) {
                problems.push(format!("parameter `{key}` more than once"));
            }
        }
        problems
    }
}

/// A name Firebase takes: a letter, then letters, digits and `_`, up to
/// `max` characters, with no reserved prefix.
pub fn valid_name(name: &str, max: usize) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= max
        && !RESERVED_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// `text` cut to at most `max` characters, on a character boundary.
pub fn fit(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// `TELEMETRY event run_start mapa=piazza personagem=marco modos=nenhum`.
pub fn event_line(name: &str, params: &[(&'static str, Value)]) -> String {
    params
        .iter()
        .fold(format!("TELEMETRY event {name}"), |line, (key, value)| {
            format!("{line} {key}={value}")
        })
}

/// `TELEMETRY property conquistas=12`.
pub fn property_line(name: &str, value: &str) -> String {
    format!("TELEMETRY property {name}={value}")
}

/// `TELEMETRY crash_log <text>`.
pub fn crash_log_line(text: &str) -> String {
    format!("TELEMETRY crash_log {text}")
}

/// `TELEMETRY crash_key tela=Playing/None`.
pub fn crash_key_line(name: &str, value: &str) -> String {
    format!("TELEMETRY crash_key {name}={value}")
}

/// `TELEMETRY user_id 3f2b...`.
pub fn user_id_line(id: &str) -> String {
    format!("TELEMETRY user_id {id}")
}

/// `TELEMETRY consent analytics=1 ad_storage=0 ad_user_data=0
/// ad_personalization=0`.
pub fn consent_line(measure: Measure) -> String {
    let bit = |on: bool| u8::from(on);
    format!(
        "TELEMETRY consent analytics={} ad_storage={} ad_user_data={} ad_personalization={}",
        bit(measure.analytics_storage),
        bit(measure.ad_storage),
        bit(measure.ad_user_data),
        bit(measure.ad_personalization)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_writes_each_parameter_in_order_quoting_only_text_with_spaces() {
        let event = TelemetryEvent::new("run_end")
            .with("mapa", "piazza")
            .with("morto_por", "Polpo (chefe)")
            .with("abates", 1234u32)
            .with("fps_medio", 59.96f32)
            .with("modos", "");
        assert_eq!(
            event_line(event.name, &event.params),
            "TELEMETRY event run_end mapa=piazza morto_por=\"Polpo (chefe)\" abates=1234 \
             fps_medio=60.0 modos=\"\""
        );
        assert_eq!(event_line("run_start", &[]), "TELEMETRY event run_start");
    }

    #[test]
    fn decimals_keep_one_place_and_huge_counts_stay_numbers() {
        assert_eq!(Value::from(16.66f32), Value::Real(16.7));
        assert_eq!(Value::from(u64::MAX), Value::Int(i64::MAX));
        assert_eq!(Value::from(3u8).to_string(), "3");
    }

    #[test]
    fn the_other_lines_name_what_they_carry() {
        assert_eq!(
            property_line("conquistas", "12"),
            "TELEMETRY property conquistas=12"
        );
        assert_eq!(
            crash_key_line("tela", "Playing/None"),
            "TELEMETRY crash_key tela=Playing/None"
        );
        assert_eq!(
            crash_log_line("panic at src/x.rs:3:5: boom"),
            "TELEMETRY crash_log panic at src/x.rs:3:5: boom"
        );
    }

    #[test]
    fn the_log_says_the_user_id_and_the_consent() {
        assert_eq!(
            user_id_line("3f2b8c1e-0000-4000-8000-000000000001"),
            "TELEMETRY user_id 3f2b8c1e-0000-4000-8000-000000000001"
        );
        let measure = Measure {
            analytics_storage: true,
            ad_storage: false,
            ad_user_data: true,
            ad_personalization: false,
        };
        assert_eq!(
            consent_line(measure),
            "TELEMETRY consent analytics=1 ad_storage=0 ad_user_data=1 ad_personalization=0"
        );
    }

    #[test]
    fn a_name_is_a_letter_then_letters_digits_and_underscores() {
        assert!(valid_name("run_end", MAX_NAME));
        assert!(valid_name("arma_5", MAX_NAME));
        for bad in [
            "",
            "5_armas",
            "_x",
            "duração",
            "pior quadro",
            "run-end",
            "firebase_x",
            "ga_x",
        ] {
            assert!(!valid_name(bad, MAX_NAME), "{bad}");
        }
        assert!(valid_name(&"a".repeat(40), MAX_NAME));
        assert!(!valid_name(&"a".repeat(41), MAX_NAME));
    }

    #[test]
    fn a_text_is_cut_on_a_character_boundary() {
        assert_eq!(fit("piazza", 100), "piazza");
        assert_eq!(fit("ação", 2), "aç");
        assert_eq!(fit(&"x".repeat(150), MAX_TEXT).len(), 100);
    }

    #[test]
    fn problems_name_what_firebase_refuses() {
        let fine = TelemetryEvent::new("revive").with("origem", "cannoli");
        assert!(fine.problems().is_empty());
        let mut crowded = TelemetryEvent::new("ad_reward")
            .with("user_id", "x")
            .with("nome", "y".repeat(101));
        for i in 0..24u32 {
            let name: &'static str = format!("n{i}").leak();
            crowded = crowded.with(name, i);
        }
        let problems = crowded.problems();
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("ad_reward")));
        assert!(problems.iter().any(|p| p.contains("user_id")));
        assert!(problems.iter().any(|p| p.contains("nome")));
        assert!(problems.iter().any(|p| p.contains("26 parameters")));
    }

    #[test]
    fn a_parameter_twice_is_a_problem() {
        let twice = TelemetryEvent::new("revive")
            .with("origem", "cannoli")
            .with("origem", "anuncio_1");
        assert_eq!(twice.problems().len(), 1);
    }
}
