package app

import (
	"fmt"
	"math"
	"net/url"
	"slices"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func TestExploreSeasonTrendChronologyVenueAndPartialXG(t *testing.T) {
	archive := testArchive(t, map[string]archiveState{"2026": {Lifecycle: cache.SourceScopeActive, Goals: 3, XGCovered: 19}})
	season := &archive[0]
	season.Data.Teams = []standings.Team{{ID: "alpha", Name: "Alpha"}, {ID: "bravo", Name: "Bravo"}}
	for index := range season.Data.Games {
		game := &season.Data.Games[index]
		game.RawJSON = `{"stadium_id":"7vQ7xbOMD1"}`
		game.KickoffUTC = time.Date(2026, 3, 1+index, 19, 0, 0, 0, time.UTC).Format(time.RFC3339)
		if index%2 == 0 {
			game.KickoffUTC = time.Date(2026, 3, 1+index, 19, 0, 0, 0, time.UTC).Format("2006-01-02 15:04:05 MST")
		}
		game.HomeScore.Int64, game.AwayScore.Int64 = int64(index%5), int64(index%3)
		if index == 1 {
			game.HomeTeamID, game.AwayTeamID = "bravo", "alpha"
		}
		if index < len(season.Data.XGoals) {
			xg := &season.Data.XGoals[index]
			xg.HomeTeamID, xg.AwayTeamID = game.HomeTeamID, game.AwayTeamID
			xg.HomeXG.Float64, xg.AwayXG.Float64 = float64(index)/10, .5
		}
	}
	// Deliberately reverse source order; an equivalent offset must sort by instant.
	season.Data.Games[0].KickoffUTC = "2026-03-02T00:00:00Z"
	season.Data.Games[1].KickoffUTC = "2026-03-01T23:30:00-08:00"
	season.Data.Games[1].HomeScore.Int64, season.Data.Games[1].AwayScore.Int64 = 3, 1
	slices.Reverse(season.Data.Games)
	summaries, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	teams, err := exploreTeams(nil, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	for _, view := range []string{"balance", "compare", "difference"} {
		query := url.Values{"view": {"season-trend"}, "trend-view": {view}, "window": {"3"}}
		page, err := testSeasonTrend(query, teams, teamNameView{ID: "alpha"})
		if err != nil || len(page.TrendRows) != 20 || !page.TrendMissingXG || !page.TrendActive || page.TrendUndated || page.TrendVenueDateUnavailable {
			t.Fatalf("%s: invalid trend: %+v, %v", view, page, err)
		}
		for index, row := range page.TrendRows {
			if row.ID != fmt.Sprintf("history-2026-%d", index) || row.Number != index+1 {
				t.Fatalf("source order or ID order replaced played order: %+v", row)
			}
		}
		first, away := page.TrendRows[0], page.TrendRows[1]
		if first.Opponent != "Bravo" || away.Venue != "Away" || away.Score != "1–3" || first.Date != "Mar 1, 2026" || away.Date != "Mar 1, 2026" || first.DisplayValues[len(page.TrendTableColumns)-len(page.TrendColumns)] != exploreTrendNumber(&first.Values[page.TrendColumns[0].Measure].Actual) || first.Values[0].Expected == nil || *first.Values[0].Expected != 0 {
			t.Fatalf("date/venue/zero-xG/full-window semantics: %+v / %+v", first, away)
		}
		// The browser resolves the opponent logo from the season's team records.
		if first.OpponentID != "bravo" || !slices.ContainsFunc(teams.TeamSeasons[0].Teams, func(team exploreTeamRecord) bool {
			return team.ID == first.OpponentID && team.LogoURL == clubLogoURL("bravo")
		}) {
			t.Fatalf("opponent logo is not resolvable: %+v", first)
		}
		if away.Values[0].Actual != 1 || away.Values[1].Actual != 3 || away.Values[2].Actual != -2 || *away.Values[0].Expected != .5 || *away.Values[1].Expected != .1 || *away.Values[2].Expected != .4 {
			t.Fatalf("orientation changed: %+v", away)
		}
		last := len(page.TrendTableColumns) - 1
		if page.TrendRows[18].DisplayValues[last] == "Unavailable" || page.TrendRows[19].DisplayValues[last] != "Unavailable" || page.TrendRows[19].DisplayValues[0] == "Unavailable" {
			t.Fatalf("%s: partial coverage changed: %+v", view, page.TrendRows)
		}
	}
}

func TestExploreSeasonTrendVenueDates(t *testing.T) {
	for _, test := range []struct {
		name, kickoff, stadium, id, date string
		undated, venueDateUnavailable    bool
	}{
		{"ASA west coast", "2026-07-12 05:30:00 UTC", "7vQ7xbOMD1", "game", "Jul 11, 2026", false, false},
		{"same instant east coast", "2026-07-12T05:30:00Z", "vzqoJrj5ap", "game", "Jul 12, 2026", false, false},
		{"central", "2026-07-12T05:30:00Z", "xW5p3L0Mg1", "game", "Jul 12, 2026", false, false},
		{"mountain", "2026-07-12T05:30:00Z", "p6qb18650G", "game", "Jul 11, 2026", false, false},
		{"before spring DST", "2026-03-08T04:30:00Z", "vzqoJrj5ap", "game", "Mar 7, 2026", false, false},
		{"after spring DST", "2026-03-09T04:30:00Z", "vzqoJrj5ap", "game", "Mar 9, 2026", false, false},
		{"before fall DST", "2026-11-01T04:30:00Z", "vzqoJrj5ap", "game", "Nov 1, 2026", false, false},
		{"after fall DST", "2026-11-02T04:30:00Z", "vzqoJrj5ap", "game", "Nov 1, 2026", false, false},
		{"venue midnight", "2026-07-12T07:00:00Z", "7vQ7xbOMD1", "game", "Jul 12, 2026", false, false},
		{"unknown venue", "2026-07-12T05:30:00Z", "new-venue", "game", "Venue date unavailable", false, true},
		{"missing venue", "2026-07-12T05:30:00Z", "", "game", "Venue date unavailable", false, true},
		{"verified May correction", "2026-05-09 00:00:00 UTC", "", "Xj5YPveRMb", "May 8, 2026", false, false},
		{"verified August correction", "2026-08-07 23:00:00 UTC", "", "KXMeXv6vQ6", "Aug 7, 2026", false, false},
		{"corrected source wins", "2026-05-09T05:30:00Z", "7vQ7xbOMD1", "Xj5YPveRMb", "May 8, 2026", false, false},
		{"unknown source wins", "2026-05-09T05:30:00Z", "new-venue", "Xj5YPveRMb", "Venue date unavailable", false, true},
		{"invalid kickoff", "invalid", "7vQ7xbOMD1", "game", "Date unavailable", true, false},
		{"missing kickoff", "", "7vQ7xbOMD1", "game", "Date unavailable", true, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			// Home/away orientation never changes which venue's calendar applies.
			for _, home := range []bool{true, false} {
				rows := exploreMatches([]history.TeamMatch{{ID: test.id, KickoffUTC: test.kickoff, StadiumID: test.stadium, Home: home}}, nil)
				venue := "Away"
				if home {
					venue = "Home"
				}
				if rows[0].Venue != venue {
					t.Fatalf("stadium metadata changed ASA designation: %+v", rows[0])
				}
				if rows[0].Date != test.date || rows[0].Undated != test.undated || rows[0].VenueDateUnavailable != test.venueDateUnavailable {
					t.Fatalf("home=%v: %+v", home, rows[0])
				}
			}
		})
	}
}

func TestExploreSeasonTrendUnknownVenuePreservesOrder(t *testing.T) {
	archive := testArchive(t, map[string]archiveState{"2026": {Lifecycle: cache.SourceScopeActive, Goals: 3}})
	for index := range archive[0].Data.Games {
		game := &archive[0].Data.Games[index]
		game.KickoffUTC = time.Date(2026, 3, index+1, 1, 0, 0, 0, time.UTC).Format("2006-01-02 15:04:05 MST")
		game.RawJSON = `{"stadium_id":"7vQ7xbOMD1"}`
	}
	archive[0].Data.Games[0].RawJSON = `{"stadium_id":"unknown"}`
	archive[0].Data.Games[1].RawJSON = `{invalid`
	archive[0].Data.Games[2].KickoffUTC = "invalid"
	slices.Reverse(archive[0].Data.Games)
	summaries, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	teams, err := exploreTeams(nil, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	page, err := testSeasonTrend(nil, teams, teamNameView{ID: "alpha"})
	if err != nil || !page.TrendUndated || !page.TrendVenueDateUnavailable || len(page.TrendRows) != 20 {
		t.Fatalf("missing date notices or dropped results: %+v, %v", page, err)
	}
	if page.TrendRows[0].ID != "history-2026-0" || page.TrendRows[1].ID != "history-2026-1" || page.TrendRows[19].ID != "history-2026-2" {
		t.Fatal("venue metadata must not change chronological ordering")
	}
}

func TestExploreSeasonTrendRollingWindows(t *testing.T) {
	matches := make([]exploreMatchRecord, 14)
	for index := range matches {
		for measure := range 4 {
			expected := float64(index-measure) + .1234
			matches[index].Values[measure] = exploreTeamValues{Actual: float64(index - measure), Expected: &expected}
		}
	}
	for _, window := range []int{3, 5, 10} {
		for measure := range 4 {
			for end := range matches {
				got := exploreRollingValue(matches, end, measure, window)
				want := float64(end-measure) - float64(min(end+1, window)-1)/2
				if math.Abs(got.Actual-want) > 1e-12 || got.Expected == nil || math.Abs(*got.Expected-(want+.1234)) > 1e-12 {
					t.Fatalf("window=%d measure=%d end=%d: %+v, want %f", window, measure, end, got, want)
				}
			}
		}
	}
	// A missing early observation must break even a shorter initial window,
	// while actual values keep averaging all played matches.
	for measure := range 4 {
		saved := matches[1].Values[measure].Expected
		matches[1].Values[measure].Expected = nil
		for _, window := range []int{3, 5, 10} {
			for end := range matches {
				got := exploreRollingValue(matches, end, measure, window)
				wantCovered := end == 0 || end > window
				wantActual := float64(end-measure) - float64(min(end+1, window)-1)/2
				if (got.Expected != nil) != wantCovered || math.Abs(got.Actual-wantActual) > 1e-12 {
					t.Fatalf("early missing observation: window=%d measure=%d end=%d: %+v", window, measure, end, got)
				}
			}
		}
		matches[1].Values[measure].Expected = saved
	}
	matches[3].Values[0].Expected = nil
	for end := 3; end < 6; end++ {
		if exploreRollingValue(matches, end, 0, 3).Expected != nil {
			t.Fatal("missing xG must withhold every window containing that match")
		}
	}
	if exploreRollingValue(matches, 6, 0, 3).Expected == nil {
		t.Fatal("xG rolling line must recover once the missing match leaves the window")
	}
}

// The chart card's segmented controls and switches render the URL's selection,
// and the status line names each active switch.
func TestExploreSeasonTrendChartCard(t *testing.T) {
	archive := apptest.Scenario(t, apptest.ScenarioSeasonTrend)
	path := exploreSelectionPath(exploreSelection{View: "season-trend", Team: opponentsTeam, Season: "2025"}, newExploreTeamPaths(archive))
	_, plain := getPage(t, archive, path)
	requireExact(t, plain, "[data-trend-view] legend", "Chart")
	requireExact(t, plain, "[data-trend-view] label span", "Scoring balance", "Goals vs xG", "Margins", "Points vs xPoints", "Benchmarks")
	requireAttr(t, plain, "[data-trend-view] input[value=balance]", "checked", "")
	requireExact(t, plain, "[data-trend-smoothing] legend", "Smoothing")
	requireExact(t, plain, "[data-trend-smoothing] label span", "None", "3", "5", "10")
	requireAttr(t, plain, "[data-trend-smoothing] input[value='5']", "checked", "")
	requireAttr(t, plain, "[data-trend-smoothing] input[value='5']", "aria-label", "5-match average")
	requireAttr(t, plain, "[data-trend-chart-card] input[data-penalties-selector]", "form", "season-trend-controls")
	requireAttr(t, plain, "[data-trend-chart-card] input[data-penalties-selector]", "role", "switch")
	requireAttr(t, plain, "[data-trend-opponents]", "role", "switch")
	requireElements(t, plain, `[data-trend-basis="non-penalty"][hidden]`, `[data-trend-basis="opponents"][hidden]`)
	forbidElements(t, plain, "[data-trend-submit]", "[data-season-trend-controls] noscript")
}
