package forecaststate

import (
	"reflect"
	"strings"
	"testing"
)

// FuzzParse checks that Parse never panics, that successful parses survive
// an encode/parse round trip, and that unsupported models are rejected.
func FuzzParse(f *testing.F) {
	const (
		recommended = "results-poisson-v1"
		second      = "xg-poisson-v1"
	)
	supported := func(id string) bool { return id == recommended || id == second }

	// Seeds mirror the cases in state_test.go plus comparison and edge forms.
	// Fixed results are one "|"-separated string because the fuzzer cannot
	// generate []string.
	for _, seed := range []struct{ model, comparison, values string }{
		{"", "", ""},
		{recommended, "", "two:a|one:h"},
		{recommended, "", ""},
		{recommended, second, "one:h|two:d|three:a"},
		{"", "", "one:h"},
		{"other", "", "one:h"},
		{recommended, "", "one:x"},
		{recommended, "", "one:h|one:a"},
		{recommended, recommended, ""},
		{recommended, "", ":h"},
		{recommended, "", "a:b:c"},
	} {
		f.Add(seed.model, seed.comparison, seed.values)
	}

	f.Fuzz(func(t *testing.T, modelID, comparisonID, joined string) {
		var values []string
		if joined != "" {
			values = strings.Split(joined, "|")
		}

		state, err := Parse(modelID, comparisonID, values, supported)

		if !supported(modelID) && err == nil {
			t.Fatalf("Parse accepted unsupported model %q: %+v", modelID, state)
		}
		if err != nil {
			return
		}

		if len(state.Fixed) > MaxFixed {
			t.Fatalf("state has %d fixed results, limit %d", len(state.Fixed), MaxFixed)
		}
		again, err := Parse(state.ModelID, state.ComparisonModelID, state.Values(), supported)
		if err != nil {
			t.Fatalf("re-parsing %+v failed: %v", state, err)
		}
		if !reflect.DeepEqual(state, again) {
			t.Fatalf("round trip changed state: %+v -> %+v", state, again)
		}
	})
}
