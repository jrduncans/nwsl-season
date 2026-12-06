package app

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestCacheHeadersByResponseKind(t *testing.T) {
	handler := NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{CurrentSeason: "2026", Location: time.UTC})
	for _, tc := range []struct {
		method string
		path   string
		status int
		want   string
		edge   string
		tags   string
	}{
		{http.MethodGet, "/seasons/2026/regular-season", http.StatusOK, cacheControlPage, edgeCacheCurrentPage, "nwsl-page,nwsl-live"},
		{http.MethodHead, "/seasons/2026/regular-season", http.StatusOK, cacheControlPage, edgeCacheCurrentPage, "nwsl-page,nwsl-live"},
		{http.MethodGet, "/seasons", http.StatusSeeOther, cacheControlPage, edgeCacheCurrentPage, "nwsl-page,nwsl-live"},
		{http.MethodGet, "/seasons/2026/fixtures/", http.StatusSeeOther, cacheControlNoStore, "", ""},
		{http.MethodGet, "/not-a-route", http.StatusNotFound, cacheControlPage, edgeCacheNotFound, "nwsl-page,nwsl-live,nwsl-explore"},
		{http.MethodGet, "/seasons/2026/fixtures/", http.StatusSeeOther, cacheControlNoStore, "", ""},
		{http.MethodGet, "/healthz", http.StatusOK, cacheControlNoStore, "", ""},
		{http.MethodGet, "/cache/status", http.StatusOK, cacheControlNoStore, "", ""},
		// Files that change only with a deploy stay at the edge until the
		// deploy's nwsl-page purge.
		{http.MethodGet, "/robots.txt", http.StatusOK, cacheControlPage, edgeCacheCurrentPage, "nwsl-page"},
		{http.MethodGet, "/static/site.css", http.StatusOK, "no-cache", edgeCacheCurrentPage, "nwsl-page"},
		// Versioned static files keep the handler's own policy and need no
		// invalidation.
		{http.MethodGet, "/" + staticURL("/", "site.css"), http.StatusOK, "public, max-age=31536000, immutable", "", ""},
	} {
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(tc.method, tc.path, nil))
		if response.Code != tc.status {
			t.Errorf("%s %s status = %d, want %d", tc.method, tc.path, response.Code, tc.status)
		}
		if got := response.Header().Get("Cache-Control"); got != tc.want {
			t.Errorf("%s %s Cache-Control = %q, want %q", tc.method, tc.path, got, tc.want)
		}
		if got := response.Header().Get(edgeCacheControlHeader); got != tc.edge {
			t.Errorf("%s %s %s = %q, want %q", tc.method, tc.path, edgeCacheControlHeader, got, tc.edge)
		}
		if got := response.Header().Get("Cache-Tag"); got != tc.tags {
			t.Errorf("%s %s Cache-Tag = %q, want %q", tc.method, tc.path, got, tc.tags)
		}
	}
}

// With edge cache invalidation on, pages keep their tags and stay cached
// longer.
func TestCacheHeadersWithEdgeCachePurge(t *testing.T) {
	handler := NewHandlerWithOptions(fakeStore{season: testSeasonData()}, Options{CurrentSeason: "2026", Location: time.UTC, EdgeCachePurge: true})
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season", nil))
	if got := response.Header().Get(edgeCacheControlHeader); got != edgeCachePurgedCurrentPage {
		t.Errorf("%s = %q, want %q", edgeCacheControlHeader, got, edgeCachePurgedCurrentPage)
	}
	if got, want := response.Header().Get("Cache-Tag"), "nwsl-page,nwsl-live"; got != want {
		t.Errorf("Cache-Tag = %q, want %q", got, want)
	}
}

func TestCachePolicyHeaders(t *testing.T) {
	for _, tc := range []struct {
		name   string
		purged bool
		kind   pageCache
		want   string
		edge   string
		tags   string
	}{
		{"live", false, pageLive, cacheControlPage, edgeCacheCurrentPage, "nwsl-page,nwsl-live"},
		{"live purged", true, pageLive, cacheControlPage, edgeCachePurgedCurrentPage, "nwsl-page,nwsl-live"},
		{"past season", false, pagePastSeason, cacheControlPage, edgeCachePastSeasonPage, "nwsl-page"},
		{"past season purged", true, pagePastSeason, cacheControlPage, edgeCachePurgedPastSeasonPage, "nwsl-page"},
		{"explore", false, pageExplore, cacheControlPage, edgeCacheExplorePage, "nwsl-explore"},
		{"explore purged", true, pageExplore, cacheControlPage, edgeCachePurgedExplorePage, "nwsl-explore"},
		{"deployment", false, pageDeployment, cacheControlPage, edgeCacheCurrentPage, "nwsl-page"},
		{"deployment purged", true, pageDeployment, cacheControlPage, edgeCachePurgedCurrentPage, "nwsl-page"},
		{"not found", false, pageNotFound, cacheControlPage, edgeCacheNotFound, "nwsl-page,nwsl-live,nwsl-explore"},
		{"not found purged", true, pageNotFound, cacheControlPage, edgeCachePurgedNotFound, "nwsl-page,nwsl-live,nwsl-explore"},
		{"not cached", true, pageNotCached, cacheControlNoStore, "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			header := http.Header{}
			cachePolicy{currentSeason: "2026", purged: tc.purged}.setHeaders(header, tc.kind)
			if got := header.Get("Cache-Control"); got != tc.want {
				t.Errorf("Cache-Control = %q, want %q", got, tc.want)
			}
			if got := header.Get(edgeCacheControlHeader); got != tc.edge {
				t.Errorf("%s = %q, want %q", edgeCacheControlHeader, got, tc.edge)
			}
			if got := header.Get("Cache-Tag"); got != tc.tags {
				t.Errorf("Cache-Tag = %q, want %q", got, tc.tags)
			}
		})
	}
}

