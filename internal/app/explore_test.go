package app

import (
	"encoding/json"
	"fmt"
	"html"
	"net/http"
	"net/http/httptest"
	"net/url"
	"reflect"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/history"
)

func TestExploreRegularSeasonFinalityWhileSourceScopeIsActive(t *testing.T) {
	for _, tc := range []struct {
		name      string
		inventory cache.InventoryCompleteness
		pending   bool
		active    bool
	}{
		{name: "final before playoffs", inventory: cache.InventoryCompletenessComplete},
		{name: "pending fixture", inventory: cache.InventoryCompletenessComplete, pending: true, active: true},
		{name: "unverified inventory", inventory: cache.InventoryCompletenessUnknown, active: true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			archive := testArchive(t, map[string]archiveState{
				"2026": {Lifecycle: cache.SourceScopeActive, Inventory: tc.inventory},
			})
			archive[0].Data = completeCatalogSeasonData()
			// Equal points, with distinct goal differences from best at
			// team-14 down to last at alpha.
			for i := range archive[0].Data.Games {
				home := i % len(archive[0].Data.Teams)
				archive[0].Data.Games[i].HomeScore.Int64 = int64(1 + home*(home+1)/2)
			}
			teamPlayed := 30
			if tc.pending {
				archive[0].Data.Games[0].Status = fixtures.PreMatchStatus
				teamPlayed--
			}
			code, body := getPage(t, archive, "/explore/match-by-match/alpha-co-script-alert-1-script?season=2026")
			if code != http.StatusOK {
				t.Fatalf("status = %d", code)
			}
			status := "2026 regular season"
			if tc.active {
				status += " · In progress"
			}
			requireExact(t, body, "[data-trend-season-summary]", fmt.Sprintf("%s · %d played", status, teamPlayed))

			for _, id := range []string{"explore-data", "explore-team-data", "explore-home-data", "explore-parity-data"} {
				var records []struct {
					Season string
					Active bool
				}
				payload := archivePayload(t, archive, "/explore/match-by-match/alpha-co-script-alert-1-script", body, id)
				if err := json.Unmarshal([]byte(payload), &records); err != nil {
					t.Fatalf("%s: %v", id, err)
				}
				if len(records) != 1 || records[0].Season != "2026" || records[0].Active != tc.active {
					t.Errorf("%s = %+v, want 2026 with active=%v", id, records, tc.active)
				}
			}
			if tc.active {
				if payload := archivePayload(t, archive, "/explore/match-by-match/alpha-co-script-alert-1-script", body, "explore-threshold-data"); strings.Contains(payload, `"2026"`) {
					t.Error("2026 thresholds are available before the regular season is verified complete")
				}
				return
			}

			code, body = getPage(t, archive, "/explore/playoff-thresholds?threshold-season=2026")
			if code != http.StatusOK {
				t.Fatalf("2026 thresholds status = %d", code)
			}
			requireElements(t, body, `[data-threshold-season] option[value="2026"][selected]`)
			requireText(t, body, `[data-threshold-detail="2026"] h3`, "8 playoff teams", "no byes")
			for outcome, team := range map[string]string{"shield": "Team 14", "home": "Team 11", "playoffs": "Team 07"} {
				selector := fmt.Sprintf(`[data-threshold-table-rows] tr[data-season="2026"][data-outcome="%s"]`, outcome)
				requireAttr(t, body, selector, "data-team", team)
				requireAttr(t, body, selector, "data-ppg", "1.5")
			}
		})
	}
}

