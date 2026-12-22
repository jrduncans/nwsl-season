//go:build e2e

package e2e

import (
	"encoding/json"
	"fmt"
	"strings"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"
)

// tableRow is what the standings page shows for one team.
type tableRow struct {
	ID         string `json:"id"`
	Played     int    `json:"played"`
	Wins       int    `json:"wins"`
	Draws      int    `json:"draws"`
	Losses     int    `json:"losses"`
	GoalsFor   int    `json:"gf"`
	GoalsOver  int    `json:"ga"`
	Points     int    `json:"points"`
	Badge      string `json:"badge"`
	Eliminated bool   `json:"eliminated"`
}

// readStandings returns the standings table's rows in page order. Points and
// goals come from the totals the page stores whichever display mode is active.
func readStandings(t *testing.T, page playwright.Page) []tableRow {
	t.Helper()
	raw, err := page.Evaluate(`() => JSON.stringify(Array.from(document.querySelectorAll('table.standings tbody tr')).map((tr) => {
		const cells = tr.querySelectorAll('td');
		const count = (i) => Number(cells[i].textContent.trim());
		const badge = tr.querySelector('.qualification-badge');
		const goals = tr.querySelector('[data-standings-stat-column="goals"]').dataset.total.split('/').map(Number);
		return {
			id: tr.dataset.teamId,
			played: count(1), wins: count(2), draws: count(3), losses: count(4),
			gf: goals[0], ga: goals[1],
			points: Number(tr.querySelector('[data-standings-points]').dataset.total),
			badge: badge ? badge.textContent.trim() : '',
			eliminated: tr.querySelector('.elimination-status') !== null,
		};
	}))`)
	if err != nil {
		t.Fatalf("read standings: %v", err)
	}
	text, ok := raw.(string)
	if !ok {
		t.Fatalf("read standings: got %T, want a JSON string", raw)
	}
	var rows []tableRow
	if err := json.Unmarshal([]byte(text), &rows); err != nil {
		t.Fatalf("decode standings %q: %v", text, err)
	}
	return rows
}

// expectedTable computes each team's record from the completed matches,
// independently of the site's standings code.
func expectedTable(games []game) map[string]tableRow {
	table := map[string]tableRow{}
	for i := range fixtureTeams {
		table[teamID(i)] = tableRow{ID: teamID(i)}
	}
	apply := func(id string, scored, conceded int) {
		row := table[id]
		row.Played++
		row.GoalsFor += scored
		row.GoalsOver += conceded
		switch {
		case scored > conceded:
			row.Wins++
			row.Points += 3
		case scored == conceded:
			row.Draws++
			row.Points++
		default:
			row.Losses++
		}
		table[id] = row
	}
	for _, g := range games {
		if g.Played {
			apply(g.Home, g.HomeGoals, g.AwayGoals)
			apply(g.Away, g.AwayGoals, g.HomeGoals)
		}
	}
	return table
}

// assertRecords fails unless the page rows carry exactly the expected records.
// The badge columns are not compared.
func assertRecords(t *testing.T, got []tableRow, want map[string]tableRow) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("standings has %d rows, want %d", len(got), len(want))
	}
	for _, row := range got {
		expected, ok := want[row.ID]
		if !ok {
			t.Errorf("standings has unexpected team %q", row.ID)
			continue
		}
		row.Badge, row.Eliminated = "", false
		if row != expected {
			t.Errorf("%s: standings show %+v, want %+v", row.ID, row, expected)
		}
	}
}

// rowOf returns the row for a team.
func rowOf(t *testing.T, rows []tableRow, teamID string) tableRow {
	t.Helper()
	for _, row := range rows {
		if row.ID == teamID {
			return row
		}
	}
	t.Fatalf("standings have no row for %s", teamID)
	return tableRow{}
}

// assertOthersClinched fails unless the standings show a playoffs indicator for the
// strongest team, which has clinched in every late-season scenario. It makes "team-0
// has no indicator" a meaningful check: indicators are drawn, just not for team-0.
func assertOthersClinched(t *testing.T, rows []tableRow) {
	t.Helper()
	if row := rowOf(t, rows, "team-1"); row.Badge == "" {
		t.Errorf("team-1 should show a clinched indicator, got none")
	}
}

// clinchedOnPage reports whether the clinching page lists the team as already
// clinched.
func clinchedOnPage(t *testing.T, page playwright.Page, teamName string) bool {
	t.Helper()
	count, err := page.Locator("article.clinching-opportunity").Filter(playwright.LocatorFilterOptions{Has: page.GetByRole("heading", playwright.PageGetByRoleOptions{Name: teamName, Exact: playwright.Bool(true)})}).Locator(".qualification-badge").Count()
	if err != nil {
		t.Fatalf("count clinched entries: %v", err)
	}
	return count > 0
}

