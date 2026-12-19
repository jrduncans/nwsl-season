package app

import (
	"database/sql"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

func penaltyArchive(t *testing.T, splits int) []cache.HistoricalSeason {
	t.Helper()
	return testArchive(t, map[string]archiveState{
		"2025": {Lifecycle: cache.SourceScopeCompleted, Goals: 3, XGCovered: 20, PenaltySplits: splits},
	})
}

func getPage(t *testing.T, archive []cache.HistoricalSeason, target string) (int, string) {
	t.Helper()
	response := httptest.NewRecorder()
	handler := NewHandlerWithOptions(&archiveHTTPStore{archive: archive}, Options{ForecastIterations: 20})
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, target, nil))
	return response.Code, response.Body.String()
}

// Views render all shots. explore.js loads the non-penalty payloads and swaps
// them in when a visitor excludes penalties.
func TestPenaltiesPageRendersAllShotsAndOffersTheControl(t *testing.T) {
	archive := penaltyArchive(t, 20)
	_, page := getPage(t, archive, "/explore/season-by-season/alpha")
	requireAttr(t, page, `[data-explore]`, "data-basis", "all")
	// The rest holds for every view, which the shared file has.
	plain := exploreViewsHTML(t, NewHandlerWithOptions(&archiveHTTPStore{archive: archive}, Options{ForecastIterations: 20}))
	forbidElements(t, plain, `input[data-penalties-selector][checked]`)
	forbidRaw(t, plain, `data-penalties="exclude"`)
	// Head to head's own hidden basis column is checked below.
	for _, panel := range find(t, plain, `[data-panel]`) {
		if got := text(panel); attr(panel, "data-panel") != "head-to-head" && (strings.Contains(got, "npxG") || strings.Contains(got, "Non-penalty") || strings.Contains(got, "Penalty kicks excluded.")) {
			t.Errorf("%s shows the non-penalty basis by default", attr(panel, "data-panel"))
		}
	}
	for _, note := range find(t, plain, `[data-points-note]`) {
		if _, hidden := lookupAttr(note, "hidden"); !hidden {
			t.Errorf("points note %q is shown on the default basis", attr(note, "data-points-note"))
		}
	}
	requireAttr(t, plain, `th[data-h2h-basis-column]`, "hidden", "")
	// The checkbox is last in each view's control row and unchecked by default.
	if got := len(find(t, plain, `input[data-penalties-selector][name=penalties][value=exclude]`)); got != 9 {
		t.Errorf("the views have %d penalties checkboxes, want 9", got)
	}
	requireText(t, plain, "[data-team-history-chart-card] label.penalties-select", "Exclude penalties")
	requireAttr(t, plain, `input[data-penalties-selector]`, "title", "Excluding removes penalty kicks from both goals and xG.")
	forbidRaw(t, plain, "explore-penalties", "data-penalties-control")
	if got := len(find(t, page, `nav input[data-penalties-selector]`)); got != 0 {
		t.Errorf("%d penalties checkboxes in navigation", got)
	}
}