func TestPageCacheFor(t *testing.T) {
	const html = "text/html; charset=utf-8"
	for _, tc := range []struct {
		name        string
		method      string
		path        string
		status      int
		contentType string
		want        pageCache
	}{
		{"current season page", http.MethodGet, "/seasons/2026/playoffs/matches/abc", http.StatusOK, html, pageLive},
		{"past season page", http.MethodGet, "/seasons/2021/regular-season/matches/abc", http.StatusOK, html, pagePastSeason},
		{"future season page", http.MethodGet, "/seasons/2027/regular-season", http.StatusOK, html, pageLive},
		{"page outside a season", http.MethodGet, "/", http.StatusOK, html, pageLive},
		{"explore", http.MethodGet, "/explore", http.StatusOK, html, pageExplore},
		{"explore view", http.MethodGet, "/explore/team-seasons", http.StatusOK, html, pageExplore},
		{"not explore", http.MethodGet, "/explorer", http.StatusOK, html, pageLive},
		{"malformed season", http.MethodGet, "/seasons/20x1/regular-season", http.StatusOK, html, pageLive},
		{"past season error page", http.MethodGet, "/seasons/2021/regular-season", http.StatusInternalServerError, html, pageNotCached},
		{"stage redirect is not cached", http.MethodGet, "/seasons/2021/fixtures/", http.StatusSeeOther, html, pageNotCached},
		{"root redirect", http.MethodGet, "/", http.StatusSeeOther, html, pageLive},
		{"seasons redirect", http.MethodGet, "/seasons", http.StatusSeeOther, html, pageLive},
		{"renamed team redirect", http.MethodGet, "/explore/head-to-head/old", http.StatusMovedPermanently, html, pageExplore},
		{"not found", http.MethodGet, "/nope", http.StatusNotFound, "text/plain; charset=utf-8", pageNotFound},
		{"not found past season", http.MethodGet, "/seasons/2021/nope", http.StatusNotFound, html, pageNotFound},
		{"non-HTML success", http.MethodGet, "/cache/status", http.StatusOK, "application/json", pageNotCached},
		{"non-GET request", http.MethodPost, "/seasons/2026/regular-season", http.StatusOK, html, pageNotCached},
	} {
		t.Run(tc.name, func(t *testing.T) {
			request := httptest.NewRequest(tc.method, tc.path, nil)
			if got := pageCacheFor(request, "", tc.status, tc.contentType, "2026"); got != tc.want {
				t.Errorf("pageCacheFor = %d, want %d", got, tc.want)
			}
		})
	}
}

// A handler that writes a body without calling WriteHeader still gets a
// policy, chosen from the sniffed content type.
func TestCacheHeadersWithImplicitHeader(t *testing.T) {
	handler := withCacheHeaders(cachePolicy{currentSeason: "2026"}, http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte("<!doctype html><title>t</title>"))
	}))
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2018/regular-season", nil))
	if got := response.Header().Get(edgeCacheControlHeader); got != edgeCachePastSeasonPage {
		t.Errorf("%s = %q, want %q", edgeCacheControlHeader, got, edgeCachePastSeasonPage)
	}
	if got := response.Header().Get("Cache-Tag"); got != "nwsl-page" {
		t.Errorf("Cache-Tag = %q, want nwsl-page", got)
	}
}

// Cloudflare serves no stale copy, not even while the server is down, when the
// policy it reads carries a directive that demands revalidation (s-maxage
// implies proxy-revalidate). Every edge policy must let the edge answer with
// its copy when the server fails, and every one but the degraded page's must
// let it answer with its copy while it revalidates.
func TestEdgePoliciesServeStale(t *testing.T) {
	for _, policy := range []string{
		edgeCacheCurrentPage, edgeCachePurgedCurrentPage,
		edgeCachePastSeasonPage, edgeCachePurgedPastSeasonPage,
		edgeCacheExplorePage, edgeCachePurgedExplorePage,
		edgeCacheDegradedPage,
	} {
		if revalidates := strings.Contains(policy, "stale-while-revalidate="); revalidates == (policy == edgeCacheDegradedPage) {
			t.Errorf("edge policy %q: stale-while-revalidate = %t", policy, revalidates)
		}
		for _, directive := range []string{"s-maxage", "proxy-revalidate", "must-revalidate", "no-cache"} {
			if strings.Contains(policy, directive) {
				t.Errorf("edge policy %q contains %s", policy, directive)
			}
		}
		if !strings.Contains(policy, "stale-if-error=") {
			t.Errorf("edge policy %q has no stale-if-error", policy)
		}
	}
}
