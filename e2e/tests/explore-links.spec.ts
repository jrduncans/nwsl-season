import { openDetails, readChoices } from "../support/explore.ts";
import { expectInPlace, matchList, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

// A bare team view's links name its team's page, and the script pins them at load. Views
// shown later must link their own pages, not the one loaded, and a link opened in a new
// tab must show the same selection without a redirect.
test("links follow the view that's switched to", async ({ newPage, openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/season-by-season`);
  const expectPath = (path: string) => expect.poll(() => page.url()).toContain(path);
  const sortBy = async (details: string, sort: string, path: string) => {
    await openDetails(page, details);
    const link = page.locator(sort);
    const linked = await link.evaluate((element) => (element as HTMLAnchorElement).pathname);
    expect.soft(linked, `${sort} links`).toContain(path);
    await link.click();
    await expectPath(path);
  };

  await expectInPlace(
    page,
    async () => {
      await sortBy(
        "[data-history-values]",
        '[data-history-sort="for-actual"]',
        "/explore/season-by-season",
      );
      await page.locator("[data-view-choice=head-to-head]").click();
      await sortBy(
        "[data-panel=head-to-head] details:has([data-h2h-sort])",
        "[data-h2h-sort=venue]",
        "/explore/head-to-head",
      );
      await page.locator("[data-group-choice=league]").click();
      await expectPath("/explore/scoring-trend");
      await page.locator("[data-view-choice=parity]").click();
      await sortBy(
        "[data-panel=parity] details:has([data-parity-sort])",
        "[data-parity-sort=gap]",
        "/explore/parity",
      );
    },
    { loads: [matchList] },
  );

  const link = await page
    .locator("[data-parity-sort=spread]")
    .evaluate((element) => (element as HTMLAnchorElement).href);
  const tab = await newPage();
  await visit(tab, link);
  expect.soft(tab.url()).toBe(link);
  // Sorts live in the history entry, so a link opened in a new tab has the default one.
  const header = tab.locator('th:has([data-parity-sort="spread"])');
  await expect(header).toHaveCount(1);
  await expect.soft(header).not.toHaveAttribute("aria-sort", "descending");

  for (const path of ["/explore/parity", "/explore/scoring-trend"]) {
    await page.goBack();
    await expectPath(path);
  }
  await page.goForward();
  await expectPath("/explore/parity");
});

// Every link that explore.js shows or keeps has its choices only after `#`, so crawlers
// that run scripts find no query permutations.
test("links carry no query", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore`);
  const check = async (view: string, hasSelectionLinks = true) => {
    const { shown, queried } = await page.evaluate(() => {
      const links = [...document.querySelectorAll<HTMLAnchorElement>("[data-explore] a[href]")];
      return {
        shown: links.filter(
          (link) =>
            link.closest("[data-panel]") &&
            !link.closest("[data-panel][hidden], [data-group-views][hidden]"),
        ).length,
        queried: links
          .filter((link) => new URL(link.href).search !== "" && !link.href.includes("/static/"))
          .map((link) => link.getAttribute("href")),
      };
    });
    expect.soft(queried, `${view}: links with a query`).toEqual([]);
    if (hasSelectionLinks) expect.soft(shown, `${view}: selection links`).toBeGreaterThan(0);
  };

  await check("load");
  const noSelectionLinks = ["team-rankings", "trend", "table"];
  for (const { group, views } of [
    { group: "profile", views: ["team-rankings", "season-trend", "team-history", "head-to-head"] },
    {
      group: "league",
      views: ["trend", "distribution", "home-advantage", "parity", "thresholds", "table"],
    },
    { group: "records", views: ["team-seasons", "matches"] },
  ]) {
    await page.locator(`[data-group-choice=${group}]`).click();
    for (const view of views) {
      await page.locator(`[data-view-choice=${view}]`).click();
      await expect(page.locator(`[data-panel=${view}]`)).toBeVisible();
      await check(view, !noSelectionLinks.includes(view));
    }
  }
  await page.locator("[data-group-choice=teams]").click();
  await check("teams");
  await page.goBack();
  await expect(page.locator("[data-panel=matches]")).toBeVisible();
  await check("matches");
});

// A table's sort means nothing outside its view, so switching views leaves it behind:
// neither the address nor a link takes it along.
test("switching views leaves a table's sort behind", async ({ openSite, page }) => {
  const path = "explore#display=table&season=2026&parity-sort=gap&parity-order=asc";
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const click = async (selector: string, sorts: string[] = []) => {
    await page.locator(selector).click();
    const names = [...(await readChoices(page)).keys()];
    const found = names.filter((name) => /^(.*-)?(sort|order)$/.test(name)).toSorted();
    expect.soft(found, `sorts after ${selector}, at ${page.url()}`).toEqual(sorts);
  };

  await expectInPlace(page, async () => {
    await click('[data-team-sort="for-actual"]', ["team-order", "team-sort"]);
    await click("[data-group-choice=league]");
    await click("[data-view-choice=table]");
    await click('[data-sort="2"]', ["order", "sort"]);
    await click("[data-view-choice=parity]");
    await openDetails(page, "[data-panel=parity] details:has([data-parity-sort])");
    await click('[data-parity-sort="gap"]', ["parity-order", "parity-sort"]);
    const links = await page
      .locator("[data-view-choice], [data-group-choice], a[data-team-display]")
      .evaluateAll((all) => all.map((link) => link.getAttribute("href") ?? ""));
    expect(links.length).toBeGreaterThan(0);
    expect.soft(links.filter((href) => /[?&#](team-|)(sort|order)=/.test(href))).toEqual([]);
    await click("[data-group-choice=teams]");
  });
});
