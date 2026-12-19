// Package forecaststate holds the Forecast Lab scenario state: the model, a
// comparison, and fixed results. It deliberately has no HTTP dependencies.
package forecaststate

import (
	"maps"
	"sort"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/simulation"
)

// State is a model choice and its fixed outcomes.
type State struct {
	ModelID           string
	ComparisonModelID string
	Fixed             map[string]simulation.Outcome
	PlayoffWinners    map[string]simulation.PostseasonMatch
}

// Values returns sorted p query values.
func (s State) Values() []string {
	if len(s.PlayoffWinners) > 0 {
		ids := make([]string, 0, len(s.PlayoffWinners))
		for id := range s.PlayoffWinners {
			ids = append(ids, id)
		}
		sort.Strings(ids)
		values := make([]string, 0, len(ids))
		for _, id := range ids {
			match := s.PlayoffWinners[id]
			values = append(values, strings.Join([]string{id, match.Winner, match.Home, match.Away}, ":"))
		}
		return values
	}
	ids := make([]string, 0, len(s.Fixed))
	for id := range s.Fixed {
		ids = append(ids, id)
	}
	sort.Strings(ids)
	values := make([]string, 0, len(ids))
	for _, id := range ids {
		values = append(values, id+":"+string(s.Fixed[id]))
	}
	return values
}

func (s State) copy() State {
	fixed := make(map[string]simulation.Outcome, len(s.Fixed))
	maps.Copy(fixed, s.Fixed)
	winners := make(map[string]simulation.PostseasonMatch, len(s.PlayoffWinners))
	maps.Copy(winners, s.PlayoffWinners)
	return State{ModelID: s.ModelID, ComparisonModelID: s.ComparisonModelID, Fixed: fixed, PlayoffWinners: winners}
}

// WithModel returns a copied state for another model, dropping a comparison
// that now names the same model.
func (s State) WithModel(id string) State {
	c := s.copy()
	c.ModelID = id
	if c.ComparisonModelID == id {
		c.ComparisonModelID = ""
	}
	return c
}

// WithPlayoffWinner returns a copied state with the slot's winner set, its
// participants in sorted order.
func (s State) WithPlayoffWinner(slot string, match simulation.PostseasonMatch) State {
	clone := s.copy()
	if match.Home > match.Away {
		match.Home, match.Away = match.Away, match.Home
	}
	clone.PlayoffWinners[slot] = match
	return clone
}
