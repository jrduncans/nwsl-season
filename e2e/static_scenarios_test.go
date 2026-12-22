//go:build e2e

package e2e

import (
	"bufio"
	"context"
	"database/sql"
	"encoding/json"
	"fmt"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/competition"
)

// staticPreview is the program that serves the static site for these tests
// (publisher/examples/preview_tests). `mise run test-e2e` builds it and names it
// here. With it, exploreBase, sharedFixture, and openJourney open the static site;
// without it, as in a plain `go test -tags e2e ./e2e/`, the Go server, to compare the
// two.
var staticPreview = os.Getenv("NWSL_E2E_STATIC_PREVIEW")

// e2eToday is the time that the static site's seasons in progress and just over are
// made for: now, unless NWSL_E2E_TODAY has another time, such as 2027-01-15T12:00:00Z. Browsers then
// have that time too (see newPageWith).
func e2eToday() time.Time {
	value := os.Getenv(e2eTodayEnv)
	if value == "" {
		return time.Now().UTC()
	}
	today, err := time.Parse(time.RFC3339, value)
	if err != nil {
		panic(fmt.Sprintf("%s: %v", e2eTodayEnv, err))
	}
	return today.UTC()
}

const e2eTodayEnv = "NWSL_E2E_TODAY"

// startStaticSite serves the static site until the test ends, and returns its
// address. The arguments are the preview's own.
func startStaticSite(t testing.TB, arguments ...string) string {
	t.Helper()
	_, end := startSpan(t, "e2e.fixture.build", attribute.String("e2e.fixture", "static_site"))
	defer end()
	command := exec.Command(staticPreview, arguments...) //nolint:gosec // G204: the developer names the program
	command.Stderr = os.Stderr
	stdout, err := command.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := command.Start(); err != nil {
		t.Fatalf("start the static site: %v", err)
	}
	t.Cleanup(func() {
		_ = command.Process.Kill()
		_ = command.Wait()
	})
	line, err := bufio.NewReader(stdout).ReadString('\n')
	_, address, found := strings.Cut(strings.TrimSpace(line), "Serving the site at ")
	if err != nil || !found {
		t.Fatalf("the static site didn't start: %q, %v", line, err)
	}
	browserOrigins.Store(address, struct{}{})
	t.Cleanup(func() { browserOrigins.Delete(address) })
	return address
}

// scenarioMatch is what a page can show of a match, from either site's data. Text
// stands in for each optional value, so a missing one differs from zero.
type scenarioMatch struct {
	Kickoff, Home, Away, Stadium, Status    string
	Score, Shootout, XG, XPoints, Penalties string
	ExtraTime                               bool
}

