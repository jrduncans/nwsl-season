package app

import (
	"encoding/json"
	"math"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
)

func TestExploreTeamSeasonsExtent(t *testing.T) {
	// These teamSeasonsExtent cases and testGeometryRankingBars in
	// e2e/geometry_test.go must change together: server and browser bounds agree.
	for _, tc := range []struct {
		name     string
		values   []float64
		signed   bool
		points   bool
		min, max float64
	}{
		{"empty", []float64{}, false, false, 0, .5},
		{"signed zero", []float64{0, 0}, true, false, -.5, .5},
		{"positive", []float64{1, 2}, false, false, 0, 2.5},
		{"signed", []float64{-2, 1}, true, false, -2.5, 2.5},
		{"round end", []float64{2.5, 2.37}, false, false, 0, 3},
		{"large", []float64{1e9}, false, false, 0, 2e9},
		{"points bounded", []float64{3, 2.9}, false, true, 0, 3},
	} {
		t.Run(tc.name, func(t *testing.T) {
			extent := 0.0
			for _, value := range tc.values {
				extent = math.Max(extent, math.Abs(value))
			}
			gotMax := teamSeasonsExtent(extent, tc.points)
			gotMin := 0.0
			if tc.signed {
				gotMin = -gotMax
			}
			if gotMin != tc.min || gotMax != tc.max {
				t.Fatalf("bounds = [%g, %g], want [%g, %g]", gotMin, gotMax, tc.min, tc.max)
			}
		})
	}
}

func TestExploreTeamSeasonsArchiveAndModes(t *testing.T) {
	archive := apptest.Scenario(t, apptest.ScenarioTeamHistory)
	store := &archiveHTTPStore{archive: archive}
	response := httptest.NewRecorder()
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/team-seasons", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status %d: %s", response.Code, response.Body.String())
	}
	if store.archiveCalls != 1 || store.seasonCalls != 0 || store.statusCalls != 0 {
		t.Fatalf("unexpected reads: %+v", store)
	}
	body := response.Body.String()
	requireExact(t, body, "title", "Best and worst NWSL team-seasons · NWSL by the Numbers")
	forbidRaw(t, body, "data-team-seasons-detail", "data-team-seasons-hint", `name="team-season"`, "data-team-seasons-link")
	if len(find(t, body, "[data-team-seasons-values][open]")) != 0 {
		t.Fatal("default table expanded")
	}
	requireExact(t, body, "[data-team-seasons-summary]", "Table: all 144 team-seasons")
	requireAttr(t, body, "[data-team-seasons-penalties]", "disabled", "")
	// Every control is a segmented control or switch in the chart card.
	if len(find(t, body, "[data-panel=team-seasons] select")) != 0 || len(find(t, body, "[data-team-seasons-card] input[type=radio][form=team-seasons-controls]")) != 9 {
		t.Fatalf("unexpected controls: selects=%d segments=%d", len(find(t, body, "[data-panel=team-seasons] select")), len(find(t, body, "[data-team-seasons-card] input[type=radio][form=team-seasons-controls]")))
	}
	if len(find(t, body, "[data-team-seasons-row]")) != 20 || len(find(t, body, "[data-team-seasons-rows] tr")) != 144 {
		t.Fatal("population or top/bottom count")
	}
	requireText(t, body, ".explore-archive-break", "124 more team-seasons")
	// The default view draws only bars above zero, so the legend has one sample.
	if len(find(t, body, "[data-team-seasons-legend] .explore-archive-bar-swatch")) != 1 {
		t.Fatal("legend has no bar sample")
	}
	var payload exploreTeamSeasonsPayload
	if err := json.Unmarshal([]byte(explorePayload(t, NewHandler(store), "/explore/team-seasons", body, "explore-team-seasons-data")), &payload); err != nil {
		t.Fatal(err)
	}
	for _, row := range payload.All {
		if row.LogoURL != clubLogoURL(row.TeamID) {
			t.Fatal("payload logo")
		}
	}
	if len(find(t, body, "[data-team-seasons-row] img")) != 20 || len(find(t, body, "[data-team-seasons-rows] img")) != 144 {
		t.Fatal("missing logos")
	}
	requireExact(t, body, "[data-team-seasons-axis] span", "3")
}

func TestExploreTeamSeasonsIndependentCoverageAndGate(t *testing.T) {
	archive := apptest.Scenario(t, apptest.ScenarioTeamHistory)
	// The reverse case is retained by the in-memory archive; SQLite's validated
	// observation store cannot retain xPoints when xG is unavailable.
	// The default ranks points by actual values, so a team-season without
	// xPoints still ranks.
	_, ranked := getPage(t, archive, "/explore/team-seasons")
	rows := find(t, ranked, `[data-team-seasons-rows] tr[data-team-id="315VnJ759x"][data-season="2026"]`)
	if len(rows) != 1 || text(rows[0].FirstChild) == "xPoints incomplete" {
		t.Fatal("team-season without xPoints is not ranked on actual points")
	}
	_, body := getPage(t, apptest.TeamHistoryBelowGate(t), "/explore/team-seasons")
	if len(find(t, body, "[data-team-seasons-rows] tr")) != 128 || len(find(t, body, `[data-team-seasons-rows] tr[data-season="2026"]`)) != 0 {
		t.Fatal("below-gate population")
	}
	_, body = getPage(t, archive, "/explore/team-seasons")
	requireText(t, body, "[data-team-seasons-rows]", "in progress through 12 matches")
	_, body = getPage(t, testArchive(t, map[string]archiveState{}), "/explore/team-seasons")
	requireText(t, body, "[data-team-seasons-chart-empty]", "No ranked team-seasons")
}

func TestExploreTeamSeasonsTableExpansionAndNoBreak(t *testing.T) {
	archive := apptest.TeamHistorySmall(t)
	_, body := getPage(t, archive, "/explore/team-seasons")
	requireExact(t, body, "[data-team-seasons-summary]", "Table: all 16 team-seasons")
	requireText(t, body, "[data-team-seasons-high]", "Highest points per match")
	requireText(t, body, "[data-team-seasons-low]", "Lowest points per match")
	requireAttr(t, body, "[data-team-seasons-break]", "hidden", "")
	if len(find(t, body, "[data-team-seasons-row]")) != 16 {
		t.Fatal("small population")
	}
	if len(find(t, body, "[data-team-seasons-values][open]")) > 0 {
		t.Fatal("default table expanded")
	}
}

func TestExploreTeamSeasonsSort(t *testing.T) {
	value := func(v float64) *float64 { return &v }
	for _, order := range []string{"asc", "desc"} {
		rows := []exploreTeamSeasonRow{{TeamID: "a", Rank: 2, Actual: value(2), Gap: value(.5001)}, {TeamID: "b", Rank: 1, Actual: value(1), Gap: value(.5004)}, {TeamID: "c", Actual: value(3)}}
		sortExploreTeamSeasons(rows, "gap", order)
		want := "b"
		if order == "asc" {
			want = "a"
		}
		if rows[0].TeamID != want || rows[2].TeamID != "c" {
			t.Fatal("unrounded sorting or unranked placement")
		}
		for _, key := range []string{"rank", "team", "season", "played", "actual", "expected", "gap"} {
			sortExploreTeamSeasons(rows, key, order)
			if rows[2].TeamID != "c" {
				t.Fatal("unranked not last")
			}
		}
	}
}
