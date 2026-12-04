package app

import (
	"net/http"
	"net/http/httptest"
	"net/url"
	"slices"
	"strings"
	"testing"

	"golang.org/x/net/html"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

// Every Explore link a page renders names its canonical URL: it opens without
// a redirect or an error. Hidden panels' selection links have no URL until
// explore.js shows the panel, so crawlers can't combine views' selections.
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
		links, withoutURL := 0, 0
		for _, anchor := range find(t, response.Body.String(), "[data-panel][hidden] a[rel=nofollow], [data-group-views][hidden] a[data-team-display]") {
			withoutURL++
			if href, present := lookupAttr(anchor, "href"); present {
				t.Errorf("%s: hidden link has URL %q", page, href)
			}
		}
		if withoutURL < 50 {
			t.Errorf("%s: only %d links in hidden panels", page, withoutURL)
		}
		for _, anchor := range find(t, response.Body.String(), "[data-panel] a[rel=nofollow]") {
			if _, present := lookupAttr(anchor, "href"); !present && !hasHiddenPanel(anchor) {
				t.Errorf("%s: visible link %q has no URL", page, text(anchor))
			}
		}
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
		if links < 8 {
			t.Errorf("%s: only %d Explore links", page, links)
		}
	}
}

// A table's sort means nothing outside its view. The edge redirect rule in
// front of production relies on no page leading to another view with it.
func TestExploreDropsOtherViewsSorts(t *testing.T) {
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
	every := url.Values{}
	for key, value := range map[string]string{
		"team": "name", "trend": "venue", "history": "season", "h2h": "venue", "distribution": "season",
		"home": "season", "parity": "season", "threshold": "ppg", "team-seasons": "season",
	} {
		every.Set(key+"-sort", value)
		every.Set(key+"-order", "asc")
	}
	every.Set("sort", "1")
	every.Set("order", "asc")
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			for _, name := range view.SortParams {
				if !every.Has(name) {
					t.Fatalf("%s: no test value for %s", view.Key, name)
				}
			}
			page := exploreViewPath(view) + "?" + every.Encode()
			response := get(page)
			if response.Code != http.StatusOK {
				t.Fatalf("%s: status = %d, location %q", page, response.Code, response.Header().Get("Location"))
			}
			base, err := url.Parse(page)
			if err != nil {
				t.Fatal(err)
			}
			for _, anchor := range find(t, response.Body.String(), "a[href]") {
				href := attr(anchor, "href")
				link, err := base.Parse(href)
				if err != nil {
					t.Fatalf("%s: %q: %v", page, href, err)
				}
				if link.IsAbs() || (link.Path != "/explore" && !strings.HasPrefix(link.Path, "/explore/")) || strings.HasPrefix(href, "#") {
					continue
				}
				slug, _, _ := strings.Cut(strings.TrimPrefix(strings.TrimPrefix(link.Path, "/explore"), "/"), "/")
				destination, found := exploreViewForSlug(slug)
				if slug == "" {
					destination = exploreViewGroups[0].Views[0]
				} else if !found {
					t.Fatalf("%s: link %q names no view", page, href)
				}
				for _, name := range foreignSortParams(destination) {
					if link.Query().Has(name) {
						t.Errorf("%s: link %q carries %s to %s", page, href, name, destination.Key)
					}
				}
			}
			for _, input := range find(t, response.Body.String(), "[data-panel="+view.Key+"] input[type=hidden]") {
				if name := attr(input, "name"); slices.Contains(foreignSortParams(view), name) {
					t.Errorf("%s: form carries %s", page, name)
				}
			}
		}
	}

	// A redirect keeps the selections and the view's own sort.
	response := get("/explore?view=parity&season=2025&team-sort=name&parity-sort=gap&history-order=asc&sort=1")
	if got, want := response.Header().Get("Location"), "explore/parity?season=2025&parity-sort=gap"; response.Code != http.StatusPermanentRedirect || got != want {
		t.Errorf("redirect: status = %d, location %q, want %q", response.Code, got, want)
	}
}

// hasHiddenPanel reports whether node is in a hidden view panel.
func hasHiddenPanel(node *html.Node) bool {
	for parent := node.Parent; parent != nil; parent = parent.Parent {
		if _, panel := lookupAttr(parent, "data-panel"); panel {
			_, hidden := lookupAttr(parent, "hidden")
			return hidden
		}
	}
	return false
}
