package app

import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
)

func contextTestTeam(id, name string, scored, allowed float64, xg ...float64) exploreTeamRecord {
	team := exploreTeamRecord{ID: id, Name: name, Played: 20, Values: [4]exploreTeamValues{{Actual: scored}, {Actual: allowed}, {Actual: scored - allowed}}}
	if len(xg) == 2 {
		difference := xg[0] - xg[1]
		team.Values[0].Expected, team.Values[1].Expected, team.Values[2].Expected = &xg[0], &xg[1], &difference
	}
	return team
}

func TestExploreContextRecordsKeepHoldersTiesAndExcludeActiveSeasons(t *testing.T) {
	seasons := []exploreTeamSeason{
		{Season: "2026", Active: true, Teams: []exploreTeamRecord{contextTestTeam("a", "New name", 10, 0, 12, 0)}},
		{Season: "2025", Teams: []exploreTeamRecord{contextTestTeam("a", "New name", 2, 1, 3, 1), contextTestTeam("b", "Beta", 2, 4, 2, 4), contextTestTeam("c", "Gamma", 1, 1)}},
		{Season: "2024"},
		{Season: "2019", Teams: []exploreTeamRecord{contextTestTeam("a", "Old name", 2, 2, 0, 1), contextTestTeam("d", "Delta", 0, 3, 2, 1)}},
	}
	metrics := exploreTeamContext(seasons)
	goals, xg := metrics[0].Goals, metrics[0].XG
	if goals.High.Value != 2 || goals.Low.Value != 0 || goals.Since != "2019" || len(goals.High.Holders) != 3 {
		t.Fatalf("completed records or ties lost: %+v / %+v", goals.High, goals.Low)
	}
	last := goals.High.Holders[2]
	if last.ID != "a" || last.Name != "Old name" || last.Season != "2019" || last.Played != 20 {
		t.Fatalf("record did not retain season identity and count: %+v", last)
	}
	if goals.Seasons[0].High.Value != 10 || !goals.Seasons[0].Active || len(goals.Seasons[1].High.Holders) != 2 || goals.Seasons[2].High != nil {
		t.Fatalf("active, tied, or absent season bounds: %+v", goals.Seasons)
	}
	if !xg.Partial || xg.Seasons[1].High != nil || xg.Seasons[1].Low != nil || xg.Seasons[1].Covered != 2 || xg.Seasons[1].Teams != 3 {
		t.Fatalf("partial xG presented as league range: %+v", xg)
	}
	if xg.High.Value != 2 || xg.Low.Value != 0 || xg.Low.Holders[0].Name != "Old name" || xg.Seasons[0].High.Value != 12 {
		t.Fatalf("xG records lost valid zero, coverage, or active exclusion: %+v", xg)
	}
	if metrics[1].Goals.High.Value != 4 || metrics[1].Goals.Low.Value != 1 || metrics[2].Goals.High.Value != 1 || metrics[2].Goals.Low.Value != -3 || metrics[2].XG.Low.Value != -1 {
		t.Fatal("allowed or signed differential extrema used the wrong measure")
	}
	if len(seasons[1].Teams) != 3 || seasons[0].Teams[0].Values[0].Actual != 10 {
		t.Fatal("context changed shared team data")
	}
}

func TestExploreContextComparesBeforeRoundingAndHandlesNoRecords(t *testing.T) {
	metrics := exploreTeamContext([]exploreTeamSeason{{Season: "2025", Teams: []exploreTeamRecord{
		contextTestTeam("a", "Alpha", 1.0001, 0), contextTestTeam("b", "Beta", 1.0004, 0),
	}}})
	goals := metrics[0].Goals
	if goals.High.Display != goals.Low.Display || goals.High.Value == goals.Low.Value || len(goals.High.Holders) != 1 || goals.High.Holders[0].ID != "b" || goals.Low.Holders[0].ID != "a" {
		t.Fatalf("rounded rates created a false tie: %+v", goals)
	}
	if metrics[0].XG.High != nil || metrics[0].XG.Low != nil || metrics[0].XG.Since != "" {
		t.Fatal("missing xG invented a record")
	}
	for _, seasons := range [][]exploreTeamSeason{nil, {{Season: "2026", Active: true, Teams: []exploreTeamRecord{contextTestTeam("a", "Alpha", 1, 0, 0, 0)}}}} {
		metrics := exploreTeamContext(seasons)
		for _, metric := range metrics {
			for _, series := range []exploreSeriesContext{metric.Goals, metric.XG} {
				if series.High != nil || series.Low != nil || series.Since != "" {
					t.Fatal("empty or active-only archive invented completed records")
				}
			}
		}
	}
}