func TestExplorePenaltiesExcludedComputesAndLabelsNonPenaltyBasis(t *testing.T) {
	archive := penaltyArchive(t, 20)
	all, err := history.SummarizeScoring(archive)
	if err != nil {
		t.Fatal(err)
	}
	np, err := history.SummarizeScoringBasis(archive, history.NonPenalty)
	if err != nil {
		t.Fatal(err)
	}
	basic, err := exploreTeams(nil, all, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	page, err := exploreTeams(url.Values{"penalties": {"exclude"}}, np, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	var alpha, official exploreTeamRecord
	for _, team := range page.TeamSeasons[0].Teams {
		if team.ID == "alpha" {
			alpha = team
		}
	}
	for _, team := range basic.TeamSeasons[0].Teams {
		if team.ID == "alpha" {
			official = team
		}
	}
	// Alpha hosts every game: 1 goal (a penalty) and 1.00 xG (0.76 penalty).
	if official.Totals[0].Actual != 20 || *official.Totals[0].Expected != 20 {
		t.Fatalf("default totals = %+v", official.Totals[0])
	}
	if alpha.Totals[0].Actual != 0 || alpha.Totals[1].Actual != 40 || alpha.Totals[2].Actual != -40 {
		t.Fatalf("non-penalty goal totals = %+v", alpha.Totals)
	}
	if got := *alpha.Totals[0].Expected; got < 4.79 || got > 4.81 {
		t.Fatalf("non-penalty xG for = %v, want 20 x 0.24", got)
	}
	if alpha.Totals[3] != official.Totals[3] || alpha.Values[3] != official.Values[3] {
		t.Fatalf("points and xPoints changed with the basis: %+v vs %+v", alpha.Totals[3], official.Totals[3])
	}
	if page.TeamActualLabel != "Non-penalty goal differential" || page.TeamXGLabel != "npxG differential" {
		t.Fatalf("labels = %q / %q", page.TeamActualLabel, page.TeamXGLabel)
	}
	for _, rank := range alpha.Rankings[0] {
		if strings.Contains(rank.Label, "Goals") || strings.Contains(rank.Label, "xG ") && !strings.Contains(rank.Label, "npxG") {
			t.Errorf("ranking label %q was not switched", rank.Label)
		}
	}
}

func TestPointsOnlyExplorePredicateMatchesSharedCases(t *testing.T) {
	for _, selection := range apptest.ExplorePointsOnlyCases() {
		query, err := url.ParseQuery(selection.Query)
		if err != nil {
			t.Fatalf("parse shared query %q: %v", selection.Query, err)
		}
		if got := pointsOnlyExploreSelection(query); got != selection.PointsOnly {
			t.Errorf("pointsOnlyExploreSelection(%q) = %v, want %v", selection.Query, got, selection.PointsOnly)
		}
	}
}

// npxgSeasonData has two completed alpha-bravo games with xG. Alpha has 3.00
// xG for across them, 0.76 of it from a first-game penalty.
func npxgSeasonData(firstSplit, secondSplit *cache.PenaltySplit) cache.SeasonData {
	data := testSeasonData()
	data.Games = append(data.Games, cache.Game{
		ASAID: "completed-2", Season: "2026", Stage: "Regular Season", KickoffUTC: "2026-07-05 19:00:00 UTC",
		Status: standings.CompletedStatus, HomeTeamID: "bravo", AwayTeamID: "alpha",
		HomeScore: sql.NullInt64{Int64: 0, Valid: true}, AwayScore: sql.NullInt64{Int64: 1, Valid: true}, Matchday: sql.NullInt64{Int64: 2, Valid: true},
	})
	xg := func(id, home, away string, homeXG, awayXG float64, split *cache.PenaltySplit) cache.GameXG {
		return cache.GameXG{
			GameID: id, Availability: cache.XGAvailable, HomeTeamID: home, AwayTeamID: away,
			HomeXG: sql.NullFloat64{Float64: homeXG, Valid: true}, AwayXG: sql.NullFloat64{Float64: awayXG, Valid: true},
			Penalties: split,
		}
	}
	// Alpha: 2.36 + 0.64 = 3.00 xG for, 1.11 + 1.00 = 2.11 against.
	data.XGoals = []cache.GameXG{
		xg("completed", "alpha", "bravo", 2.36, 1.11, firstSplit),
		xg("completed-2", "bravo", "alpha", 1.00, 0.64, secondSplit),
	}
	return data
}

// Standings stay on official results and team-model xG: a season-total npxG
// difference cannot rank a table the way per-game points do, so non-penalty
// xG lives in Explore and the fixture results instead.
func TestStandingsDoNotOfferNonPenaltyXG(t *testing.T) {
	response := httptest.NewRecorder()
	data := npxgSeasonData(&cache.PenaltySplit{HomeXG: .76, HomeGoals: 1, HomeShots: 1}, &cache.PenaltySplit{})
	NewHandlerWithOptions(fakeStore{season: data}, Options{Rules: testRules(30), Location: time.UTC}).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status = %d, want 200", response.Code)
	}
	body := response.Body.String()
	requireElements(t, body, "input[data-standings-stat-value=goals]", "input[data-standings-stat-value=xg]")
	forbidElements(t, body, "[data-standings-stat-value=npxg]", "[data-standings-stat-warning]")
	forbidText(t, body, "table.standings", "npxG", "Non-penalty")
}

func TestFixtureResultsShowNonPenaltyXGOnlyWhenAPenaltyHadXG(t *testing.T) {
	data := npxgSeasonData(&cache.PenaltySplit{HomeXG: .76, HomeGoals: 1, HomeShots: 1}, &cache.PenaltySplit{AwayXG: 0, HomeXG: 0, AwayShots: 1})
	groups := fixtureGroups(data, time.UTC)
	byID := map[string]fixtureView{}
	for _, group := range groups {
		for _, game := range group.Games {
			byID[game.ID] = game
		}
	}
	if got := byID["completed"].NPXG; got != "1.60–1.11" {
		t.Errorf("penalty match NPXG = %q, want 1.60–1.11", got)
	}
	if byID["completed-2"].NPXG != "" || byID["completed-2"].XG == "" {
		t.Errorf("a split with zero penalty xG must not show npxG: %+v", byID["completed-2"])
	}
	noSplit := fixtureGroups(npxgSeasonData(nil, nil), time.UTC)
	for _, group := range noSplit {
		for _, game := range group.Games {
			if game.NPXG != "" {
				t.Errorf("match without a split shows npxG %q", game.NPXG)
			}
		}
	}

	body := renderFixturesPage(t, data)
	// Each line is home value, label, away value.
	requireExact(t, body, `.stat-line[data-stat="xG"]`, "xG 2.36 1.11", "xG 1.00 0.64")
	requireExact(t, body, `.stat-line[data-stat="npxG"]`, "npxG 1.60 1.11")
	requireAttr(t, body, `.stat-line[data-stat="npxG"] dt`, "title", "Non-penalty expected goals")
	if got := len(find(t, body, `.stat-line[data-stat="npxG"]`)); got != 1 {
		t.Errorf("%d npxG lines, want one", got)
	}
}

func renderFixturesPage(t *testing.T, data cache.SeasonData) string {
	t.Helper()
	response := httptest.NewRecorder()
	NewHandlerWithOptions(fakeStore{season: data}, Options{Rules: testRules(30), Location: time.UTC}).ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/seasons/2026/regular-season/fixtures", nil))
	if response.Code != http.StatusOK {
		t.Fatalf("fixtures status = %d", response.Code)
	}
	return response.Body.String()
}

func TestBasisTextRewritesLabelsOncePerBasis(t *testing.T) {
	for _, test := range []struct{ in, want string }{
		{"Goals and xG", "Non-penalty goals and npxG"},
		{"Goal differential: Goals", "Non-penalty goal differential: Non-penalty goals"},
		{"Expected goals (xG)", "Non-penalty expected goals (npxG)"},
		{"Goals minus expected goals per match", "Non-penalty goals minus non-penalty expected goals per match"},
		{"4+ goals", "4+ non-penalty goals"},
		{"1 goal", "1 non-penalty goal"},
		{"Total goals", "Total non-penalty goals"},
		{"xG differential", "npxG differential"},
		{"Points", "Points"},
		{"xPoints", "xPoints"},
	} {
		if got := basisText(history.NonPenalty, test.in); got != test.want {
			t.Errorf("basisText(%q) = %q, want %q", test.in, got, test.want)
		}
		if got := basisText(history.AllShots, test.in); got != test.in {
			t.Errorf("default basis rewrote %q to %q", test.in, got)
		}
		if again := basisText(history.NonPenalty, test.want); again != test.want {
			t.Errorf("basisText is not idempotent on %q: %q", test.want, again)
		}
	}
}
