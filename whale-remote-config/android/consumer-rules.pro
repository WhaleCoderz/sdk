# Rust calls RemoteConfig's static methods by name (fetch, activate, through
# whale_android::with_class) and Java calls Rust back through its native
# method (nativeActivated): R8 must keep them.
-keep class br.com.whalecoderz.remoteconfig.** { *; }
