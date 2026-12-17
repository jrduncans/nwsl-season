package app

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"regexp"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/forecast"
)

const forecastLabPage = "/seasons/2026/regular-season/forecast"

func fetch(t *testing.T, handler http.Handler, target string) *httptest.ResponseRecorder {
	t.Helper()
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
	return response
}

// linkedForecastLab is the data file the page links: its path and contents.
func linkedForecastLab(t *testing.T, handler http.Handler) (string, []byte) {
	t.Helper()
	page := fetch(t, handler, forecastLabPage)
	link := regexp.MustCompile(`data-scenario-data="(forecast/data/lab\.[0-9a-f]{12}\.json)"`).FindStringSubmatch(page.Body.String())
	if link == nil {
		t.Fatalf("status %d, and no versioned data file linked: %s", page.Code, page.Body.String())
	}
	path := "/seasons/2026/regular-season/" + link[1]
	file := fetch(t, handler, path)
	if file.Code != http.StatusOK || file.Header().Get("Content-Type") != "application/json" || !strings.Contains(file.Header().Get("Cache-Control"), "immutable") {
		t.Fatalf("data file: status %d, headers %v", file.Code, file.Header())
	}
	return path, file.Body.Bytes()
}

// drawnRoot is the contents of the scenario root in a response.
func drawnRoot(t *testing.T, response *httptest.ResponseRecorder) string {
	t.Helper()
	_, rest, found := strings.Cut(response.Body.String(), "<div data-scenario-root ")
	_, rest, closed := strings.Cut(rest, ">")
	end := strings.LastIndex(rest, "</details>")
	if response.Code != http.StatusOK || !found || !closed || end < 0 {
		t.Fatalf("status %d, and no scenario root: %s", response.Code, response.Body.String())
	}
	return rest[:end+len("</details>")]
}

// A browser has only the season's data file and the engine. From those it must
// draw exactly what the server does, which forecasts each scenario itself and
// gives the engine the results.
func TestBrowsersDrawWhatTheServerDraws(t *testing.T) {
	application := scenarioTestApplication(Options{BrowserScenarios: true})
	_, lab := linkedForecastLab(t, application)
	other := forecast.Catalog()[0].Model.Info().ID
	standard := forecast.Default().Model.Info().ID
	for name, test := range map[string]struct {
		target     string
		model      string
		comparison string
		assumed    []string
	}{
		"baseline":           {target: forecastLabPage, model: standard},
		"another model":      {target: forecastLabPage + "/" + other, model: other},
		"comparison":         {target: "/api" + forecastLabPage + "?c=" + other, model: standard, comparison: other},
		"assumed result":     {target: "/api" + forecastLabPage + "?p=future-1%3Ad", model: standard, assumed: []string{"future-1:d"}},
		"both, another page": {target: "/api" + forecastLabPage + "/" + other + "?c=" + standard + "&p=future-1%3Aa", model: other, comparison: standard, assumed: []string{"future-1:a"}},
	} {
		t.Run(name, func(t *testing.T) {
			response := httptest.NewRecorder()
			application.ServeHTTP(response, sameOriginRequest(test.target))
			server := drawnRoot(t, response)
			browser, err := engine.DrawForecastLab(context.Background(), engine.ForecastLabRequest{Lab: lab, Model: test.model, Comparison: test.comparison, Assumed: test.assumed})
			if err != nil {
				t.Fatal(err)
			}
			if strings.TrimSpace(browser) != strings.TrimSpace(server) {
				t.Errorf("the browser draws\n%s\n\nand the server\n%s", browser, server)
			}
		})
	}
}

// The browser explains a scenario it can't show in the endpoint's words.
func TestBrowsersRefuseWhatTheServerRefuses(t *testing.T) {
	application := scenarioTestApplication(Options{BrowserScenarios: true})
	_, lab := linkedForecastLab(t, application)
	standard := forecast.Default().Model.Info().ID
	thirteen := make([]string, 13)
	for i := range thirteen {
		thirteen[i] = string(rune('a'+i)) + ":h"
	}
	for name, test := range map[string]struct {
		query   string
		request engine.ForecastLabRequest
	}{
		"played match":     {"p=completed%3Ah", engine.ForecastLabRequest{Assumed: []string{"completed:h"}}},
		"unknown match":    {"p=gone%3Ah", engine.ForecastLabRequest{Assumed: []string{"gone:h"}}},
		"unreadable":       {"p=future-1%3Ax", engine.ForecastLabRequest{Assumed: []string{"future-1:x"}}},
		"unknown model":    {"c=nope", engine.ForecastLabRequest{Comparison: "nope"}},
		"itself":           {"c=" + standard, engine.ForecastLabRequest{Comparison: standard}},
		"too many results": {"p=" + strings.ReplaceAll(strings.Join(thirteen, "&p="), ":", "%3A"), engine.ForecastLabRequest{Assumed: thirteen}},
	} {
		t.Run(name, func(t *testing.T) {
			response := httptest.NewRecorder()
			application.ServeHTTP(response, sameOriginRequest("/api"+forecastLabPage+"?"+test.query))
			if response.Code != http.StatusBadRequest && response.Code != http.StatusConflict {
				t.Fatalf("the endpoint answered %d", response.Code)
			}
			test.request.Lab, test.request.Model = lab, standard
			_, err := engine.DrawForecastLab(context.Background(), test.request)
			if want := strings.TrimSpace(response.Body.String()); err == nil || err.Error() != want {
				t.Errorf("the browser says %v, and the server %q", err, want)
			}
		})
	}
}

