package app

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"regexp"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
)

// explorePayloadFields maps each browser payload, by the id of the script
// element that once embedded it, to the part and member that now carry it.
var explorePayloadFields = map[string]struct{ part, member string }{
	"explore-data":              {"all", "chartData"},
	"explore-team-data":         {"all", "teamSeasons"},
	"explore-context-data":      {"all", "historyContext"},
	"explore-home-data":         {"all", "homeAdvantage"},
	"explore-h2h-data":          {"shared", "h2h"},
	"explore-team-seasons-data": {"shared", "teamSeasons"},
	"explore-threshold-data":    {"shared", "thresholds"},
	"explore-parity-data":       {"shared", "parity"},
	"explore-views":             {"shared", "views"},
}

// explorePayload fetches one payload as a browser does, through the versions
// file, and returns its JSON.
func explorePayload(t testing.TB, handler http.Handler, id string) string {
	t.Helper()
	field, ok := explorePayloadFields[id]
	if !ok {
		t.Fatalf("unknown Explore payload %q", id)
	}
	response := getExploreData(t, handler, field.part)
	if response.Code != http.StatusOK {
		t.Fatalf("%s: status %d", id, response.Code)
	}
	var members map[string]json.RawMessage
	if err := json.Unmarshal(response.Body.Bytes(), &members); err != nil {
		t.Fatalf("%s: %v", id, err)
	}
	return string(members[field.member])
}

// archivePayload is explorePayload for an archive.
func archivePayload(t testing.TB, archive []cache.HistoricalSeason, id string) string {
	t.Helper()
	return explorePayload(t, NewHandlerWithOptions(&archiveHTTPStore{archive: archive}, Options{ForecastIterations: 20}), id)
}

// exploreDataLink is part's path in the versions file.
func exploreDataLink(t testing.TB, handler http.Handler, part string) string {
	t.Helper()
	response := get(t, handler, exploreVersionsPath)
	if response.Code != http.StatusOK {
		t.Fatalf("versions: status %d: %s", response.Code, response.Body.String())
	}
	var files map[string]string
	if err := json.Unmarshal(response.Body.Bytes(), &files); err != nil {
		t.Fatal(err)
	}
	if files[part] == "" {
		t.Fatalf("the versions file names no %s: %v", part, files)
	}
	return exploreDataPath + files[part]
}

func getExploreData(t testing.TB, handler http.Handler, part string) *httptest.ResponseRecorder {
	t.Helper()
	return get(t, handler, exploreDataLink(t, handler, part))
}

// exploreViewsHTML is the shared file of every view's default render, inside
// the root explore.js adds them to.
func exploreViewsHTML(t testing.TB, handler http.Handler) string {
	t.Helper()
	var views string
	if err := json.Unmarshal(getExploreData(t, handler, exploreViewsPart).Body.Bytes(), &views); err != nil {
		t.Fatal(err)
	}
	return `<div data-explore data-basis="all">` + views + `</div>`
}

// TestExplorePagesHoldOnlyTheirOwnView checks that a page has its own view's
// content and the versions link, and names no versioned data file, which
// would change it with every result.
func TestExplorePagesHoldOnlyTheirOwnView(t *testing.T) {
	handler := NewHandlerWithOptions(&archiveHTTPStore{archive: apptest.Scenario(t, apptest.ScenarioTeamHistory)}, Options{ForecastIterations: 20})
	for _, group := range exploreViewGroups {
		for _, view := range group.Views {
			target := exploreViewPath(view)
			response := get(t, handler, target)
			if response.Code != http.StatusOK {
				t.Fatalf("%s: status %d", target, response.Code)
			}
			body := response.Body.String()
			panels := find(t, body, "[data-panel]")
			if len(panels) != 1 || attr(panels[0], "data-panel") != view.Key {
				t.Errorf("%s holds %d views, want only %s", target, len(panels), view.Key)
			}
			if versioned := regexp.MustCompile(`data/[a-z-]+\.[0-9a-f]{12}\.json`).FindString(body); versioned != "" {
				t.Errorf("%s names the data file %s", target, versioned)
			}
			want := relativeURL(target, exploreVersionsPath)
			requireAttr(t, body, "[data-explore]", "data-versions-url", want)
			requireAttr(t, body, `head link[rel="preload"]`, "href", want)
		}
	}
}

