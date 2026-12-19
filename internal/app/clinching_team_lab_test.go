package app

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/engine"
	"github.com/jrduncans/nwsl-season/internal/simulation"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
)

const clinchingKCPage = "/seasons/2026/regular-season/clinching/kansas-city-current"

// linkedClinchingTeamData returns the versioned clinching data file path and
// contents linked by pagePath.
func linkedClinchingTeamData(t *testing.T, handler http.Handler, pagePath string) (string, []byte) {
	t.Helper()
	page := fetch(t, handler, pagePath)
	link := regexp.MustCompile(`data-scenario-data="(data/team\.[0-9a-f]{12}\.json)"`).FindStringSubmatch(page.Body.String())
	if link == nil {
		t.Fatalf("status %d, and no versioned clinching data file linked: %s", page.Code, page.Body.String())
	}
	path := "/seasons/2026/regular-season/clinching/" + link[1]
	file := fetch(t, handler, path)
	if file.Code != http.StatusOK || file.Header().Get("Content-Type") != "application/json" || !strings.Contains(file.Header().Get("Cache-Control"), "immutable") {
		t.Fatalf("data file %s: status %d, headers %v", path, file.Code, file.Header())
	}
	return path, file.Body.Bytes()
}

// drawnClinchingRoot extracts the inner HTML of [data-scenario-root] from a
// full page or /api/ response.
func drawnClinchingRoot(t *testing.T, response *httptest.ResponseRecorder) string {
	t.Helper()
	_, rest, found := strings.Cut(response.Body.String(), "<div data-scenario-root")
	_, rest, closed := strings.Cut(rest, ">")
	if response.Code != http.StatusOK || !found || !closed {
		t.Fatalf("status %d, and no scenario root: %s", response.Code, response.Body.String())
	}
	// Strip the closing </div> of data-scenario-root (either at end of /api/
	// response or right before </main>).
	if before, _, ok := strings.Cut(rest, "</main>"); ok {
		rest = before
	}
	rest = strings.TrimSpace(rest)
	rest = strings.TrimSuffix(rest, "</div>")
	return strings.TrimSpace(rest)
}

func clinchingTeamIDByAbbr(t *testing.T, data cache.SeasonData, abbr string) string {
	t.Helper()
	for _, team := range data.Teams {
		if team.Abbreviation == abbr {
			return team.ID
		}
	}
	t.Fatalf("team %q not found", abbr)
	return ""
}

func clinchingPendingGameIDs(data cache.SeasonData) []string {
	ids := []string{}
	for _, g := range data.Games {
		if g.Status == simulation.RemainingStatus {
			ids = append(ids, g.ASAID)
		}
	}
	slices.Sort(ids)
	return ids
}

// A browser has only the season's clinching data file and the engine. From
// those it must draw the exact same HTML as the server, which computes the
// forecast through its shared executor and passes it to the engine.
func TestClinchingTeamBrowsersDrawWhatTheServerDraws(t *testing.T) {
	t.Parallel()
	for _, firstPending := range []int{26, 27} {
		t.Run(fmt.Sprintf("matchday-%d", firstPending), func(t *testing.T) {
			t.Parallel()
			store := clinchingSeasonStore(t, firstPending)
			app := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 500, BrowserScenarios: true})
			_, dataFile := linkedClinchingTeamData(t, app, clinchingKCPage)
			kc := clinchingTeamIDByAbbr(t, store.season, "KC")
			orl := clinchingTeamIDByAbbr(t, store.season, "ORL")
			pending := clinchingPendingGameIDs(store.season)
			p1 := pending[0] + ":h"
			p2 := pending[1] + ":a"

			for name, tc := range map[string]struct {
				target  string
				teamID  string
				assumed []string
			}{
				"contender baseline": {target: clinchingKCPage, teamID: kc},
				"eliminated":         {target: "/seasons/2026/regular-season/clinching/orlando-pride", teamID: orl},
				"one assumption":     {target: "/api" + clinchingKCPage + "?p=" + url.QueryEscape(p1), teamID: kc, assumed: []string{p1}},
				"two assumptions":    {target: "/api" + clinchingKCPage + "?p=" + url.QueryEscape(p1) + "&p=" + url.QueryEscape(p2), teamID: kc, assumed: []string{p1, p2}},
			} {
				t.Run(name, func(t *testing.T) {
					rec := httptest.NewRecorder()
					app.ServeHTTP(rec, sameOriginRequest(tc.target))
					server := drawnClinchingRoot(t, rec)
					browser, err := engine.DrawClinchingTeam(context.Background(), engine.ClinchingTeamRequest{
						Data:    dataFile,
						Team:    tc.teamID,
						Assumed: tc.assumed,
					})
					if err != nil {
						t.Fatal(err)
					}
					if strings.TrimSpace(browser) != server {
						t.Errorf("browser differs from server:\nbrowser:\n%s\n\nserver:\n%s", browser, server)
					}
				})
			}
		})
	}
}