func TestExploreUsesOneSnapshotAndPreservesMissingXG(t *testing.T) {
	for _, path := range []string{"/explore", "/nwsl-season/explore/scoring-trend?metric=gap", "/nwsl-season/explore/goal-distribution", "/explore/scoring-table", "/nwsl-season/explore/rankings/alpha", "/nwsl-season/explore", "/nwsl-season/explore?display=gap", "/nwsl-season/explore?display=scatter", "/nwsl-season/explore/season-by-season/alpha"} {
		t.Run(path, func(t *testing.T) {
			store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
				"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 19},
				"2026": {Lifecycle: cache.SourceScopeActive, Goals: 2, XGCovered: 20},
			})}
			response := httptest.NewRecorder()
			NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
			body := response.Body.String()
			if response.Code != http.StatusOK || store.archiveCalls != 1 || store.seasonCalls != 0 {
				t.Fatalf("status=%d reads=%d/%d body=%s", response.Code, store.archiveCalls, store.seasonCalls, body)
			}
			for _, want := range []string{`<h1>Explore</h1>`, `data-panel="trend"`, `data-panel="distribution"`, `data-panel="table"`, `data-chart="trend"`, `data-chart="distribution"`, `data-team-scatter-logos checked`, `name="metric" value="gap"><span>Goals − xG</span>`, `static/explore.js?v=`, `static/vendor/chart.js-4.5.1/chart.umd.min.js?v=`} {
				if !strings.Contains(body, want) {
					t.Errorf("missing %q", want)
				}
			}
			data, found := explorePayload(t, NewHandler(store), path, body, "explore-data"), true
			var records []exploreChartRecord
			if !found || json.Unmarshal([]byte(data), &records) != nil || len(records) != 2 {
				t.Fatalf("invalid chart payload: %s", data)
			}
			if records[0].Season != "2025" || records[0].XG != nil || records[0].Gap != nil || records[0].Active || records[0].Goals == nil || *records[0].Goals != 3 || records[1].XG == nil || records[1].Gap == nil || !records[1].Active {
				t.Fatalf("chart payload changed missing-xG or goal semantics: %+v", records)
			}
			if *records[1].Gap != *records[1].Goals-*records[1].XG {
				t.Fatalf("chart gap does not match goals minus xG: %+v", records[1])
			}
			for _, record := range records {
				count := 0
				for _, bin := range record.Bins {
					count += bin
				}
				if count != record.Played {
					t.Errorf("%s distribution counts %d != matches %d", record.Season, count, record.Played)
				}
			}
			data = explorePayload(t, NewHandler(store), path, body, "explore-team-data")
			var seasons []exploreTeamSeason
			if !found || json.Unmarshal([]byte(data), &seasons) != nil || len(seasons) != 2 {
				t.Fatalf("invalid team payload: %s", data)
			}
			if seasons[0].Season != "2026" || len(seasons[0].Teams) != 2 || len(seasons[1].Teams) != 2 {
				t.Fatalf("unexpected team seasons: %+v", seasons)
			}
			for _, row := range seasons[0].Teams {
				if row.Played != 20 || row.XGCovered != 20 || row.Values[0].Actual != 1 || row.Values[1].Actual != 1 || row.Values[2].Actual != 0 {
					t.Fatalf("team rates: %+v", row)
				}
				for _, value := range row.Values[:3] {
					if value.Expected == nil {
						t.Fatal("complete xG missing")
					}
				}
			}
			for _, row := range seasons[1].Teams {
				for _, value := range row.Values[:3] {
					if value.Expected != nil {
						t.Fatal("partial xG presented as full-season rate")
					}
				}
			}
			for _, label := range []string{"Standings", "Matches", "Schedule difficulty", "Clinching scenarios", "Forecast lab", "Explore"} {
				if !strings.Contains(body, ">"+label+"</a>") {
					t.Errorf("missing main-site navigation %q", label)
				}
			}
			internalPath, _ := stripBasePath(strings.Split(path, "?")[0])
			if !strings.Contains(body, `href="`+relativeURL(internalPath, "/explore")+`" aria-current="page">Explore</a>`) {
				t.Error("Explore is not the active navigation item")
			}
			for _, unwanted := range []string{"Current season", "data-close", "data-year-button", "data-readout", "data-bin=", "Inventory verified", "Inventory unverified", "No regular season", "selected-season-heading", "About this data"} {
				if strings.Contains(body, unwanted) {
					t.Errorf("unexpected %q", unwanted)
				}
			}
		})
	}
}