func TestExplorePointsContextRequiresCompleteXPointsIndependentlyOfXG(t *testing.T) {
	xa, xb, xc := 1.1, 1.7, 2.2
	team := func(id string, points float64, expected *float64) exploreTeamRecord {
		return exploreTeamRecord{ID: id, Name: id, Played: 3, Values: [4]exploreTeamValues{{Actual: 2}, {Actual: 1}, {Actual: 1}, {Actual: points, Expected: expected}}}
	}
	seasons := []exploreTeamSeason{
		{Season: "2026", Active: true, Teams: []exploreTeamRecord{team("active", 3, &xc)}},
		{Season: "2025", Teams: []exploreTeamRecord{team("alpha", 1, &xa), team("bravo", 2, &xb)}},
		{Season: "2024", Teams: []exploreTeamRecord{team("alpha", 0, &xa), team("bravo", 3, nil)}},
	}
	points := exploreTeamContext(seasons)[3]
	if points.Goals.Label != "Points" || points.XG.Label != "xPoints" || points.Goals.High.Value != 3 || points.Goals.High.Holders[0].Season != "2024" {
		t.Fatalf("actual points records wrong: %+v", points.Goals)
	}
	if !points.XG.Partial || points.XG.Seasons[2].Covered != 1 || points.XG.Seasons[2].High != nil || points.XG.Seasons[2].Low != nil {
		t.Fatalf("partial xPoints produced season range: %+v", points.XG)
	}
	if points.XG.High.Value != xb || points.XG.Low.Value != xa || points.XG.Since != "2025" || points.XG.High.Holders[0].ID != "bravo" {
		t.Fatalf("xPoints records did not use complete covered seasons: %+v", points.XG)
	}
	if points.XG.Seasons[0].High.Value != xc || points.XG.High.Value == xc {
		t.Fatal("active season incorrectly replaced completed xPoints record")
	}
}

func TestExploreContextHTTPUsesSnapshotAndPreservesControls(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2019": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20},
		"2022": {Lifecycle: cache.SourceScopeCompleted, Inventory: cache.InventoryCompletenessIncomplete, Goals: 100},
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20},
		"2026": {Lifecycle: cache.SourceScopeActive, Goals: 10, XGCovered: 19},
	})}
	handler := NewHandler(store)
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/nwsl-season/explore/season-by-season/alpha?measure=against&series=xg&context=on&history-sort=played", nil))
	body := response.Body.String()
	if response.Code != http.StatusOK || store.archiveCalls != 1 || store.seasonCalls != 0 {
		t.Fatalf("status=%d reads=%d/%d", response.Code, store.archiveCalls, store.seasonCalls)
	}
	payload := explorePayload(t, handler, "/nwsl-season/explore/season-by-season/alpha", body, "explore-context-data")
	var metrics [4]exploreMetricContext
	if err := json.Unmarshal([]byte(payload), &metrics); err != nil {
		t.Fatal(err)
	}
	if metrics[0].Goals.High.Value != 2 || len(metrics[0].Goals.High.Holders) != 2 || metrics[0].Goals.Seasons[2].High != nil {
		t.Fatalf("record payload included excluded results or dropped ties: %+v", metrics[0].Goals)
	}
	for _, fragment := range []string{`name="series" value="xg" form="team-history-controls" checked`, `type="checkbox" role="switch" name="context" value="on" form="team-history-controls" data-history-context checked`, `data-history-context-details>`, `explore-context-dot`, `<dt>Rank</dt><dd>`, `data-history-playoff-key hidden`, `<h4>xG allowed</h4>`, `alpha · 2019 · 20 played`, `bravo · 2025 · 20 played`, `context=on`, `series=xg`} {
		if !strings.Contains(body, fragment) {
			t.Errorf("context fallback missing %q", fragment)
		}
	}
	for _, query := range []string{"series=bad", "series=", "series=xg&series=goals", "context=", "context=true", "context=bars", "context=on&context=off", "context=bars&context=on"} {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season?"+query, nil))
		if response.Code != http.StatusBadRequest {
			t.Errorf("%s status=%d, want 400", query, response.Code)
		}
	}
	page, err := exploreTeamHistory(url.Values{"series": {"goals"}, "measure": {"for"}}, nil)
	if err != nil || page.HistoryContext != "off" || len(page.HistoryContextDetails) != 1 || page.HistoryContextDetails[0].Label != "Goals scored" {
		t.Fatalf("context selection disagrees with chart: %+v, %v", page, err)
	}
}

