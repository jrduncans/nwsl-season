package app

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/forecast"
	"github.com/jrduncans/nwsl-season/internal/forecaststate"
	"github.com/jrduncans/nwsl-season/internal/simulation"
)

const playoffsForecastPage = "/seasons/2026/playoffs/forecast"

// linkedPlayoffsLab is the playoff data file the page links: its path and contents.
func linkedPlayoffsLab(t *testing.T, handler http.Handler) (string, []byte) {
	t.Helper()
	page := fetch(t, handler, playoffsForecastPage)
	link := regexp.MustCompile(`data-scenario-data="(forecast/data/lab\.[0-9a-f]{12}\.json)"`).FindStringSubmatch(page.Body.String())
	if link == nil {
		t.Fatalf("status %d, and no versioned data file linked: %s", page.Code, page.Body.String())
	}
	path := "/seasons/2026/playoffs/" + link[1]
	file := fetch(t, handler, path)
	if file.Code != http.StatusOK || file.Header().Get("Content-Type") != "application/json" || !strings.Contains(file.Header().Get("Cache-Control"), "immutable") {
		t.Fatalf("data file: status %d, headers %v", file.Code, file.Header())
	}
	return path, file.Body.Bytes()
}

func assertPlayoffsBrowserMatchesServer(t *testing.T, handler http.Handler, lab []byte, target, model, comparison string, assumed []string) {
	t.Helper()
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, sameOriginRequest(target))
	server := drawnRoot(t, response)
	browser, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
		Lab: lab, Model: model, Comparison: comparison, Assumed: assumed,
	})
	if err != nil {
		t.Fatalf("%s: browser draw failed: %v", target, err)
	}
	if strings.TrimSpace(browser) != strings.TrimSpace(server) {
		at := 0
		for at < min(len(browser), len(server)) && browser[at] == server[at] {
			at++
		}
		t.Errorf("%s: mismatch at byte %d:\nbrowser: %q\nserver:  %q", target, at,
			browser[at:min(at+250, len(browser))], server[at:min(at+250, len(server))])
	}
}

func assertPlayoffsBrowserRefusesLikeServer(t *testing.T, handler http.Handler, lab []byte, model, query string, request engine.PlayoffsForecastRequest) {
	t.Helper()
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, sameOriginRequest("/api"+playoffsForecastPage+"?"+query))
	if response.Code != http.StatusBadRequest && response.Code != http.StatusConflict {
		t.Fatalf("endpoint %q answered %d: %s", query, response.Code, response.Body.String())
	}
	request.Lab, request.Model = lab, model
	_, err := engine.DrawPlayoffsForecast(context.Background(), request)
	if want := strings.TrimSpace(response.Body.String()); err == nil || err.Error() != want {
		t.Errorf("query %q: browser says %v, server says %q", query, err, want)
	}
}

