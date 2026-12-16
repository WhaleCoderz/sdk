//! The Java side (`Store.java`), Android only. Rust calls its static
//! methods through `whale_android::with_class`; its answers land in the
//! `native*` functions below, which only write the library's state
//! (`BRIDGE`) and never panic (a panic across JNI aborts the process).
//!
//! The CI does not build this target: after a change, the Android clippy
//! (`cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace`, with
//! and without the game's features) with no warning.

use jni::objects::{JClass, JString, JValue};
use jni::refs::Reference;
use jni::sys::{jboolean, jint, jlong};
use jni::{EnvUnowned, Outcome, jni_sig, jni_str};
use log::warn;

use crate::bridge::{Bridge, Java, connect};
use crate::{Store, Transaction};

/// The library's Java class, found by the activity's class loader.
const CLASS: &str = "br.com.whalecoderz.store.Store";

/// Everything Java said; the store reads it.
static BRIDGE: Bridge = Bridge::new();

/// Calls into `Store.java`.
struct Jni;

impl Java for Jni {
    fn configure(&self, api_key: &str, app_user_id: &str, product_ids: &str) -> bool {
        whale_android::with_class("STORE configure", CLASS, |env, class, activity| {
            let api_key = env.new_string(api_key)?;
            let app_user_id = env.new_string(app_user_id)?;
            let ids = env.new_string(product_ids)?;
            env.call_static_method(
                class,
                jni_str!("configure"),
                jni_sig!(
                    "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"
                ),
                &[
                    JValue::Object(activity),
                    JValue::Object(&api_key),
                    JValue::Object(&app_user_id),
                    JValue::Object(&ids),
                ],
            )
            .map(drop)
        })
        .is_some()
    }

    fn buy(&self, product: &str) -> bool {
        whale_android::with_class("STORE buy", CLASS, |env, class, activity| {
            let product = env.new_string(product)?;
            env.call_static_method(
                class,
                jni_str!("buy"),
                jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)V"),
                &[JValue::Object(activity), JValue::Object(&product)],
            )
            .map(drop)
        })
        .is_some()
    }

    fn restore(&self) {
        whale_android::with_class("STORE restore", CLASS, |env, class, _| {
            env.call_static_method(class, jni_str!("restore"), jni_sig!("()V"), &[])
                .map(drop)
        });
    }

    fn identify(&self, app_user_id: &str) {
        whale_android::with_class("STORE identify", CLASS, |env, class, _| {
            let id = env.new_string(app_user_id)?;
            env.call_static_method(
                class,
                jni_str!("identify"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&id)],
            )
            .map(drop)
        });
    }

    fn attribution(&self, tenjin_id: &str, device_ids: bool) {
        whale_android::with_class("STORE attribution", CLASS, |env, class, _| {
            let tenjin_id = env.new_string(tenjin_id)?;
            env.call_static_method(
                class,
                jni_str!("attribution"),
                jni_sig!("(Ljava/lang/String;Z)V"),
                &[JValue::Object(&tenjin_id), JValue::Bool(device_ids)],
            )
            .map(drop)
        });
    }
}

/// Configures RevenueCat with the game's public SDK key `api_key` as the
/// player `app_user_id`, loads the products `product_ids` and the player's
/// list, and hands the game its store. Call it once per process.
///
/// With an empty key (a build without it), or when the call does not reach
/// Java, nothing starts: `None` and a `STORE off` line. The key never goes
/// to the log.
pub fn revenuecat(
    api_key: &str,
    app_user_id: &str,
    product_ids: &[String],
) -> Option<Box<dyn Store>> {
    let store = connect(Box::new(Jni), &BRIDGE, api_key, app_user_id, product_ids)?;
    Some(Box::new(store))
}

/// The texts Java handed over, or `None` (and a warning naming `what`) if
/// one does not read: an empty text in its place would be an empty list,
/// and a fresh empty list says every purchase was refunded. A null string
/// is empty.
fn texts<const N: usize>(
    env: &mut EnvUnowned,
    strings: [&JString; N],
    what: &str,
) -> Option<[String; N]> {
    let read = env.with_env(|env| -> jni::errors::Result<Vec<String>> {
        strings
            .iter()
            .map(|string| {
                if string.is_null() {
                    Ok(String::new())
                } else {
                    string.try_to_string(env)
                }
            })
            .collect()
    });
    let Outcome::Ok(texts) = read.into_outcome() else {
        warn!("STORE {what} unreadable, dropped");
        return None;
    };
    texts.try_into().ok()
}

/// The products RevenueCat found (`Store.java`'s text; empty on a failure).
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_store_Store_nativeProducts<'caller>(
    mut env: EnvUnowned<'caller>,
    _: JClass<'caller>,
    products: JString<'caller>,
) {
    if let Some([products]) = texts(&mut env, [&products], "products") {
        BRIDGE.products(&products);
    }
}

/// The whole list of `user` (`Store.java`'s text), `fresh` from the server.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_store_Store_nativeLedger<'caller>(
    mut env: EnvUnowned<'caller>,
    _: JClass<'caller>,
    user: JString<'caller>,
    transactions: JString<'caller>,
    fresh: jboolean,
) {
    if let Some([user, transactions]) = texts(&mut env, [&user, &transactions], "list") {
        BRIDGE.ledger(user, &transactions, fresh);
    }
}

/// A purchase of `product` closed as the transaction `id`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_store_Store_nativeBought<'caller>(
    mut env: EnvUnowned<'caller>,
    _: JClass<'caller>,
    id: JString<'caller>,
    product: JString<'caller>,
    purchased_at_ms: jlong,
) {
    if let Some([id, product]) = texts(&mut env, [&id, &product], "purchase") {
        BRIDGE.bought(Transaction {
            id,
            product,
            purchased_at_ms,
        });
    }
}

/// A purchase of `product` that did not close: `Store.java`'s `outcome`
/// with RevenueCat's error `code`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_br_com_whalecoderz_store_Store_nativeEnded<'caller>(
    mut env: EnvUnowned<'caller>,
    _: JClass<'caller>,
    product: JString<'caller>,
    outcome: jint,
    code: jint,
) {
    if let Some([product]) = texts(&mut env, [&product], "end") {
        BRIDGE.ended(product, outcome, code);
    }
}