func TestExploreContextDirectURLAndSortLinks(t *testing.T) {
	store := &archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20},
	})}
	handler := NewHandler(store)
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season/alpha?measure=for&series=both&context=on&history-sort=played", nil))
	if response.Code != http.StatusOK || store.archiveCalls != 1 || store.seasonCalls != 0 {
		t.Fatalf("status=%d reads=%d/%d", response.Code, store.archiveCalls, store.seasonCalls)
	}
	body := response.Body.String()
	for _, fragment := range []string{`type="checkbox" role="switch" name="context" value="on" form="team-history-controls" data-history-context checked`, `data-history-context-details>`, `explore-context-dot`, `<dt>Rank</dt><dd>`, `context=on`, `history-sort=played`} {
		if !strings.Contains(body, fragment) {
			t.Errorf("league context direct URL missing %q", fragment)
		}
	}
	page, err := exploreTeamHistory(url.Values{"context": {"on"}}, nil)
	if err != nil || page.HistoryContext != "on" {
		t.Fatalf("context=on URL did not enable league context: %q, %v", page.HistoryContext, err)
	}
	off := httptest.NewRecorder()
	handler.ServeHTTP(off, httptest.NewRequest(http.MethodGet, "/explore/season-by-season/alpha?context=off", nil))
	if off.Code != http.StatusOK || !strings.Contains(off.Body.String(), `type="checkbox" role="switch" name="context" value="on" form="team-history-controls" data-history-context>`) || !strings.Contains(off.Body.String(), `data-history-context-details hidden`) {
		t.Fatalf("context=off did not leave league context unchecked and hidden: status=%d", off.Code)
	}
}

func TestExploreContextDetailsRankSharesTiesAndFavorsLowAllowed(t *testing.T) {
	seasons := []exploreTeamSeason{{Season: "2025", Teams: []exploreTeamRecord{
		contextTestTeam("a", "Alpha", 2, 1, 3, 1), contextTestTeam("b", "Beta", 2, 4, 2, 4), contextTestTeam("c", "Gamma", 1, 1),
	}}, {Season: "2024", Teams: []exploreTeamRecord{contextTestTeam("b", "Beta", 1, 1, 1, 1)}}}
	metrics := exploreTeamContext(seasons)
	for _, test := range []struct {
		series   exploreSeriesContext
		measure  int
		expected bool
		want     map[string]string
	}{
		{metrics[0].Goals, 0, false, map[string]string{"a": "Tied 1st of 3", "b": "Tied 1st of 3", "c": "3rd of 3"}},
		{metrics[1].Goals, 1, false, map[string]string{"a": "Tied 1st of 3", "b": "3rd of 3", "c": "Tied 1st of 3"}},
		{metrics[2].Goals, 2, false, map[string]string{"a": "1st of 3", "b": "3rd of 3", "c": "2nd of 3"}},
		{metrics[0].XG, 0, true, map[string]string{"a": "", "b": "", "c": ""}},
	} {
		for id, want := range test.want {
			details := exploreContextDetailsFor(test.series, seasons, test.measure, test.expected, id)
			if got := details.Seasons[0].Rank; got != want {
				t.Errorf("%s rank for %s = %q, want %q", test.series.Label, id, got, want)
			}
			if details.Seasons[0].Season != "2025" || details.Label != test.series.Label {
				t.Fatal("details lost the shared context")
			}
		}
	}
	if details := exploreContextDetailsFor(metrics[0].Goals, seasons, 0, false, "a"); details.Seasons[1].Rank != "" || details.Seasons[1].High == nil {
		t.Fatalf("absent team ranked: %+v", details.Seasons[1])
	}
}

