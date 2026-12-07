//go:build e2e

package e2e

import (
	"path"
	"regexp"
	"strings"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"
)

func TestPagesClinchingSeeding(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPage(t, vp)
		visit(t, page, j.URL(stagePath("clinching/seeding")))
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Locator(page.Locator("#seeding-conditions-title")).ToContainText("Guaranteed 1st place"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-grid, .seeding-most-likely, .seeding-alternative-pages")).ToHaveCount(0); err != nil {
			t.Fatal(err)
		}
		if _, err := page.Locator("#seeding-team").SelectOption(playwright.SelectOptionValues{Labels: &[]string{"Team 0 FC"}}); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL("**/clinching/seeding/team-0"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("#seeding-opponents")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		outlook, err := page.Locator("#seeding-opponents").InnerHTML()
		if err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-grid")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		// Without a chosen finish, only the likeliest one's conditions render.
		conditions, err := page.Locator("#seeding-conditions").Count()
		if err != nil {
			t.Fatal(err)
		}
		if mostLikely, err := page.Locator(".seeding-most-likely").Count(); err != nil || mostLikely != conditions {
			t.Fatalf("conditions %d, most likely %d, %v", conditions, mostLikely, err)
		}
		assertSeedingDOMBudget(t, page)
		if err := page.Locator(".seeding-grid tbody th a").First().Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL(regexp.MustCompile(`/clinching/seeding/team-0/(\d+|miss)#seeding-conditions$`)); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("#seeding-conditions")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		if after, err := page.Locator("#seeding-opponents").InnerHTML(); err != nil || after != outlook {
			t.Fatalf("selecting a seed changed the overall opponent outlook: %v", err)
		}
		assertSeedingDOMBudget(t, page)
		assertSeedingAlternatives(t, page)
		assertSeedingFocus(t, page, vp)
		if err := page.Locator(".seeding-fixed-results > summary").Click(); err != nil {
			t.Fatal(err)
		}
		fixture := page.Locator("#forecast-fixture")
		fixtureID, err := fixture.InputValue()
		if err != nil || fixtureID == "" {
			t.Fatalf("fixture=%q err=%v", fixtureID, err)
		}
		if err := page.GetByRole("button", playwright.PageGetByRoleOptions{Name: "Add result", Exact: playwright.Bool(true)}).Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator("#forecast-update-button").Click(); err != nil {
			t.Fatal(err)
		}
		// Applying from a finish's page opens the team's seeding page with the
		// assumption after #.
		if err := waitForecastURL(page, regexp.MustCompile(`/clinching/seeding/team-0#p=`)); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".forecast-scenario .forecast-assumptions li")).ToHaveCount(1); err != nil {
			t.Fatal(err)
		}
		assumedURL := page.URL()
		own := j.pendingGameOf(t, teamZero)
		visit(t, page, j.URL(stagePath("clinching/seeding/team-0#p="+own.GameID+":d")))
		if err := waitForecastURL(page, regexp.MustCompile(`#p=`+regexp.QuoteMeta(own.GameID)+`%3Ad$`)); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-grid thead th")).ToHaveCount(2); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-focus-control")).ToHaveCount(0); err != nil {
			t.Fatal(err)
		}
		visit(t, page, j.URL(seasonPath("clinching")))
		visit(t, page, assumedURL)
		if err := waitForecastURL(page, assumedURL); err != nil {
			t.Fatal(err)
		}
		// Changing teams retains the fixed result, including behind a proxy prefix.
		options, err := page.Locator("#seeding-team option").All()
		if err != nil || len(options) < 2 {
			t.Fatalf("team options: %v", err)
		}
		other, err := options[1].GetAttribute("data-path")
		if err != nil {
			t.Fatal(err)
		}
		if _, err := page.Locator("#seeding-team").SelectOption(playwright.SelectOptionValues{Values: &[]string{other}}); err != nil {
			t.Fatal(err)
		}
		if err := waitForecastURL(page, regexp.MustCompile(`/clinching/seeding/`+regexp.QuoteMeta(path.Base(other))+`#p=`)); err != nil {
			t.Fatalf("team switch lost fixed result: %v", err)
		}
		if err := expect.Locator(page.Locator(".forecast-scenario .forecast-assumptions li")).ToHaveCount(1); err != nil {
			t.Fatal(err)
		}
	})
}