// A browser has only the playoff data file and the engine. From those it must
// draw exactly what the server does across active and withheld playoff states.
func TestPlayoffsBrowsersDrawWhatTheServerDraws(t *testing.T) {
	standard := forecast.Default().Model.Info().ID
	other := forecast.Catalog()[0].Model.Info().ID
	regular := resolvedHandoffSeason()
	seeds := playoffSeedsFrom("2026", regular)

	t.Run("waiting", func(t *testing.T) {
		store := handoffStore{regular: regular}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
		_, lab := linkedPlayoffsLab(t, app)
		qf1 := forecaststate.State{}.WithPlayoffWinner("quarterfinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[8], Winner: seeds.Seeds[8]}).Values()[0]
		qf2 := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[4], Away: seeds.Seeds[5], Winner: seeds.Seeds[4]}).Values()[0]
		for name, tc := range map[string]struct {
			target     string
			model      string
			comparison string
			assumed    []string
		}{
			"baseline":           {target: playoffsForecastPage, model: standard},
			"another model":      {target: playoffsForecastPage + "/" + other, model: other},
			"comparison":         {target: "/api" + playoffsForecastPage + "?c=" + other, model: standard, comparison: other},
			"assumed winner":     {target: "/api" + playoffsForecastPage + "?p=" + url.QueryEscape(qf1), model: standard, assumed: []string{qf1}},
			"two winners":        {target: "/api" + playoffsForecastPage + "?p=" + url.QueryEscape(qf1) + "&p=" + url.QueryEscape(qf2), model: standard, assumed: []string{qf1, qf2}},
			"both, another page": {target: "/api" + playoffsForecastPage + "/" + other + "?c=" + standard + "&p=" + url.QueryEscape(qf1), model: other, comparison: standard, assumed: []string{qf1}},
		} {
			t.Run(name, func(t *testing.T) {
				assertPlayoffsBrowserMatchesServer(t, app, lab, tc.target, tc.model, tc.comparison, tc.assumed)
			})
		}
	})

	t.Run("after quarterfinals", func(t *testing.T) {
		store := handoffStore{regular: regular}
		for i, pair := range [][2]int{{1, 8}, {4, 5}, {2, 7}, {3, 6}} {
			game := forecastPlayoffGame(seeds, fmt.Sprintf("qf-%d", i), pair[0], pair[1], true)
			game.KickoffUTC = fmt.Sprintf("2026-11-%02dT20:00:00Z", i+1)
			store.playoffs.Games = append(store.playoffs.Games, game)
		}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
		_, lab := linkedPlayoffsLab(t, app)
		sf1 := forecaststate.State{}.WithPlayoffWinner("semifinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[4], Winner: seeds.Seeds[4]}).Values()[0]
		assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard, "", nil)
		assertPlayoffsBrowserMatchesServer(t, app, lab, "/api"+playoffsForecastPage+"?c="+other+"&p="+url.QueryEscape(sf1), standard, other, []string{sf1})
	})

	t.Run("withheld unresolved seeds", func(t *testing.T) {
		store := handoffStore{regular: completeCatalogSeasonData()}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
		_, lab := linkedPlayoffsLab(t, app)
		assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard, "", nil)
		assertPlayoffsBrowserMatchesServer(t, app, lab, "/api"+playoffsForecastPage+"?c="+other, standard, other, nil)
	})

	t.Run("withheld failed refresh", func(t *testing.T) {
		store := handoffStore{regular: regular}
		store.playoffs.Games = []cache.Game{forecastPlayoffGame(seeds, "qf-1", 1, 8, true)}
		store.status.LastAttempt = &cache.SyncRun{Outcome: "failure"}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
		_, lab := linkedPlayoffsLab(t, app)
		assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard, "", nil)
		assertPlayoffsBrowserMatchesServer(t, app, lab, "/api"+playoffsForecastPage+"?c="+other, standard, other, nil)
	})
}

