package app

import (
	"net/http"
	"net/http/httptest"
	"net/url"
	"reflect"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func TestExploreTeamHistoryKeepsRatesCoverageAndEligibility(t *testing.T) {
	archive := testArchive(t, map[string]archiveState{
		"2019": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20},
		"2021": {Lifecycle: cache.SourceScopeCompleted, Goals: 4, XGCovered: 19},
		"2022": {Lifecycle: cache.SourceScopeCompleted, Inventory: cache.InventoryCompletenessIncomplete, Goals: 9},
		"2026": {Lifecycle: cache.SourceScopeActive, Goals: 1, XGCovered: 20},
	})
	for i := range archive {
		if archive[i].Entry.Season == "2026" {
			// Even one played match is eligible, with its sample size explicit.
			archive[i].Data.Games = archive[i].Data.Games[:1]
			archive[i].Data.XGoals = archive[i].Data.XGoals[:1]
		}
	}
	summaries, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	teams, err := exploreTeams(nil, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	page, err := testTeamHistory(url.Values{"team": {"alpha"}}, teams.TeamSeasons)
	if err != nil {
		t.Fatal(err)
	}
	want := []exploreTeamHistoryRow{
		{Season: "2026", Active: true, Played: 1, Values: []exploreTeamRowValues{{Actual: "-1.00", Expected: "1.00"}, {Actual: "0.00", Expected: "1.00"}, {Actual: "1.00", Expected: "0.00"}, {Actual: "0.00", Expected: "Unavailable"}}},
		{Season: "2021", Played: 20, Values: []exploreTeamRowValues{{Actual: "0.00", Expected: "Unavailable"}, {Actual: "2.00", Expected: "Unavailable"}, {Actual: "2.00", Expected: "Unavailable"}, {Actual: "1.00", Expected: "Unavailable"}}},
		{Season: "2019", Played: 20, Values: []exploreTeamRowValues{{Actual: "-1.00", Expected: "1.00"}, {Actual: "1.00", Expected: "1.00"}, {Actual: "2.00", Expected: "0.00"}, {Actual: "0.00", Expected: "Unavailable"}}},
	}
	if !reflect.DeepEqual(page.TeamHistoryRows, want) || !page.TeamHistoryMissingXG {
		t.Fatalf("history rates, coverage, or eligibility changed: %+v", page)
	}
	// The HTML fallback contains every measure, even when the chart shows one.
	store := &archiveHTTPStore{archive: archive}
	response := httptest.NewRecorder()
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/nwsl-season/explore/season-by-season/alpha", nil))
	body := response.Body.String()
	for _, fragment := range []string{`data-panel="team-history" aria-labelledby=`, `value="alpha" selected`, `<th scope="row">2026</th>`, `<th scope="colgroup" colspan="2"><span data-basis-only="all">Goals allowed</span><span data-basis-only="non-penalty">Non-penalty goals allowed</span></th>`, `<td>-1.00</td><td>1.00</td>`, `Some seasons have incomplete xG and xPoints for this team`} {
		if !strings.Contains(body, fragment) {
			t.Errorf("missing %q", fragment)
		}
	}
	if response.Code != http.StatusOK || store.archiveCalls != 1 || store.seasonCalls != 0 {
		t.Fatalf("status=%d reads=%d/%d", response.Code, store.archiveCalls, store.seasonCalls)
	}
}

func TestExploreTeamHistoryUsesIDsAcrossNameChanges(t *testing.T) {
	archive := testArchive(t, map[string]archiveState{
		"2019": {Lifecycle: cache.SourceScopeCompleted, Goals: 2},
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
	})
	for i := range archive {
		season := &archive[i]
		name := "Current name"
		if season.Entry.Season == "2019" {
			name = "Former name"
			for j := range season.Data.Games {
				season.Data.Games[j].AwayTeamID = "former-club"
			}
		}
		season.Data.Teams = []standings.Team{{ID: "alpha", Name: name}, {ID: "bravo", Name: "Same name"}, {ID: "former-club", Name: "Same name"}}
	}
	summaries, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	teams, err := exploreTeams(nil, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		id, name string
		seasons  int
	}{{"alpha", "Current name", 2}, {"bravo", "Same name", 1}, {"former-club", "Same name", 1}} {
		page, err := testTeamHistory(url.Values{"team": {tc.id}}, teams.TeamSeasons)
		if err != nil || page.HistoryTeam.ID != tc.id || page.HistoryTeam.Name != tc.name || len(page.TeamHistoryRows) != tc.seasons || len(page.HistoryTeamOptions) != 3 {
			t.Fatalf("identity %s changed: %+v, %v", tc.id, page, err)
		}
	}
}

func TestExploreDefaultTeamPrefersPortlandThorns(t *testing.T) {
	for _, tc := range []struct {
		name, awayID, want string
	}{
		{"Thorns recorded", portlandThornsTeamID, portlandThornsTeamID},
		{"Thorns absent", "bravo", "alpha"},
	} {
		archive := testArchive(t, map[string]archiveState{
			"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
		})
		for i := range archive {
			for j := range archive[i].Data.Games {
				archive[i].Data.Games[j].AwayTeamID = tc.awayID
			}
			archive[i].Data.Teams = []standings.Team{{ID: "alpha", Name: "Alpha"}, {ID: tc.awayID, Name: "Portland Thorns FC"}}
		}
		summaries, err := history.SummarizeScoring(archive)
		if err != nil {
			t.Fatal(err)
		}
		teams, err := exploreTeams(nil, summaries, archive, nil)
		if err != nil {
			t.Fatal(err)
		}
		page, err := testTeamHistory(nil, teams.TeamSeasons)
		if err != nil || page.HistoryTeam.ID != tc.want {
			t.Fatalf("%s: default team = %q, %v", tc.name, page.HistoryTeam.ID, err)
		}
		// Rankings and Match by match follow the same default.
		if rankings := exploreTeamRankings(teams, page.HistoryTeam); rankings.RankingTeam.ID != tc.want {
			t.Fatalf("%s: rankings team = %q", tc.name, rankings.RankingTeam.ID)
		}
	}
}

func TestExploreTeamHistoryHeadingNamesTheView(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
	})}
	response := httptest.NewRecorder()
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season", nil))
	if heading := "Season-by-season scoring</h2>"; !strings.Contains(response.Body.String(), heading) {
		t.Errorf("missing heading %q", heading)
	}
}

