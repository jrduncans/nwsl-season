package app

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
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

func assertPlayoffsBrowserMatchesServer(t *testing.T, handler http.Handler, lab []byte, target, model string) {
	t.Helper()
	response := fetch(t, handler, target)
	server := drawnRoot(t, response)
	browser, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
		Lab: lab, Model: model,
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

// A browser has only the playoff data file and the engine. From those it must
// draw exactly what the server does across active and withheld playoff states,
// and also draw scenarios with comparisons and assumed winners.
func TestPlayoffsBrowsersDrawWhatTheServerDraws(t *testing.T) {
	standard := forecast.Default().Model.Info().ID
	other := forecast.Catalog()[0].Model.Info().ID
	regular := resolvedHandoffSeason()
	seeds := playoffSeedsFrom("2026", regular)

	t.Run("waiting", func(t *testing.T) {
		store := handoffStore{regular: regular}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
		_, lab := linkedPlayoffsLab(t, app)
		qf1 := forecaststate.State{}.WithPlayoffWinner("quarterfinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[8], Winner: seeds.Seeds[8]}).Values()[0]
		qf2 := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[4], Away: seeds.Seeds[5], Winner: seeds.Seeds[4]}).Values()[0]
		t.Run("baseline", func(t *testing.T) {
			assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard)
		})
		t.Run("another model", func(t *testing.T) {
			assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage+"/"+other, other)
		})
		for name, req := range map[string]engine.PlayoffsForecastRequest{
			"comparison":         {Lab: lab, Model: standard, Comparison: other},
			"assumed winner":     {Lab: lab, Model: standard, Assumed: []string{qf1}},
			"two winners":        {Lab: lab, Model: standard, Assumed: []string{qf1, qf2}},
			"both, another page": {Lab: lab, Model: other, Comparison: standard, Assumed: []string{qf1}},
		} {
			t.Run(name, func(t *testing.T) {
				html, err := engine.DrawPlayoffsForecast(context.Background(), req)
				if err != nil {
					t.Fatal(err)
				}
				if !strings.Contains(html, "playoffs-forecast-table") {
					t.Errorf("expected playoffs forecast table in %s", html)
				}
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
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
		_, lab := linkedPlayoffsLab(t, app)
		sf1 := forecaststate.State{}.WithPlayoffWinner("semifinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[4], Winner: seeds.Seeds[4]}).Values()[0]
		assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard)
		if _, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
			Lab: lab, Model: standard, Comparison: other, Assumed: []string{sf1},
		}); err != nil {
			t.Fatal(err)
		}
	})

	t.Run("withheld unresolved seeds", func(t *testing.T) {
		store := handoffStore{regular: completeCatalogSeasonData()}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
		_, lab := linkedPlayoffsLab(t, app)
		assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard)
		if _, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
			Lab: lab, Model: standard, Comparison: other,
		}); err != nil {
			t.Fatal(err)
		}
	})

	t.Run("withheld failed refresh", func(t *testing.T) {
		store := handoffStore{regular: regular}
		store.playoffs.Games = []cache.Game{forecastPlayoffGame(seeds, "qf-1", 1, 8, true)}
		store.status.LastAttempt = &cache.SyncRun{Outcome: "failure"}
		app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
		_, lab := linkedPlayoffsLab(t, app)
		assertPlayoffsBrowserMatchesServer(t, app, lab, playoffsForecastPage, standard)
		if _, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
			Lab: lab, Model: standard, Comparison: other,
		}); err != nil {
			t.Fatal(err)
		}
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

	app := NewApplication(db, Options{ForecastIterations: 200, Location: time.UTC})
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
		assertPlayoffsBrowserMatchesServer(t, app, labBytes, playoffsForecastPage, standard)
	})
	t.Run("another model", func(t *testing.T) {
		assertPlayoffsBrowserMatchesServer(t, app, labBytes, playoffsForecastPage+"/"+other, other)
	})
	t.Run("model comparison", func(t *testing.T) {
		if _, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
			Lab: labBytes, Model: standard, Comparison: other,
		}); err != nil {
			t.Fatal(err)
		}
	})

	// Extract every option value offered by the server page and verify every
	// assumed winner (including pairs whose home ID > away ID) draws cleanly.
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
			if _, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
				Lab: labBytes, Model: standard, Assumed: []string{option},
			}); err != nil {
				t.Fatal(err)
			}
		})
	}
	// Combined assumed winner + model comparison on a non-default model page.
	t.Run("assumed and comparison", func(t *testing.T) {
		chosen := playoffOptions[0]
		if _, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
			Lab: labBytes, Model: third, Comparison: other, Assumed: []string{chosen},
		}); err != nil {
			t.Fatal(err)
		}
	})

	// Refusals on the sandbox.
	for name, req := range map[string]engine.PlayoffsForecastRequest{
		"unknown slot":   {Assumed: []string{"semifinal-1:a:a:b"}},
		"wrong opponent": {Assumed: []string{"quarterfinal-1:x:x:y"}},
		"malformed":      {Assumed: []string{"quarterfinal-1:bad"}},
		"unknown model":  {Comparison: "nope"},
		"compare self":   {Comparison: standard},
	} {
		t.Run("refusal/"+name, func(t *testing.T) {
			req.Lab, req.Model = labBytes, standard
			if _, err := engine.DrawPlayoffsForecast(context.Background(), req); err == nil {
				t.Errorf("expected refusal for %s", name)
			}
		})
	}
}

