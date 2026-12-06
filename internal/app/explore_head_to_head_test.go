package app

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"reflect"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/apptest"
	"github.com/jrduncans/nwsl-season/internal/cache"
	"github.com/jrduncans/nwsl-season/internal/history"
	"github.com/jrduncans/nwsl-season/internal/standings"
)

const h2hSeattleID = "7vQ7BBzqD1"

func TestExploreHeadToHeadOfficialAndTable(t *testing.T) {
	t.Parallel()
	archive := apptest.Scenario(t, apptest.ScenarioTeamHistory)
	store := &archiveHTTPStore{archive: archive}
	response := httptest.NewRecorder()
	path := "/explore/head-to-head/portland-thorns/seattle-reign"
	NewHandler(store).ServeHTTP(response, httptest.NewRequest(http.MethodGet, path, nil))
	if response.Code != http.StatusOK {
		t.Fatalf("status %d: %s", response.Code, response.Body.String())
	}
	if store.archiveCalls != 1 || store.seasonCalls != 0 || store.statusCalls != 0 {
		t.Fatal("must read one archive snapshot")
	}
	body := response.Body.String()
	requireExact(t, body, "[data-h2h-summary]", "Table: all 26 meetings")
	requireText(t, body, "[data-h2h-record]", "13 meetings")
	if len(find(t, body, "[data-h2h-tile]")) != 3 || len(find(t, body, "[data-h2h-record] table, .explore-h2h-legend")) != 0 {
		t.Fatal("three stat tiles without a separate legend")
	}
	for _, venue := range []string{"All", "Home", "Away"} {
		selector := "[data-h2h-tile=" + venue + "]"
		requireText(t, body, selector, venue)
		requireText(t, body, selector, "pts/match")
		requireText(t, body, selector, "goals")
		requireText(t, body, selector, "meetings")
	}
	if len(find(t, body, "[data-h2h-tile=All] i")) != 0 || len(find(t, body, "[data-h2h-tile=Home] [data-h2h-encoding=home], [data-h2h-tile=Away] [data-h2h-encoding=away]")) != 2 {
		t.Fatal("home and away tile swatches")
	}
	requireExact(t, body, "[data-h2h-direction]", "Up: win · Zero: draw · Down: loss")
	requireText(t, body, "[data-h2h-scope]", "Regular season 2016–2026 · 26 meetings · 2026 in progress")
	if len(find(t, body, "[data-h2h-values][open]")) != 0 {
		t.Fatal("default table open")
	}
	if len(find(t, body, "[data-h2h-controls] select")) != 2 || len(find(t, body, `[data-h2h-chart-card] input[name=h2h-series][form=h2h-controls]`)) != 3 || len(find(t, body, "[data-h2h-chart-card] [data-h2h-penalties]")) != 1 {
		t.Fatalf("controls: selects=%d chart segments=%d penalties=%d", len(find(t, body, "[data-h2h-controls] select")), len(find(t, body, `[data-h2h-chart-card] input[name=h2h-series]`)), len(find(t, body, "[data-h2h-chart-card] [data-h2h-penalties]")))
	}
	if len(find(t, body, "[data-h2h-title] img[alt='']")) != 2 || len(find(t, body, "[data-h2h-rows] img, [data-h2h-rows] a, [data-h2h-chart-wrap] a")) != 0 {
		t.Fatal("logos / click targets")
	}
	if len(find(t, body, "[data-h2h-rows] tr")) != 26 || len(find(t, body, "[data-h2h-fallback] li")) != 26 {
		t.Fatal("chart and table population")
	}
	payload := explorePayload(t, NewHandler(store), path, body, "explore-h2h-data")
	var data exploreHeadToHeadPayload
	if err := json.Unmarshal([]byte(payload), &data); err != nil {
		t.Fatal(err)
	}
	if len(data.Teams) != 16 {
		t.Fatal("all teams must switch from payload")
	}
	if len(payload) >= 550_000 {
		t.Fatalf("head-to-head payload %d bytes exceeds 550KB", len(payload))
	}
	for _, field := range []string{`"values"`, `"expected"`} {
		if strings.Contains(payload, field) {
			t.Fatalf("unused expected data: %s", field)
		}
	}
	seen := map[string]bool{}
	for _, f := range data.Fixtures {
		key := data.Seasons[f.Season].Year + "/" + f.ID
		if seen[key] {
			t.Fatalf("fixture stored twice: %s", key)
		}
		seen[key] = true
		if f.Home == f.Away {
			t.Fatal("same team fixture")
		}
	}
	summaries, err := history.SummarizeScoringBasis(archive, history.AllShots)
	if err != nil {
		t.Fatal(err)
	}
	played := 0
	for _, season := range summaries {
		if season.TeamComparisonEligible() {
			played += season.Played
		}
	}
	if len(data.Fixtures) != played {
		t.Fatalf("fixtures: %d, want %d", len(data.Fixtures), played)
	}
	// Either team's browser orientation must reproduce the reviewed Go records.
	for _, selected := range []string{portlandThornsTeamID, h2hSeattleID} {
		opponent := h2hSeattleID
		if selected == h2hSeattleID {
			opponent = portlandThornsTeamID
		}
		want := history.HeadToHead(summaries, summaries, archive, selected, opponent)
		var goalsFor, goalsAgainst int64
		count := 0
		for _, f := range data.Fixtures {
			home, away := data.Teams[f.Home].ID, data.Teams[f.Away].ID
			if home == selected && away == opponent {
				goalsFor += f.Score[0]
				goalsAgainst += f.Score[1]
				count++
			}
			if away == selected && home == opponent {
				goalsFor += f.Score[1]
				goalsAgainst += f.Score[0]
				count++
			}
		}
		if count != want.All.Played || goalsFor != want.All.GoalsFor || goalsAgainst != want.All.GoalsAgainst {
			t.Fatal("compact fixture orientation")
		}
	}

}