// The late-season arrangement, for J3 and J5.
//
// The league has played 29 of 30 rounds. Strength is a fixed order, strongest
// first: team-1 ... team-7, then team-0, then team-8 ... team-15. The stronger
// team wins 1-0 in every completed game, with one exception: both games between
// team-1 and team-8 are 1-1 draws.
//
// Only two games are unplayed, both in the last round: team-0 v team-14 and
// team-8 v team-5. Every other game has a result. Team-14 and team-5 are not
// near the playoff line.
//
// Points after 29 rounds:
//
//	team-0 (8th strongest): wins both games against each of the 8 weaker teams
//	  = 16 wins, less the unplayed win at team-14, so 15 wins = 45 points.
//	team-8 (9th strongest): wins both games against each of the 7 weaker teams
//	  = 14 wins = 42 points, plus the two draws with team-1 = 44 points. Its
//	  unplayed game is against the stronger team-5, so it is not missing a win.
//	team-9 and weaker: team-9 wins both games against each of the 6 weaker
//	  teams = 12 wins = 36 points, and it has no unplayed game, so 36 is its
//	  final total. Weaker teams have fewer wins.
//	team-1 ... team-7: at least 54 points.
//
// Playoffs are the top 8 of 16, so team-0 has clinched when fewer than 8 of
// its 15 opponents can finish with at least as many points as it is guaranteed
// (its worst case, losing every unplayed game).
//
// Before the matchday, team-0's worst case is 45 points (it loses at team-14).
// Team-8 can reach 44 + 3 = 47 > 45, and so can the seven stronger teams, so 8
// opponents can finish strictly ahead: team-0 has not clinched.
//
// If team-0 beats team-14, the worst case is 45 + 3 = 48 points. Team-8 can
// reach only 47 < 48. Team-9 and weaker are final at 36 or fewer points: their
// games are all played, and team-14's only unplayed game is the one team-0 just
// won. So only the seven stronger teams can reach 48: fewer than 8, so team-0 has clinched the playoffs.
var strengthOrder = []string{
	"team-1", "team-2", "team-3", "team-4", "team-5", "team-6", "team-7",
	"team-0", "team-8", "team-9", "team-10", "team-11", "team-12", "team-13", "team-14", "team-15",
}

func strength(teamID string) int {
	for i, id := range strengthOrder {
		if id == teamID {
			return i
		}
	}
	panic("unknown team " + teamID)
}

// lateSeasonScore is the strength order's result, with the team-1 v team-8
// draws.
func lateSeasonScore(g game) (int, int) {
	pair := g.Home + " " + g.Away
	if pair == "team-1 team-8" || pair == "team-8 team-1" {
		return 1, 1
	}
	if strength(g.Home) < strength(g.Away) {
		return 1, 0
	}
	return 0, 1
}

const (
	teamZero   = "team-0"
	teamZeroNm = "Team 0 FC"
	teamEight  = "team-8"
)

// lateSeason is the arrangement above.
func lateSeason() seasonConfig {
	return seasonConfig{
		scenario:     "late-season",
		playedRounds: 29,
		leaveUnplayed: func(g game) bool {
			return g.Home == teamZero || g.Away == teamZero || g.Home == teamEight || g.Away == teamEight
		},
		score: lateSeasonScore,
	}
}

// assertLateSeasonArithmetic checks the numbers in the late-season comment.
func assertLateSeasonArithmetic(t *testing.T, games []game) {
	t.Helper()
	table := expectedTable(games)
	if got := table[teamZero].Points; got != 45 {
		t.Fatalf("team-0 has %d points, want 45", got)
	}
	if got := table[teamEight].Points; got != 44 {
		t.Fatalf("team-8 has %d points, want 44", got)
	}
	for i := range fixtureTeams {
		id := teamID(i)
		if id == teamZero || id == teamEight {
			continue
		}
		points := table[id].Points
		rank := strength(id)
		if rank < 7 && points < 54 {
			t.Fatalf("%s has %d points, want at least 54", id, points)
		}
		if rank > 8 && points > 36 {
			t.Fatalf("%s has %d points, want at most 36", id, points)
		}
	}
}

