package app

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"regexp"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/forecast"
)

const forecastLabPage = "/seasons/2026/regular-season/forecast"

func forecastLabTestApplication() *Application {
	return NewApplication(fakeStore{season: testSeasonData()}, Options{Rules: testRules(30), ForecastIterations: 20, Location: time.UTC})
}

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
// draw exactly what the server does on baseline pages, and also draw scenarios
// with comparisons and assumed results.
func TestBrowsersDrawWhatTheServerDraws(t *testing.T) {
	application := forecastLabTestApplication()
	_, lab := linkedForecastLab(t, application)
	other := forecast.Catalog()[0].Model.Info().ID
	standard := forecast.Default().Model.Info().ID
	for name, test := range map[string]struct {
		target string
		model  string
	}{
		"baseline":      {target: forecastLabPage, model: standard},
		"another model": {target: forecastLabPage + "/" + other, model: other},
	} {
		t.Run(name, func(t *testing.T) {
			response := fetch(t, application, test.target)
			server := drawnRoot(t, response)
			browser, err := engine.DrawForecastLab(context.Background(), engine.ForecastLabRequest{Lab: lab, Model: test.model})
			if err != nil {
				t.Fatal(err)
			}
			if strings.TrimSpace(browser) != strings.TrimSpace(server) {
				t.Errorf("the browser draws\n%s\n\nand the server\n%s", browser, server)
			}
		})
	}
	for name, req := range map[string]engine.ForecastLabRequest{
		"comparison":         {Lab: lab, Model: standard, Comparison: other},
		"assumed result":     {Lab: lab, Model: standard, Assumed: []string{"future-1:d"}},
		"both, another page": {Lab: lab, Model: other, Comparison: standard, Assumed: []string{"future-1:a"}},
	} {
		t.Run(name, func(t *testing.T) {
			html, err := engine.DrawForecastLab(context.Background(), req)
			if err != nil {
				t.Fatal(err)
			}
			if !strings.Contains(html, "forecast-table") {
				t.Errorf("expected forecast table in %s", html)
			}
		})
	}
}

// The browser's engine refuses stale and invalid scenarios with clear reasons.
func TestBrowsersRefuseInvalidAndStaleScenarios(t *testing.T) {
	application := forecastLabTestApplication()
	_, lab := linkedForecastLab(t, application)
	standard := forecast.Default().Model.Info().ID
	thirteen := make([]string, 13)
	for i := range thirteen {
		thirteen[i] = string(rune('a'+i)) + ":h"
	}
	for name, test := range map[string]struct {
		wantSubstring string
		request       engine.ForecastLabRequest
	}{
		"played match":     {"out of date", engine.ForecastLabRequest{Assumed: []string{"completed:h"}}},
		"unknown match":    {"out of date", engine.ForecastLabRequest{Assumed: []string{"gone:h"}}},
		"unreadable":       {"invalid", engine.ForecastLabRequest{Assumed: []string{"future-1:x"}}},
		"unknown model":    {"invalid comparison", engine.ForecastLabRequest{Comparison: "nope"}},
		"itself":           {"invalid comparison", engine.ForecastLabRequest{Comparison: standard}},
		"too many results": {"at most 12", engine.ForecastLabRequest{Assumed: thirteen}},
	} {
		t.Run(name, func(t *testing.T) {
			test.request.Lab, test.request.Model = lab, standard
			_, err := engine.DrawForecastLab(context.Background(), test.request)
			if err == nil || !strings.Contains(strings.ToLower(err.Error()), test.wantSubstring) {
				t.Errorf("DrawForecastLab error = %v, want substring %q", err, test.wantSubstring)
			}
		})
	}
}

func TestForecastLabFileVersions(t *testing.T) {
	application := forecastLabTestApplication()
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

func TestForecastLabLinksWhatBrowsersNeed(t *testing.T) {
	page := fetch(t, forecastLabTestApplication(), forecastLabPage)
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-model", forecast.Default().Model.Info().ID)
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-worker", staticURL(forecastLabPage, scenarioWorkerFile))
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-engine", staticURL(forecastLabPage, engineFile))
}

func TestEngineFile(t *testing.T) {
	application := forecastLabTestApplication()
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
	_, encoded := linkedForecastLab(t, forecastLabTestApplication())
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