// The browser explains an invalid or stale clinching scenario in the endpoint's
// exact words.
func TestClinchingTeamBrowsersRefuseWhatTheServerRefuses(t *testing.T) {
	t.Parallel()
	store := clinchingSeasonStore(t, 26)
	app := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, BrowserScenarios: true})
	_, dataFile := linkedClinchingTeamData(t, app, clinchingKCPage)
	kc := clinchingTeamIDByAbbr(t, store.season, "KC")
	pending := clinchingPendingGameIDs(store.season)
	completed := ""
	for _, g := range store.season.Games {
		if g.Status != simulation.RemainingStatus {
			completed = g.ASAID
			break
		}
	}
	thirteen := make([]string, 13)
	for i := range thirteen {
		thirteen[i] = string(rune('a'+i)) + ":h"
	}
	for name, tc := range map[string]struct {
		query   string
		assumed []string
	}{
		"played match":     {"p=" + url.QueryEscape(completed+":h"), []string{completed + ":h"}},
		"unknown match":    {"p=gone%3Ah", []string{"gone:h"}},
		"unreadable":       {"p=" + url.QueryEscape(pending[0]+":x"), []string{pending[0] + ":x"}},
		"too many results": {"p=" + strings.ReplaceAll(strings.Join(thirteen, "&p="), ":", "%3A"), thirteen},
	} {
		t.Run(name, func(t *testing.T) {
			rec := httptest.NewRecorder()
			app.ServeHTTP(rec, sameOriginRequest("/api"+clinchingKCPage+"?"+tc.query))
			if rec.Code != http.StatusBadRequest && rec.Code != http.StatusConflict {
				t.Fatalf("endpoint answered %d: %s", rec.Code, rec.Body.String())
			}
			_, err := engine.DrawClinchingTeam(context.Background(), engine.ClinchingTeamRequest{
				Data:    dataFile,
				Team:    kc,
				Assumed: tc.assumed,
			})
			if want := strings.TrimSpace(rec.Body.String()); err == nil || err.Error() != want {
				t.Errorf("browser refused with %v, server refused with %q", err, want)
			}
		})
	}
}

