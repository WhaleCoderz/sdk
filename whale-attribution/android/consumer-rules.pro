# Rust calls Attribution's static methods by name (init, optIn, optOut,
# event, through whale_android::with_class): R8 must keep them.
#
# Tenjin's own consumer rules (its proguard.txt, 2.1.0) already keep:
# TenjinSDK and its public API, the callbacks and models, the Room classes,
# com.android.installreferrer.api.**, the AdvertisingIdClient classes it
# calls and com.google.android.gms.appset.**. The broader packages below
# are the Tenjin guide's, minus the appset line (covered whole).
-keep class br.com.whalecoderz.attribution.** { *; }
-keep class com.tenjin.** { *; }
-keep class com.google.android.gms.ads.identifier.** { *; }
-keep class com.android.installreferrer.** { *; }
