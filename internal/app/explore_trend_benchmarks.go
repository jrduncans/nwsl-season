package app

import (
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

type exploreTrendMean struct {
	Value *float64 `json:"value"`
	Count int      `json:"count"`
	Total int      `json:"total"`
	Names []string `json:"names"`
}

type exploreTrendBenchmark struct {
	Key   string                 `json:"key"`
	Label string                 `json:"label"`
	Note  string                 `json:"note"`
	Means [4][2]exploreTrendMean `json:"means"`
}

type exploreTrendReferenceOption struct{ Key, Label string }

// Means use raw team match appearances, independent of the chart's window.
// xG and xPoints have separate coverage; neither is filled from actual results.
func exploreTrendMeanFor(teams []exploreTeamRecord, measure int, expected bool) exploreTrendMean {
	mean := exploreTrendMean{}
	total := 0.0
	for _, team := range teams {
		mean.Names = append(mean.Names, team.Name)
		for _, match := range team.Matches {
			mean.Total++
			value := match.Values[measure].Actual
			if expected {
				if match.Values[measure].Expected == nil {
					continue
				}
				value = *match.Values[measure].Expected
			}
			mean.Count++
			total += value
		}
	}
	if mean.Count > 0 {
		value := total / float64(mean.Count)
		mean.Value = &value
	}
	return mean
}

func exploreTrendBenchmarks(season exploreTeamSeason, input cache.HistoricalSeason, projection ...*simulation.Result) []exploreTrendBenchmark {
	labels := []string{"League average", "Playoff-team average", "Home playoff average", "Shield winner", "Best team average"}
	if season.Active {
		labels[1], labels[2], labels[3] = "Projected playoff-team average", "Projected home playoff average", "Shield favorite"
	}
	groups := make(map[string][]exploreTeamRecord)
	groups["league"] = season.Teams
	groupNote := "Membership follows the total-points standings. Includes this team when it belongs to the group."
	if season.Active {
		groupNote = "Membership uses the default Forecast Lab model's projected final standings. Reference values use recorded matches so far."
	}
	groupUnavailable := exploreStandingsUnavailable(season, input)
	if groupUnavailable == "" && !season.Active {
		table := exploreStandingsTable(input)
		// The "top-four" key predates seasons where fewer teams hosted; its
		// group is the season's home playoff game place threshold.
		for key, size := range map[string]int{"playoff": input.Entry.PlayoffPlaces, "top-four": input.Entry.Rules.Places(competition.AchievementHomePlayoff), "shield": 1} {
			if size <= 0 || size > len(table) || !exploreStandingsThresholdSettled(input, table, size) {
				continue
			}
			for _, row := range table[:size] {
				for _, team := range season.Teams {
					if team.ID == row.Team.ID {
						groups[key] = append(groups[key], team)
						break
					}
				}
			}
			if len(groups[key]) != size {
				delete(groups, key)
			}
		}
	}
	if season.Active && len(projection) > 0 && projection[0] != nil {
		groups = exploreProjectedGroups(season, input.Entry.PlayoffPlaces, input.Entry.Rules.Places(competition.AchievementHomePlayoff), *projection[0])
		groups["league"] = season.Teams
		groupNote += " Model: " + projection[0].Model.Name + "."
	}
	benchmarks := make([]exploreTrendBenchmark, 0, len(labels))
	for index, key := range []string{"league", "playoff", "top-four", "shield", "best"} {
		benchmark := exploreTrendBenchmark{Key: key, Label: labels[index], Note: groupNote}
		if key == "league" {
			benchmark.Note = "All teams, weighted by recorded match appearances. Expected means use available observations."
		}
		if key == "shield" && season.Active {
			benchmark.Note = "Shield favorite has the highest Shield probability in the default Forecast Lab model. Equal favorites include every tied team. Reference values use recorded matches so far."
			if len(projection) > 0 && projection[0] != nil {
				benchmark.Note += " Model: " + projection[0].Model.Name + "."
			}
		}
		if key != "league" && key != "best" && len(groups[key]) == 0 {
			benchmark.Note = "Membership unavailable: insufficient teams or a standings tie at the cut line without verified tiebreak resolution."
			if season.Active {
				benchmark.Note = "The default Forecast Lab projection is unavailable for this season. Reference values require every selected team to have recorded matches."
			}
			if groupUnavailable != "" {
				benchmark.Note = groupUnavailable
			}
		}
		if key == "best" {
			benchmark.Note = "Best season average for each metric; lower is better for Allowed. Expected comparisons require complete coverage for every team. Tied holders are all listed."
		}
		for measure := range 4 {
			for basis := range 2 {
				members := groups[key]
				if key == "best" {
					members = exploreTrendBestTeams(season.Teams, measure, basis == 1, len(input.Data.Teams))
				}
				benchmark.Means[measure][basis] = exploreTrendMeanFor(members, measure, basis == 1)
			}
		}
		if key == "league" {
			// Both panels use the identical paired-fixture league benchmark,
			// including its unrounded value and coverage counts.
			benchmark.Means[1] = benchmark.Means[0]
		}
		benchmarks = append(benchmarks, benchmark)
	}
	return benchmarks
}

func exploreProjectedGroups(season exploreTeamSeason, places, homePlaces int, result simulation.Result) map[string][]exploreTeamRecord {
	groups := make(map[string][]exploreTeamRecord)
	rows := append([]simulation.TeamResult(nil), result.Teams...)
	// Match Forecast Lab's displayed projected standings, including tie order.
	slices.SortStableFunc(rows, func(a, b simulation.TeamResult) int {
		if a.ExpectedPoints != b.ExpectedPoints {
			if a.ExpectedPoints > b.ExpectedPoints {
				return -1
			}
			return 1
		}
		if a.PlayoffProbability != b.PlayoffProbability {
			if a.PlayoffProbability > b.PlayoffProbability {
				return -1
			}
			return 1
		}
		if a.TopFourProbability != b.TopFourProbability {
			if a.TopFourProbability > b.TopFourProbability {
				return -1
			}
			return 1
		}
		if names := strings.Compare(standings.DisplayName(a.Team), standings.DisplayName(b.Team)); names != 0 {
			return names
		}
		return strings.Compare(a.Team.ID, b.Team.ID)
	})
	ids := make(map[string]exploreTeamRecord, len(season.Teams))
	for _, team := range season.Teams {
		ids[team.ID] = team
	}
	for key, size := range map[string]int{"playoff": places, "top-four": homePlaces} {
		if size <= 0 || size > len(rows) {
			continue
		}
		for _, row := range rows[:size] {
			team, found := ids[row.Team.ID]
			if !found {
				delete(groups, key)
				break
			}
			groups[key] = append(groups[key], team)
		}
	}
	maxShield := 0.0
	for _, row := range rows {
		maxShield = max(maxShield, row.ShieldProbability)
	}
	if maxShield > 0 {
		for _, row := range rows {
			if row.ShieldProbability != maxShield {
				continue
			}
			team, found := ids[row.Team.ID]
			if !found {
				delete(groups, "shield")
				break
			}
			groups["shield"] = append(groups["shield"], team)
		}
	}
	return groups
}

func exploreTrendBestTeams(teams []exploreTeamRecord, measure int, expected bool, teamCount int) []exploreTeamRecord {
	if len(teams) == 0 || len(teams) != teamCount {
		return nil
	}
	var best *float64
	var holders []exploreTeamRecord
	for _, team := range teams {
		mean := exploreTrendMeanFor([]exploreTeamRecord{team}, measure, expected)
		if mean.Value == nil || mean.Count != mean.Total {
			return nil
		}
		value := *mean.Value
		if best == nil || (measure == 1 && value < *best) || (measure != 1 && value > *best) {
			best, holders = &value, []exploreTeamRecord{team}
		} else if value == *best {
			holders = append(holders, team)
		}
	}
	return holders
}

func exploreTrendReferenceOptions(season exploreTeamSeason) []exploreTrendReferenceOption {
	options := []exploreTrendReferenceOption{{Key: "team", Label: "None (team average only)"}}
	for _, benchmark := range season.Benchmarks {
		options = append(options, exploreTrendReferenceOption{Key: benchmark.Key, Label: benchmark.Label})
	}
	return options
}

func exploreTrendUnavailableReference(season exploreTeamSeason, columns []exploreTrendColumn, reference string) string {
	for _, benchmark := range season.Benchmarks {
		if benchmark.Key != reference {
			continue
		}
		var missing []string
		for _, column := range columns {
			basis := 0
			if column.Expected {
				basis = 1
			}
			if benchmark.Means[column.Measure][basis].Value == nil {
				missing = append(missing, column.Label)
			}
		}
		if len(missing) > 0 {
			return benchmark.Label + " unavailable for " + strings.Join(missing, ", ") + ". " + benchmark.Note
		}
	}
	return ""
}

// exploreStandingsUnavailable says why a season has no usable standings: none
// are supported, or a completed season still has unplayed matches. An active
// season's current table is usable.
func exploreStandingsUnavailable(season exploreTeamSeason, input cache.HistoricalSeason) string {
	if !input.Entry.Supports(competition.CapabilityStandings) {
		return "Standings are unavailable for this season."
	}
	if !season.Active && slices.ContainsFunc(input.Data.Games, func(game cache.Game) bool {
		return game.Status != fixtures.CompletedStatus && game.Status != fixtures.AbandonedStatus
	}) {
		return "Final standings are unavailable while matches remain unplayed."
	}
	return ""
}

func exploreStandingsTable(input cache.HistoricalSeason) []standings.TableRow {
	return standings.Calculate(input.Data.Teams, standingsGames(input.Data.Games), standings.RulesForSeason(input.Entry.Season, standings.OrderOfficialTotal))
}

// exploreStandingsThresholdSettled reports whether the table's first size
// rows are a settled group. The table omits official record adjustments
// (awards and deductions), which finished seasons may have, so for a season
// Forecast Lab doesn't serve a points tie at the place threshold is unsettled,
// and a display tie never invents membership across it.
func exploreStandingsThresholdSettled(input cache.HistoricalSeason, table []standings.TableRow, size int) bool {
	if input.Entry.Historical() && size < len(table) && table[size-1].Record.Points == table[size].Record.Points {
		return false
	}
	ids := make(map[string]bool, size)
	for _, row := range table[:size] {
		ids[row.Team.ID] = true
	}
	return !slices.ContainsFunc(table[:size], func(row standings.TableRow) bool {
		return row.TieBreak.Undetermined && slices.ContainsFunc(row.TieBreak.TiedTeamIDs, func(id string) bool { return !ids[id] })
	})
}

// explorePlayoffLineTeamsFor takes a season's playoff line teams from its
// recorded qualifiers. Until those are settled, an active season uses its
// current table and a completed season has none.
func explorePlayoffLineTeamsFor(season exploreTeamSeason, input cache.HistoricalSeason, recorded map[string]explorePlayoffLineTeams) *explorePlayoffLineTeams {
	if teams, found := recorded[season.Season]; found {
		return &teams
	}
	if !season.Active {
		return nil
	}
	places := input.Entry.PlayoffPlaces
	if places <= 0 || exploreStandingsUnavailable(season, input) != "" {
		return nil
	}
	table := exploreStandingsTable(input)
	if places >= len(table) || !exploreStandingsThresholdSettled(input, table, places) {
		return nil
	}
	return &explorePlayoffLineTeams{Places: places, LastIn: table[places-1].Team.ID, FirstOut: table[places].Team.ID}
}
