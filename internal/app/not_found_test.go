package app

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestUnknownPagePathsGetTheSiteNotFoundPage(t *testing.T) {
	for _, test := range []struct {
		path, standings, explore string
	}{
		// No route matches: the catch-all root handler answers.
		{"/seasons/2026", "..", "../explore"},
		// A route matches, but the match ID names no match.
		{"/seasons/2026/regular-season/matches/missing", "../../../..", "../../../../explore"},
		// A route matches, but the model names no forecast model.
		{"/seasons/2026/regular-season/forecast/other", "../../../..", "../../../../explore"},
	} {
		t.Run(test.path, func(t *testing.T) {
			response := httptest.NewRecorder()
			NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{CurrentSeason: "2026", Rules: testRules(30), ForecastIterations: 20, Location: time.UTC}).
				ServeHTTP(response, httptest.NewRequest(http.MethodGet, test.path, nil))

			if response.Code != http.StatusNotFound {
				t.Fatalf("status = %d, want 404", response.Code)
			}
			if got := response.Header().Get("Content-Type"); !strings.HasPrefix(got, "text/html") {
				t.Fatalf("Content-Type = %q, want the HTML error page", got)
			}
			body := response.Body.String()
			requireExact(t, body, "h1", "Page not found")
			requireExact(t, body, "nav.site-nav a", "Standings", "Explore")
			requireExact(t, body, `nav.site-nav a[href="`+test.standings+`"]`, "Standings")
			requireExact(t, body, `nav.site-nav a[href="`+test.explore+`"]`, "Explore")
			forbidText(t, body, ".site-footer", "Data last fetched", "Data fetch time unavailable")
		})
	}
}

func TestScenarioEndpointKeepsPlainTextNotFound(t *testing.T) {
	response := httptest.NewRecorder()
	NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{Rules: testRules(30), ForecastIterations: 20, Location: time.UTC}).
		ServeHTTP(response, sameOriginRequest("/api/seasons/2026/regular-season/forecast/other?p=future-1%3Ah"))

	if response.Code != http.StatusNotFound {
		t.Fatalf("status = %d, want 404", response.Code)
	}
	if got := response.Header().Get("Content-Type"); !strings.HasPrefix(got, "text/plain") {
		t.Errorf("Content-Type = %q, want plain text for the page's script", got)
	}
}