func TestExploreDistributionValuesMatchEligibleChartSeasons(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2019": {Lifecycle: cache.SourceScopeCompleted, Inventory: cache.InventoryCompletenessIncomplete, Goals: 0},
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
		"2026": {Lifecycle: cache.SourceScopeActive, Goals: 4},
	})}
	response := httptest.NewRecorder()
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/goal-distribution", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status = %d: %s", response.Code, response.Body.String())
	}
	_, values, found := strings.Cut(response.Body.String(), `<details class="explore-context-details" data-distribution-values>`)
	values, _, _ = strings.Cut(values, `</details>`)
	if !found || !strings.Contains(values, `<summary><span data-basis-only="all">Table: all 2 seasons</span>`) || !strings.Contains(values, `<table class="explore-table explore-distribution-table">`) || !strings.Contains(values, `<caption><span>Count (share of matches).</span></caption>`) {
		t.Fatalf("server-rendered distribution values missing: %s", values)
	}
	for _, row := range []string{
		`<tr data-matches="20" data-basis-only="all"><th scope="row" data-value="2025">2025</th><td data-value="20">20</td><td data-value="0">0 (0.0%)</td><td data-value="0">0 (0.0%)</td><td data-value="0">0 (0.0%)</td><td data-value="20">20 (100.0%)</td><td data-value="0">0 (0.0%)</td></tr>`,
		`<tr data-matches="20" data-basis-only="all"><th scope="row" data-value="2026">2026</th><td data-value="20">20</td><td data-value="0">0 (0.0%)</td><td data-value="0">0 (0.0%)</td><td data-value="0">0 (0.0%)</td><td data-value="0">0 (0.0%)</td><td data-value="20">20 (100.0%)</td></tr>`,
	} {
		if !strings.Contains(values, row) {
			t.Errorf("missing distribution row %q", row)
		}
	}
	if strings.Contains(values, `data-value="2019"`) {
		t.Error("ineligible season appears in distribution values")
	}
}

func TestExploreNavigationGroupsViewsByScope(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
		"2026": {Lifecycle: cache.SourceScopeActive, Goals: 4},
	})}
	groups := map[string]string{"league": "League trends", "teams": "Compare teams", "profile": "Team profile"}
	for _, tc := range []struct{ query, group, current string }{
		{"/explore", "teams", `data-team-display="chart" aria-current="page">Actual vs expected</a>`},
		{"/explore/2025", "teams", `data-team-display="chart" aria-current="page">Actual vs expected</a>`},
		{"/explore/scoring-trend", "league", `data-view-choice="trend" aria-current="page">Scoring trend</a>`},
		{"/explore/goal-distribution", "league", `data-view-choice="distribution" aria-current="page">Goal distribution</a>`},
		{"/explore/home-advantage", "league", `data-view-choice="home-advantage" aria-current="page">Home advantage</a>`},
		{"/explore/parity", "league", `data-view-choice="parity" aria-current="page">Parity</a>`},
		{"/explore/scoring-table", "league", `data-view-choice="table" aria-current="page">Scoring table</a>`},
		{"/explore/rankings", "profile", `data-view-choice="team-rankings" aria-current="page">Rankings</a>`},
		{"/explore/match-by-match", "profile", `data-view-choice="season-trend" aria-current="page">Match by match</a>`},
		{"/explore/season-by-season", "profile", `data-view-choice="team-history" aria-current="page">Season by season</a>`},
	} {
		response := httptest.NewRecorder()
		NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, tc.query, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status = %d", tc.query, response.Code)
		}
		body := response.Body.String()
		if !strings.Contains(body, tc.current) {
			t.Errorf("%s: missing current view %q", tc.query, tc.current)
		}
		view, _ := exploreViewFor(attr(find(t, body, "[data-explore]")[0], "data-view"))
		title := "<title>" + html.EscapeString(view.DocumentTitle) + "</title>"
		if tc.query == "/explore/2025" {
			title = "<title>" + html.EscapeString(documentTitle(fmt.Sprintf(view.SeasonTitle, "2025"))) + "</title>"
		}
		if !strings.Contains(body, title) {
			t.Errorf("%s: missing view title %q", tc.query, title)
		}
		for group, label := range groups {
			current := strings.Contains(body, `data-group-choice="`+group+`" aria-current="page">`+label+`</a>`)
			hidden := strings.Contains(body, `data-group-views="`+group+`" aria-label="`+label+` views" hidden>`)
			if current != (group == tc.group) || hidden != (group != tc.group) {
				t.Errorf("%s: group %s current=%t hidden=%t", tc.query, group, current, hidden)
			}
		}
	}
	response := httptest.NewRecorder()
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore", nil))
	body := response.Body.String()
	links := []string{
		`<a href="explore" data-group-choice="teams" aria-current="page">Compare teams</a>`,
		`<a href="explore/rankings" data-group-choice="profile">Team profile</a>`,
		`<a href="explore/scoring-trend" data-group-choice="league">League trends</a>`,
	}
	previous := -1
	for _, link := range links {
		index := strings.Index(body, link)
		if index < 0 || index < previous {
			t.Fatalf("group links must run from this season to league history; missing or out of order: %q", link)
		}
		previous = index
	}
}

