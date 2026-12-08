package app

import (
	"context"
	"database/sql"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

func playoffResponse(store handoffStore, target string) *httptest.ResponseRecorder {
	response := httptest.NewRecorder()
	NewHandlerWithOptions(store, Options{ForecastIterations: 40, Location: time.UTC}).ServeHTTP(response, sameOriginRequest(target))
	return response
}

func TestPlayoffsForecastAvailabilityAndRegularRedirect(t *testing.T) {
	regular := resolvedHandoffSeason()
	store := handoffStore{regular: regular}
	base := "/seasons/2026/regular-season/forecast"
	// The browser keeps the fragment, the scenario, across the redirect.
	for _, tc := range []struct{ path, want string }{
		{"", "../playoffs/forecast"},
		{"/current-pace-v1", "../../playoffs/forecast/current-pace-v1"},
	} {
		response := playoffResponse(store, base+tc.path)
		// Temporary: once the playoffs are decided it redirects to the
		// Regular Season page instead.
		if response.Code != http.StatusTemporaryRedirect || response.Header().Get("Location") != tc.want {
			t.Fatalf("redirect = %d %q, want %q", response.Code, response.Header().Get("Location"), tc.want)
		}
	}
	response := playoffResponse(store, "/api/seasons/2026/regular-season/forecast/current-pace-v1?p=old%3Ah")
	if response.Code != http.StatusConflict || !strings.Contains(response.Body.String(), "out of date") {
		t.Fatalf("stale = %d %s", response.Code, response.Body.String())
	}
	response = playoffResponse(store, "/seasons/2026/playoffs/forecast")
	if response.Code != http.StatusOK {
		t.Fatalf("playoff forecast = %d: %s", response.Code, response.Body.String())
	}
	requireExact(t, response.Body.String(), `nav a[aria-current=page]`, "Forecast lab")
	requireElements(t, response.Body.String(), ".playoffs-forecast-table", ".playoffs-heatmap", "#playoff-selection")
	var headings []string
	for _, n := range find(t, response.Body.String(), ".playoffs-forecast-table thead th") {
		headings = append(headings, text(n))
	}
	// Rounds read outward from Champion.
	if want := []string{"Team", "Champion", "Reach final", "Reach semifinal"}; !slices.Equal(headings, want) {
		t.Fatalf("headings = %q, want %q", headings, want)
	}
	// The Champion card keeps its connector without repeating its heading.
	requireElements(t, response.Body.String(), `[data-bracket-node="champion"] [data-bracket-source="final"]`)
	forbidText(t, response.Body.String(), ".playoff-forecast-bracket", "Winner of Final")
	if got := len(find(t, response.Body.String(), ".playoffs-forecast-table tbody tr")); got != 8 {
		t.Fatalf("qualifiers=%d", got)
	}
	body := handoffResponse(t, store, "/seasons/2026/regular-season")
	forbidText(t, body, "nav", "Forecast lab")
	body = handoffResponse(t, store, "/seasons/2026/playoffs")
	requireText(t, body, "nav", "Playoffs", "Matches", "Forecast lab", "Explore")
	store.regular.Games[0].Status = fixtures.PreMatchStatus
	response = playoffResponse(store, "/seasons/2026/playoffs/forecast")
	if response.Code != http.StatusNotFound {
		t.Fatalf("early playoffs = %d", response.Code)
	}
	requireRedirect(t, playoffResponse(store, "/seasons/2025/playoffs/forecast"), "/seasons/2025/playoffs/forecast", http.StatusPermanentRedirect, "/seasons/2025/playoffs")
}

func TestPlayoffsForecastScenariosAndStaleness(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	seeds := playoffSeedsFrom("2026", store.regular)
	state := forecaststate.State{ModelID: "current-pace-v1"}
	state = state.WithPlayoffWinner("quarterfinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[8], Winner: seeds.Seeds[8]})
	target := forecastScenarioURL("2026", "playoffs", state)
	response := playoffResponse(store, target)
	if response.Code != http.StatusOK {
		t.Fatalf("scenario = %d %s", response.Code, response.Body.String())
	}
	requireText(t, response.Body.String(), ".forecast-assumptions", "Quarterfinal 1: "+playoffTeamName(store.regular, seeds.Seeds[8])+" advances")
	requireText(t, response.Body.String(), ".playoffs-forecast-table", "Out in quarterfinal", "Through")
	// The chosen winner remains but its opponent changes.
	changed := state.WithPlayoffWinner("quarterfinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[2], Away: seeds.Seeds[8], Winner: seeds.Seeds[8]})
	response = playoffResponse(store, forecastScenarioURL("2026", "playoffs", changed))
	if response.Code != http.StatusConflict {
		t.Fatalf("changed participant was not stale: %d", response.Code)
	}
	store.playoffs.Games = []cache.Game{forecastPlayoffGame(seeds, "played", 1, 8, true)}
	response = playoffResponse(store, target)
	if response.Code != http.StatusConflict || !strings.Contains(response.Body.String(), "out of date") {
		t.Fatalf("recorded result was not stale: %d", response.Code)
	}
}

func TestPlayoffsForecastSettledAndWithheld(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	seeds := playoffSeedsFrom("2026", store.regular)
	for _, pair := range [][2]int{{1, 8}, {4, 5}, {2, 7}, {3, 6}, {1, 4}, {2, 3}, {1, 2}} {
		game := forecastPlayoffGame(seeds, fmt.Sprintf("game-%d", len(store.playoffs.Games)), pair[0], pair[1], true)
		game.KickoffUTC = fmt.Sprintf("2026-11-%02dT20:00:00Z", len(store.playoffs.Games)+1)
		store.playoffs.Games = append(store.playoffs.Games, game)
	}
	// A decided championship retires both Forecast Labs: each redirects
	// permanently to its own stage page, and the open page's scenario
	// request is out of date so it reloads into the redirect.
	for _, tc := range []struct{ path, want string }{
		{"/seasons/2026/playoffs/forecast", "/seasons/2026/playoffs"},
		{"/seasons/2026/playoffs/forecast/current-pace-v1", "/seasons/2026/playoffs"},
		{"/seasons/2026/regular-season/forecast", "/seasons/2026/regular-season"},
	} {
		requireRedirect(t, playoffResponse(store, tc.path), tc.path, http.StatusPermanentRedirect, tc.want)
	}
	response := playoffResponse(store, "/api/seasons/2026/playoffs/forecast/current-pace-v1?c=results-poisson-home-two-seasons-v1")
	if response.Code != http.StatusConflict {
		t.Fatalf("settled scenario=%d %s", response.Code, response.Body.String())
	}
	body := handoffResponse(t, store, "/seasons/2026/playoffs")
	forbidText(t, body, "nav", "Forecast lab")
	requireText(t, body, "nav", "Results")
	store.playoffs.Games = store.playoffs.Games[:2]
	store.playoffs.Games[1].AwayScore = store.playoffs.Games[1].HomeScore

	response = playoffResponse(store, "/seasons/2026/playoffs/forecast")
	if response.Code != http.StatusOK {
		t.Fatal(response.Body.String())
	}
	requireText(t, response.Body.String(), ".data-warning", "withheld")
	requireText(t, response.Body.String(), ".playoffs-forecast-table", "Out")
	forbidText(t, response.Body.String(), ".playoffs-forecast-table", "%")
}

func TestPlayoffsForecastRowsSortAndBoundExtremes(t *testing.T) {
	data := resolvedHandoffSeason()
	seeds := playoffSeedsFrom("2026", data)
	state := &simulation.Postseason{Seeds: seeds.Seeds, Slots: map[string]simulation.PostseasonMatch{}}
	entry, _ := competition.Lookup("2026", "Playoffs")
	result := simulation.Result{}
	for seed := 1; seed <= 8; seed++ {
		var team simulation.TeamResult
		for _, candidate := range data.Teams {
			if candidate.ID == seeds.Seeds[seed] {
				team.Team = candidate
			}
		}
		team.ChampionshipProbability = .2
		team.RoundReach = map[string]float64{"semifinals": 1, "final": 0}
		if seed == 1 {
			team.ChampionshipProbability = 1
		}
		if seed == 7 || seed == 8 {
			team.ChampionshipEliminated = true
			team.EliminatedRound = "quarterfinals"
			if seed == 8 {
				team.EliminatedRound = "semifinals"
				team.ReachedRounds = map[string]bool{"semifinals": true}
			}
		}
		result.Teams = append(result.Teams, team)
	}
	page := playoffsForecastView(forecastPage{Season: "2026"}, data, state, *entry.BracketFormat, result, nil)
	if page.PlayoffRows[0].Champion != ">99.9%" || page.PlayoffRows[0].Rounds[1] != ">99.9%" {
		t.Fatalf("unproven extreme: %+v", page.PlayoffRows[0])
	}
	// Columns run Reach final, then Reach semifinal.
	if page.PlayoffRows[6].Rounds[1] != "Through" || page.PlayoffRows[6].Rounds[0] != "Out in semifinal" {
		t.Fatalf("settled rounds: %+v", page.PlayoffRows[6])
	}
	if page.PlayoffRows[6].Seed != 8 || page.PlayoffRows[7].Seed != 7 {
		t.Fatalf("elimination order=%+v", page.PlayoffRows)
	}
}

func TestPlayoffForecastBaselineReusesWarmCache(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	app := NewApplication(store, Options{ForecastIterations: 10})
	if err := app.PrecacheForecasts(context.Background()); err != nil {
		t.Fatal(err)
	}
	before := app.app.forecasts.cache.len()
	response := httptest.NewRecorder()
	app.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/playoffs/forecast", nil))
	// The baseline is warm. Only By match's conditional runs are new: one per
	// possible winner of each unplayed quarterfinal.
	if added := app.app.forecasts.cache.len() - before; response.Code != http.StatusOK || added != 8 {
		t.Fatalf("baseline cache miss: %d, %d -> %d", response.Code, before, app.app.forecasts.cache.len())
	}
	before = app.app.forecasts.cache.len()
	response = httptest.NewRecorder()
	app.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/playoffs/forecast", nil))
	if response.Code != http.StatusOK || app.app.forecasts.cache.len() != before {
		t.Fatalf("conditional runs not cached: %d, %d -> %d", response.Code, before, app.app.forecasts.cache.len())
	}
}

func TestPlayoffForecastUnresolvedSeedsWithholdsPercentages(t *testing.T) {
	response := playoffResponse(handoffStore{regular: completeCatalogSeasonData()}, "/seasons/2026/playoffs/forecast")
	if response.Code != http.StatusOK {
		t.Fatal(response.Body.String())
	}
	requireText(t, response.Body.String(), ".data-warning", "final playoff seeds are unresolved")
	forbidText(t, response.Body.String(), ".playoffs-forecast-table", "%")
}

// Keep malformed score coverage alongside the page's conservative withholding.
func TestPlayoffForecastMissingResultWithholds(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	seeds := playoffSeedsFrom("2026", store.regular)
	game := forecastPlayoffGame(seeds, "missing", 1, 8, true)
	game.HomeScore = sql.NullInt64{}
	store.playoffs.Games = []cache.Game{game}
	response := playoffResponse(store, "/seasons/2026/playoffs/forecast")
	requireText(t, response.Body.String(), ".data-warning", "withheld")
}

func TestWithheldPlayoffForecastOrdersRecordedEliminations(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	seeds := playoffSeedsFrom("2026", store.regular)
	for i, pair := range [][2]int{{1, 8}, {4, 5}, {2, 7}, {3, 6}, {1, 4}, {2, 3}} {
		game := forecastPlayoffGame(seeds, fmt.Sprintf("known-%d", i), pair[0], pair[1], true)
		game.KickoffUTC = fmt.Sprintf("2026-11-%02dT20:00:00Z", i+1)
		store.playoffs.Games = append(store.playoffs.Games, game)
	}
	store.status.LastAttempt = &cache.SyncRun{Outcome: "failure"}
	state, err := (&application{store: store}).forecastPostseason(context.Background(), "2026", store.regular, 8)
	if err != nil || state.EliminatedRounds[seeds.Seeds[3]] != "semifinals" {
		t.Fatalf("recorded round lost: %+v, %v", state, err)
	}
	result := simulation.Result{}
	for _, team := range store.regular.Teams {
		result.Teams = append(result.Teams, simulation.TeamResult{Team: team})
	}
	entry, _ := competition.Lookup("2026", "Playoffs")
	page := playoffsForecastView(forecastPage{Season: "2026"}, store.regular, state, *entry.BracketFormat, result, nil)
	if page.PlayoffRows[2].Seed != 3 || page.PlayoffRows[3].Seed != 4 || page.PlayoffRows[4].Seed != 5 {
		t.Fatalf("withheld order: %+v", page.PlayoffRows)
	}
}

// The season picker on Forecast lab keeps the forecast page only for seasons
// that have one; other seasons link to their stage page, so neither visitors
// nor crawlers follow it to a 404.
func TestForecastSeasonPickerLinksOnlyToServedForecasts(t *testing.T) {
	for _, tc := range []struct {
		name, path string
		response   func() *httptest.ResponseRecorder
	}{
		{"regular season", "/seasons/2026/regular-season/forecast", func() *httptest.ResponseRecorder {
			response := httptest.NewRecorder()
			NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{Rules: testRules(30), ForecastIterations: 20, Location: time.UTC}).ServeHTTP(response, sameOriginRequest("/seasons/2026/regular-season/forecast"))
			return response
		}},
		{"playoffs", "/seasons/2026/playoffs/forecast", func() *httptest.ResponseRecorder {
			return playoffResponse(handoffStore{regular: resolvedHandoffSeason()}, "/seasons/2026/playoffs/forecast")
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			response := tc.response()
			if response.Code != http.StatusOK {
				t.Fatalf("status = %d: %s", response.Code, response.Body.String())
			}
			destinations := find(t, response.Body.String(), "[data-season-destination]")
			if len(destinations) < 2 {
				t.Fatalf("season destinations = %d, want several", len(destinations))
			}
			for _, n := range destinations {
				season, href := attr(n, "data-season-destination"), attr(n, "href")
				if season == "2026" {
					if href != "forecast" {
						t.Errorf("2026 destination = %q, want forecast", href)
					}
					continue
				}
				if strings.Contains(href, "forecast") {
					t.Errorf("%s destination = %q links to a forecast it has none of", season, href)
				}
			}
		})
	}
}

// requireRedirect checks that response, to a request for from, redirects with
// status to the site path want.
func requireRedirect(t *testing.T, response *httptest.ResponseRecorder, from string, status int, want string) {
	t.Helper()
	location := response.Header().Get("Location")
	if strings.HasPrefix(location, "/") {
		t.Errorf("%s: redirect %q is not relative", from, location)
	}
	base, _ := url.Parse("https://example.test" + from)
	target, err := base.Parse(location)
	if response.Code != status || err != nil || target.Path != want {
		t.Errorf("%s: redirect = %d %q, want %d to %s", from, response.Code, location, status, want)
	}
}

// archiveHandoffStore serves handoffStore's 2026 Regular Season through the
// archive that Explore reads.
type archiveHandoffStore struct{ handoffStore }

func (s archiveHandoffStore) HistoricalRegularSeasons(context.Context) ([]cache.HistoricalSeason, error) {
	entry, _ := competition.Lookup("2026", "Regular Season")
	return []cache.HistoricalSeason{{Entry: entry, Data: s.regular}}, nil
}

// Once the Regular Season's forecast moves to the Playoffs, Explore drops its
// link, like the stage pages, instead of linking a redirect.
func TestExploreNavigationFollowsPlayoffsForecast(t *testing.T) {
	store := archiveHandoffStore{handoffStore{regular: resolvedHandoffSeason()}}
	response := httptest.NewRecorder()
	NewHandlerWithOptions(store, Options{CurrentSeason: "2026", Location: time.UTC}).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("explore = %d: %s", response.Code, response.Body.String())
	}
	requireText(t, response.Body.String(), "nav", "Explore")
	forbidText(t, response.Body.String(), "nav", "Forecast lab")
}