// TestClinchingTeamSandboxBrowserMatchesServer compares the browser path
// (data file + engine) with the server on the local matchday25 and matchday26
// sandboxes when present.
func TestClinchingTeamSandboxBrowserMatchesServer(t *testing.T) {
	t.Parallel()
	entry, ok := competition.LookupSlug("2026", "regular-season")
	if !ok {
		t.Fatal("missing 2026 regular-season entry")
	}
	loc, err := time.LoadLocation("America/Los_Angeles")
	if err != nil {
		t.Fatal(err)
	}
	dataRoot, err := os.OpenRoot(filepath.Join("..", "..", "data"))
	if err != nil {
		t.Skipf("local sandbox data directory not present: %v", err)
	}
	defer func() { _ = dataRoot.Close() }()

	for _, md := range []string{"matchday25", "matchday26"} {
		t.Run(md, func(t *testing.T) {
			src, err := dataRoot.Open(filepath.Join(md, "nwsl-season.sqlite"))
			if err != nil {
				t.Skipf("sandbox %s not present: %v", md, err)
			}
			dstPath := filepath.Join(t.TempDir(), "nwsl-season.sqlite")
			dst, err := os.Create(dstPath) // #nosec G304 -- t.TempDir() path.
			if err != nil {
				_ = src.Close()
				t.Fatal(err)
			}
			_, copyErr := io.Copy(dst, src)
			_ = src.Close()
			_ = dst.Close()
			if copyErr != nil {
				t.Fatal(copyErr)
			}
			store, err := cache.Open(context.Background(), dstPath)
			if err != nil {
				t.Fatal(err)
			}
			defer func() { _ = store.Close() }()
			data, err := store.Season(context.Background(), "2026", entry.Stage)
			if err != nil {
				t.Fatal(err)
			}
			app := NewApplication(store, Options{CurrentSeason: "2026", Location: loc, ForecastIterations: 500, BrowserScenarios: true})
			_, dataFile := linkedClinchingTeamData(t, app, clinchingKCPage)
			paths := newExploreTeamPaths([]cache.HistoricalSeason{{Entry: entry, Data: data}})
			pending := clinchingPendingGameIDs(data)
			assumed := []string{pending[0] + ":h", pending[1] + ":d"}
			q := url.Values{"p": assumed}

			for _, abbr := range []string{"KC", "LA", "SD", "SEA", "ORL"} {
				teamID := clinchingTeamIDByAbbr(t, data, abbr)
				slug, _ := paths.slug(teamID)
				for _, withAssumed := range []bool{false, true} {
					target := "/seasons/2026/regular-season/clinching/" + slug
					reqAssumed := []string(nil)
					if withAssumed {
						target = "/api" + target + "?" + q.Encode()
						reqAssumed = assumed
					}
					rec := httptest.NewRecorder()
					app.ServeHTTP(rec, sameOriginRequest(target))
					server := drawnClinchingRoot(t, rec)
					browser, err := engine.DrawClinchingTeam(context.Background(), engine.ClinchingTeamRequest{
						Data:    dataFile,
						Team:    teamID,
						Assumed: reqAssumed,
					})
					if err != nil {
						t.Fatalf("%s assumed=%t: %v", abbr, withAssumed, err)
					}
					if strings.TrimSpace(browser) != server {
						t.Errorf("%s assumed=%t: browser and server differ", abbr, withAssumed)
					}
				}
			}
		})
	}
}

func TestClinchingTeamFileVersionsAndBrowserAttrs(t *testing.T) {
	t.Parallel()
	store := clinchingSeasonStore(t, 26)
	kc := clinchingTeamIDByAbbr(t, store.season, "KC")
	onApp := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, BrowserScenarios: true})
	path, _ := linkedClinchingTeamData(t, onApp, clinchingKCPage)

	page := fetch(t, onApp, clinchingKCPage)
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-kind", "clinching")
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-team", kc)
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-worker", staticURL(clinchingKCPage, scenarioWorkerFile))
	requireAttr(t, page.Body.String(), "[data-scenario-root]", "data-scenario-engine", staticURL(clinchingKCPage, engineFile))
	forbidElements(t, page.Body.String(), "[data-scenario-model]")

	old := fetch(t, onApp, "/seasons/2026/regular-season/clinching/data/team.0123456789ab.json")
	if location := old.Header().Get("Location"); old.Code != http.StatusTemporaryRedirect || !strings.HasSuffix(path, "/"+location) {
		t.Errorf("old version answered %d with Location %q, want redirect to %s", old.Code, location, path)
	}
	if plain := fetch(t, onApp, "/seasons/2026/regular-season/clinching/data/team.json"); plain.Code != http.StatusOK || plain.Header().Get("Cache-Control") != "no-cache" {
		t.Errorf("unversioned answered %d with Cache-Control %q", plain.Code, plain.Header().Get("Cache-Control"))
	}

	offApp := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, BrowserScenarios: false})
	off := fetch(t, offApp, clinchingKCPage)
	requireElements(t, off.Body.String(), "[data-scenario-root]")
	forbidElements(t, off.Body.String(), "[data-scenario-worker]")

	// 404 when file name or season is unknown, or before rest-of-season team
	// pages exist, or once the season is complete.
	earlyApp := NewApplication(clinchingSeasonStore(t, 23), Options{CurrentSeason: "2026", Location: time.UTC, BrowserScenarios: true})
	completeStore := fullFakeStore{season: completeCatalogSeasonData()}
	completeApp := NewApplication(completeStore, Options{CurrentSeason: "2026", Location: time.UTC, BrowserScenarios: true})
	for name, resp := range map[string]*httptest.ResponseRecorder{
		"other file":      fetch(t, onApp, "/seasons/2026/regular-season/clinching/data/other.json"),
		"unknown season":  fetch(t, onApp, "/seasons/2099/regular-season/clinching/data/team.json"),
		"early season":    fetch(t, earlyApp, "/seasons/2026/regular-season/clinching/data/team.json"),
		"complete season": fetch(t, completeApp, "/seasons/2026/regular-season/clinching/data/team.json"),
	} {
		if resp.Code != http.StatusNotFound {
			t.Errorf("%s answered %d, want 404", name, resp.Code)
		}
	}
}

