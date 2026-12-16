//! An event's parameters as one text (#418): they cross into Java as a
//! single string, which `Telemetry.java` turns into a `Bundle` with the
//! numbers kept as numbers.

use crate::Value;

/// Between one parameter and the next in `bundle`'s text.
const PARAM: char = '\u{1e}';
/// Between a parameter's name and its kind.
const KIND: char = '\u{1f}';

/// `params` as `Telemetry.bundle` reads them: per parameter its name,
/// `KIND`, its kind (`s` text, `i` whole, `d` real) and its value, joined by
/// `PARAM`. A real Java cannot read (NaN, infinite) goes as 0.
pub fn bundle(params: &[(&'static str, Value)]) -> String {
    let mut text = String::new();
    for (i, (key, value)) in params.iter().enumerate() {
        if i > 0 {
            text.push(PARAM);
        }
        text.push_str(key);
        text.push(KIND);
        match value {
            Value::Text(t) => {
                text.push('s');
                text.extend(
                    t.chars()
                        .map(|c| if c == PARAM || c == KIND { ' ' } else { c }),
                );
            }
            Value::Int(n) => text.push_str(&format!("i{n}")),
            Value::Real(x) => text.push_str(&format!("d{}", if x.is_finite() { *x } else { 0.0 })),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_keeps_each_parameter_with_its_kind() {
        let params = [
            ("mapa", Value::from("piazza")),
            ("abates", Value::Int(412)),
            ("fps_medio", Value::Real(58.5)),
        ];
        assert_eq!(
            bundle(&params),
            "mapa\u{1f}spiazza\u{1e}abates\u{1f}i412\u{1e}fps_medio\u{1f}d58.5"
        );
        assert_eq!(bundle(&[]), "");
    }

    #[test]
    fn a_text_never_breaks_the_bundle_apart() {
        let params = [("morto_por", Value::from("a\u{1e}b\u{1f}c"))];
        assert_eq!(bundle(&params), "morto_por\u{1f}sa b c");
    }

    #[test]
    fn a_number_java_cannot_read_goes_as_zero() {
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                bundle(&[("fps_medio", Value::Real(x))]),
                "fps_medio\u{1f}d0"
            );
        }
        assert_eq!(
            bundle(&[("pior_quadro_ms", Value::Real(1e21))]),
            "pior_quadro_ms\u{1f}d1000000000000000000000"
        );
    }
}
