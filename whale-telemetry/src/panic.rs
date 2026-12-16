//! A panic reaches the crash report (#416, #418). The hook hands the
//! message and the place to `crash_log`, runs the hook that was there
//! (Rust's: the message on stderr; on Android the logcat), so nothing that
//! showed before is lost, and last the provider's `panicked`. On Android a
//! panic only unwinds: the game closes, the process stays and Crashlytics
//! sees no crash, so Firebase ends the app there with a fatal report.
//! Every panic counts, a caught one too: Bevy's asset server turns a
//! panicking loader into a load error, and with Firebase that ends the app.
//! The assets are embedded, so such a panic is a bug worth the report.

use std::panic::{self, PanicHookInfo};
use std::sync::{Arc, Once};

use crate::Telemetry;

type Hook = Box<dyn Fn(&PanicHookInfo<'_>) + Sync + Send + 'static>;

static INSTALLED: Once = Once::new();

/// Puts the hook in, once a process: a second app keeps the first one's.
pub fn install_panic_hook(telemetry: Arc<dyn Telemetry>) {
    INSTALLED.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(chain(telemetry, previous));
    });
}

/// The hook: the crash log first, then `previous`, then `panicked`.
fn chain(telemetry: Arc<dyn Telemetry>, previous: Hook) -> Hook {
    Box::new(move |info| {
        let text = panic_text(info);
        telemetry.crash_log(&text);
        previous(info);
        telemetry.panicked(&text, info.location());
    })
}

/// `panic at src/x.rs:3:5: the message`.
fn panic_text(info: &PanicHookInfo) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no message)");
    match info.location() {
        Some(at) => format!(
            "panic at {}:{}:{}: {message}",
            at.file(),
            at.line(),
            at.column()
        ),
        None => format!("panic: {message}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::testing::{Recorder, Sent};

    /// How this test's panic text ends: the hook is the whole process's, so
    /// another test's panic comes through it too (#647).
    const OURS: &str = ": telemetry hook test 416";

    #[test]
    fn a_panic_reaches_the_crash_log_the_hook_before_it_then_the_provider() {
        let recorder = Arc::new(Recorder::default());
        let seen_by_previous = Arc::new(Mutex::new(Vec::new()));
        let original: Arc<Hook> = Arc::new(panic::take_hook());
        let (seen, sent, hook) = (
            Arc::clone(&seen_by_previous),
            Arc::clone(&recorder),
            Arc::clone(&original),
        );
        panic::set_hook(chain(
            Arc::clone(&recorder) as Arc<dyn Telemetry>,
            Box::new(move |info| {
                if panic_text(info).ends_with(OURS) {
                    *seen.lock().expect("seen") = sent.sent();
                }
                hook(info);
            }),
        ));
        let line = line!() + 1;
        let caught = panic::catch_unwind(|| panic!("telemetry hook test {}", 416));
        // The test harness's hook back for every other test.
        drop(panic::take_hook());
        panic::set_hook(Box::new(move |info| original(info)));

        assert!(caught.is_err());
        // Other tests may panic meanwhile: only this one's calls count.
        let ours = |sent: Vec<Sent>| -> Vec<Sent> {
            sent.into_iter()
                .filter(|s| match s {
                    Sent::CrashLog(text) | Sent::Panic(text, _) => text.ends_with(OURS),
                    _ => false,
                })
                .collect()
        };
        let file = file!();
        let text = format!("panic at {file}:{line}:45: telemetry hook test 416");
        assert_eq!(
            ours(seen_by_previous.lock().expect("seen").clone()),
            [Sent::CrashLog(text.clone())],
            "the hook before it runs after the crash log, before the provider's panicked"
        );
        assert_eq!(
            ours(recorder.sent()),
            [
                Sent::CrashLog(text.clone()),
                Sent::Panic(text, Some((file.to_string(), line))),
            ]
        );
    }
}
