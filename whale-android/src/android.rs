//! Rust → Java, Android only. A thread Rust attached sees only the system's
//! classes through `FindClass`, so calls go through the activity: its own
//! methods ([`activity`]), or a library's class that the activity's class
//! loader finds ([`with_class`]). Neither ever panics: Java out of reach or
//! an exception is `None` and a warning, so a panic hook can call them.
//!
//! The CI does not build this target: after a change, the Android clippy
//! (`cargo ndk -t arm64-v8a -t armeabi-v7a -P 31 clippy --workspace`, with
//! and without the game's features) with no warning.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

use jni::objects::{JClass, JObject, JValue};
use jni::refs::Global;
use jni::{Env, JavaVM, jni_sig, jni_str};
use log::warn;

/// How to reach the JVM and the activity of the moment.
#[derive(Clone, Copy)]
pub struct Handles {
    pub vm: *mut c_void,
    pub activity: *mut c_void,
}

/// How the core reaches the JVM and the activity, read at every call and
/// never kept (the activity changes on a recreation, #482): it runs the
/// closure it gets at most once, with handles that stay valid while the
/// closure runs, or never when there is no JVM or activity at hand.
pub type Source = fn(&mut dyn FnMut(Handles));

/// The game's [`Source`]: only the first [`init`] counts.
static SOURCE: OnceLock<Source> = OnceLock::new();

/// A class found once, kept for the whole process.
type Class = Arc<Global<JClass<'static>>>;

/// The classes found so far, by binary name. The lock is never held while
/// Java runs, nor where Rust could panic.
static CLASSES: LazyLock<Mutex<HashMap<String, Class>>> = LazyLock::new(Mutex::default);

/// Hands the core the way to the JVM and the activity, before any call
/// (the game does it first thing in its native entry). Only the first call
/// counts; a later one does nothing.
///
/// # Safety
///
/// Each time the core runs it, `source` must call the closure it is given
/// at most once, and only with `vm` pointing to the process's `JavaVM` and
/// `activity` a JNI global reference to the activity, both valid until the
/// closure returns; with no JVM or activity at hand, `source` must not call
/// it. The core dereferences both pointers inside the closure, never after.
pub unsafe fn init(source: Source) {
    // A later source is dropped: the first stays.
    let _ = SOURCE.set(source);
}

/// Runs `call` with the activity, on this thread attached to the JVM, for
/// the activity's own methods, while the [`Source`] keeps the activity
/// alive. `None` and a warning if Java could not be reached or threw:
/// `<what>: not initialized` (no [`init`]), `<what>: no Android app` (the
/// source had no activity) or `<what> failed: <error>`.
pub fn activity<T>(
    what: &str,
    call: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    let Some(source) = SOURCE.get() else {
        warn!("{what}: not initialized");
        return None;
    };
    // The closure is `FnMut`: the call goes in once and its answer comes out.
    let mut call = Some(call);
    let mut answer = None;
    source(&mut |handles| {
        if let Some(call) = call.take() {
            answer = attached(handles, call);
        }
    });
    match answer {
        None => {
            warn!("{what}: no Android app");
            None
        }
        Some(Err(err)) => {
            warn!("{what} failed: {err}");
            None
        }
        Some(Ok(value)) => Some(value),
    }
}

/// `call` on this thread attached to the JVM, with a local reference to the
/// activity. Runs inside the source's closure; `None` if a handle is null.
fn attached<T>(
    Handles { vm, activity }: Handles,
    call: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> Option<jni::errors::Result<T>> {
    if vm.is_null() || activity.is_null() {
        return None;
    }
    // SAFETY: `init`'s contract: inside the source's closure, `vm` points
    // to the process's JavaVM (and it is not null, checked above).
    let vm = unsafe { JavaVM::from_raw(vm.cast()) };
    let activity = activity as jni::sys::jobject;
    Some(vm.attach_current_thread(|env| {
        let activity = {
            // SAFETY: `init`'s contract: inside the source's closure,
            // `activity` is a live global reference to the activity. It is
            // only borrowed, never deleted, and the borrow ends here, once
            // the local reference exists.
            let held = unsafe { env.as_cast_raw::<Global<JObject>>(&activity)? };
            env.new_local_ref(&*held)?
        };
        call(env, &activity)
    }))
}

/// Runs `call` with `class` (a binary name, `com.example.Bridge`), found by
/// the activity's class loader, and the activity, for a static method that
/// takes a `Context` or an `Activity`. The class is found once and kept.
/// `None` as [`activity`], also when the class is not in the APK.
pub fn with_class<T>(
    what: &str,
    class: &str,
    call: impl FnOnce(&mut Env, &JClass, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    activity(what, |env, activity| {
        let found = find(env, activity, class)?;
        call(env, &found, activity)
    })
}

/// The cache, also after a panic elsewhere: nothing inside it can panic, so
/// a poisoned lock still holds a whole map.
fn classes() -> MutexGuard<'static, HashMap<String, Class>> {
    CLASSES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `class` from the cache, or loaded and kept. Two threads may load it at
/// once: the first kept wins, and the other's reference is deleted after
/// the lock is released.
fn find(env: &mut Env, activity: &JObject, class: &str) -> jni::errors::Result<Class> {
    let cached = classes().get(class).cloned();
    if let Some(found) = cached {
        return Ok(found);
    }
    let loaded = Arc::new(load(env, activity, class)?);
    let kept = Arc::clone(
        classes()
            .entry(class.to_owned())
            .or_insert_with(|| Arc::clone(&loaded)),
    );
    Ok(kept)
}

/// `activity.getClassLoader().loadClass(class)`, as a global reference.
fn load(
    env: &mut Env,
    activity: &JObject,
    class: &str,
) -> jni::errors::Result<Global<JClass<'static>>> {
    let loader = env
        .call_method(
            activity,
            jni_str!("getClassLoader"),
            jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )?
        .l()?;
    let name = env.new_string(class)?;
    let found = env
        .call_method(
            &loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&name)],
        )?
        .l()?;
    let found = env.cast_local::<JClass>(found)?;
    env.new_global_ref(&found)
}
