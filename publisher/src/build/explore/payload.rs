//! Explore's data files are JSON, with each number that has a fraction rounded to six
//! decimal places.

use std::io;

use serde::Serialize;

/// Six places after the point keep every two-decimal display
/// and comparison while dropping noise such as 1.6077000000000001.
const SCALE: f64 = 1e6;

/// A value as the data files have it.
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

    /// Writes three characters as escapes, so that JSON can go inside HTML.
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

/// A number as the data files have it. A page that uses the same one agrees with what
/// `explore.js` calculates, sorts, and shows.
///
/// It leaves a whole number as it is, even -0, and rounds halves away from zero.
pub fn rounded(value: f64) -> f64 {
    if value.fract() == 0.0 || !value.is_finite() {
        return value;
    }
    let rounded = (value * SCALE).round() / SCALE;
    // Not "-0", which reads oddly.
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// A number with this many decimal places, as JavaScript writes it, so that a page's
/// numbers stay when its script draws them again.
pub fn fixed(value: f64, places: u8) -> String {
    // Only a whole number of such halves can be halfway between two results. Rust gives the
    // even one, and JavaScript the one further from zero, as this small step does.
    let halves = value * 2_f64.powi(i32::from(places) + 1);
    let halfway = halves.fract() == 0.0 && halves % 2.0 != 0.0;
    let step = if halfway {
        (0.1 * 10_f64.powi(-i32::from(places))).copysign(value)
    } else {
        0.0
    };
    let places = usize::from(places);
    format!("{:.places$}", value + step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_as_the_script_writes_them() {
        for (value, text) in [
            (0.125, "0.13"),
            (-0.125, "-0.13"),
            (0.375, "0.38"),
            (2.5, "2.50"),
            (0.874_999_999_999, "0.87"),
            (rounded(0.874_999_999_999), "0.88"),
            // It's just under halfway, as a computer has it.
            (1.005, "1.00"),
            (0.0, "0.00"),
        ] {
            assert_eq!(fixed(value, 2), text);
        }
        assert_eq!(fixed(1.0625, 3), "1.063");
        assert_eq!(fixed(0.25, 1), "0.3");
        assert_eq!(fixed(16_777_216.5, 0), "16777217");
    }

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
