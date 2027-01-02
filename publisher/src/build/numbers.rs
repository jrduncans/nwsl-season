//! Numbers as pages show them.

pub fn decimal(value: f64) -> String {
    format!("{value:.2}")
}

/// Puts a plus or a true minus sign on a number, and none on zero.
pub fn signed(number: &str) -> String {
    let (digits, sign) = match number.strip_prefix('-') {
        Some(digits) => (digits, '−'),
        None => (number, '+'),
    };
    if digits.chars().all(|c| c == '0' || c == '.') {
        return digits.to_owned();
    }
    format!("{sign}{digits}")
}

/// Puts a true minus sign on a negative number, and none on zero.
pub fn minus(number: &str) -> String {
    let text = signed(number);
    text.strip_prefix('+').map_or(text.clone(), str::to_owned)
}

/// A place, such as "4th".
pub fn ordinal(place: usize) -> String {
    let suffix = match (place % 100, place % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{place}{suffix}")
}

/// Every digit of a number, for a script to read. Tiny ones have an exponent.
pub fn exact(value: f64) -> String {
    if value == 0.0 || value.abs() >= 1e-4 {
        return value.to_string();
    }
    let text = format!("{value:e}");
    match text.split_once("e-") {
        Some((digits, exponent)) => format!("{digits}e-{exponent:0>2}"),
        None => text,
    }
}

/// A small number as a word.
pub fn word(number: usize) -> String {
    let words = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    words
        .get(number)
        .map_or_else(|| number.to_string(), |word| (*word).into())
}

/// A part as a percentage. None if there is nothing to take a part of.
pub fn percentage(part: u32, whole: u32) -> Option<f64> {
    (whole > 0).then(|| 100.0 * f64::from(part) / f64::from(whole))
}

#[cfg(test)]
mod tests {
    use super::{exact, minus, ordinal, signed};

    #[test]
    fn numbers_have_true_signs_and_zero_has_none() {
        for (number, text) in [
            ("3", "+3"),
            ("-3", "−3"),
            ("0", "0"),
            ("-0.00", "0.00"),
            ("0.05", "+0.05"),
        ] {
            assert_eq!(signed(number), text);
            assert_eq!(minus(number), text.trim_start_matches('+'));
        }
    }

    #[test]
    fn places_have_their_endings() {
        assert_eq!(
            [1, 2, 3, 4, 11, 12, 13, 21, 22, 101, 111].map(ordinal),
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st",
                "111th"
            ]
        );
    }

    #[test]
    fn small_numbers_have_an_exponent() {
        assert_eq!(exact(-0.25), "-0.25");
        assert_eq!(exact(0.0001), "0.0001");
        assert_eq!(exact(0.000_05), "5e-05");
        assert_eq!(exact(-1.25e-16), "-1.25e-16");
        assert_eq!(exact(0.0), "0");
    }
}