// Prove exact HTML and refusal parity against the real playoffs sandbox
// (mise.playoffs.toml / data/playoffs/nwsl-season.sqlite) when present locally.
func TestPlayoffsSandboxBrowsersDrawWhatTheServerDraws(t *testing.T) {
	const source = "../../data/playoffs/nwsl-season.sqlite"
	if _, err := os.Stat(source); os.IsNotExist(err) {
		t.Skip("playoffs sandbox not present")
	}
	dir := t.TempDir()
	root, err := os.OpenRoot(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = root.Close() }()
	src, err := os.Open(source)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = src.Close() }()
	dst, err := root.Create("nwsl-season.sqlite")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := io.Copy(dst, src); err != nil {
		_ = dst.Close()
		t.Fatal(err)
	}
	if err := dst.Close(); err != nil {
		t.Fatal(err)
	}
	db, err := cache.Open(context.Background(), filepath.Join(dir, "nwsl-season.sqlite"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()

	app := NewApplication(db, Options{ForecastIterations: 200, Location: time.UTC, BrowserScenarios: true})
	_, labBytes := linkedPlayoffsLab(t, app)

	var lab engine.PlayoffsLab
	if err := json.Unmarshal(labBytes, &lab); err != nil {
		t.Fatal(err)
	}
	if len(lab.Seeds) == 0 || lab.Warning != "" {
		t.Fatalf("sandbox playoff lab unexpected state: seeds=%d warning=%q", len(lab.Seeds), lab.Warning)
	}

	standard := forecast.Default().Model.Info().ID
	other := "results-poisson-home-two-seasons-v1"
	third := "current-pace-v1"

	// Baseline and another model.
	t.Run("baseline", func(t *testing.T) {
		assertPlayoffsBrowserMatchesServer(t, app, labBytes, playoffsForecastPage, standard, "", nil)
	})
	t.Run("another model", func(t *testing.T) {
		assertPlayoffsBrowserMatchesServer(t, app, labBytes, playoffsForecastPage+"/"+other, other, "", nil)
	})
	t.Run("model comparison", func(t *testing.T) {
		assertPlayoffsBrowserMatchesServer(t, app, labBytes, "/api"+playoffsForecastPage+"?c="+other, standard, other, nil)
	})

	// Extract every option value offered by the server page and verify every
	// assumed winner (including pairs whose home ID > away ID) matches exactly.
	page := fetch(t, app, playoffsForecastPage)
	optionRe := regexp.MustCompile(`<option value="([^"]+)">`)
	matches := optionRe.FindAllStringSubmatch(page.Body.String(), -1)
	var playoffOptions []string
	for _, m := range matches {
		if strings.Count(m[1], ":") == 3 {
			playoffOptions = append(playoffOptions, m[1])
		}
	}
	if len(playoffOptions) == 0 {
		t.Fatal("sandbox page offered no playoff scenario options")
	}
	for _, option := range playoffOptions {
		t.Run("assumed/"+option, func(t *testing.T) {
			query := "p=" + url.QueryEscape(option)
			assertPlayoffsBrowserMatchesServer(t, app, labBytes, "/api"+playoffsForecastPage+"?"+query, standard, "", []string{option})
		})
	}
	// Combined assumed winner + model comparison on a non-default model page.
	t.Run("assumed and comparison", func(t *testing.T) {
		chosen := playoffOptions[0]
		query := "c=" + other + "&p=" + url.QueryEscape(chosen)
		assertPlayoffsBrowserMatchesServer(t, app, labBytes, "/api"+playoffsForecastPage+"/"+third+"?"+query, third, other, []string{chosen})
	})

	// Refusal parity on the sandbox.
	for name, tc := range map[string]struct {
		query   string
		request engine.PlayoffsForecastRequest
	}{
		"unknown slot":   {"p=" + url.QueryEscape("semifinal-1:a:a:b"), engine.PlayoffsForecastRequest{Assumed: []string{"semifinal-1:a:a:b"}}},
		"wrong opponent": {"p=" + url.QueryEscape("quarterfinal-1:x:x:y"), engine.PlayoffsForecastRequest{Assumed: []string{"quarterfinal-1:x:x:y"}}},
		"malformed":      {"p=" + url.QueryEscape("quarterfinal-1:bad"), engine.PlayoffsForecastRequest{Assumed: []string{"quarterfinal-1:bad"}}},
		"unknown model":  {"c=nope", engine.PlayoffsForecastRequest{Comparison: "nope"}},
		"compare self":   {"c=" + standard, engine.PlayoffsForecastRequest{Comparison: standard}},
	} {
		t.Run("refusal/"+name, func(t *testing.T) {
			assertPlayoffsBrowserRefusesLikeServer(t, app, labBytes, standard, tc.query, tc.request)
		})
	}
}

func TestPlayoffsBrowsersRefuseWhatTheServerRefuses(t *testing.T) {
	regular := resolvedHandoffSeason()
	seeds := playoffSeedsFrom("2026", regular)
	store := handoffStore{regular: regular}
	// Record quarterfinal-1 so we can also test a played match refusal.
	store.playoffs.Games = []cache.Game{forecastPlayoffGame(seeds, "qf-1", 1, 8, true)}
	app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
	_, lab := linkedPlayoffsLab(t, app)
	standard := forecast.Default().Model.Info().ID

	playedQF1 := forecaststate.State{}.WithPlayoffWinner("quarterfinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[8], Winner: seeds.Seeds[8]}).Values()[0]
	wrongPair := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[5], Winner: seeds.Seeds[5]}).Values()[0]
	qf2A := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[4], Away: seeds.Seeds[5], Winner: seeds.Seeds[4]}).Values()[0]
	qf2B := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[4], Away: seeds.Seeds[5], Winner: seeds.Seeds[5]}).Values()[0]

	thirteen := make([]string, 13)
	thirteenQuery := make([]string, 13)
	for i := range thirteen {
		thirteen[i] = fmt.Sprintf("s%02d:a:a:b", i)
		thirteenQuery[i] = "p=" + url.QueryEscape(thirteen[i])
	}

	for name, tc := range map[string]struct {
		query   string
		request engine.PlayoffsForecastRequest
	}{
		"played match":      {"p=" + url.QueryEscape(playedQF1), engine.PlayoffsForecastRequest{Assumed: []string{playedQF1}}},
		"wrong opponent":    {"p=" + url.QueryEscape(wrongPair), engine.PlayoffsForecastRequest{Assumed: []string{wrongPair}}},
		"unopened slot":     {"p=" + url.QueryEscape("semifinal-1:a:a:b"), engine.PlayoffsForecastRequest{Assumed: []string{"semifinal-1:a:a:b"}}},
		"unknown slot":      {"p=" + url.QueryEscape("nope:a:a:b"), engine.PlayoffsForecastRequest{Assumed: []string{"nope:a:a:b"}}},
		"malformed":         {"p=" + url.QueryEscape("quarterfinal-2:only-two"), engine.PlayoffsForecastRequest{Assumed: []string{"quarterfinal-2:only-two"}}},
		"winner not inpair": {"p=" + url.QueryEscape("quarterfinal-2:c:a:b"), engine.PlayoffsForecastRequest{Assumed: []string{"quarterfinal-2:c:a:b"}}},
		"duplicate slot":    {"p=" + url.QueryEscape(qf2A) + "&p=" + url.QueryEscape(qf2B), engine.PlayoffsForecastRequest{Assumed: []string{qf2A, qf2B}}},
		"unknown model":     {"c=nope", engine.PlayoffsForecastRequest{Comparison: "nope"}},
		"itself":            {"c=" + standard, engine.PlayoffsForecastRequest{Comparison: standard}},
		"too many results":  {strings.Join(thirteenQuery, "&"), engine.PlayoffsForecastRequest{Assumed: thirteen}},
	} {
		t.Run(name, func(t *testing.T) {
			assertPlayoffsBrowserRefusesLikeServer(t, app, lab, standard, tc.query, tc.request)
		})
	}

	t.Run("withheld page refuses assumptions", func(t *testing.T) {
		withheldStore := handoffStore{regular: completeCatalogSeasonData()}
		withheldApp := NewApplication(withheldStore, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
		_, withheldLab := linkedPlayoffsLab(t, withheldApp)
		assertPlayoffsBrowserRefusesLikeServer(t, withheldApp, withheldLab, standard, "p="+url.QueryEscape(qf2A), engine.PlayoffsForecastRequest{Assumed: []string{qf2A}})
	})
}

