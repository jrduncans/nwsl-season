package app

import (
	"testing"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// A finished table gives each row one badge naming the best outcome its
// place earned under the season's rules. The accessible text lists every
// outcome, and an unresolved rank earns none.
func TestFinishedStandingsResultBadges(t *testing.T) {
	table := []standings.TableRow{}
	for _, id := range []string{"a", "b", "c", "houston", "kc", "f", "g"} {
		table = append(table, standings.TableRow{Team: standings.Team{ID: id}})
	}
	for _, test := range []struct {
		season string
		want   []string
	}{
		{"2022", []string{"Shield", "Playoff bye", "Home playoff game", "Home playoff game", "Playoffs", "Playoffs", ""}},
		{"2016", []string{"Shield", "Home playoff game", "Playoffs", "Playoffs", "", "", ""}},
		{"2024", []string{"Shield", "Home playoff game", "Home playoff game", "Home playoff game", "Playoffs", "Playoffs", "Playoffs"}},
	} {
		rules, _ := competition.ForSeason(test.season, "Regular Season")
		rows := addResultBadges(tableViews(table, rules.PlayoffPlaces()), table, rules)
		for i, row := range rows {
			if row.ResultBadge != test.want[i] {
				t.Errorf("%s place %d badge %q, want %q", test.season, i+1, row.ResultBadge, test.want[i])
			}
		}
	}
	rules, _ := competition.ForSeason("2022", "Regular Season")
	rows := addResultBadges(tableViews(table, 6), table, rules)
	if got, want := rows[0].ResultTitle, "Earned the Shield, a playoff bye, a home playoff game, and a playoff spot."; got != want {
		t.Fatalf("title = %q, want %q", got, want)
	}
	if got, want := rows[4].ResultTitle, "Earned a playoff spot."; got != want {
		t.Fatalf("title = %q, want %q", got, want)
	}
	table[0].TieBreak.Undetermined = true
	rows = addResultBadges(tableViews(table, 6), table, rules)
	if rows[0].ResultBadge != "" || rows[0].ResultTitle != "" {
		t.Fatal("unresolved rank received a badge")
	}
}
