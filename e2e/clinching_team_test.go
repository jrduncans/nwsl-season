//go:build e2e

package e2e

import (
	"regexp"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"
)

// TestPagesClinchingTeam opens a team's page from Next matchday, assumes a
// result there, and keeps it when changing teams.
func TestPagesClinchingTeam(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	own := j.pendingGameOf(t, teamZero)
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPage(t, vp)
		expect := playwright.NewPlaywrightAssertions()
		visit(t, page, j.URL(stagePath("clinching")+"/team-0"))
		if err := expect.Locator(page.Locator("h1")).ToHaveText("How Team 0 FC can finish"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".clinching-finish").First()).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		assertNoHorizontalOverflow(t, page)
		if err := page.Locator(".clinching-assume > summary").Click(); err != nil {
			t.Fatal(err)
		}
		selectValue(t, page.Locator("#forecast-fixture"), own.GameID)
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Add result", Exact: playwright.Bool(true)}).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator("#forecast-update-button").Click(); err != nil {
			t.Fatal(err)
		}
		if err := waitForecastURL(page, regexp.MustCompile(`/clinching/team-0#p=`+regexp.QuoteMeta(own.GameID))); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
			t.Fatal(err)
		}
		assertNoHorizontalOverflow(t, page)
		if _, err := page.Locator("#clinching-team").SelectOption(playwright.SelectOptionValues{Labels: &[]string{"Team 8 FC"}}); err != nil {
			t.Fatal(err)
		}
		if err := waitForecastURL(page, regexp.MustCompile(`/clinching/team-8#p=`)); err != nil {
			t.Fatalf("changing team lost the assumed result: %v", err)
		}
		if err := expect.Locator(page.Locator(".clinching-assumptions")).ToContainText("Assuming:"); err != nil {
			t.Fatal(err)
		}
		// Going back shows the first team's page, and its picker says so.
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("#clinching-team option:checked")).ToHaveText("Team 0 FC"); err != nil {
			t.Fatal(err)
		}
		// The control goes to this matchday and, from there, to a team again.
		// Back returns to a page whose control names it.
		if err := page.Locator(`.clinching-view-controls input[value="next-matchday"]`).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL("**/clinching"); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator(`.clinching-view-controls input[value="team"]`).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL("**/clinching/team-*"); err != nil {
			t.Fatal(err)
		}
		if _, err := page.GoBack(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(`.clinching-view-controls input[value="next-matchday"]`)).ToBeChecked(); err != nil {
			t.Fatal(err)
		}
	})
}
