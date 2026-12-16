//! The game holds still while a consent form is on screen (#727). On some
//! GLES drivers (the PowerVR of a 32-bit LG K41S) the game's render thread
//! and the form's web view deadlock: the driver waits for a free buffer of
//! the game's surface from inside `eglMakeCurrent`, holding libEGL's
//! display lock, while the window's draw (which frees that buffer) waits
//! for the web view, which waits for the lock. The main thread waits on
//! the window's draw: ANR, and the form never shows.
//!
//! So `Consent.java` asks the game to stop (`nativeHold(true)`), shows the
//! form only once the game says it stopped (`nativeHeld`), and lets it go
//! when the form closes (`nativeHold(false)`, which wakes the loop). The
//! stop is winit's own wait (`WinitSettings` in `Reactive` with no
//! deadline): no thread blocks, so the activity's lifecycle still reaches
//! the native thread.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use ::bevy::prelude::*;
use ::bevy::winit::{
    EventLoopProxy, EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent,
};
use log::{info, warn};

use crate::bevy::ConsentHeld;
use crate::shared::{HELD, WANTED};

/// Wakes the winit loop from Java's thread, once the form closed.
static WAKER: Mutex<Option<EventLoopProxy<WinitUserEvent>>> = Mutex::new(None);

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Startup, keep_waker).add_systems(Last, hold);
}

/// Wakes the loop held for a form. Never panics: Java's thread calls it.
pub(crate) fn wake() {
    let waker = WAKER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(proxy) = waker.as_ref()
        && proxy.send_event(WinitUserEvent::WakeUp).is_err()
    {
        warn!("CONSENT could not wake the game after the form");
    }
}

/// What the loop does this frame, given whether Java wants it still and
/// whether it already stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Nothing changes.
    Stay,
    /// Stop after this update.
    Stop,
    /// Go back to the settings from before the stop.
    Go,
}

fn step(wanted: bool, stopped: bool) -> Step {
    match (wanted, stopped) {
        (true, false) => Step::Stop,
        (false, true) => Step::Go,
        _ => Step::Stay,
    }
}

/// Waits for nothing but a user event (the `WakeUp` of `nativeHold(false)`):
/// no deadline, and neither window nor device events wake it.
fn still() -> WinitSettings {
    let mode = UpdateMode::Reactive {
        wait: Duration::MAX,
        react_to_device_events: false,
        react_to_user_events: true,
        react_to_window_events: false,
    };
    WinitSettings {
        focused_mode: mode,
        unfocused_mode: mode,
    }
}

fn keep_waker(proxy: Option<Res<EventLoopProxyWrapper>>) {
    if let Some(proxy) = proxy {
        *WAKER.lock().unwrap_or_else(PoisonError::into_inner) = Some((**proxy).clone());
    }
}

/// Stops the loop after this update, or gives the old settings back. The
/// frame this update made still renders; Java waits a margin for it.
fn hold(
    settings: Option<ResMut<WinitSettings>>,
    mut before: Local<Option<WinitSettings>>,
    mut commands: Commands,
) {
    let Some(mut settings) = settings else {
        return;
    };
    match step(WANTED.load(Ordering::Acquire), before.is_some()) {
        Step::Stay => {}
        Step::Stop => {
            *before = Some(settings.clone());
            *settings = still();
            HELD.store(true, Ordering::Release);
            info!("CONSENT game held for a form");
            commands.trigger(ConsentHeld(true));
        }
        Step::Go => {
            if let Some(old) = before.take() {
                *settings = old;
            }
            HELD.store(false, Ordering::Release);
            info!("CONSENT game goes on after the form");
            commands.trigger(ConsentHeld(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial;
    use crate::shared::{held, want};

    #[test]
    fn stops_once_when_asked_and_goes_on_when_let_go() {
        assert_eq!(step(true, false), Step::Stop);
        assert_eq!(step(true, true), Step::Stay);
        assert_eq!(step(false, true), Step::Go);
        assert_eq!(step(false, false), Step::Stay);
    }

    #[test]
    fn the_stop_waits_for_nothing_but_the_wake_up() {
        let settings = still();
        for focused in [true, false] {
            let UpdateMode::Reactive {
                wait,
                react_to_device_events,
                react_to_user_events,
                react_to_window_events,
            } = settings.update_mode(focused)
            else {
                panic!("the stop must be reactive");
            };
            assert_eq!(wait, Duration::MAX);
            assert!(react_to_user_events);
            assert!(!react_to_device_events && !react_to_window_events);
        }
    }

    #[test]
    fn the_settings_come_back_after_the_form() {
        let _serial = serial();
        let mut app = App::new();
        app.insert_resource(WinitSettings::game());
        app.init_resource::<Told>();
        app.add_observer(|held: On<ConsentHeld>, mut told: ResMut<Told>| {
            told.0.push(held.0);
        });
        // No event loop in a test: the waker stays empty and wakes nothing.
        plugin(&mut app);
        want(true);
        app.update();
        assert!(held());
        // Told in the frame of the stop, before the loop waits (#987).
        assert_eq!(app.world().resource::<Told>().0, [true]);
        assert_eq!(
            app.world().resource::<WinitSettings>().update_mode(true),
            still().update_mode(true)
        );
        want(false);
        app.update();
        assert!(!held());
        assert_eq!(
            app.world().resource::<WinitSettings>().update_mode(true),
            UpdateMode::Continuous
        );
        app.update();
        assert_eq!(app.world().resource::<Told>().0, [true, false]);
    }

    /// What `ConsentHeld` said, in order.
    #[derive(Resource, Default)]
    struct Told(Vec<bool>);
}
