package app

import "testing"

func TestNumberTextUsesTrueMinusSign(t *testing.T) {
	for _, tc := range []struct {
		got, want string
	}{
		{decimalText(-0.21, 2), "−0.21"},
		{decimalText(0.46, 2), "0.46"},
		{decimalText(-0.004, 2), "0.00"},
		{decimalText(-0.4, 0), "0"},
		{signedDecimalText(0.46, 2), "+0.46"},
		{signedDecimalText(-0.21, 2), "−0.21"},
		{signedDecimalText(0.004, 2), "0.00"},
		{signedDecimalText(-0.004, 2), "0.00"},
		{signedDecimalText(-12.34, 1), "−12.3"},
		{integerText(-3), "−3"},
		{signedIntegerText(3), "+3"},
		{signedIntegerText(-3), "−3"},
		{signedIntegerText(0), "0"},
		{minusText("-1.5"), "−1.5"},
		{minusText("-0"), "0"},
	} {
		if tc.got != tc.want {
			t.Errorf("got %q, want %q", tc.got, tc.want)
		}
	}
}
