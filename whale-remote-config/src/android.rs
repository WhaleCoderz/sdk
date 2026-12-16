//! The Java side (`RemoteConfig.java`), Android only. Rust calls its static
//! methods through `whale_android::with_class`; the activation's result
//! comes back in `nativeActivated`, which only writes the library's state
//! and never panics (a panic across JNI aborts the process).
//!
//! The CI does not build this target: after a change, the Android clippy
//! (`cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace`, with
//! and without the game's features) with no warning.

use jni::objects::{JClass, JString, JValue};
use jni::sys::jboolean;
use jni::{EnvUnowned, Outcome, jni_sig, jni_str};
use log::{info, warn};

use crate::{Pending, RemoteConfig, Snapshot, parse};

/// The library's Java class, found by the activity's class loader.
const CLASS: &str = "br.com.whalecoderz.remoteconfig.RemoteConfig";

/// What Java sends for "the SDK's default interval".
const DEFAULT_INTERVAL: i64 = -1;

/// The activation Java finished and nobody took yet.
static PENDING: Pending = Pending::new();

/// Firebase Remote Config, from [`firebase`].
#[derive(Debug)]
pub struct FirebaseRemote {
    _private: (),
}

/// Firebase Remote Config. An APK built without `google-services.json` has
/// no Firebase app: Java writes one line for each call and delivers
/// nothing, so the game keeps its own values.
pub fn firebase() -> FirebaseRemote {
    FirebaseRemote { _private: () }
}

impl RemoteConfig for FirebaseRemote {
    fn fetch(&self, min_interval_secs: Option<u64>) {
        info!("REMOTE fetch");
        let secs = min_interval_secs.map_or(DEFAULT_INTERVAL, |secs| {
            i64::try_from(secs).unwrap_or(i64::MAX)
        });
        whale_android::with_class("REMOTE fetch", CLASS, |env, class, activity| {
            env.call_static_method(
                class,
                jni_str!("fetch"),
                jni_sig!("(Landroid/content/Context;J)V"),
                &[JValue::Object(activity), JValue::Long(secs)],
            )
            .map(drop)
        });
    }

    fn activate(&self) {
        whale_android::with_class("REMOTE activate", CLASS, |env, class, activity| {
            env.call_static_method(
                class,
                jni_str!("activate"),
                jni_sig!("(Landroid/content/Context;)V"),
                &[JValue::Object(activity)],
            )
            .map(drop)
        });
    }

    fn take_activated(&self) -> Option<Snapshot> {
        PENDING.take()
    }
}

/// An activation finished: whether it activated a newer fetch, and every
/// active key and text, joined as `key\u{1f}value\u{1e}...` (`parse`). A
/// text Java could not hand over is dropped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_remoteconfig_RemoteConfig_nativeActivated<
    'caller,
>(
    mut env: EnvUnowned<'caller>,
    _: JClass<'caller>,
    changed: jboolean,
    pairs: JString<'caller>,
) {
    let read = env.with_env(|env| -> jni::errors::Result<_> {
        if pairs.is_null() {
            return Ok(String::new());
        }
        pairs.try_to_string(env)
    });
    let Outcome::Ok(pairs) = read.into_outcome() else {
        warn!("REMOTE activation unreadable, dropped");
        return;
    };
    PENDING.put(Snapshot {
        changed,
        values: parse(&pairs),
    });
}