type failingArchiveClinchingStore struct {
	fullFakeStore
}

func (failingArchiveClinchingStore) HistoricalRegularSeasons(context.Context) ([]cache.HistoricalSeason, error) {
	return nil, errors.New("archive unavailable")
}

// TestClinchingTeamFileDegraded checks that a degraded data file (failing
// historical archive OR failing forecast fit) serves its own matching hash
// normally, but answers an uncached 500 for mismatched or unversioned requests
// so browsers fall back to /api/ instead of being redirected to degraded bytes.
// A season without a forecast by design is not degraded.
func TestClinchingTeamFileDegraded(t *testing.T) {
	t.Parallel()
	checkDegraded := func(t *testing.T, handler http.Handler) {
		t.Helper()
		page := fetch(t, handler, clinchingKCPage)
		if page.Code != http.StatusOK {
			t.Fatalf("page status %d", page.Code)
		}
		if edge := page.Header().Get(edgeCacheControlHeader); edge != edgeCacheDegradedPage {
			t.Errorf("page edge cache = %q, want degraded %q", edge, edgeCacheDegradedPage)
		}
		// Matching degraded hash serves 200 immutable.
		path, _ := linkedClinchingTeamData(t, handler, clinchingKCPage)
		if !strings.Contains(path, "/clinching/data/team.") {
			t.Fatalf("unexpected data path %q", path)
		}
		// Mismatched hash (as from a previously cached healthy page) must NOT
		// redirect to the degraded file; it returns an uncached 500 with a
		// recorded page-load cause rather than http.unrecorded_server_error.
		mismatch, mismatchSpan := serveTraced(t, handler, "/seasons/2026/regular-season/clinching/data/team.0123456789ab.json")
		if mismatch.Code != http.StatusInternalServerError || mismatch.Header().Get("Cache-Control") != cacheControlNoStore {
			t.Errorf("mismatched hash: status %d, Cache-Control %q, want 500 no-store", mismatch.Code, mismatch.Header().Get("Cache-Control"))
		}
		requireServerErrorSpan(t, mismatchSpan, nwslconv.ErrorCodeHTTPPageLoad, telemetry.ErrorTypeOther)
		// Unversioned request also returns uncached 500 with a recorded cause.
		unversioned, unversionedSpan := serveTraced(t, handler, "/seasons/2026/regular-season/clinching/data/team.json")
		if unversioned.Code != http.StatusInternalServerError || unversioned.Header().Get("Cache-Control") != cacheControlNoStore {
			t.Errorf("unversioned: status %d, Cache-Control %q, want 500 no-store", unversioned.Code, unversioned.Header().Get("Cache-Control"))
		}
		requireServerErrorSpan(t, unversionedSpan, nwslconv.ErrorCodeHTTPPageLoad, telemetry.ErrorTypeOther)
	}

	t.Run("failing score-record archive", func(t *testing.T) {
		t.Parallel()
		store := failingArchiveClinchingStore{fullFakeStore: clinchingSeasonStore(t, 26)}
		app := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, BrowserScenarios: true})
		checkDegraded(t, app)
		rules, _ := competition.ForSeason("2026", "Regular Season")
		built, err := app.app.clinchingTeamData(context.Background(), "2026", rules, store.season, true)
		if err != nil {
			t.Fatal(err)
		}
		if !built.degraded || built.degradedErr == nil || !strings.Contains(built.degradedErr.Error(), "score-record archive") {
			t.Errorf("degraded=%t degradedErr=%v, want score-record archive cause", built.degraded, built.degradedErr)
		}
	})

	t.Run("failing forecast fit", func(t *testing.T) {
		t.Parallel()
		store := clinchingSeasonStore(t, 26)
		// A negative xG value makes forecast.Default().Model.Fit return an error.
		for _, g := range store.season.Games {
			if g.Status != simulation.RemainingStatus {
				store.season.XGoals = []cache.GameXG{{
					GameID: g.ASAID, Availability: cache.XGAvailable,
					HomeXG: sql.NullFloat64{Float64: -1, Valid: true},
					AwayXG: sql.NullFloat64{Float64: 1, Valid: true},
				}}
				break
			}
		}
		app := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, BrowserScenarios: true})
		checkDegraded(t, app)
		// Also verify clinchingTeamData keeps the underlying forecast-fit cause.
		rules, _ := competition.ForSeason("2026", "Regular Season")
		built, err := app.app.clinchingTeamData(context.Background(), "2026", rules, store.season, true)
		if err != nil {
			t.Fatal(err)
		}
		if !built.degraded || built.degradedErr == nil || !strings.Contains(built.degradedErr.Error(), "invalid xG") {
			t.Errorf("degraded=%t degradedErr=%v, want underlying invalid xG cause", built.degraded, built.degradedErr)
		}
	})

	t.Run("no forecast by design is not degraded", func(t *testing.T) {
		t.Parallel()
		store := clinchingSeasonStore(t, 26)
		// Rules with 6 playoff places do not match 2026's 8-team playoff bracket
		// (4 seed pairs), so no forecast is expected by design.
		rules, _ := competition.ForSeason("2026", "Regular Season")
		for i := range rules.Achievements {
			if rules.Achievements[i].ID == competition.AchievementPlayoffs {
				rules.Achievements[i].TopK = 6
			}
		}
		app := NewApplication(store, Options{CurrentSeason: "2026", Rules: rules, Location: time.UTC, ForecastIterations: 200, BrowserScenarios: true})
		unversioned := fetch(t, app, "/seasons/2026/regular-season/clinching/data/team.json")
		if unversioned.Code != http.StatusOK {
			t.Fatalf("unversioned status %d, want 200", unversioned.Code)
		}
		var decoded engine.ClinchingTeamData
		if err := json.Unmarshal(unversioned.Body.Bytes(), &decoded); err != nil {
			t.Fatal(err)
		}
		if decoded.Forecast != nil {
			t.Errorf("expected nil forecast when playoff places don't match seed pairs")
		}
	})
}

// Names come from the source, so the engine must escape them.
func TestClinchingTeamEscapesNames(t *testing.T) {
	t.Parallel()
	store := clinchingSeasonStore(t, 26)
	app := NewApplication(store, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 200, BrowserScenarios: true})
	_, encoded := linkedClinchingTeamData(t, app, clinchingKCPage)
	var data engine.ClinchingTeamData
	if err := json.Unmarshal(encoded, &data); err != nil {
		t.Fatal(err)
	}
	data.Teams[0].Name = `<script>"it's"`
	encoded, err := json.Marshal(data)
	if err != nil {
		t.Fatal(err)
	}
	html, err := engine.DrawClinchingTeam(context.Background(), engine.ClinchingTeamRequest{Data: encoded, Team: data.Teams[0].ID})
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(html, "<script") || strings.Contains(html, `"it`) || strings.Contains(html, "it's") {
		t.Errorf("a team name is not escaped: %s", html)
	}
}