// checkTeamZero visits the standings and clinching pages at each viewport and
// checks team-0's playoff indicator against wantClinched. It returns the
// standings rows from the desktop viewport.
func checkTeamZero(t *testing.T, f *fixture, wantClinched bool, viewports ...viewport) []tableRow {
	t.Helper()
	var desktop []tableRow
	for _, vp := range viewports {
		t.Run(vp.Name, func(t *testing.T) {
			page := newPage(t, vp)
			visit(t, page, f.URL(""))
			rows := readStandings(t, page)
			if vp == Desktop {
				desktop = rows
			}
			row := rowOf(t, rows, teamZero)
			if got := strings.Contains(row.Badge, "Playoffs"); got != wantClinched {
				t.Errorf("standings badge for team-0 = %q, clinched indicator want %v", row.Badge, wantClinched)
			}
			assertNoHorizontalOverflow(t, page)

			visit(t, page, f.URL("seasons/"+currentSeason+"/regular-season/clinching"))
			if got := clinchedOnPage(t, page, teamZeroNm); got != wantClinched {
				t.Errorf("clinching page lists team-0 as clinched = %v, want %v", got, wantClinched)
			}
			assertNoHorizontalOverflow(t, page)
		})
	}
	return desktop
}

// TestJ3Matchday is journey J3: a result changes the standings, and the team that the
// arrangement says it clinches shows the clinched indicator on the standings and
// clinching pages.
func TestJ3Matchday(t *testing.T) {
	t.Parallel()
	f := openSeason(t, lateSeason())
	assertLateSeasonArithmetic(t, f.Games)
	before := expectedTable(f.Games)
	t.Run("before the result", func(t *testing.T) {
		rows := checkTeamZero(t, f, false, Desktop)
		assertRecords(t, rows, before)
		assertOthersClinched(t, rows)
	})

	// Team-0 wins its last game at team-14.
	won := openScenario(t, "late-season-won")
	after := expectedTable(withGame(f.Games, winFor(pendingGameOf(t, f.Games, teamZero), teamZero)))
	if after[teamZero].Points != before[teamZero].Points+3 {
		t.Fatalf("test bug: the result should add 3 points, %d -> %d", before[teamZero].Points, after[teamZero].Points)
	}
	t.Run("after the result", func(t *testing.T) {
		// Mobile too: the clinched badges are the widest standings rows.
		assertRecords(t, checkTeamZero(t, won, true, Desktop, Mobile), after)
	})
}

// TestJ5MissingXG is journey J5: when only half of the completed games have xG,
// Explore labels the teams' xG as incomplete, the season page says how much xG
// is missing, and Forecast Lab still produces its outlook without page errors.
func TestJ5MissingXG(t *testing.T) {
	t.Parallel()
	cfg := lateSeason()
	cfg.scenario = "late-season-half-xg"
	f := openSeason(t, cfg)
	completed := 0
	for _, g := range f.Games {
		if g.Played {
			completed++
		}
	}
	withXG := completed / 2
	expect := playwright.NewPlaywrightAssertions()
	// Phone only: the text is the same at both widths, the long notices are
	// likelier to overflow here, and the Explore tests cover partial xG on desktop.
	for _, vp := range []viewport{Mobile} {
		t.Run(vp.Name, func(t *testing.T) {
			page := newPage(t, vp)
			main := page.Locator("main")
			contain := func(path string, want ...any) {
				t.Helper()
				visit(t, page, f.URL(path))
				for _, text := range want {
					if err := expect.Locator(main).ToContainText(text); err != nil {
						t.Errorf("%s should show %v: %v", path, text, err)
					}
				}
				assertNoHorizontalOverflow(t, page)
			}

			// Every team's matches are only partly covered, so no team has a
			// complete xG comparison.
			for _, display := range []string{"gap", "scatter"} {
				contain("explore#display="+display,
					"Some match xG data is missing. Affected teams have no xG comparison yet.",
					"No teams have complete xG differential for this measure yet.")
			}
			visit(t, page, f.URL("explore#display=quadrant&quadrant-data=xg"))
			if err := expect.Locator(page.Locator("[data-team-quadrant-missing]")).ToContainText("Incomplete xG for"); err != nil {
				t.Errorf("quadrant plot should list the teams with incomplete xG: %v", err)
			}

			contain("seasons/"+currentSeason+"/regular-season",
				fmt.Sprintf("Incomplete xG data: xG is unavailable for %d of %d completed matches", completed-withXG, completed))
			contain("seasons/"+currentSeason+"/regular-season/forecast", "Forecast settings")
			if err := expect.Locator(page.Locator(".forecast-table tbody tr")).ToHaveCount(fixtureTeams); err != nil {
				t.Errorf("partial xG should still produce an outlook for every team: %v", err)
			}
			contain("seasons/" + currentSeason + "/regular-season/fixtures")

			visit(t, page, f.URL(""))
			if rows := readStandings(t, page); len(rows) != fixtureTeams {
				t.Errorf("standings have %d rows, want %d", len(rows), fixtureTeams)
			}
		})
	}
}
