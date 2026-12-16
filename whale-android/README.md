# whale-android

JNI plumbing shared by the Android libraries of this workspace. It is only
Rust: no Java or Kotlin ships in the crate, and it has no Bevy dependency.
On any other target the crate holds only `jni_symbol`.

## Calling Java

A thread Rust attached sees only the system's classes through `FindClass`,
so every call goes through the activity:

- `init(source)` (`unsafe`): the game hands a `Source`, first thing in its
  native entry. At every call the core runs the source with a closure,
  which the source calls at most once with the JVM and the activity of the
  moment (`Handles`), and never without them. The handles must stay valid
  until the closure returns (the game keeps the object that owns them
  alive meanwhile); the core never keeps them, since the activity changes
  when Android recreates it. Only the first `init` counts.
- `activity(what, |env, activity| ...)`: the activity's own methods.
- `with_class(what, "com.example.Bridge", |env, class, activity| ...)`: a
  library's class, found once by `activity.getClassLoader().loadClass` and
  kept as a global reference, for its static methods; the activity goes as
  the `Context` (or `Activity`) the method asks for, and the JNI signature
  repeats the type the Java declares. R8 renames what nothing references,
  so each library's `consumer-rules.pro` needs a `-keep` for every class
  and static method Rust reaches by name through `with_class`; the game
  does not add them.

Neither ever panics, so a panic hook can call them: Java out of reach or
an exception is `None` and a `log` warning, `<what>: not initialized`,
`<what>: no Android app` or `<what> failed: <error>`.

The CI does not build Android: after a change, `cargo ndk -t arm64-v8a -t
armeabi-v7a -P 31 clippy --workspace -- -D warnings`, with and without the
game's features.

## Callback convention

Java reaches Rust only through `#[unsafe(no_mangle)] extern "system" fn
Java_*` functions. Each one:

- is an exported symbol, named as `jni_symbol` computes it;
- only writes the library's static state, never calls back into the game;
- never panics: a panic across the JNI boundary aborts the process;
- needs no `-keep` for the `native` method itself: AGP's default
  `proguard-android-optimize.txt` already keeps native method names.

## Linking

The game must reference each library in its code (a `use` or a call), or
the linker drops the library and the `cdylib` does not export its `Java_*`
symbols.