func TestExploreHeadToHeadDefaultsEmptyAndBadState(t *testing.T) {
	t.Parallel()
	archive := apptest.Scenario(t, apptest.ScenarioTeamHistory)
	query := url.Values{"view": {"head-to-head"}}
	summaries, err := history.SummarizeScoringBasis(archive, history.AllShots)
	if err != nil {
		t.Fatal(err)
	}
	teams, err := exploreTeams(query, summaries, archive, nil)
	if err != nil {
		t.Fatal(err)
	}
	shared, err := testTeamHistory(query, teams.TeamSeasons)
	if err != nil {
		t.Fatal(err)
	}
	page, err := testExploreHeadToHead(query, summaries, summaries, archive, shared.HistoryTeam, shared.HistoryTeamOptions)
	if err != nil {
		t.Fatal(err)
	}
	if page.H2HTeam.ID != portlandThornsTeamID || page.H2HPair.All.Played != 54 {
		t.Fatal("most met opponent default")
	}
	for i, p := range page.H2HOpponents {
		if i > 0 && page.H2HOpponents[i-1].Opponent.Name > p.Opponent.Name {
			t.Fatal("name order")
		}
	}
	code, empty := getPage(t, archive, exploreSelectionPath(exploreSelection{View: "head-to-head", Team: portlandThornsTeamID, Opponent: "315VnJ759x"}, newExploreTeamPaths(archive)))
	if code != http.StatusOK {
		t.Fatal("valid never-met pair")
	}
	requireExact(t, empty, "[data-h2h-empty]", "Portland Thorns FC and Bay FC have not met in a regular-season match.")
	requireAttr(t, empty, "[data-h2h-opponent] option[value='315VnJ759x']", "selected", "")
	requireExact(t, empty, "[data-h2h-summary]", "Table: all 0 meetings")
	code, _ = getPage(t, archive, "/explore/head-to-head/portland-thorns/portland-thorns")
	if code != http.StatusNotFound {
		t.Fatal("same team")
	}
}

