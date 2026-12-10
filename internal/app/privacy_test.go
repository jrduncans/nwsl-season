package app

import (
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func TestPrivacyPageNamesEachRecipientRetentionAndTurnstile(t *testing.T) {
	request := httptest.NewRequest(http.MethodGet, "/privacy", nil)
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
	requireExact(t, body, "main h1", "Privacy")
	requireText(t, body, "main", "no accounts, ads, or tracking cookies")
	requireExact(t, body, "main h2", "Cloudflare", "Honeycomb", "The server", "Forecast Lab and clinching scenarios")
	requireText(t, body, "main", "31 days", "60 days", "up to 30 days")
	// The proxy in front of the server traces every request it forwards, so the
	// page must not say Honeycomb gets only a sample.
	requireText(t, body, "main", "every request that reaches it")
	requireElements(t, body, `main a[href="https://www.cloudflare.com/turnstile-privacy-policy/"]`)
	requireAttr(t, body, ".footer-links a[href=privacy]", "href", "privacy")
	forbidText(t, body, ".site-footer", "Data last fetched", "Data fetch time unavailable")
}

func TestFooterLinksPrivacyPageRelativeToEachPage(t *testing.T) {
	for _, tc := range []struct{ stylesheet, want string }{
		{"static/site.abc.css", "privacy"},
		{"../../static/site.abc.css", "../../privacy"},
		{"../../../nwsl/static/site.abc.css", "../../../nwsl/privacy"},
	} {
		if got := sitePath(tc.stylesheet, "privacy"); got != tc.want {
			t.Errorf("sitePath(%q) = %q, want %q", tc.stylesheet, got, tc.want)
		}
	}

	store := fakeStore{season: testSeasonData()}
	request := httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season", nil)
	response := httptest.NewRecorder()
	NewHandlerWithOptions(store, Options{CurrentSeason: "2026", Rules: testRules(30), Location: time.UTC}).ServeHTTP(response, request)
	requireElements(t, response.Body.String(), `.site-footer a[href="../../privacy"]`)
}
