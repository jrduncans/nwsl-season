package app

import "testing"

// TestScheduleDirectionMatchesLabel checks that the mark style follows the
// text label's rule, so a near-average delta never gets a harder or easier mark.
func TestScheduleDirectionMatchesLabel(t *testing.T) {
	cases := []struct {
		delta float64
		want  string
	}{
		{0.03, "average"},
		{-0.06, "average"},
		{0.10, "average"},
		{-0.10, "average"},
		{0.104, "average"},
		{0.11, "harder"},
		{-0.11, "easier"},
		{0, "average"},
	}
	for _, tc := range cases {
		if got := scheduleDirection(tc.delta); got != tc.want {
			t.Errorf("scheduleDirection(%v) = %q, want %q", tc.delta, got, tc.want)
		}
	}
}
