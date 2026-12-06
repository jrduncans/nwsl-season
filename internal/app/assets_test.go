package app

import (
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestStaticAssetsCacheByContentVersion(t *testing.T) {
	handler := NewHandler(fakeStore{season: testSeasonData()})
	version := staticVersions["site.css"]
	for _, tc := range []struct {
		name, file, cacheControl string
	}{
		{"current version", versionedName("site.css", version), "public, max-age=31536000, immutable"},
		{"unversioned", "site.css", "no-cache"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			response := httptest.NewRecorder()
			handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/static/"+tc.file, nil))
			if response.Code != http.StatusOK {
				t.Fatalf("status = %d, want 200", response.Code)
			}
			if got := response.Header().Get("Cache-Control"); got != tc.cacheControl {
				t.Errorf("Cache-Control = %q, want %q", got, tc.cacheControl)
			}
			if got, want := response.Header().Get("ETag"), `"`+version+`"`; got != want {
				t.Errorf("ETag = %q, want %q", got, want)
			}
		})
	}

	stale := httptest.NewRecorder()
	handler.ServeHTTP(stale, httptest.NewRequest(http.MethodGet, "/static/site.000000000000.css", nil))
	if stale.Code != http.StatusTemporaryRedirect || stale.Header().Get("Location") != versionedName("site.css", version) {
		t.Errorf("stale version: status %d, location %q; want a redirect to the current file", stale.Code, stale.Header().Get("Location"))
	}
	// A directory is not listed, with or without its trailing slash.
	for _, target := range []string{"/static/nope.000000000000.css", "/static/nope.css", "/static/", "/static/vendor", "/static/vendor/", "/static/vendor/chart.js-4.5.1/"} {
		missing := httptest.NewRecorder()
		handler.ServeHTTP(missing, httptest.NewRequest(http.MethodGet, target, nil))
		if missing.Code != http.StatusNotFound {
			t.Errorf("%s status = %d, want 404", target, missing.Code)
		}
	}

	request := httptest.NewRequest(http.MethodGet, "/static/site.css", nil)
	request.Header.Set("If-None-Match", `"`+version+`"`)
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, request)
	if response.Code != http.StatusNotModified {
		t.Errorf("revalidation status = %d, want 304", response.Code)
	}
}
