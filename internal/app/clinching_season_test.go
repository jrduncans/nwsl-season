package app

import (
	"database/sql"
	"net/http"
	"net/http/httptest"
	"reflect"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// seasonEndData leaves two matchdays: future-4 then future-5.
func seasonEndData(remaining int) cache.SeasonData {
	data := testSeasonData()
	data.FixtureSnapshotID = "snapshot"
	for i := range data.Games {
		if data.Games[i].Status == "PreMatch" && i <= len(data.Games)-1-remaining {
			data.Games[i].Status = standings.CompletedStatus
			data.Games[i].HomeScore = sql.NullInt64{Int64: 1, Valid: true}
			data.Games[i].AwayScore = sql.NullInt64{Int64: 1, Valid: true}
		}
	}
	return data
}

// clinchingResponse requests the clinching page at suffix, the path after
// /clinching. A suffix with a query goes to the scenario endpoint, as the
// page's script sends it.
func clinchingResponse(store fullFakeStore, suffix string) *httptest.ResponseRecorder {
	response := httptest.NewRecorder()
	request := httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/clinching"+suffix, nil)
	if strings.Contains(suffix, "?") {
		request = sameOriginRequest(scenarioAPIPrefix + "/seasons/2026/regular-season/clinching" + suffix)
	}
	NewHandlerWithOptions(store, Options{CurrentSeason: "2026", Location: time.UTC}).ServeHTTP(response, request)
	return response
}

func getClinching(t *testing.T, store fullFakeStore, suffix string) string {
	t.Helper()
	response := clinchingResponse(store, suffix)
	if response.Code != http.StatusOK {
		t.Fatalf("%s: status = %d: %s", suffix, response.Code, response.Body.String())
	}
	return response.Body.String()
}

func TestClinchingSummaryStatesEverySharedRequirementOnce(t *testing.T) {
	shared := []scenarioRequirement{
		{GameID: "a", Mask: 1},
		{GameID: "b", Mask: 2},
		{GameID: "e", Mask: 3},
	}
	paths := [][]scenarioRequirement{
		append(append([]scenarioRequirement{}, shared...), scenarioRequirement{GameID: "c", Mask: 1}),
		append(append([]scenarioRequirement{}, shared...), scenarioRequirement{GameID: "d", Mask: 4}),
	}
	summary := factorRequirements(paths, 2)
	if len(summary.Conditions) != len(shared) || len(summary.Alternatives) != 2 {
		t.Fatalf("shared conditions should occupy one level: %+v", summary)
	}
	for _, branch := range summary.Alternatives {
		if len(branch.Conditions) != 1 || len(branch.Alternatives) != 0 {
			t.Fatalf("only the differing result belongs in an alternative: %+v", branch)
		}
	}
	if !reflect.DeepEqual(uniqueConjunctions(summary.Combinations()), uniqueConjunctions(paths)) {
		t.Fatal("factoring changed the represented scenarios")
	}
}

func TestClinchingGroupsMergeIdenticalTwoMatchResultsIntoAPointsTotal(t *testing.T) {
	// WAS clinches with any result but two losses; then it needs CHA to win.
	teams := map[string]string{"was": "WAS", "kc": "KC", "chi": "CHI", "cha": "CHA", "den": "DEN"}
	games := map[string]cache.Game{
		"a": {HomeTeamID: "kc", AwayTeamID: "was", KickoffUTC: "2026-10-25T21:00:00Z"},
		"b": {HomeTeamID: "was", AwayTeamID: "chi", KickoffUTC: "2026-11-01T22:00:00Z"},
		"h": {HomeTeamID: "cha", AwayTeamID: "den", KickoffUTC: "2026-11-01T22:00:00Z"},
	}
	c := testScenarioCondition
	clauses := []scenarios.Clause{
		testScenarioClause(c("a", 6)),
		testScenarioClause(c("a", 1), c("b", 3)),
		testScenarioClause(c("a", 1), c("b", 4), c("h", 1)),
	}
	groups := clinchingGroupViews(clauses, "was", teams, games)
	if len(groups) != 2 || partsText(groups[0].HeadingParts) != "Earn 1+ points (at KC, vs CHI)" || len(groups[0].Summary.Combinations()) != 1 || len(groups[0].Summary.Combinations()[0]) != 0 {
		t.Fatalf("groups = %+v", groups)
	}
	assertScenarioCoverage(t, clauses, groups, games, true)
}

func TestRemovedClinchingPagesAreNotFound(t *testing.T) {
	store := clinchingSeasonStore(t, 26)
	for _, suffix := range []string{"/rest-of-season", "/seeding", "/seeding/kansas-city-current", "/seeding/kansas-city-current/3", "/kansas-city-current/3"} {
		if response := clinchingResponse(store, suffix); response.Code != http.StatusNotFound {
			t.Errorf("%s: status %d, want 404", suffix, response.Code)
		}
	}
}

func TestHeavyClinchingRendersAreLimited(t *testing.T) {
	t.Parallel()
	page := func(store fullFakeStore) (*Application, func(string) *httptest.ResponseRecorder) {
		application := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, renderWait: 20 * time.Millisecond})
		for range cap(application.app.clinchingRenders.slots) {
			application.app.clinchingRenders.slots <- struct{}{}
		}
		return application, func(suffix string) *httptest.ResponseRecorder {
			request := httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/clinching"+suffix, nil)
			if strings.Contains(suffix, "?") {
				request = sameOriginRequest(scenarioAPIPrefix + "/seasons/2026/regular-season/clinching" + suffix)
			}
			response := httptest.NewRecorder()
			application.ServeHTTP(response, request)
			return response
		}
	}
	requireBusy := func(name string, response *httptest.ResponseRecorder) {
		t.Helper()
		if response.Code != http.StatusServiceUnavailable || response.Header().Get("Retry-After") == "" || response.Header().Get("Cache-Control") != cacheControlNoStore {
			t.Fatalf("%s with every slot busy: status %d, Retry-After %q, Cache-Control %q", name, response.Code, response.Header().Get("Retry-After"), response.Header().Get("Cache-Control"))
		}
	}

	_, decisionDay := page(clinchingSeasonStore(t, 27))
	requireBusy("decision day", decisionDay(""))

	application, get := page(clinchingSeasonStore(t, 26))
	requireBusy("team page", get("/kansas-city-current"))
	if response := get(""); response.Code != http.StatusOK {
		t.Fatalf("matchday with every slot busy: status %d, want 200", response.Code)
	}
	// A refused request is refused without waiting for a slot.
	for suffix, want := range map[string]int{
		"/unknown":                           http.StatusNotFound,
		"/kansas-city-current?p=no-game%3Ah": http.StatusConflict,
		"/kansas-city-current?p=no-game%3Ax": http.StatusBadRequest,
		"/kansas-city-current?finish=1":      http.StatusBadRequest,
	} {
		if response := get(suffix); response.Code != want {
			t.Errorf("%s with every slot busy: status %d, want %d", suffix, response.Code, want)
		}
	}
	<-application.app.clinchingRenders.slots
	if response := get("/kansas-city-current"); response.Code != http.StatusOK {
		t.Fatalf("team page with a free slot: status %d", response.Code)
	}
	if got := len(application.app.clinchingRenders.slots); got != cap(application.app.clinchingRenders.slots)-1 {
		t.Fatalf("busy slots after the render = %d, want the slot released", got)
	}
}