func TestExploreDataCaching(t *testing.T) {
	archive := penaltyArchive(t, 20)
	handler := NewHandlerWithOptions(&archiveHTTPStore{archive: archive}, Options{ForecastIterations: 20})
	versions := get(t, handler, exploreVersionsPath)
	if got := versions.Header().Get("Cache-Control"); got != cacheControlPage {
		t.Errorf("versions Cache-Control = %q, want %q", got, cacheControlPage)
	}
	if got := versions.Header().Get(edgeCacheControlHeader); got != edgeCacheExplorePage {
		t.Errorf("versions %s = %q, want %q", edgeCacheControlHeader, got, edgeCacheExplorePage)
	}
	for _, part := range exploreDataParts() {
		data := getExploreData(t, handler, part)
		if data.Code != http.StatusOK || data.Header().Get("Cache-Control") != "public, max-age=31536000, immutable" || data.Header().Get("Content-Type") != "application/json" {
			t.Errorf("%s: status %d, Cache-Control %q, Content-Type %q; want the named version", part, data.Code, data.Header().Get("Cache-Control"), data.Header().Get("Content-Type"))
		}
	}
	current := getExploreData(t, handler, "all")
	etag := current.Header().Get("ETag")
	if current.Code != http.StatusOK || etag == "" {
		t.Fatalf("status %d, ETag %q", current.Code, etag)
	}

	stale := httptest.NewRecorder()
	handler.ServeHTTP(stale, httptest.NewRequest(http.MethodGet, "/explore/data/all.000000000000.json", nil))
	if stale.Code != http.StatusTemporaryRedirect || !strings.HasPrefix(stale.Header().Get("Location"), "all.") || strings.Contains(stale.Header().Get("Location"), "000000000000") {
		t.Errorf("stale version: status %d, location %q; want a redirect to the current file", stale.Code, stale.Header().Get("Location"))
	}
	unversioned := httptest.NewRecorder()
	handler.ServeHTTP(unversioned, httptest.NewRequest(http.MethodGet, "/explore/data/all.json", nil))
	if unversioned.Code != http.StatusOK || unversioned.Header().Get("Cache-Control") != "no-cache" || unversioned.Body.String() != current.Body.String() {
		t.Errorf("unversioned: status %d, Cache-Control %q; want the current payload, revalidated", unversioned.Code, unversioned.Header().Get("Cache-Control"))
	}
	// The edge keeps the unversioned payload like an Explore page, until the
	// next nwsl-explore purge, instead of asking the server every time.
	if got := unversioned.Header().Get(edgeCacheControlHeader); got != edgeCacheExplorePage {
		t.Errorf("unversioned %s = %q, want %q", edgeCacheControlHeader, got, edgeCacheExplorePage)
	}
	if got := unversioned.Header().Get("Cache-Tag"); got != "nwsl-explore" {
		t.Errorf("unversioned Cache-Tag = %q, want nwsl-explore", got)
	}

	revalidated := httptest.NewRecorder()
	request := httptest.NewRequest(http.MethodGet, "/explore/data/all.json", nil)
	request.Header.Set("If-None-Match", etag)
	handler.ServeHTTP(revalidated, request)
	if revalidated.Code != http.StatusNotModified || revalidated.Body.Len() != 0 {
		t.Errorf("revalidation: status %d, %d bytes; want 304", revalidated.Code, revalidated.Body.Len())
	}

	for _, target := range []string{"/explore/data/other.json", "/explore/data/all", "/explore/data/"} {
		missing := httptest.NewRecorder()
		handler.ServeHTTP(missing, httptest.NewRequest(http.MethodGet, target, nil))
		if missing.Code != http.StatusNotFound {
			t.Errorf("%s: status %d, want 404", target, missing.Code)
		}
	}
}
