package app

import (
	"database/sql"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/clinching"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/scenarios"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

// clinchingSeasonStore serves the real 2026 season with the matches from
// matchday firstPending on still to play, the first of them next.
func clinchingSeasonStore(t *testing.T, firstPending int) fullFakeStore {
	t.Helper()
	body, err := os.ReadFile("../../testdata/season-2026.json")
	if err != nil {
		t.Fatal(err)
	}
	var file struct {
		Teams []struct{ ID, Name, Abbreviation string }
		Games []struct {
			ID, Home, Away string
			HomeScore      int64  `json:"home_score"`
			AwayScore      int64  `json:"away_score"`
			Matchday       int64  `json:"matchday"`
			Kickoff        string `json:"kickoff_utc"`
		}
	}
	if err := json.Unmarshal(body, &file); err != nil {
		t.Fatal(err)
	}
	data := cache.SeasonData{FixtureSnapshotID: "real-season"}
	for _, team := range file.Teams {
		data.Teams = append(data.Teams, standings.Team{ID: team.ID, Name: team.Name, Abbreviation: team.Abbreviation})
	}
	next := []string{}
	for _, game := range file.Games {
		g := cache.Game{ASAID: game.ID, Season: "2026", Stage: "Regular Season", KickoffUTC: game.Kickoff, HomeTeamID: game.Home, AwayTeamID: game.Away, Matchday: sql.NullInt64{Int64: game.Matchday, Valid: true}, Status: standings.CompletedStatus}
		if game.Matchday < int64(firstPending) {
			g.HomeScore, g.AwayScore = sql.NullInt64{Int64: game.HomeScore, Valid: true}, sql.NullInt64{Int64: game.AwayScore, Valid: true}
		} else {
			g.Status = simulation.RemainingStatus
			if game.Matchday == int64(firstPending) {
				next = append(next, game.ID)
			}
		}
		data.Games = append(data.Games, g)
	}
	slate := scenarios.Slate{State: scenarios.SlateReady, StartsAtUTC: time.Date(2026, 10, 24, 0, 0, 0, 0, time.UTC), FixtureIDs: next}
	results := []cache.ScenarioResult{}
	for _, team := range data.Teams {
		out := slices.Contains([]string{"ORL", "HOU", "BOS", "BAY", "LOU", "CHI"}, team.Abbreviation)
		results = append(results, cache.ScenarioResult{TeamID: team.ID, Achievement: competition.AchievementPlayoffs, TopK: 8, AlreadyEliminated: out})
	}
	return fullFakeStore{season: data, scenario: cache.ScenarioSnapshot{Run: cache.ScenarioRun{Slate: slate}, Results: results}}
}

func TestClinchingTeamPage(t *testing.T) {
	t.Parallel()
	store := clinchingSeasonStore(t, 26)
	page := getClinching(t, store, "/kansas-city-current")
	requireExact(t, page, "h1", "How Kansas City Current can finish")
	requireText(t, page, "main", "Kansas City Current can’t win the Shield.", "Home playoff game", "Possible finishes", "Finishes 3rd if WAS draws or loses vs CHI", "Too many ways to list.")
	requireText(t, page, `.site-nav [aria-current="true"]`, "Clinching")

	front := getClinching(t, store, "")
	// The control opens the first team in the table.
	requireAttr(t, front, `.clinching-view-controls input[value="team"]`, "data-path", "clinching/gotham-fc")
	forbidElements(t, front, "#clinching-team")
	requireText(t, page, "#clinching-team option[selected]", "Kansas City Current")
	forbidText(t, page, "#clinching-team", "Orlando Pride")
	out := getClinching(t, store, "/orlando-pride")
	requireText(t, out, "#clinching-team option[selected]", "Orlando Pride")
	requireText(t, out, "main", "Orlando Pride can’t make the playoffs.")
	forbidRaw(t, out, "Possible finishes", "Home playoff game")
	for suffix, want := range map[string]int{
		"/unknown":                              http.StatusNotFound,
		"/kansas-city-current?p=no-game%3Ah":    http.StatusConflict,
		"/kansas-city-current?p=9vQ2GgwmMK%3Ah": http.StatusConflict,
		"/kansas-city-current?finish=1":         http.StatusBadRequest,
	} {
		if response := clinchingResponse(store, suffix); response.Code != want {
			t.Errorf("%s: status %d, want %d", suffix, response.Code, want)
		}
	}
}

func TestClinchingTeamPageWithAssumedResults(t *testing.T) {
	t.Parallel()
	store := clinchingSeasonStore(t, 26)
	kc, query := "", ""
	for _, team := range store.season.Teams {
		if team.Abbreviation == "KC" {
			kc = team.ID
		}
	}
	for _, game := range store.season.Games {
		if game.Status != simulation.RemainingStatus || game.Matchday.Int64 != 26 {
			continue
		}
		switch kc {
		case game.HomeTeamID:
			query = game.ASAID + "%3Ah"
		case game.AwayTeamID:
			query = game.ASAID + "%3Aa"
		}
	}
	body := getClinching(t, store, "/kansas-city-current?p="+query)
	requireText(t, body, "[data-scenario-root]", "Assuming: KC wins vs WAS", "Kansas City Current will have clinched a playoff spot with these assumptions.")
	if strings.Contains(body, "<!doctype") {
		t.Error("the endpoint returned a whole page")
	}
}

// On decision day the matchday is the rest of the season, so the front page
// shows each contender's full answers, including those tiebreaks decide.
func TestClinchingFrontPageOnDecisionDay(t *testing.T) {
	t.Parallel()
	body := getClinching(t, clinchingSeasonStore(t, 27), "")
	requireText(t, body, ".clinching-opportunity", "San Diego Wave FC", "Clinches if NJY loses vs UTA", "Win or draw vs CHI", "Utah Royals FC", "KC loses at LOU, and its margin and UTA’s add up to 7 or more")
	forbidText(t, body, ".clinching-opportunity", "Misses out", "chance", "Still in it")
	// Seattle loses a tiebreak to Denver, which points alone don't show.
	requireText(t, body, ".clinching-opportunity-elimination", "Eliminated if any of: NC wins vs DEN DEN wins at NC")
	forbidElements(t, body, ".clinching-entry-no-help")

	// The page never reads stored clauses here, so the background batch doesn't
	// search for them (scenarios.Slate.DecisionDay).
	store := clinchingSeasonStore(t, 27)
	for i := range store.scenario.Results {
		if result := &store.scenario.Results[i]; !result.AlreadyEliminated {
			result.CanClinch, result.Clauses = true, []scenarios.Clause{{}}
			result.CanBeEliminated, result.EliminationClauses = true, []scenarios.Clause{{}}
		}
	}
	if getClinching(t, store, "") != body {
		t.Error("stored clauses changed the decision-day page")
	}
}

// The page has one mode until a matchday can settle something, then two, and a
// team's page says how many wins clinch until its full scenarios exist.
func TestClinchingStagesOfTheSeason(t *testing.T) {
	t.Parallel()
	store := clinchingSeasonStore(t, 23)
	ids := map[string]string{}
	for _, team := range store.season.Teams {
		ids[team.Abbreviation] = team.ID
	}
	wins := func(team string, achievement competition.AchievementID, topK, n int) cache.QualificationStatus {
		path := clinching.NoHelpPath{State: clinching.NoHelpImpossible}
		if n > 0 {
			path.State = clinching.NoHelpGuaranteed
			for _, game := range store.season.Games {
				if len(path.FixtureIDs) < n && game.Status == simulation.RemainingStatus && (game.HomeTeamID == ids[team] || game.AwayTeamID == ids[team]) {
					path.FixtureIDs = append(path.FixtureIDs, game.ASAID)
				}
			}
		}
		return cache.QualificationStatus{TeamID: ids[team], Achievement: achievement, TopK: topK, Status: clinching.NotClinched, NoHelp: path}
	}
	store.qualification = cache.QualificationSnapshot{Statuses: []cache.QualificationStatus{
		wins("KC", competition.AchievementShield, 1, 0), wins("KC", competition.AchievementHomePlayoff, 4, 0), wins("KC", competition.AchievementPlayoffs, 8, 4),
		wins("NJY", competition.AchievementShield, 1, 4),
	}}
	results := store.scenario.Results
	for i := range results {
		results[i].AlreadyEliminated = false
	}
	early := getClinching(t, store, "")
	requireExact(t, early, "main h2", "Clinch without help")
	requireText(t, early, ".clinching-entry-no-help", "Clinches a playoff spot by winning its next 4 matches")
	forbidElements(t, early, ".clinching-view-controls")
	if got := clinchingResponse(store, "/kansas-city-current").Code; got != http.StatusNotFound {
		t.Errorf("team page before anything can be settled: status %d, want 404", got)
	}

	for i := range results {
		results[i].AlreadyEliminated = results[i].TeamID == ids["CHI"]
		if results[i].TeamID == ids["BAY"] {
			results[i].CanBeEliminated, results[i].EliminationClauses = true, []scenarios.Clause{{}}
		}
	}
	front := getClinching(t, store, "")
	requireText(t, front, ".clinching-view-controls", "This matchday", "Team finishes")
	forbidElements(t, front, ".clinching-entry-no-help")
	if got := len(find(t, front, "article.clinching-opportunity")); got != 1 {
		t.Errorf("entries = %d, want only Bay", got)
	}
	requireText(t, front, ".clinching-entries-end", "Chicago Stars FC")
	page := getClinching(t, store, "/kansas-city-current")
	requireText(t, page, "main", "Can’t clinch by winning alone.", "Clinches by winning its next 4 matches", "chance")
	requireAttr(t, page, `.clinching-view-controls input[checked]`, "value", clinchingViewTeam)
	forbidElements(t, page, "[data-scenario-controls]")
	requireText(t, getClinching(t, store, "/chicago-stars"), "main", "Chicago Stars FC can’t make the playoffs.")
}

func TestClinchingTeamPageSurvivesNoForecast(t *testing.T) {
	t.Parallel()
	options := Options{CurrentSeason: "2026", Location: time.UTC}
	executor := newForecastExecutor(1, time.Second)
	executor.slots <- struct{}{}
	response := httptest.NewRecorder()
	newApplicationWithForecastExecutor(clinchingSeasonStore(t, 26), options, executor).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/clinching/kansas-city-current", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status %d", response.Code)
	}
	requireText(t, response.Body.String(), "main", "Chances are unavailable right now.", "Finishes 3rd if")
}