func TestExploreRouteValidation(t *testing.T) {
	handler := NewHandler(&archiveHTTPStore{})
	for _, tc := range []struct {
		path     string
		status   int
		location string
	}{
		{"/explore/", http.StatusSeeOther, "../explore"},
		{"/explore/unknown", http.StatusNotFound, ""},
		{"/explore/teams", http.StatusNotFound, ""},
		{"/explore/1900", http.StatusNotFound, ""},
		{"/explore/scoring-trend/2025", http.StatusNotFound, ""},
		{"/explore?view=bad&season=1900&measure=bad", http.StatusOK, ""},
	} {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, tc.path, nil))
		if response.Code != tc.status || response.Header().Get("Location") != tc.location {
			t.Errorf("%s: status=%d location=%q", tc.path, response.Code, response.Header().Get("Location"))
		}
	}
}

func TestExploreTeamTableSortsUnroundedValuesAndKeepsMissingLast(t *testing.T) {
	a, b, zero := 1.0004, 1.0001, 0.0
	rows := []exploreTeamRecord{
		{ID: "a", Name: "Alpha", Played: 4, Values: [4]exploreTeamValues{{Actual: 2, Expected: &a}}},
		{ID: "c", Name: "Missing", Played: 3, Values: [4]exploreTeamValues{{Actual: 3}}},
		{ID: "b", Name: "Bravo", Played: 2, Values: [4]exploreTeamValues{{Actual: 2, Expected: &b}}},
		{ID: "d", Name: "Zero", Played: 1, Values: [4]exploreTeamValues{{Actual: 0, Expected: &zero}}},
	}
	for _, tc := range []struct{ column, order, want string }{
		{"for-gap", "desc", "badc"}, {"for-gap", "asc", "dabc"},
		{"for-expected", "asc", "dbac"}, {"for-expected", "desc", "abdc"},
		{"for-actual", "desc", "cabd"}, {"played", "desc", "acbd"},
		{"name", "asc", "abcd"}, {"name", "desc", "dcba"},
	} {
		t.Run(tc.column+"/"+tc.order, func(t *testing.T) {
			copyRows := slices.Clone(rows)
			sortExploreTeams(copyRows, tc.column, tc.order)
			var got string
			for _, row := range copyRows {
				got += row.ID
			}
			if got != tc.want {
				t.Fatalf("got %s, want %s", got, tc.want)
			}
		})
	}
}

