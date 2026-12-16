# Rust calls Consent's static methods by name (start, openPrivacyOptions,
# calm, through whale_android::with_class): R8 must keep them. The native
# methods keep their names with Android's default rules.
-keep class br.com.whalecoderz.consent.Consent { *; }
