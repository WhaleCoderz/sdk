//! JNI plumbing shared by the Android libraries. Pure Rust, no Bevy.
//!
//! On Android, the calls from Rust into Java (`init`, `activity`,
//! `with_class`); everywhere, the names of the calls back (`jni_symbol`).

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::*;

/// The symbol the JVM looks up for `native` method `method` of `class`
/// (a binary name with dots, such as `br.com.whalecoderz.ads.Ads`).
///
/// Dots become `_` and a literal `_` becomes `_1`, as in the JNI spec
/// ("Resolving Native Method Names"). Names with `$` or non-ASCII
/// characters are not handled: no library uses them.
pub fn jni_symbol(class: &str, method: &str) -> String {
    format!("Java_{}_{}", mangle(class), mangle(method))
}

fn mangle(name: &str) -> String {
    name.replace('_', "_1").replace('.', "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_method_is_named_as_jni_exports_it() {
        assert_eq!(
            jni_symbol("br.com.whalecoderz.ads.Ads", "nativePaid"),
            "Java_br_com_whalecoderz_ads_Ads_nativePaid"
        );
        // JNI escapes an underscore as `_1` (JNI spec, "Resolving Native Method Names").
        assert_eq!(jni_symbol("a.b_c.D", "m_x"), "Java_a_b_1c_D_m_1x");
    }
}