func TestExploreTeamTotalSortUsesTotalsAndKeepsMissingLast(t *testing.T) {
	x1, x2 := 1.0, 4.5
	t1, t2 := 1.0, 45.0
	rows := []exploreTeamRecord{
		{ID: "a", Name: "Alpha", Played: 1, Values: [4]exploreTeamValues{{}, {}, {}, {Actual: 2, Expected: &x1}}, Totals: [4]exploreTeamValues{{}, {}, {}, {Actual: 2, Expected: &t1}}},
		{ID: "b", Name: "Bravo", Played: 10, Values: [4]exploreTeamValues{{}, {}, {}, {Actual: 5, Expected: &x2}}, Totals: [4]exploreTeamValues{{}, {}, {}, {Actual: 50, Expected: &t2}}},
		{ID: "c", Name: "Charlie", Played: 2, Values: [4]exploreTeamValues{{}, {}, {}, {Actual: 3}}, Totals: [4]exploreTeamValues{{}, {}, {}, {Actual: 6}}},
	}
	for _, tc := range []struct{ units, order, want string }{
		{"per-match", "desc", "abc"},
		{"total", "desc", "bac"},
		{"total", "asc", "abc"},
	} {
		copyRows := slices.Clone(rows)
		sortExploreTeams(copyRows, "points-gap", tc.order, tc.units)
		got := ""
		for _, row := range copyRows {
			got += row.ID
		}
		if got != tc.want {
			t.Errorf("%s/%s sorted %s, want %s", tc.units, tc.order, got, tc.want)
		}
	}
}

func TestExploreUnifiedTableDefaults(t *testing.T) {
	archive := testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20},
	})
	summaries, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	page, err := exploreTeams(url.Values{}, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	if page.TeamMeasure != "difference" {
		t.Fatal("chart does not default to goal differential")
	}
	if page.TeamSort != "difference-gap" || len(page.TeamColumns) != 14 || len(page.TeamRows) != 2 {
		t.Fatalf("unexpected unified table: %+v", page)
	}
	want := []exploreTeamRowValues{
		{Actual: "1.00", Expected: "-1.00", Gap: "+2.00"},
		{Actual: "2.00", Expected: "0.00", Gap: "+2.00"},
		{Actual: "1.00", Expected: "1.00", Gap: "+0.00"},
		{Actual: "3.00", Expected: "Unavailable", Gap: "Unavailable"},
	}
	if page.TeamRows[0].Team.ID != "bravo" || !reflect.DeepEqual(page.TeamRows[0].Values, want) {
		t.Fatalf("incorrect table group values: %+v", page.TeamRows[0])
	}
}

func TestLinkExploreTeamMatchesReferencesSharedFixtures(t *testing.T) {
	data := exploreHeadToHeadPayload{Fixtures: []exploreHeadToHeadFixture{{ID: "m1"}, {ID: "m2"}}}
	seasons := []exploreTeamSeason{{Teams: []exploreTeamRecord{
		{ID: "home", Matches: []exploreMatchRecord{{ID: "m2", Venue: "Home", Opponents: &exploreOpponentFactors{Scored: 1.1, Allowed: 0.9, ExpectedPoints: 1.5}}, {ID: "m1", Venue: "Away"}}},
		{ID: "away", Matches: []exploreMatchRecord{{ID: "m2", Venue: "Away", Opponents: &exploreOpponentFactors{Scored: 0.8, Allowed: 1.2, ExpectedPoints: 1.3}}}},
	}}}
	if err := linkExploreTeamMatches(seasons, &data); err != nil {
		t.Fatal(err)
	}
	if got := seasons[0].Teams[0].MatchRefs; !slices.Equal(got, []int{1, 0}) {
		t.Errorf("home refs = %v, want [1 0]", got)
	}
	if got, want := data.Fixtures[1].Opponents, (&[2][3]float64{{1.1, 0.9, 1.5}, {0.8, 1.2, 1.3}}); got == nil || *got != *want {
		t.Errorf("fixture opponents = %v, want %v", got, want)
	}
	if data.Fixtures[0].Opponents != nil {
		t.Errorf("unadjusted fixture opponents = %v, want none", data.Fixtures[0].Opponents)
	}
	payload, err := json.Marshal(seasons[0].Teams[0])
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(payload), `"matches":[1,0]`) {
		t.Errorf("team payload = %s, want match indexes", payload)
	}

	seasons[0].Teams[0].Matches = append(seasons[0].Teams[0].Matches, exploreMatchRecord{ID: "missing"})
	if err := linkExploreTeamMatches(seasons, &data); err == nil {
		t.Error("missing fixture linked without error")
	}
}

