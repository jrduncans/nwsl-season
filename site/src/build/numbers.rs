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

#[cfg(test)]
mod tests {
    use super::{minus, signed};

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
}
