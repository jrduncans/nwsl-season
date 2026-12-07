//go:build e2e

package e2e

import (
	"encoding/json"
	"flag"
	"os"
	"reflect"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
)

// Explore used to render every choice on the server too, and E2E tests
// compared those Go renders with the browser's. Since the choices moved after
// `#` (#307) the server renders only each path's default, so the browser
// alone computes these numbers. testdata/explore-go-reference.json keeps the
// last Go renders, captured from the server before that change with the same
// fixtures, and this test holds the browser to them.
//
// After an intended change to these numbers (or to the fixtures), run the
// test with -update-explore-reference to rewrite the file from the browser,
// and review the diff: the Go server can no longer produce it.

var updateExploreReference = flag.Bool("update-explore-reference", false, "rewrite testdata/explore-go-reference.json from the browser")

const exploreReferencePath = "testdata/explore-go-reference.json"

// exploreReferenceCase is one selection whose rendered numbers are pinned.
// The capture used view + "?" + query; the browser now reads view + "#" +
// query.
type exploreReferenceCase struct {
	Name, Scenario, View, Query string
	// Read is a JavaScript function of Arg returning what to compare.
	Read string
	Arg  any
	// Archive adjusts the scenario's fixtures before seeding.
	Archive func([]cache.HistoricalSeason)
}

// exploreTilesState reads each tile's lines and accessible record.
const exploreTilesState = `selector=>[...document.querySelector(selector).children].map(tile=>({lines:[...tile.children].map(line=>line.textContent.trim()),record:tile.querySelector('strong')?.getAttribute('aria-label') || ''}))`

// explorePointsTilesState reads each points tile's text without whitespace.
const explorePointsTilesState = `selector=>[...document.querySelectorAll(selector)].map(tile=>tile.textContent.replace(/\s+/g,''))`

// withoutPenaltySplit drops every match's penalty split, so non-penalty
// values are unavailable.
func withoutPenaltySplit(archive []cache.HistoricalSeason) {
	for i := range archive {
		for j := range archive[i].Data.XGoals {
			archive[i].Data.XGoals[j].Penalties = nil
			archive[i].Data.XGoals[j].PenaltyRawJSON = ""
		}
	}
}

// portlandHostsWashington gives Portland only home meetings with Washington,
// keeping every team's fixture count, so its head-to-head Away tile is empty.
func portlandHostsWashington(archive []cache.HistoricalSeason) {
	for i := range archive {
		switched := map[string]bool{}
		for j := range archive[i].Data.Games {
			game := &archive[i].Data.Games[j]
			if game.HomeTeamID == "aDQ0lzvQEv" && game.AwayTeamID == "Pk5LeeNqOW" {
				game.HomeTeamID, game.AwayTeamID = game.AwayTeamID, game.HomeTeamID
				game.HomeScore, game.AwayScore = game.AwayScore, game.HomeScore
				switched[game.ASAID] = true
			}
		}
		for j := range archive[i].Data.XGoals {
			xg := &archive[i].Data.XGoals[j]
			if switched[xg.GameID] {
				xg.HomeTeamID, xg.AwayTeamID = xg.AwayTeamID, xg.HomeTeamID
				xg.HomeXG, xg.AwayXG = xg.AwayXG, xg.HomeXG
				xg.HomeXPoints, xg.AwayXPoints = xg.AwayXPoints, xg.HomeXPoints
			}
		}
	}
}