// TestStaticScenariosMatchGo checks that the static site's test data has the same
// teams and matches as the Go fixtures it replaces. It goes when they do.
func TestStaticScenariosMatchGo(t *testing.T) {
	t.Parallel()
	if staticPreview == "" {
		t.Skip("run `mise run test-e2e`")
	}
	for _, scenario := range []string{
		apptest.ScenarioTeams, apptest.ScenarioNoXG, apptest.ScenarioTeamHistory, apptest.ScenarioSeasonTrend,
		apptest.ScenarioOverview, apptest.ScenarioThresholds, apptest.ScenarioSingle,
		scenarioMeetingWithoutXG, scenarioNoPenaltySplit, scenarioPortlandHosts, scenarioFirstMeeting,
		scenarioOneSeason, scenarioEarly, scenarioTrendNoXG, scenarioTrendNoXPoints,
		// Not ScenarioEmpty: its past season is missing most of its matches, which
		// the publisher never accepts. The static site's has no matches at all.
	} {
		t.Run(scenario, func(t *testing.T) {
			t.Parallel()
			folder := t.TempDir()
			startStaticSite(t, scenario, folder)
			goTeams, goMatches := goScenario(t, scenario)
			teams, matches := staticScenario(t, folder)
			for key, match := range matches {
				// The overview scenario's current season has no kickoffs in Go. The
				// publisher's records always have one.
				if want, ok := goMatches[key]; ok && want.Kickoff == "" {
					match.Kickoff = ""
					matches[key] = match
				}
			}
			compareMaps(t, "teams", teams, goTeams)
			compareMaps(t, "matches", matches, goMatches)
		})
	}
	// The Go versions of the rest come from a fake ASA, and have only the current season.
	compareCurrent := func(t *testing.T, scenario, dbPath string, today time.Time) {
		t.Helper()
		folder := t.TempDir()
		startStaticSite(t, scenario, folder, today.Format(time.RFC3339))
		goTeams, goMatches := goCache(t, dbPath)
		teams, matches := staticScenario(t, folder)
		maps.DeleteFunc(teams, func(id, _ string) bool { return !strings.HasPrefix(id, "team-") })
		maps.DeleteFunc(matches, func(key string, _ scenarioMatch) bool { return !strings.HasPrefix(key, currentSeason+"/") })
		compareMaps(t, "teams", teams, goTeams)
		compareMaps(t, "matches", matches, goMatches)
	}
	t.Run(scenarioHalfSeason, func(t *testing.T) {
		t.Parallel()
		f := newFixture(t)
		compareCurrent(t, scenarioHalfSeason, f.DBPath, time.Now().UTC())
	})
	halfXG := lateSeason()
	halfXG.static, halfXG.xg = "late-season-half-xg", 0.5
	for _, cfg := range []journeyConfig{lateSeason(), halfXG, clinchingNeedsSeason()} {
		t.Run(cfg.static, func(t *testing.T) {
			t.Parallel()
			j := newJourney(t, cfg)
			compareCurrent(t, cfg.static, j.cfg.DBPath, j.Clock.Now())
		})
	}
	t.Run("late-season-won", func(t *testing.T) {
		t.Parallel()
		skipOnceGoSeasonEnds(t)
		j := newJourney(t, lateSeason())
		start := j.Clock.Now()
		j.upsert(winFor(j.pendingGameOf(t, teamZero), teamZero))
		j.Clock.Advance(lateRoundsDue)
		j.sync(t)
		compareCurrent(t, "late-season-won", j.cfg.DBPath, start)
	})
	for _, stage := range postseasonStages {
		t.Run(postseasonScenario(stage), func(t *testing.T) {
			t.Parallel()
			j := newJourney(t, finishedSeason(stage))
			if games := postseasonStageGames(j, stage); len(games) > 0 {
				replacePlayoffs(t, j, games)
			}
			compareCurrent(t, postseasonScenario(stage), j.cfg.DBPath, j.Clock.Now())
		})
	}
}

// compareMaps reports the first few differences.
func compareMaps[V comparable](t *testing.T, kind string, got, want map[string]V) {
	t.Helper()
	if len(want) == 0 {
		t.Fatalf("the Go scenario has no %s", kind)
	}
	keys := map[string]bool{}
	for key := range got {
		keys[key] = true
	}
	for key := range want {
		keys[key] = true
	}
	differences := 0
	for _, key := range slices.Sorted(maps.Keys(keys)) {
		static, inStatic := got[key]
		server, inGo := want[key]
		if static == server && inStatic == inGo {
			continue
		}
		if differences++; differences <= 5 {
			t.Errorf("%s: %s\n static %+v (present: %t)\n Go     %+v (present: %t)", kind, key, static, inStatic, server, inGo)
		}
	}
	if differences > 5 {
		t.Errorf("%d differences between %s in all", differences, kind)
	}
}

// goScenario reads a scenario back from the Go server's cache.
func goScenario(t *testing.T, scenario string) (map[string]string, map[string]scenarioMatch) {
	t.Helper()
	path := filepath.Join(t.TempDir(), "scenario.sqlite")
	db, err := cache.Open(context.Background(), path)
	if err != nil {
		t.Fatal(err)
	}
	apptest.SeedArchive(t, db, goArchive(t, scenario))
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	return goCache(t, path)
}

