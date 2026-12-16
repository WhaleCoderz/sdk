//! The Java side (`Consent.java`), Android only. Rust calls its static
//! methods through `whale_android::with_class`; its answers land in the
//! `native*` functions below, which only write the library's state and
//! never panic (a panic across JNI aborts the process).
//!
//! The CI does not build this target: after a change, the Android clippy
//! (`cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace`, with
//! and without the game's features) with no warning.

use jni::objects::JValue;
use jni::sys::{JNIEnv, jboolean, jclass, jint, jlong};
use jni::{jni_sig, jni_str};
use log::warn;

use crate::shared::{form_now_here, held, want};
use crate::{Failure, Signals, Status, Step, answer, record_failure, retry_wait};

/// The library's Java class, found by the activity's class loader.
const CLASS: &str = "br.com.whalecoderz.consent.Consent";

/// How the game starts consent. Only a test build ever sets them; the game
/// reads its own test switch and passes it here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Start {
    /// UMP answers as in the EEA on this device (its debug geography), so
    /// the GDPR message opens outside Europe.
    pub eea_test: bool,
    /// With `eea_test`: the stored answer is forgotten first, so the
    /// message opens again without clearing the app's data.
    pub reset: bool,
}

/// Asks UMP for this launch's answer (`requestConsentInfoUpdate`) and shows
/// the form where it is due, with the game held; every answer comes back
/// as `Signals`. Call it at every launch, on each new activity: the stored
/// answer comes at once, the update's after it.
pub fn start(start: Start) {
    whale_android::with_class("CONSENT start", CLASS, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/app/Activity;ZZ)V"),
            &[
                JValue::Object(activity),
                JValue::Bool(start.eea_test),
                JValue::Bool(start.reset),
            ],
        )
        .map(drop)
    });
}

/// The player's privacy button (shown when `Signals::privacy_button`):
/// UMP's privacy options form, or the consent form while no answer is in.
pub fn open_privacy_options() {
    whale_android::with_class("CONSENT privacy options", CLASS, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("openPrivacyOptions"),
            jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(activity)],
        )
        .map(drop)
    });
}

/// The game turned calm: a form that waited opens now.
#[cfg(feature = "bevy")]
pub(crate) fn calm() {
    whale_android::with_class("CONSENT calm", CLASS, |env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("calm"),
            jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(activity)],
        )
        .map(drop)
    });
}

/// A new answer of UMP: the status code and what it allows. Java never
/// sends `UNKNOWN` (0); a code UMP does not have is dropped.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeSignals(
    _: *mut JNIEnv,
    _: jclass,
    status: jint,
    analytics: jboolean,
    ad_storage: jboolean,
    ad_user_data: jboolean,
    ad_personalization: jboolean,
    can_request_ads: jboolean,
    privacy_button: jboolean,
) {
    let Some(status) = Status::from_ump(status) else {
        warn!("CONSENT answer with an unknown UMP status {status}, dropped");
        return;
    };
    answer(Signals {
        status,
        analytics_storage: analytics,
        ad_storage,
        ad_user_data,
        ad_personalization,
        can_request_ads,
        privacy_button,
    });
}

/// A UMP call failed: `step` as Java numbers it (`Step::from_java`), `code`
/// the `FormError`'s. A step UMP's calls do not have is dropped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeFailed(
    _: *mut JNIEnv,
    _: jclass,
    step: jint,
    code: jint,
) {
    let Some(step) = Step::from_java(step) else {
        warn!("CONSENT failure {code} at an unknown step {step}, dropped");
        return;
    };
    record_failure(Failure::Error { step, code });
}

/// A step that had failed got through on try `attempt` (`Failure::Recovered`:
/// 1 after a start over). An unknown step or a try below 1 is dropped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeRecovered(
    _: *mut JNIEnv,
    _: jclass,
    step: jint,
    attempt: jint,
) {
    let known = Step::from_java(step);
    let (Some(step), Ok(attempt @ 1..)) = (known, u32::try_from(attempt)) else {
        warn!("CONSENT recovery at step {step} on try {attempt}, dropped");
        return;
    };
    record_failure(Failure::Recovered { step, attempt });
}

/// Java wants the game still while a form is on screen (`true`), or lets
/// it go (`false`, `hold.rs`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeHold(
    _: *mut JNIEnv,
    _: jclass,
    still: jboolean,
) {
    want(still);
}

/// Whether the game stopped for the form.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeHeld(
    _: *mut JNIEnv,
    _: jclass,
) -> jboolean {
    held()
}

/// Whether a consent form may open now (`form_now` with the game's calm);
/// `tapped`: the player asked for it with the privacy button.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeFormNow(
    _: *mut JNIEnv,
    _: jclass,
    tapped: jboolean,
) -> jboolean {
    form_now_here(tapped)
}

/// After `failed` tries of the consent form (or its update) in a row ended
/// with UMP error `code`, the milliseconds to wait before the next, or -1
/// to stop (`retry_wait`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_consent_Consent_nativeRetry(
    _: *mut JNIEnv,
    _: jclass,
    failed: jint,
    code: jint,
) -> jlong {
    u32::try_from(failed)
        .ok()
        .and_then(|failed| retry_wait(failed, code))
        .map_or(-1, |wait| jlong::try_from(wait.as_millis()).unwrap_or(-1))
}