func TestExplorePlayoffLineUsesCurrentTableForActiveSeasonOnPointsOnly(t *testing.T) {
	line := func(archive []cache.HistoricalSeason, recorded map[string]explorePlayoffLineTeams) (exploreTeamSeason, [4]exploreMetricContext) {
		t.Helper()
		summaries, err := history.SummarizeScoring(archive)
		if err != nil {
			t.Fatal(err)
		}
		teams, err := exploreTeams(nil, summaries, archive, recorded)
		if err != nil {
			t.Fatal(err)
		}
		return teams.TeamSeasons[0], exploreTeamContext(teams.TeamSeasons)
	}
	archive := exploreBenchmarkArchive(t, "2026", true)
	places := archive[0].Entry.PlayoffPlaces
	season, metrics := line(archive, nil)
	want := explorePlayoffLineTeams{Places: places, LastIn: fmt.Sprintf("team-%d", places-1), FirstOut: fmt.Sprintf("team-%d", places)}
	if season.PlayoffLineTeams == nil || *season.PlayoffLineTeams != want {
		t.Fatalf("active line teams = %+v, want %+v", season.PlayoffLineTeams, want)
	}
	drawn := metrics[3].Goals.Seasons[0].PlayoffLine
	var in, out float64
	for _, team := range season.Teams {
		switch team.ID {
		case want.LastIn:
			in = team.Values[3].Actual
		case want.FirstOut:
			out = team.Values[3].Actual
		}
	}
	if drawn == nil || drawn.Value != (in+out)/2 || drawn.Places != places || drawn.LastIn.ID != want.LastIn || drawn.FirstOut.Name != fmt.Sprintf("Team %d", places) {
		t.Fatalf("active line = %+v", drawn)
	}
	if metrics[3].XG.Seasons[0].PlayoffLine != nil || metrics[0].Goals.Seasons[0].PlayoffLine != nil {
		t.Fatal("playoff line drawn outside actual points")
	}
	// Recorded qualifiers win once the season's Playoffs threshold is settled.
	recorded := explorePlayoffLineTeams{Places: places, LastIn: "team-1", FirstOut: "team-2"}
	if season, _ := line(archive, map[string]explorePlayoffLineTeams{"2026": recorded}); *season.PlayoffLineTeams != recorded {
		t.Fatalf("recorded line teams ignored: %+v", season.PlayoffLineTeams)
	}
	// Completed seasons wait for recorded qualifiers, even with a clean table.
	if season, _ := line(exploreBenchmarkArchive(t, "2016", false), nil); season.PlayoffLineTeams != nil {
		t.Fatalf("completed season used the table: %+v", season.PlayoffLineTeams)
	}
	// A points tie at the current place threshold is not settled.
	archive = exploreBenchmarkArchive(t, "2026", true)
	for i := range archive[0].Data.Games {
		archive[0].Data.Games[i].HomeScore.Int64 = 0
	}
	if season, _ := line(archive, nil); season.PlayoffLineTeams != nil {
		t.Fatalf("tied place threshold drew a line: %+v", season.PlayoffLineTeams)
	}
}

func TestExplorePlayoffLinesUseSettledPlayoffsThresholds(t *testing.T) {
	ppg := 1.5
	recorded := []history.Threshold{
		{Label: history.ShieldThreshold, PPG: &ppg, Cutoff: history.ThresholdFinish{ID: "shield"}, Next: history.ThresholdFinish{ID: "second"}},
		{Label: history.PlayoffsThreshold, PPG: &ppg, Cutoff: history.ThresholdFinish{ID: "in"}, Next: history.ThresholdFinish{ID: "out"}},
	}
	lines := explorePlayoffLines([]exploreThresholdRecord{
		{Season: "2024", Playoffs: 8, Values: recorded},
		{Season: "2023", Playoffs: 6, Values: []history.Threshold{{Label: history.PlayoffsThreshold, Reason: "Tied finishing order remains ambiguous"}}},
	})
	if len(lines) != 1 || lines["2024"] != (explorePlayoffLineTeams{Places: 8, LastIn: "in", FirstOut: "out"}) {
		t.Fatalf("lines = %+v", lines)
	}
}

// 2023 ended with three teams on 31 points around the sixth and last place;
// the recorded playoffs settle who was in.
func TestExplorePlayoffLineFollowsRecordedQualifiersOnTiedCut(t *testing.T) {
	handler := NewHandler(&archiveHTTPStore{archive: apptest.Scenario(t, apptest.ScenarioThresholds)})
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/season-by-season?context=on&measure=points&series=goals", nil))
	body := response.Body.String()
	start := strings.Index(body, "<h5>2023</h5>")
	if response.Code != http.StatusOK || start < 0 {
		t.Fatalf("status=%d, 2023 details found=%v", response.Code, start >= 0)
	}
	if !strings.Contains(body, `data-history-playoff-key>`) {
		t.Error("Points with playoff lines hid the Playoff line legend")
	}
	season := body[start:]
	season = season[:strings.Index(season, "</dl>")]
	if !strings.Contains(season, "· 6 places") || !strings.Contains(season, "Last in: NJ/NY Gotham FC") || !strings.Contains(season, "First out: Orlando Pride") {
		t.Fatalf("2023 playoff line = %s", season)
	}
}
