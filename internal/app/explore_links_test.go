package app

import (
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// Every Explore link a page renders, in its visible and hidden panels, names
// its canonical URL: it opens without a redirect or an error.
func TestExploreRenderedLinksAreCanonical(t *testing.T) {
	t.Parallel()
	handler := NewHandlerWithOptions(&archiveHTTPStore{archive: testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3},
		"2026": {Lifecycle: cache.SourceScopeActive, Goals: 4},
	})}, Options{ForecastIterations: 20})
	get := func(target string) *httptest.ResponseRecorder {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
		return response
	}
	// Without Portland in the archive the default team is alpha, so
	// bravo/alpha is a pair whose opponent is the default team.
	followed := map[string]bool{}
	for _, page := range []string{
		"/explore",
		"/explore/parity?season=2025&team=bravo",
		"/explore/season-by-season",
		"/explore/head-to-head",
		"/explore/head-to-head?opponent=bravo",
		"/explore/rankings/bravo",
		"/explore/match-by-match/bravo?penalties=exclude&season=2025&trend-sort=venue",
		"/explore/head-to-head/bravo",
		"/explore/head-to-head/alpha/bravo",
		"/explore/head-to-head/bravo/alpha",
		"/explore/head-to-head/bravo/alpha?h2h-series=both&penalties=exclude&season=2025",
		"/nwsl-season/explore/head-to-head/bravo/alpha",
	} {
		response := get(page)
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status = %d", page, response.Code)
		}
		base, err := url.Parse(page)
		if err != nil {
			t.Fatal(err)
		}
		links := 0
		for _, anchor := range find(t, response.Body.String(), "a[href]") {
			href := attr(anchor, "href")
			link, err := base.Parse(href)
			if err != nil {
				t.Fatalf("%s: %q: %v", page, href, err)
			}
			if strings.HasPrefix(href, "#") || link.IsAbs() || !strings.Contains(link.Path, "/explore") {
				continue
			}
			links++
			if strings.HasPrefix(href, "/") {
				t.Errorf("%s: link %q is not relative", page, href)
			}
			target := link.RequestURI()
			if followed[target] {
				continue
			}
			followed[target] = true
			if got := get(target); got.Code != http.StatusOK {
				t.Errorf("%s: link %q: status = %d, location %q", page, href, got.Code, got.Header().Get("Location"))
			}
		}
		if links < 50 {
			t.Errorf("%s: only %d Explore links", page, links)
		}
	}
}
