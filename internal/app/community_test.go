package app

import (
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func TestCommunityPageLinksEachSite(t *testing.T) {
	request := httptest.NewRequest(http.MethodGet, "/community", nil)
	response := httptest.NewRecorder()

	NewHandlerWithOptions(nil, Options{CurrentSeason: "2026", Rules: testRules(30), Location: time.UTC}).ServeHTTP(response, request)

	if response.Code != http.StatusOK {
		t.Fatalf("status = %d, want %d; body=%s", response.Code, http.StatusOK, response.Body.String())
	}
	if got := response.Header().Get("Cache-Control"); got != cacheControlPage {
		t.Errorf("Cache-Control = %q, want %q", got, cacheControlPage)
	}
	if got := response.Header().Get("Cache-Tag"); got != "nwsl-page" {
		t.Errorf("cache tags = %q, want only the deploy-invalidated page tag", got)
	}
	body := response.Body.String()
	requireExact(t, body, "main h1", "Community")
	requireExact(t, body, "main h2", "American Soccer Analysis (ASA)", "goalsadded.com", "NWSL Elo Projections", "Expected Own Goals")
	for _, href := range []string{
		"https://www.americansocceranalysis.com/",
		"https://goalsadded.com/players?league=nwsl",
		"https://tlarner1.github.io/nwsl-predictions/",
		"https://xowngoals.com/",
	} {
		requireElements(t, body, `main h2 a[href="`+href+`"]`)
	}
	requireAttr(t, body, `.footer-links a[href=community]`, "href", "community")
	forbidText(t, body, ".site-footer", "Data last fetched", "Data fetch time unavailable")
}

func TestFooterLinksCommunityPageRelativeToEachPage(t *testing.T) {
	store := fakeStore{season: testSeasonData()}
	request := httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season", nil)
	response := httptest.NewRecorder()
	NewHandlerWithOptions(store, Options{CurrentSeason: "2026", Rules: testRules(30), Location: time.UTC}).ServeHTTP(response, request)
	requireElements(t, response.Body.String(), `.site-footer a[href="../../community"]`)
}