func exploreReferenceCases() []exploreReferenceCase {
	const (
		trend = "explore/match-by-match"
		h2h   = "explore/head-to-head"
	)
	tiles := func(name, scenario, view, query, selector string, archive func([]cache.HistoricalSeason)) exploreReferenceCase {
		return exploreReferenceCase{Name: "margins/" + name, Scenario: scenario, View: view, Query: query, Read: exploreTilesState, Arg: selector, Archive: archive}
	}
	opponents := func(query string) exploreReferenceCase {
		return exploreReferenceCase{Name: "opponents/" + query, Scenario: apptest.ScenarioSeasonTrend, View: trend, Query: "team=kRQa8JOqKZ&" + query, Read: opponentState}
	}
	points := func(name, view, query, selector string) exploreReferenceCase {
		return exploreReferenceCase{Name: "points/" + name, Scenario: apptest.ScenarioTeamHistory, View: view, Query: query, Read: explorePointsTilesState, Arg: selector + " [data-points-tile]", Archive: portlandHostsWashington}
	}
	return []exploreReferenceCase{
		tiles("season goal gaps", apptest.ScenarioSeasonTrend, trend, "season=2025&team=kRQa8JOqKZ&trend-view=compare&smoothing=none", "[data-trend-goal-gap-tiles]", nil),
		tiles("season goal gaps incomplete", apptest.ScenarioSeasonTrend, trend, "season=2026&team=odMX2OJqYL&trend-view=compare&smoothing=none", "[data-trend-goal-gap-tiles]", nil),
		tiles("h2h goal gaps", apptest.ScenarioTeamHistory, h2h, "opponent="+seattleH2H+"&h2h-series=both", "[data-h2h-comparison]", nil),
		tiles("h2h goal gaps empty venue", apptest.ScenarioTeamHistory, h2h, "opponent=aDQ0lzvQEv&h2h-series=both", "[data-h2h-comparison]", nil),
		tiles("h2h goal gaps incomplete", apptest.ScenarioTeams, h2h, "team=315VnJ759x&opponent=4JMAk47qKg&h2h-series=both", "[data-h2h-comparison]", nil),
		tiles("h2h goal gaps missing split", apptest.ScenarioTeamHistory, h2h, "opponent="+seattleH2H+"&h2h-series=both&penalties=exclude", "[data-h2h-comparison]", withoutPenaltySplit),
		tiles("season complete", apptest.ScenarioSeasonTrend, trend, "season=2025&team=kRQa8JOqKZ&trend-view=difference&smoothing=none", "[data-trend-margin-tiles]", nil),
		tiles("season incomplete xG", apptest.ScenarioSeasonTrend, trend, "season=2026&team=odMX2OJqYL&trend-view=difference&smoothing=none", "[data-trend-margin-tiles]", nil),
		tiles("season non-penalty", apptest.ScenarioSeasonTrend, trend, "season=2025&team=kRQa8JOqKZ&trend-view=difference&smoothing=none&penalties=exclude", "[data-trend-margin-tiles]", nil),
		tiles("h2h complete", apptest.ScenarioTeamHistory, h2h, "opponent="+seattleH2H, "[data-h2h-record]", nil),
		tiles("h2h incomplete xG", apptest.ScenarioTeams, h2h, "team=315VnJ759x&opponent=4JMAk47qKg", "[data-h2h-record]", nil),
		tiles("h2h non-penalty missing split", apptest.ScenarioTeamHistory, h2h, "opponent="+seattleH2H+"&penalties=exclude", "[data-h2h-record]", withoutPenaltySplit),
		opponents("season=2025&smoothing=none&opponents=adjusted"),
		opponents("season=2026&trend-view=difference&smoothing=none&opponents=adjusted"),
		opponents("season=2025&smoothing=5&opponents=adjusted"),
		opponents("season=2025&trend-view=difference&smoothing=none&opponents=adjusted&penalties=exclude"),
		opponents("season=2025&trend-view=compare&opponents=adjusted"),
		opponents("season=2025&trend-view=points&smoothing=none&opponents=adjusted"),
		opponents("season=2026&trend-view=points&smoothing=3&opponents=adjusted"),
		points("h2h", h2h, "h2h-series=points&opponent="+seattleH2H, "[data-h2h-points-tiles]"),
		points("h2h no away meetings", h2h, "h2h-series=points&opponent=aDQ0lzvQEv", "[data-h2h-points-tiles]"),
		points("season", trend, "season=2026&team=315VnJ759x&trend-view=points&smoothing=none", "[data-trend-points-tiles]"),
	}
}

// exploreReferenceArchive returns the case's fixtures, adjusted.
func exploreReferenceArchive(t *testing.T, tc exploreReferenceCase) []cache.HistoricalSeason {
	t.Helper()
	archive := apptest.CacheScenario(t, tc.Scenario)
	if tc.Archive != nil {
		tc.Archive(archive)
	}
	return archive
}

func readExploreReference(t *testing.T) map[string]json.RawMessage {
	t.Helper()
	data, err := os.ReadFile(exploreReferencePath)
	if err != nil {
		t.Fatalf("read %s: %v", exploreReferencePath, err)
	}
	reference := map[string]json.RawMessage{}
	if err := json.Unmarshal(data, &reference); err != nil {
		t.Fatalf("decode %s: %v", exploreReferencePath, err)
	}
	return reference
}

func writeExploreReference(t *testing.T, reference map[string]any) {
	t.Helper()
	data, err := json.MarshalIndent(reference, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(exploreReferencePath, append(data, '\n'), 0o600); err != nil {
		t.Fatalf("write %s: %v", exploreReferencePath, err)
	}
}

func TestExploreMatchesLastGoRender(t *testing.T) {
	t.Parallel()
	reference := map[string]json.RawMessage{}
	if !*updateExploreReference {
		reference = readExploreReference(t)
	}
	cases := exploreReferenceCases()
	got := make([]any, len(cases))
	// The group returns once its parallel cases finish, so got is complete.
	t.Run("cases", func(t *testing.T) {
		for i, tc := range cases {
			t.Run(tc.Name, func(t *testing.T) {
				t.Parallel()
				compareExploreReference(t, tc, reference, &got[i])
			})
		}
	})
	if *updateExploreReference && !t.Failed() {
		updated := map[string]any{}
		for i, tc := range cases {
			updated[tc.Name] = got[i]
		}
		writeExploreReference(t, updated)
	}
	if !*updateExploreReference && len(reference) != len(cases) {
		t.Errorf("%s has %d entries for %d cases; run with -update-explore-reference", exploreReferencePath, len(reference), len(cases))
	}
}

// compareExploreReference renders tc in the browser into got and, unless
// updating, compares it with the case's reference entry.
func compareExploreReference(t *testing.T, tc exploreReferenceCase, reference map[string]json.RawMessage, got *any) {
	t.Helper()
	base := exploreBaseArchive(t, exploreReferenceArchive(t, tc))
	page := explorePage(t, base, Mobile, tc.View+"#"+tc.Query)
	evalJSON(t, page, tc.Read, tc.Arg, got)
	assertNoHorizontalOverflow(t, page)
	if *updateExploreReference {
		return
	}
	raw, ok := reference[tc.Name]
	if !ok {
		t.Fatalf("%s has no %q; run with -update-explore-reference", exploreReferencePath, tc.Name)
	}
	var want any
	if err := json.Unmarshal(raw, &want); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(*got, want) {
		gotJSON, _ := json.MarshalIndent(*got, "", "  ")
		t.Fatalf("browser differs from the last Go render\nGo:      %s\nbrowser: %s", raw, gotJSON)
	}
}
