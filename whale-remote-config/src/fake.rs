//! A stand-in for Firebase Remote Config on a desktop and in tests, in the
//! SDK's own order: `fetch` stages the server's template, `activate` makes
//! it active and has the result ready before it returns.

use std::collections::BTreeMap;
use std::sync::Mutex;

use log::info;

use crate::{Pending, RemoteConfig, Snapshot};

#[derive(Debug, Default)]
struct Sdk {
    /// What a fetch brought and no activation took yet.
    staged: Option<BTreeMap<String, String>>,
    active: BTreeMap<String, String>,
}

/// A server whose template is the `values` it was made with.
#[derive(Debug)]
pub struct FakeRemote {
    template: BTreeMap<String, String>,
    sdk: Mutex<Sdk>,
    pending: Pending,
}

impl FakeRemote {
    pub fn new(values: BTreeMap<String, String>) -> FakeRemote {
        FakeRemote {
            template: values,
            sdk: Mutex::new(Sdk::default()),
            pending: Pending::new(),
        }
    }
}

impl RemoteConfig for FakeRemote {
    fn fetch(&self, _min_interval_secs: Option<u64>) {
        info!("REMOTE fetch");
        let mut sdk = self.sdk.lock().unwrap_or_else(|e| e.into_inner());
        sdk.staged = Some(self.template.clone());
    }

    fn activate(&self) {
        let mut sdk = self.sdk.lock().unwrap_or_else(|e| e.into_inner());
        // Nothing fetched: the active set is delivered as it is.
        let changed = match sdk.staged.take() {
            Some(staged) if staged != sdk.active => {
                sdk.active = staged;
                true
            }
            _ => false,
        };
        self.pending.put(Snapshot {
            changed,
            values: sdk.active.clone(),
        });
    }

    fn take_activated(&self) -> Option<Snapshot> {
        self.pending.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> BTreeMap<String, String> {
        BTreeMap::from([("a".to_string(), "1".to_string())])
    }

    #[test]
    fn an_activation_with_nothing_fetched_delivers_the_active_set_unchanged() {
        let remote = FakeRemote::new(template());
        remote.activate();
        let snapshot = remote.take_activated().expect("an activation delivers");
        assert!(!snapshot.changed);
        assert!(snapshot.values.is_empty());
        assert_eq!(remote.take_activated(), None);
    }

    #[test]
    fn a_fetch_waits_for_the_activation_and_an_equal_one_changes_nothing() {
        let remote = FakeRemote::new(template());
        remote.fetch(Some(0));
        assert_eq!(remote.take_activated(), None);
        remote.activate();
        let first = remote
            .take_activated()
            .expect("ready when activate returns");
        assert!(first.changed);
        assert_eq!(first.values, template());
        remote.fetch(None);
        remote.activate();
        let again = remote.take_activated().expect("delivered again");
        assert!(!again.changed);
        assert_eq!(again.values, template());
    }
}
