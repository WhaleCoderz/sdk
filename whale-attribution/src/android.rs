//! The Java side (`Attribution.java`), Android only. Rust calls its static
//! methods through `whale_android::with_class`; only the install id comes
//! back, as a return value (Java never calls Rust here). Every call writes
//! the same `ATTRIBUTION ...` line [`LogAttribution`](crate::LogAttribution)
//! writes, then calls Java; the SDK key is never written.
//!
//! The CI does not build this target: after a change, the Android clippy
//! (`cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace`, with
//! and without the game's features) with no warning.

use jni::objects::{JString, JValue};
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{jni_sig, jni_str};
use log::info;

use crate::{
    AdRevenue, Attribution, consent_line, customer_line, event_line, impression_json,
    impression_line,
};

/// The library's Java class, found by the activity's class loader.
const CLASS: &str = "br.com.whalecoderz.attribution.Attribution";

/// Tenjin's SDK, started by [`tenjin`].
#[derive(Debug)]
pub struct Tenjin {
    _private: (),
}

/// Starts Tenjin's SDK with the game's `sdk_key` and returns it. Nothing is
/// sent until `consent(true)`; the game starts it once, after its first
/// consent answer is in.
///
/// With an empty key (a build made without it) nothing starts: the line
/// `ATTRIBUTION off: built without the SDK key` is written and the result
/// is `None`, so the game keeps its [`LogAttribution`](crate::LogAttribution).
/// `None` too, with a line, when the call into Java failed.
pub fn tenjin(sdk_key: &str) -> Option<Tenjin> {
    if sdk_key.is_empty() {
        info!("ATTRIBUTION off: built without the SDK key");
        return None;
    }
    info!("ATTRIBUTION start");
    whale_android::with_class("ATTRIBUTION init", CLASS, |env, class, activity| {
        let key = env.new_string(sdk_key)?;
        env.call_static_method(
            class,
            jni_str!("init"),
            jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)V"),
            &[JValue::Object(activity), JValue::Object(&key)],
        )
        .map(drop)
    })?;
    Some(Tenjin { _private: () })
}

/// `value` as Java's `int`: a number outside it stops at the nearest end.
fn java_int(value: i64) -> jint {
    jint::try_from(value).unwrap_or(if value < 0 { jint::MIN } else { jint::MAX })
}

/// Calls the static `method` of `Attribution` that takes the activity (as
/// `Context`) and one string.
fn with_text(what: &str, method: &JNIStr, text: &str) {
    whale_android::with_class(what, CLASS, |env, class, activity| {
        let text = env.new_string(text)?;
        env.call_static_method(
            class,
            method,
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(activity), JValue::Object(&text)],
        )
        .map(drop)
    });
}

impl Attribution for Tenjin {
    fn event(&self, name: &str) {
        info!("{}", event_line(name, None));
        with_text("ATTRIBUTION event", jni_str!("event"), name);
    }

    fn event_with_value(&self, name: &str, value: i64) {
        info!("{}", event_line(name, Some(value)));
        whale_android::with_class("ATTRIBUTION event", CLASS, |env, class, activity| {
            let name = env.new_string(name)?;
            env.call_static_method(
                class,
                jni_str!("eventWithValue"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;I)V"),
                &[
                    JValue::Object(activity),
                    JValue::Object(&name),
                    JValue::Int(java_int(value)),
                ],
            )
            .map(drop)
        });
    }

    fn ad_impression(&self, revenue: &AdRevenue) {
        info!("{}", impression_line(revenue));
        with_text(
            "ATTRIBUTION impression",
            jni_str!("adImpression"),
            &impression_json(revenue),
        );
    }

    fn customer_user_id(&self, id: &str) {
        info!("{}", customer_line(id));
        with_text(
            "ATTRIBUTION customer user id",
            jni_str!("customerUserId"),
            id,
        );
    }

    fn consent(&self, measure: bool) {
        info!("{}", consent_line(measure));
        whale_android::with_class("ATTRIBUTION consent", CLASS, |env, class, activity| {
            let sig = jni_sig!("(Landroid/content/Context;)V");
            if measure {
                env.call_static_method(class, jni_str!("optIn"), sig, &[JValue::Object(activity)])
            } else {
                env.call_static_method(class, jni_str!("optOut"), sig, &[JValue::Object(activity)])
            }
            .map(drop)
        });
    }

    /// Asked again until it comes: no line per call.
    fn installation_id(&self) -> Option<String> {
        whale_android::with_class("ATTRIBUTION installation id", CLASS, |env, class, _| {
            let id = env
                .call_static_method(
                    class,
                    jni_str!("installationId"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            if id.is_null() {
                return Ok(None);
            }
            env.cast_local::<JString>(id)?.try_to_string(env).map(Some)
        })
        .flatten()
        .filter(|id| !id.is_empty())
    }
}
