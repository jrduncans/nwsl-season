package app

import (
	"encoding/json"
	"fmt"
	"math"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/history"
)

func TestExploreParityRendersEverySeasonFromOneArchiveRead(t *testing.T) {
	archive := apptest.Scenario(t, apptest.ScenarioOverview)
	store := &archiveHTTPStore{archive: archive}
	response := httptest.NewRecorder()
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/explore/parity", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status = %d: %s", response.Code, response.Body.String())
	}
	body := response.Body.String()
	if store.archiveCalls != 1 || store.seasonCalls != 0 || store.statusCalls != 0 {
		t.Errorf("reads: archive=%d season=%d status=%d, want one archive read only", store.archiveCalls, store.seasonCalls, store.statusCalls)
	}
	requireExact(t, body, "title", "NWSL parity by season · NWSL by the Numbers")
	requireAttr(t, body, `a[data-view-choice="parity"]`, "aria-current", "page")
	requireAttr(t, body, `canvas[data-chart="parity"]`, "role", "img")
	requireText(t, body, "[data-panel=parity]",
		"how far teams' regular-season points per game (PPG) sit from the league average",
		"random results alone if every team were equally good",
		"2026: in progress through 20 matches (6.7 per team)",
	)
	forbidText(t, body, "[data-panel=parity]", "Points include penalties", "xPoints incomplete")

	// The newest completed season is the default strip, not the active one.
	seasons, err := history.SummarizeParity(archive, history.AllShots)
	if err != nil {
		t.Fatal(err)
	}
	var want history.SeasonParity
	for _, season := range seasons {
		if season.Season == "2025" {
			want = season
		}
	}
	requireExact(t, body, "[data-parity-strip-title]", "Teams in 2025")
	requireAttr(t, body, `a[data-parity-season-link="2025"]`, "aria-current", "true")
	requireAttr(t, body, `[data-parity-season] option[value="2025"]`, "selected", "")
	requireText(t, body, "[data-parity-summary]", fmt.Sprintf("Top-to-bottom gap: %.2f PPG", want.Gap), fmt.Sprintf("interquartile range %.2f", want.IQR()))
	if got := len(find(t, body, "[data-parity-teams] tr")); got != len(want.Teams) || got != 6 {
		t.Errorf("strip teams = %d, want 6", got)
	}
	// The no-JS strip lists teams by exact PPG, highest first.
	if first := text(find(t, body, ".explore-parity-list li")[0]); !strings.HasPrefix(first, "Angel City FC: 2.20 PPG") {
		t.Errorf("first strip team = %q", first)
	}

	// Every eligible season is in the table, newest first, with the values the
	// chart receives.
	var rows []string
	for _, row := range find(t, body, `[data-parity-rows] tr`) {
		rows = append(rows, text(findIn(t, row, "th")[0]))
	}
	if got := strings.Join(rows, ","); got != "2026 (in progress),2025,2024,2023,2022,2021,2019,2018,2017,2016" {
		t.Errorf("table seasons = %s", got)
	}
	var data []exploreParityRecord
	if err := json.Unmarshal([]byte(explorePayload(t, NewHandler(store), "/explore/parity", body, "explore-parity-data")), &data); err != nil {
		t.Fatal(err)
	}
	if len(data) != 10 || data[0].Season != "2016" || !data[9].Active {
		t.Fatalf("chart data = %+v", data)
	}
	// Payload values carry six decimal places, so the rounded IQR may differ
	// from the rounded quartiles' difference in the last place.
	for _, record := range data {
		if record.Spread <= 0 || record.Chance <= 0 || record.XSpread == nil || math.Abs(record.IQR-(record.Q3-record.Q1)) > 2e-6 {
			t.Errorf("%s record = %+v", record.Season, record)
		}
	}
	// 2024 has two teams tied on the best PPG, and both are named.
	for _, record := range data {
		if record.Season == "2024" && len(record.Top) != 2 {
			t.Errorf("2024 top = %v, want both tied teams", record.Top)
		}
	}
}

func TestExploreParityIgnoresAndDropsNonPenaltyBasis(t *testing.T) {
	archive := penaltyArchive(t, 20)
	_, all := getPage(t, archive, "/explore/parity")
	_, np := getPage(t, archive, "/explore/parity?penalties=exclude")
	forbidText(t, np, "[data-panel=parity]", "Points include penalties")
	requireAttr(t, np, "[data-panel=parity] label.penalties-select", "hidden", "")
	forbidRaw(t, np, `data-parity-controls><input type="hidden" name="penalties"`)
	forbidText(t, all, "[data-panel=parity]", "Points include penalties")
	if a, b := text(find(t, all, "[data-parity-rows]")[0]), text(find(t, np, "[data-parity-rows]")[0]); a != b {
		t.Errorf("values changed with the basis: %q vs %q", a, b)
	}
	// Penalty-split coverage cannot affect Parity eligibility.
	_, partial := getPage(t, penaltyArchive(t, 19), "/explore/parity?penalties=exclude")
	forbidText(t, partial, "[data-panel=parity]", "No seasons currently have enough complete results to compare.")
}

func TestExploreParitySortUsesUnroundedValuesAndKeepsMissingLast(t *testing.T) {
	value := func(v float64) *float64 { return &v }
	build := func() []exploreParityRow {
		return []exploreParityRow{
			// .5001 and .5004 both display as 0.50.
			{Season: "2021", Spread: .5001, XSpread: value(.3), Matches: 24},
			{Season: "2022", Spread: .5004, Matches: 22},
			{Season: "2023", Spread: .2, XSpread: value(.4), Matches: 22},
		}
	}
	for _, test := range []struct{ column, order, want string }{
		{"spread", "desc", "2022,2021,2023"},
		{"spread", "asc", "2023,2021,2022"},
		{"xspread", "desc", "2023,2021,2022"},
		{"xspread", "asc", "2021,2023,2022"},
		// Equal values keep the newest season first.
		{"matches", "asc", "2023,2022,2021"},
		{"season", "asc", "2021,2022,2023"},
		{"season", "desc", "2023,2022,2021"},
	} {
		rows := build()
		sortExploreParity(rows, test.column, test.order)
		var got []string
		for _, row := range rows {
			got = append(got, row.Season)
		}
		if joined := strings.Join(got, ","); joined != test.want {
			t.Errorf("%s %s = %s, want %s", test.column, test.order, joined, test.want)
		}
	}
}

func TestExploreParityEmptyArchiveStillRenders(t *testing.T) {
	code, body := getPage(t, testArchive(t, map[string]archiveState{}), "/explore/parity")
	if code != http.StatusOK {
		t.Fatalf("status = %d", code)
	}
	requireText(t, body, "[data-panel=parity]", "No seasons currently have enough complete results to compare.")
	forbidRaw(t, body, `data-chart="parity"`, `data-parity-strip`)
}