func TestPlayoffsBrowsersRefuseInvalidAndStaleScenarios(t *testing.T) {
	regular := resolvedHandoffSeason()
	seeds := playoffSeedsFrom("2026", regular)
	store := handoffStore{regular: regular}
	// Record quarterfinal-1 so we can also test a played match refusal.
	store.playoffs.Games = []cache.Game{forecastPlayoffGame(seeds, "qf-1", 1, 8, true)}
	app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
	_, lab := linkedPlayoffsLab(t, app)
	standard := forecast.Default().Model.Info().ID

	playedQF1 := forecaststate.State{}.WithPlayoffWinner("quarterfinal-1", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[8], Winner: seeds.Seeds[8]}).Values()[0]
	wrongPair := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[1], Away: seeds.Seeds[5], Winner: seeds.Seeds[5]}).Values()[0]
	qf2A := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[4], Away: seeds.Seeds[5], Winner: seeds.Seeds[4]}).Values()[0]
	qf2B := forecaststate.State{}.WithPlayoffWinner("quarterfinal-2", simulation.PostseasonMatch{Home: seeds.Seeds[4], Away: seeds.Seeds[5], Winner: seeds.Seeds[5]}).Values()[0]

	thirteen := make([]string, 13)
	for i := range thirteen {
		thirteen[i] = fmt.Sprintf("s%02d:a:a:b", i)
	}

	for name, tc := range map[string]struct {
		wantSubstring string
		request       engine.PlayoffsForecastRequest
	}{
		"played match":      {"out of date", engine.PlayoffsForecastRequest{Assumed: []string{playedQF1}}},
		"wrong opponent":    {"out of date", engine.PlayoffsForecastRequest{Assumed: []string{wrongPair}}},
		"unopened slot":     {"out of date", engine.PlayoffsForecastRequest{Assumed: []string{"semifinal-1:a:a:b"}}},
		"unknown slot":      {"out of date", engine.PlayoffsForecastRequest{Assumed: []string{"nope:a:a:b"}}},
		"malformed":         {"invalid", engine.PlayoffsForecastRequest{Assumed: []string{"quarterfinal-2:only-two"}}},
		"winner not inpair": {"invalid", engine.PlayoffsForecastRequest{Assumed: []string{"quarterfinal-2:c:a:b"}}},
		"duplicate slot":    {"duplicate", engine.PlayoffsForecastRequest{Assumed: []string{qf2A, qf2B}}},
		"unknown model":     {"invalid comparison", engine.PlayoffsForecastRequest{Comparison: "nope"}},
		"itself":            {"invalid comparison", engine.PlayoffsForecastRequest{Comparison: standard}},
		"too many results":  {"at most 12", engine.PlayoffsForecastRequest{Assumed: thirteen}},
	} {
		t.Run(name, func(t *testing.T) {
			tc.request.Lab, tc.request.Model = lab, standard
			_, err := engine.DrawPlayoffsForecast(context.Background(), tc.request)
			if err == nil || !strings.Contains(strings.ToLower(err.Error()), tc.wantSubstring) {
				t.Errorf("DrawPlayoffsForecast error = %v, want substring %q", err, tc.wantSubstring)
			}
		})
	}

	t.Run("withheld page refuses assumptions", func(t *testing.T) {
		withheldStore := handoffStore{regular: completeCatalogSeasonData()}
		withheldApp := NewApplication(withheldStore, Options{ForecastIterations: 40, Location: time.UTC})
		_, withheldLab := linkedPlayoffsLab(t, withheldApp)
		_, err := engine.DrawPlayoffsForecast(context.Background(), engine.PlayoffsForecastRequest{
			Lab: withheldLab, Model: standard, Assumed: []string{qf2A},
		})
		if err == nil || !strings.Contains(err.Error(), "out of date") {
			t.Errorf("withheld assumption error = %v, want out of date", err)
		}
	})
}

func TestPlayoffsForecastLabFileVersionsAndBrowserAttrs(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	app := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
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

	page := fetch(t, app, playoffsForecastPage)
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-model", forecast.Default().Model.Info().ID)
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-kind", "playoffs")
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-worker", staticURL(playoffsForecastPage, scenarioWorkerFile))
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-engine", staticURL(playoffsForecastPage, engineFile))

	// Decided championship retires the playoff data file too.
	seeds := playoffSeedsFrom("2026", store.regular)
	for i, pair := range [][2]int{{1, 8}, {4, 5}, {2, 7}, {3, 6}, {1, 4}, {2, 3}, {1, 2}} {
		game := forecastPlayoffGame(seeds, fmt.Sprintf("done-%d", i), pair[0], pair[1], true)
		game.KickoffUTC = fmt.Sprintf("2026-11-%02dT20:00:00Z", i+1)
		store.playoffs.Games = append(store.playoffs.Games, game)
	}
	settled := NewApplication(store, Options{ForecastIterations: 40, Location: time.UTC})
	if resp := fetch(t, settled, "/seasons/2026/playoffs/forecast/data/lab.json"); resp.Code != http.StatusNotFound {
		t.Errorf("settled playoffs data file answered %d, want 404", resp.Code)
	}
}

func TestPlayoffsForecastLabEscapesNames(t *testing.T) {
	store := handoffStore{regular: resolvedHandoffSeason()}
	app := NewApplication(store, Options{ForecastIterations: 20, Location: time.UTC})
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
