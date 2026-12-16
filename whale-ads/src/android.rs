//! The Java side (`Ads.java`), Android only. Rust calls its static methods
//! through `whale_android::with_class`; its news lands in the `native*`
//! functions below, which only write the library's state (`BRIDGE`) and
//! never panic (a panic across JNI aborts the process).
//!
//! The CI does not build this target: after a change, the Android clippy
//! (`cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace`, with
//! and without the game's features) with no warning.

use jni::objects::{JClass, JString, JValue};
use jni::refs::Reference;
use jni::sys::{JNIEnv, jboolean, jclass, jint, jlong};
use jni::{EnvUnowned, Outcome, jni_sig, jni_str};
use log::{info, warn};

use crate::bridge::{AdEvent, AdMob, Bridge, Java, java_lines};
use crate::{AdPaid, Place, Precision};

/// The library's Java class, found by the activity's class loader.
const CLASS: &str = "br.com.whalecoderz.ads.Ads";

/// Everything Java said; the provider reads it.
static BRIDGE: Bridge = Bridge::new();

/// Calls into `Ads.java`.
struct Jni;

impl Java for Jni {
    fn show(&self, place: usize, ad: u32) {
        let Ok(place) = jint::try_from(place) else {
            warn!("ADS show: no place {place}");
            return;
        };
        whale_android::with_class("ADS show", CLASS, |env, class, activity| {
            env.call_static_method(
                class,
                jni_str!("show"),
                jni_sig!("(Landroid/app/Activity;II)V"),
                // The id wraps around in Java's int as it does in Rust's u32.
                &[
                    JValue::Object(activity),
                    JValue::Int(place),
                    JValue::Int(ad as jint),
                ],
            )
            .map(drop)
        });
    }

    fn retry(&self, place: usize) {
        let Ok(index) = jint::try_from(place) else {
            return;
        };
        info!("ADS place {place} retry");
        whale_android::with_class("ADS retry", CLASS, |env, class, _| {
            env.call_static_method(
                class,
                jni_str!("retry"),
                jni_sig!("(I)V"),
                &[JValue::Int(index)],
            )
            .map(drop)
        });
    }
}

/// Starts the SDK with the game's AdMob `app_id` (`ca-app-pub-…~…`) and
/// preloads each place's unit, `buffer` ads each (0: the SDK's own choice),
/// and hands the game its provider. A place is its index in `places`.
///
/// Call it once consent lets ads be requested, on each new activity of the
/// game: the SDK starts once per process, and the activity's lifecycle and
/// the network are followed from the first call on. The service goes back
/// to `Starting` until Java tells this launch's (#806).
pub fn start(app_id: &str, places: &'static [Place], buffer: u8) -> AdMob {
    info!("ADS start: {} places, buffer {buffer}", places.len());
    BRIDGE.open(places.len());
    let keys = java_lines(places, |place| place.key);
    let units = java_lines(places, |place| place.unit);
    whale_android::with_class("ADS start", CLASS, |env, class, activity| {
        let app_id = env.new_string(app_id)?;
        let keys = env.new_string(&keys)?;
        let units = env.new_string(&units)?;
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!(
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V"
            ),
            &[
                JValue::Object(activity),
                JValue::Object(&app_id),
                JValue::Object(&keys),
                JValue::Object(&units),
                JValue::Int(jint::from(buffer)),
            ],
        )
        .map(drop)
    });
    AdMob::new(Box::new(Jni), &BRIDGE, places.len())
}

/// The place Java numbers `place`, or `None` (and a warning) for a
/// negative one.
fn place_of(place: jint, what: &str) -> Option<usize> {
    let index = usize::try_from(place).ok();
    if index.is_none() {
        warn!("ADS {what} for place {place}, dropped");
    }
    index
}

/// The SDK has an ad for `place` (`true`) or none (`false`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativeReady(
    _: *mut JNIEnv,
    _: jclass,
    place: jint,
    ready: jboolean,
) {
    if let Some(place) = place_of(place, "ready") {
        BRIDGE.loaded(place, ready);
    }
}

/// `place`'s load failed with `LoadAdError.ErrorCode`'s `code` (#710).
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativeFailed(
    _: *mut JNIEnv,
    _: jclass,
    place: jint,
    code: jint,
) {
    if let Some(place) = place_of(place, "failure") {
        BRIDGE.failed(place, code);
    }
}

/// The news `event` of the ad shown as `ad`; an unknown code is dropped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativeAdEvent(
    _: *mut JNIEnv,
    _: jclass,
    ad: jint,
    event: jint,
) {
    let Some(event) = AdEvent::from_java(event) else {
        warn!("ADS unknown news {event} of ad {ad}, dropped");
        return;
    };
    // The id Rust sent, back from Java's int.
    BRIDGE.ad_event(ad as u32, event);
}

/// The game's activity resumed (`true`) or paused (`false`): an ad covers
/// it while paused.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativeFront(
    _: *mut JNIEnv,
    _: jclass,
    front: jboolean,
) {
    BRIDGE.front(front);
}

/// Android validated a connection again (#793): every failing place starts
/// over at the next `retry`, gap or not.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativeOnline(_: *mut JNIEnv, _: jclass) {
    BRIDGE.back_online();
}

/// Where the service is at launch (#795): up, or offline.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativeService(
    _: *mut JNIEnv,
    _: jclass,
    service: jint,
) {
    BRIDGE.set_service(service);
}

/// What an impression of `place`'s ad paid (`onAdPaid`): the value in
/// micros of `currency`, its `precision` code and where it came from. A
/// negative place is dropped; a string Java could not hand over is empty.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_ads_Ads_nativePaid<'caller>(
    mut env: EnvUnowned<'caller>,
    _: JClass<'caller>,
    place: jint,
    micros: jlong,
    currency: JString<'caller>,
    precision: jint,
    unit: JString<'caller>,
    response_id: JString<'caller>,
    network: JString<'caller>,
    network_id: JString<'caller>,
    adapter: JString<'caller>,
) {
    let Some(place) = place_of(place, "revenue") else {
        return;
    };
    let read = env.with_env(|env| -> jni::errors::Result<_> {
        let text = |string: &JString| {
            if string.is_null() {
                return String::new();
            }
            string.try_to_string(env).unwrap_or_default()
        };
        Ok([
            text(&currency),
            text(&unit),
            text(&response_id),
            text(&network),
            text(&network_id),
            text(&adapter),
        ])
    });
    let Outcome::Ok([currency, unit, response_id, network, network_id, adapter]) =
        read.into_outcome()
    else {
        warn!("ADS revenue of place {place} unreadable, dropped");
        return;
    };
    BRIDGE.paid(AdPaid {
        place,
        value_micros: micros,
        currency,
        precision: Precision::from_sdk(precision),
        unit,
        response_id,
        network,
        network_id,
        adapter,
    });
}
