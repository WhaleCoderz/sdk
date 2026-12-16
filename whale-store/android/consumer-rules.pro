# Rust calls Store's static methods by name (configure, buy, restore,
# identify, attribution, through whale_android::with_class): R8 must keep
# them. The native methods keep their names with Android's default rules.
-keep class br.com.whalecoderz.store.** { *; }
