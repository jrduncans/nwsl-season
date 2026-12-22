//go:build e2e

package e2e

import (
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
)

// Scenarios that change one of apptest's. The static site's preview has the same
// ones (publisher/examples/preview_tests/scenarios.rs).
const (
	// The first meeting of Bay and Houston in 2025 has no xG.
	scenarioMeetingWithoutXG = "teams-meeting-without-xg"
	// No match has a penalty split, so non-penalty values are unavailable.
	scenarioNoPenaltySplit = "team-history-no-penalty-split"
	// Portland has only home matches against Washington, so that Away is empty.
	scenarioPortlandHosts = "team-history-portland-hosts"
	// Portland and Boston Legacy have their first match in the last round.
	scenarioFirstMeeting = "team-history-first-meeting"
	// Only 2025, for a chart with both end labels and nothing left out between.
	scenarioOneSeason = "team-history-one-season"
	// Each team has played eight matches of 2026.
	scenarioEarly = "team-history-early"
	// No match has xG.
	scenarioTrendNoXG = "season-trend-no-xg"
	// 2026 has no expected points, and no stadium is a known one.
	scenarioTrendNoXPoints = "season-trend-no-xpoints"
)

// goArchive returns a scenario's matches for the Go server.
func goArchive(t *testing.T, scenario string) []cache.HistoricalSeason {
	t.Helper()
	switch scenario {
	case scenarioMeetingWithoutXG:
		archive := apptest.CacheScenario(t, apptest.ScenarioTeams)
		for i := range archive {
			if archive[i].Entry.Season != "2025" {
				continue
			}
			for j, xg := range archive[i].Data.XGoals {
				if sameTeams(xg.HomeTeamID, xg.AwayTeamID, "315VnJ759x", "4JMAk47qKg") {
					archive[i].Data.XGoals = append(archive[i].Data.XGoals[:j], archive[i].Data.XGoals[j+1:]...)
					return archive
				}
			}
		}
		t.Fatal("fixture has no covered Bay–Houston meeting")
	case scenarioNoPenaltySplit:
		archive := apptest.CacheScenario(t, apptest.ScenarioTeamHistory)
		for i := range archive {
			for j := range archive[i].Data.XGoals {
				archive[i].Data.XGoals[j].Penalties = nil
				archive[i].Data.XGoals[j].PenaltyRawJSON = ""
			}
		}
		return archive
	case scenarioPortlandHosts:
		archive := apptest.CacheScenario(t, apptest.ScenarioTeamHistory)
		portlandHostsWashington(archive)
		return archive
	case scenarioFirstMeeting:
		archive := apptest.CacheScenario(t, apptest.ScenarioTeamHistory)
		for i := range archive {
			if archive[i].Entry.Season == currentSeason {
				// Portland–Washington and Seattle–Boston trade away teams.
				games := archive[i].Data.Games
				games[234].AwayTeamID, games[237].AwayTeamID = games[237].AwayTeamID, games[234].AwayTeamID
			}
		}
		return archive
	case scenarioOneSeason:
		return apptest.CompleteScenarioInventories(t, apptest.TeamHistorySmall(t))
	case scenarioEarly:
		return apptest.CompleteScenarioInventories(t, apptest.TeamHistoryBelowGate(t))
	case scenarioTrendNoXG:
		archive := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
		for i := range archive {
			archive[i].Data.XGoals = nil
		}
		return archive
	case scenarioTrendNoXPoints:
		archive := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
		for i := range archive {
			for j := range archive[i].Data.Games {
				archive[i].Data.Games[j].RawJSON = `{"stadium_id":"unknown"}`
			}
			if archive[i].Entry.Season == currentSeason {
				for j := range archive[i].Data.XGoals {
					archive[i].Data.XGoals[j].HomeXPoints.Valid, archive[i].Data.XGoals[j].AwayXPoints.Valid = false, false
				}
			}
		}
		return archive
	}
	return apptest.CacheScenario(t, scenario)
}

func sameTeams(home, away, a, b string) bool {
	return home == a && away == b || home == b && away == a
}

// portlandHostsWashington gives Portland only home meetings with Washington,
// keeping every team's fixture count, so its head-to-head Away tile is empty.
func portlandHostsWashington(archive []cache.HistoricalSeason) {
	for i := range archive {
		switched := map[string]bool{}
		for j := range archive[i].Data.Games {
			game := &archive[i].Data.Games[j]
			if game.HomeTeamID == "aDQ0lzvQEv" && game.AwayTeamID == "Pk5LeeNqOW" {
				game.HomeTeamID, game.AwayTeamID = game.AwayTeamID, game.HomeTeamID
				game.HomeScore, game.AwayScore = game.AwayScore, game.HomeScore
				switched[game.ASAID] = true
			}
		}
		for j := range archive[i].Data.XGoals {
			xg := &archive[i].Data.XGoals[j]
			if switched[xg.GameID] {
				xg.HomeTeamID, xg.AwayTeamID = xg.AwayTeamID, xg.HomeTeamID
				xg.HomeXG, xg.AwayXG = xg.AwayXG, xg.HomeXG
				xg.HomeXPoints, xg.AwayXPoints = xg.AwayXPoints, xg.HomeXPoints
				if split := xg.Penalties; split != nil {
					xg.Penalties = &cache.PenaltySplit{
						HomeXG: split.AwayXG, AwayXG: split.HomeXG,
						HomeGoals: split.AwayGoals, AwayGoals: split.HomeGoals,
						HomeShots: split.AwayShots, AwayShots: split.HomeShots,
					}
				}
			}
		}
	}
}
