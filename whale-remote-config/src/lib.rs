//! Remote values for a game, on Firebase Remote Config.
//!
//! The game talks to the [`RemoteConfig`] trait: [`fetch`](RemoteConfig::fetch)
//! brings the server's template in the background, and
//! [`activate`](RemoteConfig::activate), when the game asks, makes it the
//! active one and hands over every active key and its text as a
//! [`Snapshot`]. On Android, [`firebase`] is the real one; [`FakeRemote`]
//! is the stand-in on a desktop and in tests. The library knows neither
//! which keys exist nor what limits hold: that is the game's.
//!
//! The SDK's client does not expose the template's version number, so a
//! game that needs one sends it as a parameter of the template itself.

use std::collections::BTreeMap;
use std::sync::Mutex;

use log::info;

#[cfg(target_os = "android")]
mod android;
mod fake;

#[cfg(target_os = "android")]
pub use android::{FirebaseRemote, firebase};
pub use fake::FakeRemote;

/// Between one pair and the next in the text Java hands over.
const PAIR: char = '\u{1e}';
/// Between a pair's key and its value (the same separators the telemetry
/// library's parameters use).
const KEY: char = '\u{1f}';

/// The values active after an activation; `changed` when it activated a
/// newer fetch. Every activation delivers one, changed or not: on a new
/// process the config activated last time is already active and the SDK's
/// `activate` says false, yet the game must apply it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub changed: bool,
    pub values: BTreeMap<String, String>,
}

/// Where the game's remote values come from.
pub trait RemoteConfig: Send + Sync + 'static {
    /// Brings the server's template in the background, no more often than
    /// every `min_interval_secs` (`None`: the SDK's default, 12 hours; `0`
    /// asks every time). Nothing is active until [`activate`](Self::activate).
    fn fetch(&self, min_interval_secs: Option<u64>);

    /// Makes what was fetched the active set, asynchronously; the result
    /// comes by [`take_activated`](Self::take_activated).
    fn activate(&self);

    /// The result of a finished activation, once. When several finished
    /// since the last take, the latest one's values, `changed` when any of
    /// them changed.
    fn take_activated(&self) -> Option<Snapshot>;
}

/// The pairs Java hands over (`key`, then `value`, joined by the
/// separators above). A pair with no separator is ignored; a later pair
/// with the same key wins.
pub fn parse(text: &str) -> BTreeMap<String, String> {
    text.split(PAIR)
        .filter_map(|pair| pair.split_once(KEY))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The finished activation nobody took yet: the library's one state, written
/// by Java's callback and by the fake, read by `take_activated`.
#[derive(Debug, Default)]
pub(crate) struct Pending(Mutex<Option<Snapshot>>);

impl Pending {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    /// Keeps `snapshot` for `take` and writes the `REMOTE activated` line
    /// (the counts, never the values). It takes the place of one nobody
    /// took, but keeps that one's `changed`: a change the game never read
    /// is still news when the next activation finds nothing new.
    pub(crate) fn put(&self, snapshot: Snapshot) {
        info!(
            "REMOTE activated changed={} keys={}",
            snapshot.changed,
            snapshot.values.len()
        );
        // Never panics: a poisoned lock still holds a usable value.
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let changed = snapshot.changed || slot.as_ref().is_some_and(|old| old.changed);
        *slot = Some(Snapshot {
            changed,
            ..snapshot
        });
    }

    pub(crate) fn take(&self) -> Option<Snapshot> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pairs_come_apart_as_the_java_joins_them() {
        let pairs = parse("a\u{1f}1\u{1e}b\u{1f}x y");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs["a"], "1");
        assert_eq!(pairs["b"], "x y");
        assert!(parse("").is_empty());
        // A pair with no separator is ignored.
        let loose = parse("a\u{1f}1\u{1e}loose\u{1e}b\u{1f}2");
        assert_eq!(loose.keys().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn an_activation_is_read_once() {
        let pending = Pending::new();
        assert_eq!(pending.take(), None);
        let values = parse("a\u{1f}1");
        pending.put(Snapshot {
            changed: true,
            values: values.clone(),
        });
        assert_eq!(
            pending.take(),
            Some(Snapshot {
                changed: true,
                values
            })
        );
        assert_eq!(pending.take(), None);
    }

    #[test]
    fn a_change_nobody_took_survives_the_next_activation() {
        let pending = Pending::new();
        pending.put(Snapshot {
            changed: true,
            values: parse("a\u{1f}1"),
        });
        // A second activation before anyone took the first: its values,
        // and the first one's change.
        pending.put(Snapshot {
            changed: false,
            values: parse("a\u{1f}2"),
        });
        assert_eq!(
            pending.take(),
            Some(Snapshot {
                changed: true,
                values: parse("a\u{1f}2")
            })
        );
        // Once taken, the next activation says only its own.
        pending.put(Snapshot {
            changed: false,
            values: parse("a\u{1f}2"),
        });
        assert_eq!(pending.take().map(|s| s.changed), Some(false));
    }

    #[test]
    fn an_unchanged_activation_still_delivers_the_values() {
        let pending = Pending::new();
        pending.put(Snapshot {
            changed: false,
            values: parse("a\u{1f}1\u{1e}b\u{1f}2"),
        });
        let snapshot = pending.take().expect("the values are delivered");
        assert!(!snapshot.changed);
        assert_eq!(snapshot.values.len(), 2);
    }
}