func assertSeedingFocus(t *testing.T, page playwright.Page, vp viewport) {
	t.Helper()
	expect := playwright.NewPlaywrightAssertions()
	url := page.URL()
	conditions, err := page.Locator("#seeding-conditions").InnerHTML()
	if err != nil {
		t.Fatal(err)
	}
	rows, err := page.Locator(".seeding-grid tbody tr").Count()
	if err != nil {
		t.Fatal(err)
	}
	columns, err := page.Locator(".seeding-grid thead th").Count()
	if err != nil || columns < 2 {
		t.Fatalf("columns = %d, %v", columns, err)
	}
	if err := page.SetViewportSize(390, 844); err != nil {
		t.Fatal(err)
	}
	focus := page.Locator("#seeding-focus")
	if columns == 2 {
		if err := expect.Locator(page.Locator(".seeding-focus-control")).ToHaveCount(0); err != nil {
			t.Fatal(err)
		}
		if err := page.SetViewportSize(vp.Width, vp.Height); err != nil {
			t.Fatal(err)
		}
		return
	}
	if err := expect.Locator(focus).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if value, err := focus.InputValue(); err != nil || value != "all" {
		t.Fatalf("initial focus = %q, %v", value, err)
	}
	for _, selected := range []string{"0", "all", "0"} {
		selectValue(t, focus, selected)
		want := 2
		if selected == "all" {
			want = columns
		}
		if err := expect.Locator(page.Locator(".seeding-grid thead th:visible")).ToHaveCount(want); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-grid tbody tr:visible")).ToHaveCount(rows); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-chance-key")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}

	}
	if err := page.SetViewportSize(1280, 800); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(focus).ToBeHidden(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator(".seeding-grid thead th:visible")).ToHaveCount(columns); err != nil {
		t.Fatal(err)
	}
	if err := page.SetViewportSize(390, 844); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator(".seeding-grid thead th:visible")).ToHaveCount(2); err != nil {
		t.Fatal(err)
	}
	selectValue(t, focus, "all")
	after, err := page.Locator("#seeding-conditions").InnerHTML()
	if err != nil || after != conditions || page.URL() != url {
		t.Fatalf("table focus changed scenario state: %s, %v", page.URL(), err)
	}
	if err := expect.Locator(page.Locator(".seeding-grid")).ToHaveCount(1); err != nil {
		t.Fatal(err)
	}
	assertKeyboardDisclosures(t, page)
	assertNoHorizontalOverflow(t, page)
	if err := page.SetViewportSize(vp.Width, vp.Height); err != nil {
		t.Fatal(err)
	}
}