func TestForecastLabFileVersions(t *testing.T) {
	application := scenarioTestApplication(Options{BrowserScenarios: true})
	path, _ := linkedForecastLab(t, application)
	old := fetch(t, application, "/seasons/2026/regular-season/forecast/data/lab.0123456789ab.json")
	if location := old.Header().Get("Location"); old.Code != http.StatusTemporaryRedirect || !strings.HasSuffix(path, "/"+location) {
		t.Errorf("an old version answered %d with Location %q, want a redirect to %s", old.Code, location, path)
	}
	if plain := fetch(t, application, "/seasons/2026/regular-season/forecast/data/lab.json"); plain.Code != http.StatusOK || plain.Header().Get("Cache-Control") != "no-cache" {
		t.Errorf("no version answered %d with Cache-Control %q", plain.Code, plain.Header().Get("Cache-Control"))
	}
	for _, missing := range []string{
		"/seasons/2026/regular-season/forecast/data/other.json",
		"/seasons/2026/playoffs/forecast/data/lab.json",
		"/seasons/2099/regular-season/forecast/data/lab.json",
	} {
		if response := fetch(t, application, missing); response.Code != http.StatusNotFound {
			t.Errorf("%s answered %d, want 404", missing, response.Code)
		}
	}
}

func TestForecastLabLinksWhatBrowsersNeedOnlyWhenOn(t *testing.T) {
	on := fetch(t, scenarioTestApplication(Options{BrowserScenarios: true}), forecastLabPage)
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-model", forecast.Default().Model.Info().ID)
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-worker", staticURL(forecastLabPage, scenarioWorkerFile))
	requireAttr(t, on.Body.String(), "[data-scenario-root]", "data-scenario-engine", staticURL(forecastLabPage, engineFile))
	off := fetch(t, scenarioTestApplication(Options{}), forecastLabPage)
	requireElements(t, off.Body.String(), "[data-scenario-root]")
	forbidElements(t, off.Body.String(), "[data-scenario-worker]")
	if policy := off.Header().Get("Content-Security-Policy"); strings.Contains(policy, "wasm") {
		t.Errorf("the policy allows WebAssembly with browser scenarios off: %q", policy)
	}
}

func TestEngineFile(t *testing.T) {
	application := scenarioTestApplication(Options{BrowserScenarios: true})
	response := fetch(t, application, "/static/"+versionedName(engineFile, staticVersions[engineFile]))
	if response.Code != http.StatusOK || response.Header().Get("Content-Type") != "application/wasm" || response.Body.String() != string(engine.Binary()) {
		t.Errorf("status %d, Content-Type %q, %d bytes", response.Code, response.Header().Get("Content-Type"), response.Body.Len())
	}
	if !strings.Contains(response.Header().Get("Cache-Control"), "immutable") {
		t.Errorf("Cache-Control = %q", response.Header().Get("Cache-Control"))
	}
}

// Names come from the source, so the engine must escape them.
func TestForecastLabEscapesNames(t *testing.T) {
	_, encoded := linkedForecastLab(t, scenarioTestApplication(Options{BrowserScenarios: true}))
	var lab engine.ForecastLab
	if err := json.Unmarshal(encoded, &lab); err != nil {
		t.Fatal(err)
	}
	lab.Teams[0].Name = `<script>"it's"`
	encoded, err := json.Marshal(lab)
	if err != nil {
		t.Fatal(err)
	}
	html, err := engine.DrawForecastLab(context.Background(), engine.ForecastLabRequest{Lab: encoded, Model: lab.Models[0].ID})
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(html, "<script") || strings.Contains(html, `"it`) || strings.Contains(html, "it's") {
		t.Errorf("a team name is not escaped: %s", html)
	}
}
