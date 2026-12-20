package app

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// A published copy serves one saved "Page not found" page for every unknown
// path, so the page must be the same, with links that work, at any depth.
func TestUnknownPagePathsGetTheSiteNotFoundPage(t *testing.T) {
	for _, mount := range []string{"", "/nwsl"} {
		var first string
		for _, path := range []string{
			// No route matches: the catch-all root handler answers.
			"/missing",
			"/seasons/2026",
			// A route matches, but the match ID names no match.
			"/seasons/2026/regular-season/matches/missing",
			// A route matches, but the model names no forecast model.
			"/seasons/2026/regular-season/forecast/other",
		} {
			t.Run(mount+path, func(t *testing.T) {
				response := httptest.NewRecorder()
				NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{CurrentSeason: "2026", Rules: testRules(30), ForecastIterations: 20, Location: time.UTC, PublicURL: "https://example.com" + mount}).
					ServeHTTP(response, httptest.NewRequest(http.MethodGet, mount+path, nil))

				if response.Code != http.StatusNotFound {
					t.Fatalf("status = %d, want 404", response.Code)
				}
				if got := response.Header().Get("Content-Type"); !strings.HasPrefix(got, "text/html") {
					t.Fatalf("Content-Type = %q, want the HTML error page", got)
				}
				body := response.Body.String()
				if first == "" {
					first = body
				}
				if body != first {
					t.Error("the page depends on the path")
				}
				requireExact(t, body, "h1", "Page not found")
				requireExact(t, body, "nav.site-nav a", "Standings", "Explore")
				requireExact(t, body, `nav.site-nav a[href="`+mount+`/"]`, "Standings")
				requireExact(t, body, `nav.site-nav a[href="`+mount+`/explore"]`, "Explore")
				requireExact(t, body, `.site-footer a[href="`+mount+`/privacy"]`, "Privacy")
				if !strings.Contains(body, `<link rel="stylesheet" href="`+mount+`/static/site.`) {
					t.Error("the stylesheet link depends on the path")
				}
				forbidText(t, body, ".site-footer", "Data last fetched", "Data fetch time unavailable")
			})
		}
	}
}
