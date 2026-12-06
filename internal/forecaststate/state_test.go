package forecaststate

import (
	"reflect"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/simulation"
)

func TestParseSortsValuesAndQuery(t *testing.T) {
	supported := func(id string) bool { return id == "model" || id == "other" }
	state, err := Parse("model", "other", []string{"two:a", "one:h"}, supported)
	if err != nil {
		t.Fatal(err)
	}
	if got, want := state.Values(), []string{"one:h", "two:a"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("values = %#v, want %#v", got, want)
	}
	if got, want := state.Query().Encode(), "c=other&p=one%3Ah&p=two%3Aa"; got != want {
		t.Fatalf("query = %q, want %q", got, want)
	}
}

func TestParseRejectsInvalidState(t *testing.T) {
	for _, test := range []struct {
		model, comparison string
		values            []string
	}{
		{"", "", []string{"one:h"}},
		{"other", "", []string{"one:h"}},
		{"model", "model", nil},
		{"model", "", []string{"one:x"}},
		{"model", "", []string{"one:h", "one:a"}},
		{"model", "", []string{":h"}},
	} {
		if _, err := Parse(test.model, test.comparison, test.values, func(id string) bool { return id == "model" }); err == nil {
			t.Fatalf("Parse(%q, %q, %#v) succeeded", test.model, test.comparison, test.values)
		}
	}
}

func TestWithAndWithoutDoNotMutateState(t *testing.T) {
	original := State{ModelID: "model", Fixed: map[string]simulation.Outcome{"one": simulation.HomeWin}}
	changed, err := original.With("two", simulation.Draw)
	if err != nil {
		t.Fatal(err)
	}
	if len(original.Fixed) != 1 || len(changed.Fixed) != 2 {
		t.Fatalf("original=%#v changed=%#v", original.Fixed, changed.Fixed)
	}
	without := changed.Without("one")
	if _, ok := without.Fixed["one"]; ok || len(changed.Fixed) != 2 {
		t.Fatalf("without=%#v changed=%#v", without.Fixed, changed.Fixed)
	}
}
