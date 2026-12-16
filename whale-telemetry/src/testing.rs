//! A provider for the library's own tests: it keeps every call, in order.

use std::panic::Location;
use std::sync::Mutex;

use crate::{Measure, Telemetry, Value};

/// One call to the provider.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    CrashLog(String),
    /// The panic's text and where it was (file, line).
    Panic(String, Option<(String, u32)>),
    // The other calls are not read by the library's tests.
    Other,
}

#[derive(Default)]
pub struct Recorder {
    sent: Mutex<Vec<Sent>>,
}

impl Recorder {
    fn keep(&self, sent: Sent) {
        self.sent.lock().expect("recorder").push(sent);
    }

    pub fn sent(&self) -> Vec<Sent> {
        self.sent.lock().expect("recorder").clone()
    }
}

impl Telemetry for Recorder {
    fn event(&self, _: &str, _: &[(&'static str, Value)]) {
        self.keep(Sent::Other);
    }

    fn user_property(&self, _: &str, _: &str) {
        self.keep(Sent::Other);
    }

    fn user_id(&self, _: &str) {
        self.keep(Sent::Other);
    }

    fn consent(&self, _: Measure) {
        self.keep(Sent::Other);
    }

    fn crash_log(&self, text: &str) {
        self.keep(Sent::CrashLog(text.to_string()));
    }

    fn crash_key(&self, _: &str, _: &str) {
        self.keep(Sent::Other);
    }

    fn panicked(&self, text: &str, at: Option<&Location<'_>>) {
        let at = at.map(|at| (at.file().to_string(), at.line()));
        self.keep(Sent::Panic(text.to_string(), at));
    }
}
