# Rust calls Ads' static methods by name (start, show, retry, through
# whale_android::with_class): R8 must keep them. The native methods keep
# their names with Android's default rules.
-keep class br.com.whalecoderz.ads.** { *; }
