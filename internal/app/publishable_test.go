package app

import (
	"context"
	"database/sql"
	"encoding/json"
	"encoding/xml"
	"maps"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/fixtures"
)

const publishableRoot = "https://example.test"

// publishedFiles renders every page the sitemap lists, the sitemap, the
// last-fetched file and Explore's data files, as a publisher
// would save them.
func publishedFiles(t *testing.T, db *cache.DB) map[string]string {
	t.Helper()
	// A new application, so nothing comes from an earlier render.
	application := NewApplication(db, Options{CurrentSeason: "2026", Location: time.UTC, ForecastIterations: 20, PublicURL: publishableRoot})
	files := map[string]string{}
	read := func(path string) string {
		t.Helper()
		if body, ok := files[path]; ok {
			return body
		}
		response := httptest.NewRecorder()
		application.ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
		if response.Code != http.StatusOK {
			t.Fatalf("%s: status = %d: %s", path, response.Code, response.Body.String())
		}
		files[path] = response.Body.String()
		return files[path]
	}
	read(lastFetchedPath)
	var sitemap sitemapURLSet
	if err := xml.Unmarshal([]byte(read(sitemapPath)), &sitemap); err != nil {
		t.Fatal(err)
	}
	for _, entry := range sitemap.URLs {
		read(strings.TrimPrefix(entry.Loc, publishableRoot))
	}
	var data map[string]string
	if err := json.Unmarshal([]byte(read(exploreVersionsPath)), &data); err != nil {
		t.Fatal(err)
	}
	for _, file := range data {
		read(exploreDataPath + file)
	}
	return files
}

// Publishing uploads the files that changed, so a sync that finds nothing new
// must change only the last-fetched times (docs/static-site-architecture.md).
func TestSyncWithoutChangesLeavesPagesAlone(t *testing.T) {
	ctx := context.Background()
	db, err := cache.Open(ctx, filepath.Join(t.TempDir(), "cache.sqlite"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	scenario := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
	for _, season := range scenario {
		for i := range season.Data.Games {
			season.Data.Games[i].LastUpdatedUTC = "2026-01-01 00:00:00 UTC"
		}
	}
	apptest.SeedArchive(t, db, scenario)
	// A sync that does change something dates the sitemap.
	now := time.Now().UTC()
	team := cache.Team{ASAID: "new-team", Name: "New Team", ShortName: "New", Abbreviation: "NEW", RawJSON: "{}"}
	if _, err := db.UpsertTeams(ctx, []cache.Team{team}, cache.FullRefreshMetadata{Trigger: cache.SourceTriggerCLI, StartedAt: now, FinishedAt: now}); err != nil {
		t.Fatal(err)
	}
	before := publishedFiles(t, db)
	if want := "<lastmod>" + now.Format(time.RFC3339) + "</lastmod>"; !strings.Contains(before[sitemapPath], want) {
		t.Errorf("the sitemap has no %s", want)
	}

	// Store the same rows again, as a later sync does.
	later := now.Add(time.Hour)
	metadata := cache.FullRefreshMetadata{Trigger: cache.SourceTriggerCLI, StartedAt: later, FinishedAt: later}
	for _, season := range scenario {
		name, stage := season.Entry.Season, season.Entry.Stage
		data, err := db.Season(ctx, name, stage)
		if err != nil {
			t.Fatal(err)
		}
		if len(data.Games) == 0 {
			continue
		}
		if _, err := db.UpsertTeams(ctx, []cache.Team{team}, metadata); err != nil {
			t.Fatal(err)
		}
		if _, err := db.ReplaceGameInventory(ctx, name, stage, data.Games, nil, metadata); err != nil {
			t.Fatalf("resync %s: %v", name, err)
		}
		values, err := db.GameXGStates(ctx, name, stage)
		if err != nil {
			t.Fatal(err)
		}
		available := slices.DeleteFunc(values, func(value cache.GameXG) bool { return value.Availability != cache.XGAvailable })
		// The source's rows carry no observation times.
		for i := range available {
			available[i].FirstObservedAt, available[i].LastCheckedAt = nil, time.Time{}
		}
		if _, err := db.ReplaceStageXG(ctx, name, stage, available, metadata); err != nil {
			t.Fatalf("resync %s xG: %v", name, err)
		}
	}
	after := publishedFiles(t, db)

	var changed []string
	for path := range maps.Keys(after) {
		if before[path] != after[path] {
			changed = append(changed, path)
		}
	}
	slices.Sort(changed)
	if !slices.Equal(changed, []string{lastFetchedPath}) {
		t.Errorf("%d of %d files changed, want only %s: %v", len(changed), len(after), lastFetchedPath, changed[:min(len(changed), 20)])
	}
}

// A result must leave alone the Explore pages it has nothing to do with:
// each holds only its own view, and the versions file names the data.
func TestResultLeavesUnrelatedExplorePagesAlone(t *testing.T) {
	ctx := context.Background()
	db, err := cache.Open(ctx, filepath.Join(t.TempDir(), "cache.sqlite"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	scenario := apptest.CacheScenario(t, apptest.ScenarioSeasonTrend)
	for _, season := range scenario {
		for i := range season.Data.Games {
			season.Data.Games[i].LastUpdatedUTC = "2026-01-01 00:00:00 UTC"
		}
	}
	apptest.SeedArchive(t, db, scenario)
	before := publishedFiles(t, db)

	data, err := db.Season(ctx, "2026", "Regular Season")
	if err != nil {
		t.Fatal(err)
	}
	next := slices.IndexFunc(data.Games, func(game cache.Game) bool { return game.Status == fixtures.PreMatchStatus })
	if next < 0 {
		t.Fatal("no match left to play")
	}
	game := &data.Games[next]
	game.Status, game.HomeScore, game.AwayScore = "FullTime", sql.NullInt64{Int64: 1, Valid: true}, sql.NullInt64{Valid: true}
	now := time.Now().UTC()
	if _, err := db.ReplaceGameInventory(ctx, "2026", "Regular Season", data.Games, nil, cache.FullRefreshMetadata{Trigger: cache.SourceTriggerCLI, StartedAt: now, FinishedAt: now}); err != nil {
		t.Fatal(err)
	}
	after := publishedFiles(t, db)

	if before[exploreVersionsPath] == after[exploreVersionsPath] {
		t.Error("the versions file still names the old data")
	}
	var pairs, changedPairs int
	for path, body := range after {
		changed := before[path] != body
		switch {
		case regexp.MustCompile(`^/explore/(.+/)?20\d\d$`).MatchString(path) && changed:
			t.Errorf("%s changed with a 2026 result", path)
		case regexp.MustCompile(`^/explore/head-to-head/[^/]+/[^/]+$`).MatchString(path):
			pairs++
			if changed {
				changedPairs++
			}
		}
	}
	// The two teams' page from each side.
	if pairs <= 2 || changedPairs != 2 {
		t.Errorf("%d of %d Head to head pairs changed, want the match's 2", changedPairs, pairs)
	}
}