func TestExploreHeadToHeadSortAndNewestNames(t *testing.T) {
	t.Parallel()
	archive := apptest.Scenario(t, apptest.ScenarioTeamHistory)
	for i := range archive {
		if archive[i].Entry.Season == "2026" {
			for j := range archive[i].Data.Teams {
				if archive[i].Data.Teams[j].ID == h2hSeattleID {
					archive[i].Data.Teams[j].Name = "Newest Seattle"
				}
			}
		}
	}
	code, body := getPage(t, archive, "/explore/head-to-head/portland-thorns/seattle-reign")
	if code != http.StatusOK {
		t.Fatal(code)
	}
	requireText(t, body, "[data-h2h-title]", "Newest Seattle")
	requireText(t, body, "[data-h2h-opponent]", "Newest Seattle (26)")
	requireText(t, body, "[data-h2h-rows]", "Seattle Reign FC")
	var payload exploreHeadToHeadPayload
	if err := json.Unmarshal([]byte(archivePayload(t, archive, "/explore/head-to-head/portland-thorns/seattle-reign", body, "explore-h2h-data")), &payload); err != nil {
		t.Fatal(err)
	}
	for _, season := range payload.Seasons {
		want := "Seattle Reign FC"
		if season.Year == "2026" {
			want = "Newest Seattle"
		}
		if season.Names[h2hSeattleID] != want {
			t.Fatalf("season %s opponent name %q, want %q", season.Year, season.Names[h2hSeattleID], want)
		}
	}

	for _, column := range []string{"date", "venue", "result", "margin"} {
		for _, order := range []string{"asc", "desc"} {
			rows := []exploreHeadToHeadRow{
				{Venue: "Away", Position: 0, Margin: -2, Points: 0},
				{Venue: "Home", Position: 1, Margin: 1, Points: 3},
				{Undated: true, Venue: "Away", Position: 2, Margin: 5, Points: 3},
			}
			sortExploreHeadToHead(rows, column, order)
			if !rows[2].Undated {
				t.Fatal("undated must remain last")
			}
			want := []int{0, 1}
			if order == "desc" {
				want = []int{1, 0}
			}
			if !reflect.DeepEqual([]int{rows[0].Position, rows[1].Position}, want) {
				t.Fatalf("sort %s %s: %+v", column, order, rows)
			}
		}
	}
	// Equal counts use the newest name, then ID, independent of archive order.
	inputs := apptest.Archive(t, map[string]apptest.ArchiveState{"2026": {Lifecycle: cache.SourceScopeActive, Goals: 3}})
	for i := range inputs[0].Data.Games {
		if i >= 10 {
			inputs[0].Data.Games[i].AwayTeamID = "charlie"
		}
	}
	inputs[0].Data.Teams = nil
	summaries, err := history.SummarizeScoringBasis(inputs, history.AllShots)
	if err != nil {
		t.Fatal(err)
	}
	options := []teamNameView{{ID: "alpha", Name: "Alpha"}, {ID: "bravo", Name: "Bravo"}, {ID: "charlie", Name: "Charlie"}}
	page, err := testExploreHeadToHead(url.Values{}, summaries, summaries, inputs, options[0], options)
	if err != nil || page.H2HPair.Opponent.ID != "bravo" {
		t.Fatal("ID tie")
	}
	inputs[0].Data.Teams = append(inputs[0].Data.Teams, standings.Team{ID: "charlie", Name: "A newest name"})
	page, err = testExploreHeadToHead(url.Values{}, summaries, summaries, inputs, options[0], options)
	if err != nil || !strings.HasPrefix(page.H2HPair.Opponent.Name, "A newest") {
		t.Fatal("newest name tie")
	}
}

func TestExploreHeadToHeadTeamSurvivesMissingPenaltySplits(t *testing.T) {
	t.Parallel()
	archive := apptest.Scenario(t, apptest.ScenarioNoXG)
	path := "/explore/head-to-head?team=" + portlandThornsTeamID + "&opponent=" + h2hSeattleID
	for _, penalties := range []string{"include", "exclude"} {
		code, body := getPage(t, archive, path+"&penalties="+penalties)
		if code != http.StatusOK {
			t.Fatalf("%s: %d", penalties, code)
		}
		requireAttr(t, body, "[data-h2h-team] option[value='"+portlandThornsTeamID+"']", "selected", "")
		requireExact(t, body, "[data-h2h-summary]", "Table: all 4 meetings")
	}
}