func TestTableLabel(t *testing.T) {
	for _, test := range []struct {
		rows       int
		noun, want string
	}{
		{1, "season", "Table: 1 season"},
		{10, "season", "Table: all 10 seasons"},
		{28, "match", "Table: all 28 matches"},
		{116, "team-season", "Table: all 116 team-seasons"},
	} {
		if got := tableLabel(test.rows, test.noun); got != test.want {
			t.Errorf("tableLabel(%d, %q) = %q, want %q", test.rows, test.noun, got, test.want)
		}
	}
}

func TestExploreThresholdsLeaveGapsForTiesWhileSourceScopeIsActive(t *testing.T) {
	archive := testArchive(t, map[string]archiveState{
		"2026": {Lifecycle: cache.SourceScopeActive, Inventory: cache.InventoryCompletenessComplete},
	})
	// Every team has the same record, so no rank is determined by results.
	archive[0].Data = completeCatalogSeasonData()
	code, body := getPage(t, archive, "/explore/playoff-thresholds?threshold-season=2026")
	if code != http.StatusOK {
		t.Fatalf("status = %d", code)
	}
	requireText(t, body, `[data-threshold-detail="2026"]`, "Tied finishing order remains ambiguous")
	if rows := find(t, body, `[data-threshold-table-rows] tr[data-season="2026"]`); len(rows) != 0 {
		t.Errorf("tied season published %d cutoff rows, want gaps", len(rows))
	}
}

// Each Explore page's output depends only on its path: a query string
// changes nothing, so every variant is the same page as the path alone. The
// page is its own canonical page, links each view's page plainly, and has no
// nofollow links.
func TestExplorePagesIgnoreTheQuery(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
		"2026": {Lifecycle: cache.SourceScopeActive, Goals: 4},
	})}
	render := func(t *testing.T, handler http.Handler, target string) string {
		t.Helper()
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status = %d", target, response.Code)
		}
		return response.Body.String()
	}
	canonical := regexp.MustCompile(`<link rel="canonical" href="([^"]*)">`)
	query := "?view=parity&display=table&team-sort=name&season=2025&team=alpha&opponent=bravo&penalties=exclude&threshold-season=2025&measure=points&h2h-series=both&trend-view=points&distribution-bin=3&bogus=1&penalties=bogus"
	for _, tc := range []struct{ path, canonical string }{
		{"/explore", "explore"},
		{"/explore/2025", "2025"},
		{"/explore/head-to-head", "head-to-head"},
		{"/explore/head-to-head/alpha/bravo", "bravo"},
		{"/explore/playoff-thresholds", "playoff-thresholds"},
		{"/explore/parity", "parity"},
		{"/explore/team-seasons", "team-seasons"},
		{"/explore/match-by-match", "match-by-match"},
		{"/explore/match-by-match/alpha/2025", "2025"},
	} {
		body := render(t, NewHandler(store), tc.path)
		if varied := render(t, NewHandler(store), tc.path+query); varied != body {
			t.Errorf("%s: the query changed the page", tc.path)
		}
		if match := canonical.FindStringSubmatch(body); match == nil || match[1] != tc.canonical {
			t.Errorf("%s: canonical = %v, want href %q", tc.path, match, tc.canonical)
		}
		if strings.Contains(body, `rel="nofollow"`) {
			t.Errorf("%s: renders a nofollow link", tc.path)
		}
		for _, group := range exploreViewGroups {
			for _, view := range group.Views {
				if strings.Count(tc.path, "/") > 3 && view.TeamSegments > 0 {
					continue // A team's page links the team's page in each team view.
				}
				if href := relativeURL(tc.path, exploreViewPath(view)); !strings.Contains(body, `href="`+href+`"`) {
					t.Errorf("%s: no plain link to %s (%q)", tc.path, exploreViewPath(view), href)
				}
			}
		}
	}

	public := NewHandlerWithOptions(store, Options{PublicURL: "https://example.test/"})
	if match := canonical.FindStringSubmatch(render(t, public, "/explore/parity?season=2025")); match == nil || match[1] != "https://example.test/explore/parity" {
		t.Errorf("canonical with a public URL = %v, want https://example.test/explore/parity", match)
	}
}
