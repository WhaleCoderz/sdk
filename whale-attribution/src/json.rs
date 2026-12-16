//! The impression JSON Tenjin's `eventAdImpressionAdMobNextGen(JSONObject)`
//! takes, written by hand (six fields, no `serde_json`).

use crate::AdRevenue;

/// `value` as a JSON string literal: `"`, `\` and control characters
/// escaped.
fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The impression as the JSON object Tenjin's SDK reads (the keys its own
/// Next-Gen path writes: `ad_unit_id`, `currency_code`, `response_id`,
/// `value_micros`, `mediation_adapter_class_name`, `precision_type`).
pub fn impression_json(revenue: &AdRevenue) -> String {
    // Tenjin's own path sends the code 0..3 as a number, 0 for what it does
    // not know.
    let precision = if (0..=3).contains(&revenue.precision) {
        revenue.precision
    } else {
        0
    };
    format!(
        "{{\"ad_unit_id\":{},\"currency_code\":{},\"response_id\":{},\"value_micros\":{},\"mediation_adapter_class_name\":{},\"precision_type\":{}}}",
        quoted(&revenue.unit),
        quoted(&revenue.currency),
        quoted(&revenue.response_id),
        revenue.value_micros,
        quoted(&revenue.adapter),
        precision,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn revenue() -> AdRevenue {
        AdRevenue {
            unit: "ca-app-pub-3940256099942544/5224354917".into(),
            currency: "USD".into(),
            response_id: "resp-1".into(),
            value_micros: 1234,
            adapter: "com.google.ads.mediation.admob.AdMobAdapter".into(),
            precision: 2,
        }
    }

    #[test]
    fn the_json_has_the_keys_the_tenjin_guide_names() {
        let json = impression_json(&revenue());
        for key in [
            "ad_unit_id",
            "currency_code",
            "response_id",
            "value_micros",
            "mediation_adapter_class_name",
            "precision_type",
        ] {
            assert!(
                json.contains(&format!("\"{key}\":")),
                "{key} missing in {json}"
            );
        }
        assert!(json.contains("\"value_micros\":1234"), "{json}");
        assert!(json.contains("\"precision_type\":2"), "{json}");
    }

    #[test]
    fn the_json_escapes_what_the_sdk_names() {
        let mut r = revenue();
        r.adapter = "com.x.\"Quoted\"\\Adapter\n".into();
        let json = impression_json(&r);
        assert!(json.contains(r#"com.x.\"Quoted\"\\Adapter\n"#), "{json}");
    }

    #[test]
    fn a_control_character_becomes_a_unicode_escape() {
        let mut r = revenue();
        r.unit = "a\u{1}b\tc".into();
        let json = impression_json(&r);
        assert!(json.contains(r#""ad_unit_id":"a\u0001b\tc""#), "{json}");
    }

    #[test]
    fn a_precision_outside_the_sdk_codes_is_unknown() {
        for (given, sent) in [(-1, 0), (0, 0), (1, 1), (3, 3), (4, 0)] {
            let mut r = revenue();
            r.precision = given;
            let json = impression_json(&r);
            assert!(
                json.contains(&format!("\"precision_type\":{sent}")),
                "{given}: {json}"
            );
        }
    }

    #[test]
    fn the_json_is_one_object_the_sdk_can_parse() {
        let json = impression_json(&revenue());
        assert!(json.starts_with('{') && json.ends_with('}'), "{json}");
        assert_eq!(json.matches(',').count(), 5, "{json}");
    }
}
