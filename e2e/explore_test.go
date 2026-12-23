//go:build e2e

package e2e

// The last two tests in Go, one for each of CI's Go jobs, which fail without a test.
// e2e/tests has their replacements. They go when Go does (docs/static-site-cleanup-plan.md).

import (
	"encoding/json"
	"regexp"
	"testing"

	playwright "github.com/mxschmitt/playwright-go"
)

// exploreBase serves a scenario and returns the site's root with a trailing slash.
func exploreBase(t *testing.T, scenario string) string {
	t.Helper()
	return startStaticSite(t, scenario, t.TempDir()) + "/"
}

// explorePage opens the Explore page at path (relative to the app root) in a
// browser sized to vp, and waits for its scripts.
func explorePage(t *testing.T, base string, vp viewport, path string) playwright.Page {
	t.Helper()
	page := newPage(t, vp)
	visit(t, page, base+path)
	return page
}

// evalJSON runs fn, a JavaScript function expression, in the page with arg and
// decodes the JSON it returns into out. JSON keeps NaN and Infinity from
// reaching Go as unusable numbers.
func evalJSON(t *testing.T, page playwright.Page, fn string, arg any, out any) {
	t.Helper()
	result, err := page.Evaluate(`async (arg) => JSON.stringify(await (`+fn+`)(arg))`, arg)
	if err != nil {
		t.Fatalf("evaluate on %s: %v\n%s", page.URL(), err, fn)
	}
	text, ok := result.(string)
	if !ok {
		t.Fatalf("evaluate on %s returned %T, want a JSON string", page.URL(), result)
	}
	if err := json.Unmarshal([]byte(text), out); err != nil {
		t.Fatalf("decode %q: %v", text, err)
	}
}

// TestExploreScoringGapPillsFollowTheSign checks that every Goals − xG cell
// gets the pill matching its sign.
func TestExploreScoringGapPillsFollowTheSign(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
	page := explorePage(t, base, Desktop, "explore/scoring-table")
	var result struct {
		Positive   int      `json:"positive"`
		Mismatches []string `json:"mismatches"`
	}
	evalJSON(t, page, `() => {
		const out = {positive: 0, mismatches: []};
		document.querySelectorAll('[data-panel="table"] .explore-gap').forEach((cell) => {
			const raw = cell.dataset.value;
			if (raw === '') return;
			const value = Number(raw);
			const want = value > 0 ? 'positive' : value < 0 ? 'negative' : 'zero';
			if (value > 0) out.positive++;
			if (cell.dataset.direction !== want) out.mismatches.push(cell.textContent.trim() + ' -> ' + cell.dataset.direction);
		});
		return out;
	}`, nil, &result)
	// The season-trend fixture has only positive gaps, so the negative branch
	// is not exercised here; the direction comes from data-value either way.
	if result.Positive == 0 {
		t.Fatalf("fixture has no positive gap cells; the pill check has nothing to test")
	}
	if len(result.Mismatches) > 0 {
		t.Errorf("gap cells with the wrong pill: %v", result.Mismatches)
	}
}

// historyTableSeasons returns the Season column of the Season by season table.
func historyTableSeasons(t *testing.T, page playwright.Page) []string {
	t.Helper()
	texts, err := page.Locator("[data-team-history-rows] tr th").AllTextContents()
	if err != nil {
		t.Fatalf("history table seasons: %v", err)
	}
	return texts
}

// TestExploreWithoutScriptShowsEachPathsDefault turns scripts off: each path
// shows its default selection, a past season's path shows that season, and
// no control offers a submit the server would ignore.
func TestExploreWithoutScriptShowsEachPathsDefault(t *testing.T) {
	t.Parallel()
	base := exploreBase(t, scenarioSeasonTrend)
	page := newPageWith(t, pageOptions{Viewport: Desktop, NoScript: true})
	expect := playwright.NewPlaywrightAssertions()

	visitStatic(t, page, base+"explore/2025")
	if err := expect.Locator(page.Locator("[data-team-season]")).ToHaveValue("2025"); err != nil {
		t.Errorf("season path select: %v", err)
	}
	if err := expect.Page(page).ToHaveTitle(regexp.MustCompile(`^2025 NWSL`)); err != nil {
		t.Errorf("season path title: %v", err)
	}

	visitStatic(t, page, base+"explore/season-by-season")
	if got := historyTableSeasons(t, page); len(got) != 2 || got[0] != "2026" || got[1] != "2025" {
		t.Errorf("default season order = %v, want newest first", got)
	}

	visitStatic(t, page, base+"explore/parity")
	if err := expect.Locator(page.Locator("[data-parity-strip-title]")).ToHaveText("Teams in 2025"); err != nil {
		t.Errorf("default strip: %v", err)
	}
	if err := expect.Locator(page.Locator(".explore-parity-list li")).ToHaveCount(14); err != nil {
		t.Errorf("server-rendered strip: %v", err)
	}
	if count, err := page.Locator("form button[type=submit]").Count(); err != nil || count != 0 {
		t.Errorf("Explore offers %d submit buttons (%v); the server ignores the query they would send", count, err)
	}
}