func TestPlayoffsForecastLabFileVersionsAndBrowserAttrs(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
	path, _ := linkedPlayoffsLab(t, app)

	// Old version redirects to current; unversioned serves no-cache.
	old := fetch(t, app, "/seasons/2026/playoffs/forecast/data/lab.0123456789ab.json")
	if location := old.Header().Get("Location"); old.Code != http.StatusTemporaryRedirect || !strings.HasSuffix(path, "/"+location) {
		t.Errorf("old version answered %d with Location %q, want redirect to %s", old.Code, location, path)
	}
	if plain := fetch(t, app, "/seasons/2026/playoffs/forecast/data/lab.json"); plain.Code != http.StatusOK || plain.Header().Get("Cache-Control") != "no-cache" {
		t.Errorf("unversioned answered %d with Cache-Control %q", plain.Code, plain.Header().Get("Cache-Control"))
	}
	// Regular-season lab file is 404 once playoffs forecast takes over, and
	// historical seasons have no playoff lab file.
	for _, missing := range []string{
		"/seasons/2026/regular-season/forecast/data/lab.json",
		"/seasons/2026/playoffs/forecast/data/other.json",
		"/seasons/2025/playoffs/forecast/data/lab.json",
	} {
		if resp := fetch(t, app, missing); resp.Code != http.StatusNotFound {
			t.Errorf("%s answered %d, want 404", missing, resp.Code)
		}
	}

	// Browser attributes are present only when BrowserScenarios is enabled.
	on := fetch(t, app, playoffsForecastPage)
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-model", forecast.Default().Model.Info().ID)
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-kind", "playoffs")
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-worker", staticURL(playoffsForecastPage, scenarioWorkerFile))
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-engine", staticURL(playoffsForecastPage, engineFile))

	offApp := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: false})
	off := fetch(t, offApp, playoffsForecastPage)
	requireElements(t, off.Body.String(), "[data-scenario-root]")
	forbidElements(t, off.Body.String(), "[data-scenario-worker]")

	// Decided championship retires the playoff data file too.
	seeds := playoffSeedsFrom("2026", store.regular)
	for i, pair := range [][2]int{{1, 8}, {4, 5}, {2, 7}, {3, 6}, {1, 4}, {2, 3}, {1, 2}} {
		game := forecastPlayoffGame(seeds, fmt.Sprintf("done-%d", i), pair[0], pair[1], true)
		game.KickoffUTC = fmt.Sprintf("2026-11-%02dT20:00:00Z", i+1)
		store.playoffs.Games = append(store.playoffs.Games, game)
	}
	settled := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC, BrowserScenarios: true})
	if resp := fetch(t, settled, "/seasons/2026/playoffs/forecast/data/lab.json"); resp.Code != http.StatusNotFound {
		t.Errorf("settled playoffs data file answered %d, want 404", resp.Code)
	}
}

func TestPlayoffsForecastLabEscapesNames(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	app := NewApplication(store, Options{ForecastIterations: 20, Location: time.UTC, BrowserScenarios: true})
	_, encoded := linkedPlayoffsLab(t, app)
	var lab engine.PlayoffsLab
	if err := json.Unmarshal(encoded, &lab); err != nil {
		t.Fatal(err)
	}
	lab.Teams[lab.Seeds[0]].Name = `<script>"it's"`
	encoded, err := json.Marshal(lab)
	if err != nil {
		t.Fatal(err)
	}
	html, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{Lab: encoded, Model: lab.Models[0].ID})
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(html, "<script") || strings.Contains(html, `"it`) || strings.Contains(html, "it's") {
		t.Errorf("a team name is not escaped: %s", html)
	}
}
