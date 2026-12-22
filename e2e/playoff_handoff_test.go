//go:build e2e

package e2e

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"

	playwright "github.com/mxschmitt/playwright-go"

	"github.com/jrduncans/nwsl-season/internal/cache"
)

func TestPlayoffHandoff(t *testing.T) {
	t.Parallel()
	j := openPostseason(t, "waiting")
	forEachViewport(t, func(t *testing.T, vp viewport) {
		for _, noScript := range []bool{false, true} {
			page := newPageWith(t, pageOptions{Viewport: vp, NoScript: noScript})
			load := visit
			if noScript {
				load = visitStatic
			}
			expect := playwright.NewPlaywrightAssertions()
			load(t, page, j.URL(""))
			if err := page.WaitForURL(j.URL("seasons/2026/playoffs")); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(page.GetByRole("link", playwright.PageGetByRoleOptions{Name: "Forecast lab", Exact: playwright.Bool(true)})).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			load(t, page, j.URL("seasons/2026/regular-season"))
			if err := expect.Locator(page.Locator(".season-handoff")).ToBeVisible(); err != nil {
				t.Fatal(err)
			}
			capturePlayoffPage(t, page, vp, noScript, "standings")
			click(t, page.Locator(".season-handoff a").First())
			if err := page.WaitForURL(j.URL("seasons/2026/playoffs")); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(page.Locator(".bracket-slot")).ToHaveCount(7); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(page.Locator(".bracket-slot .fixture-outlook")).ToHaveCount(4); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(page.Locator("main")).ToContainText("Extra time"); err != nil {
				t.Fatal(err)
			}
			if !noScript {
				assertNoHorizontalOverflow(t, page)
			}
			capturePlayoffPage(t, page, vp, noScript, "bracket")
			click(t, page.GetByRole("link", playwright.PageGetByRoleOptions{Name: "View final standings", Exact: playwright.Bool(true)}))
			if err := page.WaitForURL(j.URL("seasons/2026/regular-season")); err != nil {
				t.Fatal(err)
			}
		}
	})

	for _, tc := range []struct{ name, stage, state string }{
		{name: "partial", stage: "partial", state: "partial"},
		{name: "full", stage: "champion", state: "ready"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			j := j.after(t, postseasonScenario(tc.stage), func() {
				replacePlayoffs(t, j, postseasonStageGames(j, tc.stage))
			})
			forEachViewport(t, func(t *testing.T, vp viewport) {
				page := newPageWith(t, pageOptions{Viewport: vp})
				visit(t, page, j.URL("seasons/2026/playoffs"))
				expect := playwright.NewPlaywrightAssertions()
				if err := expect.Locator(page.Locator(fmt.Sprintf(`[data-bracket-state="%s"]`, tc.state))).ToBeVisible(); err != nil {
					t.Fatal(err)
				}
				if err := expect.Locator(page.Locator(".bracket-provenance")).ToHaveCount(0); err != nil {
					t.Fatal(err)
				}
				assertNoHorizontalOverflow(t, page)
				capturePlayoffPage(t, page, vp, false, tc.name)
			})
		})
	}
}

// replacePlayoffs writes the season's playoff matches straight to the cache,
// standing in for a sync that has picked them up from ASA.
func replacePlayoffs(t *testing.T, j *journey, games []cache.Game) {
	t.Helper()
	ctx := context.Background()
	db, err := cache.Open(ctx, j.cfg.DBPath)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = db.Close() }()
	teams := make([]cache.Team, 0, len(j.Teams))
	for _, team := range j.Teams {
		teams = append(teams, cache.Team{ASAID: team.TeamID, Name: team.TeamName, ShortName: team.TeamShortName, Abbreviation: team.TeamAbbreviation, RawJSON: "{}"})
	}
	if _, err := db.ReplaceSeason(ctx, currentSeason, "Playoffs", teams, games, time.Now().UTC()); err != nil {
		t.Fatalf("seed playoffs: %v", err)
	}
	// Like cmd/sync, a write outside the server waits until it renders from
	// the new data.
	time.Sleep(cache.RevisionShareWindow)
}

func capturePlayoffPage(t *testing.T, page playwright.Page, vp viewport, noScript bool, name string) {
	t.Helper()
	if dir := os.Getenv(traceDirEnv); dir != "" {
		path := filepath.Join(dir, fmt.Sprintf("playoffs-%s-noscript-%t-%s.png", vp.Name, noScript, name))
		if _, err := page.Screenshot(playwright.PageScreenshotOptions{Path: playwright.String(path), FullPage: playwright.Bool(true)}); err != nil {
			t.Fatal(err)
		}
	}
}
