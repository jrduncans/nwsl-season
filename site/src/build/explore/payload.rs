//! Explore's data files are JSON as Go's `payload` writes it: as Go's encoder
//! does, with each number that has a fraction rounded to six decimal places.

use std::io;

use serde::Serialize;

/// Six places after the point keep every two-decimal display
/// and comparison while dropping noise such as 1.6077000000000001.
const SCALE: f64 = 1e6;

/// A value as Go's `payload` writes it.
pub fn json(value: &impl Serialize) -> String {
    let mut body = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut body, Payload);
    value
        .serialize(&mut serializer)
        .expect("Explore's data is plain data");
    String::from_utf8(body).expect("JSON is UTF-8")
}

struct Payload;

impl serde_json::ser::Formatter for Payload {
    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f64) -> io::Result<()> {
        write!(w, "{}", rounded(value))
    }

    /// Go writes these three as escapes, so that JSON can go inside HTML.
    fn write_string_fragment<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let escaped = fragment
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e");
        w.write_all(escaped.as_bytes())
    }
}

/// Go leaves a whole number as it is, even -0, and rounds halves away from zero.
fn rounded(value: f64) -> f64 {
    if value.fract() == 0.0 || !value.is_finite() {
        return value;
    }
    let rounded = (value * SCALE).round() / SCALE;
    // Not "-0", which reads oddly.
    if rounded == 0.0 { 0.0 } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_six_places_and_whole_numbers_stay_whole() {
        assert_eq!(json(&1.607_700_000_000_000_1), "1.6077");
        assert_eq!(json(&0.123_456_5), "0.123457");
        assert_eq!(json(&2.0), "2");
        assert_eq!(json(&-0.000_000_1), "0");
        assert_eq!(json(&1e-7), "0");
        assert_eq!(json(&-0.0), "-0");
        assert_eq!(json(&3_i64), "3");
        assert_eq!(json(&"a<b"), r#""a\u003cb""#);
    }
}
