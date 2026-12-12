package app

import (
	"strconv"
	"strings"
)

// minusSign is U+2212, which is as wide as a plus sign and sits on the same
// line, so signed values align in tabular columns. It is for display text
// only: JSON, data attributes, and URL state keep ASCII hyphen-minus.
const minusSign = "−"

// minusText replaces a leading hyphen-minus in formatted number text with a
// true minus sign. Text that is all zeros once the sign is dropped ("-0.00")
// loses its sign instead.
func minusText(text string) string {
	rest, negative := strings.CutPrefix(text, "-")
	if !negative {
		return text
	}
	if isZeroText(rest) {
		return rest
	}
	return minusSign + rest
}

// plusText prefixes nonzero, non-negative number text with a plus sign.
func plusText(text string) string {
	if isZeroText(text) || strings.HasPrefix(text, minusSign) {
		return text
	}
	return "+" + text
}

func isZeroText(text string) bool { return strings.Trim(text, "0.") == "" }

// decimalText formats value with a fixed number of decimals for display.
func decimalText(value float64, decimals int) string {
	return minusText(strconv.FormatFloat(value, 'f', decimals, 64))
}

// signedDecimalText is decimalText with a plus sign on values that do not
// round to zero.
func signedDecimalText(value float64, decimals int) string {
	return plusText(decimalText(value, decimals))
}

// integerText formats an integer for display.
func integerText(value int) string { return minusText(strconv.Itoa(value)) }

// signedIntegerText is integerText with a plus sign on positive values.
func signedIntegerText(value int) string { return plusText(integerText(value)) }
