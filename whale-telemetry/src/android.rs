//! JNI glue of the Firebase provider, Android only (`whale_android` says
//! how to check it): Rust calls `Telemetry.java`'s static methods, through
//! the activity's class loader, with the activity as their `Context`. Calls
//! come from any thread, the panic hook's too. Every call also writes its
//! `TELEMETRY` line, so the logcat shows what went to Firebase.

use std::panic::Location;

use jni::objects::JValue;
use jni::{jni_sig, jni_str};
use log::info;

use crate::{LogTelemetry, Measure, Telemetry, Value, bundle};

/// The library's Java class, by its binary name.
const CLASS: &str = "br.com.whalecoderz.telemetry.Telemetry";
/// The exit records' class (#628, #987).
const EXITS: &str = "br.com.whalecoderz.telemetry.ExitReasons";

/// Firebase Analytics and Crashlytics, each call in the log as well.
pub struct Firebase;

impl Telemetry for Firebase {
    fn event(&self, name: &str, params: &[(&'static str, Value)]) {
        LogTelemetry.event(name, params);
        let params = bundle(params);
        whale_android::with_class("TELEMETRY event", CLASS, |env, class, activity| {
            let name = env.new_string(name)?;
            let params = env.new_string(&params)?;
            env.call_static_method(
                class,
                jni_str!("event"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
                &[
                    JValue::Object(activity),
                    JValue::Object(&name),
                    JValue::Object(&params),
                ],
            )
            .map(drop)
        });
    }

    fn user_property(&self, name: &str, value: &str) {
        LogTelemetry.user_property(name, value);
        whale_android::with_class("TELEMETRY property", CLASS, |env, class, activity| {
            let name = env.new_string(name)?;
            let value = env.new_string(value)?;
            env.call_static_method(
                class,
                jni_str!("property"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
                &[
                    JValue::Object(activity),
                    JValue::Object(&name),
                    JValue::Object(&value),
                ],
            )
            .map(drop)
        });
    }

    fn user_id(&self, id: &str) {
        LogTelemetry.user_id(id);
        whale_android::with_class("TELEMETRY user_id", CLASS, |env, class, activity| {
            let id = env.new_string(id)?;
            env.call_static_method(
                class,
                jni_str!("userId"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                &[JValue::Object(activity), JValue::Object(&id)],
            )
            .map(drop)
        });
    }

    fn consent(&self, measure: Measure) {
        LogTelemetry.consent(measure);
        whale_android::with_class("TELEMETRY consent", CLASS, |env, class, activity| {
            env.call_static_method(
                class,
                jni_str!("consent"),
                jni_sig!("(Landroid/content/Context;ZZZZ)V"),
                &[
                    JValue::Object(activity),
                    JValue::Bool(measure.analytics_storage),
                    JValue::Bool(measure.ad_storage),
                    JValue::Bool(measure.ad_user_data),
                    JValue::Bool(measure.ad_personalization),
                ],
            )
            .map(drop)
        });
    }

    fn crash_log(&self, text: &str) {
        LogTelemetry.crash_log(text);
        whale_android::with_class("TELEMETRY crash_log", CLASS, |env, class, activity| {
            let text = env.new_string(text)?;
            env.call_static_method(
                class,
                jni_str!("crashLog"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                &[JValue::Object(activity), JValue::Object(&text)],
            )
            .map(drop)
        });
    }

    fn crash_key(&self, name: &str, value: &str) {
        LogTelemetry.crash_key(name, value);
        whale_android::with_class("TELEMETRY crash_key", CLASS, |env, class, activity| {
            let name = env.new_string(name)?;
            let value = env.new_string(value)?;
            env.call_static_method(
                class,
                jni_str!("crashKey"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
                &[
                    JValue::Object(activity),
                    JValue::Object(&name),
                    JValue::Object(&value),
                ],
            )
            .map(drop)
        });
    }

    /// Crashlytics' fatal report of the panic, then the process ends (the
    /// call never returns; it does if the JNI call fails).
    fn panicked(&self, text: &str, at: Option<&Location<'_>>) {
        let (file, line) = at.map_or(("", 0), |at| (at.file(), at.line()));
        whale_android::with_class("TELEMETRY panic", CLASS, |env, class, _activity| {
            let text = env.new_string(text)?;
            let file = env.new_string(file)?;
            env.call_static_method(
                class,
                jni_str!("panic"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;I)V"),
                &[
                    JValue::Object(&text),
                    JValue::Object(&file),
                    JValue::Int(i32::try_from(line).unwrap_or(i32::MAX)),
                ],
            )
            .map(drop)
        });
    }
}

/// `ExitReasons.reach` (#987): the system keeps `stage` with this process's
/// exit, and Java writes the `EXIT stage` line.
pub(crate) fn reach(stage: &str) {
    whale_android::with_class("EXIT stage", EXITS, |env, class, activity| {
        let stage = env.new_string(stage)?;
        env.call_static_method(
            class,
            jni_str!("reach"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(activity), JValue::Object(&stage)],
        )
        .map(drop)
    });
}

/// Firebase, if this APK has it (built with `google-services.json`); `None`
/// otherwise, and the game keeps [`LogTelemetry`].
pub fn firebase() -> Option<Firebase> {
    let up = whale_android::with_class("TELEMETRY start", CLASS, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(activity)],
        )?
        .z()
    })
    .unwrap_or(false);
    info!("TELEMETRY firebase {}", if up { "on" } else { "off" });
    up.then_some(Firebase)
}