func TestPagesClinchingSeedingNoScript(t *testing.T) {
	t.Parallel()
	j := newJourney(t, lateSeason())
	forEachViewport(t, func(t *testing.T, vp viewport) {
		page := newPageWith(t, pageOptions{Viewport: vp, NoScript: true})
		visitStatic(t, page, j.URL(stagePath("clinching/seeding/team-0")))
		expect := playwright.NewPlaywrightAssertions()
		if err := expect.Locator(page.Locator("#seeding-opponents")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("#seeding-focus")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		columns, err := page.Locator(".seeding-grid thead th").Count()
		if err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator(".seeding-grid thead th:visible")).ToHaveCount(columns); err != nil {
			t.Fatal(err)
		}
		if err := page.Locator(".seeding-grid tbody th a").First().Click(); err != nil {
			t.Fatal(err)
		}
		if err := page.WaitForURL(regexp.MustCompile(`/clinching/seeding/team-0/(\d+|miss)#seeding-conditions$`)); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(page.Locator("#seeding-conditions")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		assertKeyboardDisclosures(t, page)
		assertSeedingDOMBudget(t, page)
		assertSeedingAlternatives(t, page)
	})
}

func assertSeedingAlternatives(t *testing.T, page playwright.Page) {
	t.Helper()
	before := page.URL()
	expect := playwright.NewPlaywrightAssertions()
	if err := page.Locator("#seeding-conditions a").Filter(playwright.LocatorFilterOptions{HasText: "See scenarios for"}).Click(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("#seeding-alternative")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(page.URL(), "/scenarios#seeding-alternative") {
		t.Fatalf("not on the first page of scenarios: %s", page.URL())
	}
	cards := page.Locator("#seeding-alternative > .seeding-scenario")
	count, err := cards.Count()
	if err != nil || count < 1 || count > 4 {
		t.Fatalf("unbounded scenario cards: %d, %v", count, err)
	}
	if err := expect.Locator(cards.First().Locator(".seeding-scenario-body")).ToBeVisible(); err != nil {
		t.Fatal(err)
	}
	if err := expect.Locator(page.Locator("input[name=alternative]")).ToHaveCount(0); err != nil {
		t.Fatal(err)
	}
	if count > 1 {
		if err := expect.Locator(cards.Nth(1).Locator(".seeding-scenario-body")).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		if err := cards.Nth(1).Locator("summary").First().Click(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(cards.Nth(1).Locator(".seeding-scenario-body")).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
	}
	assertSeedingDOMBudget(t, page)
	// Scenario cards can start open and contain nested score explanations.
	// Cards share their markup and script, so the first card that starts
	// open, the first that starts closed, and the first explanation of each
	// are checked.
	checked := map[bool]bool{}
	for i := range count {
		card := cards.Nth(i)
		summary := card.Locator("> summary")
		body := card.Locator(".seeding-scenario-body")
		visible, err := body.IsVisible()
		if err != nil {
			t.Fatal(err)
		}
		if checked[visible] {
			continue
		}
		checked[visible] = true
		if !visible {
			if err := summary.Press("Enter"); err != nil {
				t.Fatal(err)
			}
		}
		if err := expect.Locator(body).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
		explanations := card.Locator(".clinching-score-disclosure > summary")
		explanationCount, err := explanations.Count()
		if err != nil {
			t.Fatal(err)
		}
		for j := range min(explanationCount, 1) {
			explanation := explanations.Nth(j)
			if err := explanation.Press("Enter"); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(explanation.Locator("..")).ToHaveAttribute("open", ""); err != nil {
				t.Fatal(err)
			}
			if err := explanation.Press("Space"); err != nil {
				t.Fatal(err)
			}
			if err := expect.Locator(explanation.Locator("..")).Not().ToHaveAttribute("open", ""); err != nil {
				t.Fatal(err)
			}
		}
		if err := summary.Press("Space"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(body).ToBeHidden(); err != nil {
			t.Fatal(err)
		}
		if err := summary.Press("Enter"); err != nil {
			t.Fatal(err)
		}
		if err := expect.Locator(body).ToBeVisible(); err != nil {
			t.Fatal(err)
		}
	}
	assertNoHorizontalOverflow(t, page)
	if err := page.GetByRole("link", playwright.PageGetByRoleOptions{Name: "← All finishes and summary", Exact: playwright.Bool(true)}).Click(); err != nil {
		t.Fatal(err)
	}
	if page.URL() != before {
		t.Fatalf("alternative navigation changed selected scenario: %s => %s", before, page.URL())
	}
}

// Catch a return to eagerly rendering every cached alternative.
func assertSeedingDOMBudget(t *testing.T, page playwright.Page) {
	t.Helper()
	nodes, err := page.Locator("*").Count()
	if err != nil {
		t.Fatal(err)
	}
	if nodes > 1500 {
		t.Fatalf("seeding page rendered %d elements; limit is 1500", nodes)
	}
	images, err := page.Locator("img").Count()
	if err != nil {
		t.Fatal(err)
	}
	if images > 250 {
		t.Fatalf("seeding page rendered %d images; limit is 250", images)
	}
}
