package forecaststate

import (
	"slices"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/simulation"
)

func TestValuesAreSortedAndCopiesAreIndependent(t *testing.T) {
	state := State{ModelID: "model", Fixed: map[string]simulation.Outcome{"two": simulation.HomeWin, "one": simulation.HomeWin}}
	if got, want := state.Values(), []string{"one:" + string(simulation.HomeWin), "two:" + string(simulation.HomeWin)}; !slices.Equal(got, want) {
		t.Fatalf("Values() = %v, want %v", got, want)
	}

	changed := state.WithPlayoffWinner("qf-1", simulation.PostseasonMatch{Home: "d", Away: "c", Winner: "c"})
	if len(state.PlayoffWinners) != 0 {
		t.Fatalf("original mutated: %#v", state.PlayoffWinners)
	}
	if got, want := changed.Values(), []string{"qf-1:c:c:d"}; !slices.Equal(got, want) {
		t.Fatalf("playoff Values() = %v, want %v", got, want)
	}
	if got := changed.WithModel("other").ModelID; got != "other" {
		t.Fatalf("WithModel() = %q", got)
	}
}