func TestExploreTeamHistoryEmptyArchive(t *testing.T) {
	page, err := testTeamHistory(nil, nil)
	if err != nil || page.HistoryTeam.ID != "" || len(page.TeamHistoryRows) != 0 || page.TeamHistoryMissingXG {
		t.Fatalf("empty archive: %+v, %v", page, err)
	}
	response := httptest.NewRecorder()
	NewHandler(&archiveHTTPStore{}).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season", nil))
	if response.Code != http.StatusOK || !strings.Contains(response.Body.String(), `data-team-history-empty>No team history`) {
		t.Fatalf("empty history: %d %s", response.Code, response.Body.String())
	}
}

func TestExploreTeamHistorySortsEveryColumnBeforeRounding(t *testing.T) {
	low, high, zero, one, two, negative := 1.0001, 1.0004, 0.0, 1.0, 2.0, -1.0
	seasons := []exploreTeamSeason{
		{Season: "2026", Active: true, Teams: []exploreTeamRecord{{ID: "alpha", Name: "Alpha", Played: 2, Values: [4]exploreTeamValues{{Actual: low, Expected: &low}, {Actual: 4, Expected: &two}, {Actual: -3, Expected: &negative}, {Actual: 1, Expected: &low}}}}},
		{Season: "2025", Teams: []exploreTeamRecord{{ID: "alpha", Name: "Alpha", Played: 4, Values: [4]exploreTeamValues{{Actual: high, Expected: &high}, {Actual: 2, Expected: &zero}, {Actual: -1, Expected: &one}, {Actual: 2, Expected: &high}}}}},
		{Season: "2023", Teams: []exploreTeamRecord{{ID: "alpha", Name: "Alpha", Played: 4, Values: [4]exploreTeamValues{{}, {}, {}, {Actual: 3}}}}},
		{Season: "2021", Teams: []exploreTeamRecord{{ID: "alpha", Name: "Alpha", Played: 1, Values: [4]exploreTeamValues{{Actual: low, Expected: &zero}, {Actual: 3, Expected: &one}, {Actual: -2, Expected: &zero}, {Actual: 0, Expected: &zero}}}}},
	}
	for _, tc := range []struct{ column, ascending, descending string }{
		{"season", "2021,2023,2025,2026", "2026,2025,2023,2021"},
		{"played", "2021,2026,2025,2023", "2025,2023,2026,2021"},
		{"for-actual", "2023,2026,2021,2025", "2025,2026,2021,2023"},
		{"for-expected", "2021,2026,2025,2023", "2025,2026,2021,2023"},
		{"against-actual", "2023,2025,2021,2026", "2026,2021,2025,2023"},
		{"against-expected", "2025,2021,2026,2023", "2026,2021,2025,2023"},
		{"difference-actual", "2026,2021,2025,2023", "2023,2025,2021,2026"},
		{"difference-expected", "2026,2021,2025,2023", "2025,2021,2026,2023"},
		{"points-actual", "2021,2026,2025,2023", "2023,2025,2026,2021"},
		{"points-expected", "2021,2026,2025,2023", "2025,2026,2021,2023"},
	} {
		for _, order := range []string{"asc", "desc"} {
			t.Run(tc.column+"/"+order, func(t *testing.T) {
				var records []exploreTeamHistoryRecord
				for _, season := range seasons {
					records = append(records, exploreTeamHistoryRecord{exploreTeamRecord: season.Teams[0], Season: season.Season, Active: season.Active})
				}
				sortExploreTeamHistory(records, tc.column, order)
				var years []string
				for _, record := range records {
					years = append(years, record.Season)
				}
				want := tc.ascending
				if order == "desc" {
					want = tc.descending
				}
				if got := strings.Join(years, ","); got != want {
					t.Fatalf("got %s, want %s", got, want)
				}
			})
		}
	}
	if seasons[0].Season != "2026" || seasons[0].Teams[0].Values[0].Actual != low {
		t.Fatal("sorting changed the shared chart data")
	}
}
