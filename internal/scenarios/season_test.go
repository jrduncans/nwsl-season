package scenarios

import (
	"fmt"

	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// seasonFixture is a small league with a few remaining matches.
type seasonFixture struct {
	teams   []standings.Team
	games   []standings.Game
	pending []int // indices into games
}

func newSeasonFixture(teams int) *seasonFixture {
	f := &seasonFixture{}
	for i := range teams {
		id := string(rune('A' + i))
		f.teams = append(f.teams, standings.Team{ID: id, Name: id})
	}
	return f
}

func (f *seasonFixture) played(home, away string, homeScore, awayScore int) {
	h, a := homeScore, awayScore
	f.games = append(f.games, standings.Game{ID: fmt.Sprintf("g%d", len(f.games)), Status: standings.CompletedStatus, HomeTeamID: home, AwayTeamID: away, HomeScore: &h, AwayScore: &a})
}

func (f *seasonFixture) upcoming(home, away string) {
	f.pending = append(f.pending, len(f.games))
	f.games = append(f.games, standings.Game{ID: fmt.Sprintf("g%d", len(f.games)), Status: fixtures.PreMatchStatus, HomeTeamID: home, AwayTeamID: away})
}

// placement is the official outcome for one completed scoreline: each team's
// best and worst possible table index, which differ only for a tie that
// needs disciplinary points.
type placement struct{ best, worst map[string]int }

// eachScoreline completes the remaining matches with every scoreline whose
// goals are at most maxGoals per side.
func (f *seasonFixture) eachScoreline(maxGoals int, visit func(scores [][2]int, place placement)) {
	scores := make([][2]int, len(f.pending))
	games := append([]standings.Game(nil), f.games...)
	var walk func(int)
	walk = func(i int) {
		if i == len(f.pending) {
			for j, index := range f.pending {
				h, a := scores[j][0], scores[j][1]
				games[index].Status, games[index].HomeScore, games[index].AwayScore = standings.CompletedStatus, &h, &a
			}
			table := standings.Calculate(f.teams, games, standings.OfficialTotalRules())
			place := placement{best: map[string]int{}, worst: map[string]int{}}
			for position, row := range table {
				place.best[row.Team.ID], place.worst[row.Team.ID] = position, position
			}
			for position, row := range table {
				if !row.TieBreak.Undetermined {
					continue
				}
				for _, id := range row.TieBreak.TiedTeamIDs {
					place.best[id] = min(place.best[id], position)
					place.worst[id] = max(place.worst[id], position)
				}
			}
			visit(scores, place)
			return
		}
		for h := 0; h <= maxGoals; h++ {
			for a := 0; a <= maxGoals; a++ {
				scores[i] = [2]int{h, a}
				walk(i + 1)
			}
		}
	}
	walk(0)
}
