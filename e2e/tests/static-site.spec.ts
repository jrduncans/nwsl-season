import type { Page } from "@playwright/test";
import { portland } from "../support/scenarios.ts";
import { expectNoHorizontalOverflow, mobile, visit } from "../support/page.ts";
import { expect, test } from "../support/test.ts";

// What serving files brings, and what the site leaves to the browser because a page can't
// know when it's read. These open the site of the publisher's own tests: the 2016 season,
// and a made-up final of the current season that hasn't been played, for what a stage does
// while it has matches left.

const standings = "seasons/2016/regular-season";
const cupFinal = "seasons/2026/challenge-cup-final";

for (const { name, from, to } of [
  { name: "the home page", from: "", to: standings },
  // Cloudflare drops a last slash.
  { name: "a last slash", from: "community/", to: "community" },
  { name: "an old address", from: `${standings}/model-evaluation`, to: "model-evaluation" },
  // Browsers carry what follows the # along.
  {
    name: "a wildcard rule",
    from: `${standings}/clinching/portland-thorns#pick=1`,
    to: `${standings}#pick=1`,
  },
]) {
  test(`redirects ${name}`, async ({ openSite, page }) => {
    const site = await openSite();
    await visit(page, site + from);
    expect(page.url()).toBe(site + to);
  });
}

// last-fetched.js reads the stage's kickoffs from /last-fetched.json.
test.describe("the notice that a result is late", () => {
  for (const { name, hours, shown } of [
    { name: "while the match may still be on", hours: 2, shown: false },
    { name: "once the match should have finished", hours: 3, shown: true },
    { name: "once the match was likely postponed", hours: 73, shown: false },
  ]) {
    test(name, async ({ newPage, openSite }) => {
      const site = await openSite();
      const response = await fetch(`${site}last-fetched.json`);
      const { unfinished } = (await response.json()) as { unfinished: Record<string, string[]> };
      const kickoffs = unfinished["2026/challenge-cup-final"]!;
      expect(kickoffs).toHaveLength(1);
      const now = new Date(Date.parse(kickoffs[0]!) + hours * 60 * 60 * 1000);
      for (const path of [cupFinal, `${cupFinal}/fixtures`]) {
        const page = await newPage({ now });
        await visit(page, site + path);
        // The script shows the fetch time and decides on the notice at once.
        await expect(page.locator("[data-last-fetched]")).toBeVisible();
        await expect(page.locator("[data-results-due-in]")).toBeVisible({ visible: shown });
      }
    });
  }

  test("never on a finished stage", async ({ openSite, page }) => {
    await visit(page, (await openSite()) + standings);
    await expect(page.locator("[data-last-fetched] time")).toBeVisible();
    await expect(page.locator("[data-results-due-in]")).toHaveCount(0);
  });
});

/** Checks that Explore drew a chart, and has its data. */
async function expectDrawn(page: Page, chart: string): Promise<void> {
  await expect(page.locator(`canvas[data-chart="${chart}"]`)).toBeVisible();
  await expect(page.locator("[data-explore-unavailable]")).toBeHidden();
}

// Explore's data files have versions in their names, which the pages find in current.json.
// A view that explore.js opens has its own page to come back to.
test("Explore's views have pages of their own", async ({ openSite, page }) => {
  const site = await openSite();
  await visit(page, `${site}explore/scoring-trend`);
  await expectDrawn(page, "trend");
  await page.locator('[data-group-choice="profile"]').click();
  await expect(page).toHaveURL(`${site}explore/rankings`);
  await page.locator('[data-view-choice="season-trend"]').click();
  await expectDrawn(page, "season-trend");

  await test.step("a team's", async () => {
    await page.locator("[data-trend-team]").selectOption({ label: "Washington Spirit" });
    const address = `${site}explore/match-by-match/washington-spirit`;
    await expect(page).toHaveURL(address);
    await visit(page, address);
    await expectDrawn(page, "season-trend");
    await expect(page.locator("[data-trend-team-name]")).toHaveText("Washington Spirit");
  });

  await test.step("a pair of teams'", async () => {
    await page.locator('[data-view-choice="head-to-head"]').click();
    await expectDrawn(page, "head-to-head");
    await page.locator("[data-h2h-opponent]").selectOption(portland);
    const address = `${site}explore/head-to-head/washington-spirit/portland-thorns`;
    await expect(page).toHaveURL(address);
    await visit(page, address);
    await expectDrawn(page, "head-to-head");
    await expect(page).toHaveTitle(/^Washington Spirit vs Portland Thorns FC/);
  });
});

// A new version of the site takes a few seconds to reach all of Cloudflare, so
// current.json can name a data file that isn't there yet.
test("Explore waits for data that's late", async ({ newPage, openSite }) => {
  const page = await newPage({ mayFail: /\/explore\/data\// });
  let versions = 0;
  await page.route("**/explore/data/current.json", (route) => {
    versions += 1;
    return route.continue();
  });
  // Each is missing the first time.
  const missing: string[] = [];
  for (const file of ["all", "non-penalty"]) {
    await page.route(`**/explore/data/${file}.*.json`, (route) => {
      if (missing.includes(file)) return route.continue();
      missing.push(file);
      return route.fulfill({ status: 404 });
    });
  }
  await page.goto(`${await openSite()}explore/scoring-trend`);
  await expect(page.locator("[data-explore]")).toHaveAttribute("data-other-basis", "ready", {
    timeout: 15_000,
  });
  await expectDrawn(page, "trend");
  expect(missing.toSorted()).toEqual(["all", "non-penalty"]);
  // Only the files that must match each other need their names read again.
  expect(versions).toBe(2);
});

// One file answers every unknown address, so its links can't depend on how deep the
// address is. `newPage` fails the test if a style or script is missing.
test("an unknown address says so, and leads back", async ({ newPage, openSite }) => {
  const site = await openSite();
  const page = await newPage({ viewport: mobile, mayFail: /\/no\/such\/page$/ });
  const response = await page.goto(`${site}seasons/2016/no/such/page`);
  expect(response?.status()).toBe(404);
  await expect(page.locator("h1")).toHaveText("Page not found");
  await expectNoHorizontalOverflow(page);
  await page.locator(".error-card a").click();
  await expect(page).toHaveURL(site + standings);
});

test("a finished season's match has the outlook it had", async ({ openSite, page }) => {
  await visit(page, `${await openSite()}${standings}/fixtures`);
  await page.locator('a[href^="matches/"]').first().click();
  await expect(page.locator(".fixture-outlook-model").getByText("Before kickoff")).toBeVisible();
  await expect(page.locator('[data-stat="Predicted"]')).toBeVisible();
  await expect(page.locator(".match-model")).toBeVisible();
});