// goCache reads every match from a Go server's cache.
func goCache(t *testing.T, path string) (map[string]string, map[string]scenarioMatch) {
	t.Helper()
	ctx := context.Background()
	db, err := cache.Open(ctx, path)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()

	teams, matches := map[string]string{}, map[string]scenarioMatch{}
	for _, entry := range competition.SourceEntries() {
		data, err := db.Season(ctx, entry.Season, entry.Stage)
		if err != nil {
			t.Fatalf("read %s %s: %v", entry.Season, entry.Stage, err)
		}
		if len(data.Games) == 0 {
			continue
		}
		for _, team := range data.Teams {
			teams[team.ID] = strings.Join([]string{team.Name, team.ShortName, team.Abbreviation}, ", ")
		}
		for _, game := range data.Games {
			var raw struct {
				StadiumID string `json:"stadium_id"`
			}
			if err := json.Unmarshal([]byte(game.RawJSON), &raw); err != nil {
				t.Fatal(err)
			}
			match := scenarioMatch{
				Home: game.HomeTeamID, Away: game.AwayTeamID, Stadium: raw.StadiumID, Status: game.Status,
				Score:    pair(game.HomeScore, game.AwayScore),
				Shootout: pair(game.HomePenalties, game.AwayPenalties), ExtraTime: game.ExtraTime.Bool,
			}
			if game.KickoffUTC != "" {
				kickoff, err := time.Parse("2006-01-02 15:04:05 MST", game.KickoffUTC)
				if err != nil {
					t.Fatal(err)
				}
				match.Kickoff = kickoff.Format(time.RFC3339)
			}
			matches[scenarioKey(entry.Season, entry.Slug, game.ASAID)] = match
		}
		for _, xg := range data.XGoals {
			if xg.Availability != cache.XGAvailable {
				continue
			}
			key := scenarioKey(entry.Season, entry.Slug, xg.GameID)
			match := matches[key]
			match.XG = fmt.Sprint([]float64{xg.HomeXG.Float64, xg.AwayXG.Float64})
			if xg.HomeXPoints.Valid && xg.AwayXPoints.Valid {
				match.XPoints = fmt.Sprint([]float64{xg.HomeXPoints.Float64, xg.AwayXPoints.Float64})
			}
			if split := xg.Penalties; split != nil {
				match.Penalties = fmt.Sprint([]float64{split.HomeXG, split.AwayXG}, []int{split.HomeGoals, split.AwayGoals})
			}
			matches[key] = match
		}
	}
	return teams, matches
}

func scenarioKey(season, slug, id string) string { return season + "/" + slug + " " + id }

func pair(home, away sql.NullInt64) string {
	if !home.Valid || !away.Valid {
		return ""
	}
	return fmt.Sprint([]int64{home.Int64, away.Int64})
}

// staticScenario reads the records that the preview saved.
func staticScenario(t *testing.T, folder string) (map[string]string, map[string]scenarioMatch) {
	t.Helper()
	var savedTeams map[string]struct {
		Name      string `json:"name"`
		ShortName string `json:"short_name"`
		Code      string `json:"code"`
	}
	readRecord(t, filepath.Join(folder, "teams.json"), &savedTeams)
	teams := map[string]string{}
	for id, team := range savedTeams {
		teams[id] = strings.Join([]string{team.Name, team.ShortName, team.Code}, ", ")
	}

	files, err := filepath.Glob(filepath.Join(folder, "*", "*.json"))
	if err != nil {
		t.Fatal(err)
	}
	matches := map[string]scenarioMatch{}
	for _, file := range files {
		var stage struct {
			Matches []struct {
				ID       string `json:"id"`
				Kickoff  string `json:"kickoff"`
				Home     string `json:"home"`
				Away     string `json:"away"`
				Stadium  string `json:"stadium"`
				Status   string `json:"status"`
				Score    []int  `json:"score"`
				Shootout []int  `json:"shootout"`
				Extra    bool   `json:"extra_time"`
				XG       struct {
					All     []float64 `json:"all"`
					Points  []float64 `json:"points"`
					Penalty *struct {
						XG    []float64 `json:"xg"`
						Goals []int     `json:"goals"`
					} `json:"penalty"`
				} `json:"xg"`
			} `json:"matches"`
		}
		readRecord(t, file, &stage)
		season, slug := filepath.Base(filepath.Dir(file)), strings.TrimSuffix(filepath.Base(file), ".json")
		for _, m := range stage.Matches {
			match := scenarioMatch{
				Kickoff: m.Kickoff, Home: m.Home, Away: m.Away, Stadium: m.Stadium, Status: m.Status,
				Score: list(m.Score), Shootout: list(m.Shootout), XG: list(m.XG.All), XPoints: list(m.XG.Points),
				ExtraTime: m.Extra,
			}
			if split := m.XG.Penalty; split != nil {
				match.Penalties = fmt.Sprint(split.XG, split.Goals)
			}
			matches[scenarioKey(season, slug, m.ID)] = match
		}
	}
	return teams, matches
}

func list[V any](values []V) string {
	if values == nil {
		return ""
	}
	return fmt.Sprint(values)
}

func readRecord(t *testing.T, path string, record any) {
	t.Helper()
	contents, err := os.ReadFile(path) //nolint:gosec // G304: a file that the preview saved in the test's folder
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(contents, record); err != nil {
		t.Fatalf("read %s: %v", path, err)
	}
}
