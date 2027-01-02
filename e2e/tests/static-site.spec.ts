import type { Page } from "@playwright/test";
import { angelCity, portland, scenarios } from "../support/scenarios.ts";
import { expectNoHorizontalOverflow, mobile, viewports, visit } from "../support/page.ts";
import { expect, test } from "../support/test.ts";

// What serving files brings, and what the site leaves to the browser because a page can't
// know when it's read. These open the site of the publisher's own tests: the 2016 season,
// and a made-up final of the current season that hasn't been played, for what a stage does
// while it has matches left.

const standings = "seasons/2016/regular-season";
// It has no regular season here, so the final has its own address.
const cupFinal = "seasons/2026/challenge-cup-final";

for (const { name, from, to } of [
  { name: "the list of seasons", from: "seasons", to: standings },
  // Cloudflare drops a last slash.
  { name: "a last slash", from: "community/", to: "community" },
  // Search engines are told that these have moved for good.
  { name: "a page that moved", from: `${standings}/fixtures`, to: "seasons/2016/matches" },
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
      const page = await newPage({ now });
      await visit(page, site + cupFinal);
      // The script shows the fetch time and decides on the notice at once.
      await expect(page.locator("[data-last-fetched]")).toBeVisible();
      await expect(page.locator("[data-results-due-in]")).toBeVisible({ visible: shown });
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

const matchList = "**/explore/data/matches.*.json";

test("Explore loads the match list when a view needs it", async ({ openSite, page }) => {
  const site = await openSite();
  let requests = 0;
  let release!: () => void;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(matchList, async (route) => {
    requests += 1;
    await held;
    await route.continue();
  });
  await visit(page, `${site}explore/scoring-trend`);
  await expectDrawn(page, "trend");
  expect(requests).toBe(0);

  const loading = page.locator("[data-matches-loading]");
  await test.step("the view opens at once", async () => {
    await page.locator('[data-group-choice="profile"]').click();
    await page.locator('[data-view-choice="head-to-head"]').click();
    await expect(page).toHaveURL(`${site}explore/head-to-head`);
    await expect(page).toHaveTitle(/^NWSL head-to-head records/);
    await expect(page.locator('[data-view-choice="head-to-head"]')).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expect(loading).toBeVisible();
    await expect(page.locator('[data-panel="trend"]')).toBeHidden();
    await expect(page.locator("[data-h2h-team]")).toBeHidden();
  });

  await test.step("another view doesn't wait", async () => {
    await page.locator('[data-view-choice="team-rankings"]').click();
    await expect(page.locator('[data-panel="team-rankings"]')).toBeVisible();
    await expect(loading).toBeHidden();
    await page.locator('[data-view-choice="head-to-head"]').click();
    await expect(loading).toBeVisible();
  });

  release();
  await expectDrawn(page, "head-to-head");
  await expect(loading).toBeHidden();
  await page.locator('[data-view-choice="season-trend"]').click();
  await expectDrawn(page, "season-trend");
  expect(requests).toBe(1);
});

test("Explore opens a view's own page if the match list is gone", async ({ newPage, openSite }) => {
  const site = await openSite();
  const page = await newPage({ mayFail: /\/explore\/data\/matches/ });
  let requests = 0;
  await page.route(matchList, (route) => {
    requests += 1;
    return requests === 1 ? route.fulfill({ status: 404 }) : route.continue();
  });
  await visit(page, `${site}explore/rankings`);
  const reloaded = page.waitForEvent("load");
  await page.locator('[data-view-choice="head-to-head"]').click();
  await reloaded;
  await expect(page).toHaveURL(`${site}explore/head-to-head`);
  await expectDrawn(page, "head-to-head");
  expect(requests).toBe(2);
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
  await expect(page).toHaveURL(site);
});

test("a finished season's match has the outlook it had", async ({ openSite, page }) => {
  await visit(page, `${await openSite()}seasons/2016/matches`);
  await page.locator(`a[href^="/${standings}/matches/"]`).first().click();
  const before = page.locator(".match-before");
  await expect(before.getByRole("heading", { name: "Before kickoff" })).toBeVisible();
  await expect(before.locator('[data-stat="Predicted goals"]')).toBeVisible();
  await expect(before.locator(".fixture-outlook")).toBeVisible();
  await expect(page.locator(".match-factors").first()).toBeHidden();
  await before.locator(".match-model summary").click();
  await expect(page.locator(".match-factors").first()).toBeVisible();
});

for (const viewport of viewports) {
  test(`a match's page counts its shots, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const season = `${await openSite(scenarios.seasonTrend)}seasons/2025`;
    // Angel City's first match has easy numbers: 2–0, with 1.1 and 0.7 xG.
    await visit(page, `${season}/matches`);
    const match = page.locator(`[data-fixture-home-team="${angelCity}"]`);
    await match.last().locator(".fixture-match-link").click();
    const line = (label: string) => page.locator(`[data-stat="${label}"]`);
    await expect(line("xG").locator("dd")).toHaveText(["1.10", "0.70"]);
    await expect(line("Shots").locator("dd")).toHaveText(["5", "3"]);
    await expect(line("xG per shot").locator("dd")).toHaveText(["0.22", "0.23"]);
    await expect(line("Quality chances").locator("dd")).toHaveText(["3", "1"]);
    await expect(page.locator(".match-board-note")).toContainText("0.15 xG or more");
    await expectNoHorizontalOverflow(page);

    // On a phone, the numbers are below the names, which they would otherwise run into.
    const box = async (selector: string) => (await page.locator(selector).boundingBox())!;
    const numbers = await box(".match-board .stat-lines");
    const names = [
      await box(".match-board-team:first-child"),
      await box(".match-board-team:last-child"),
    ] as const;
    if (viewport === mobile) {
      for (const name of names) expect(numbers.y).toBeGreaterThanOrEqual(name.y + name.height);
    } else {
      expect(numbers.x).toBeGreaterThanOrEqual(names[0].x + names[0].width);
      expect(numbers.x + numbers.width).toBeLessThanOrEqual(names[1].x);
    }
  });

  test(`a match's page has its passes, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.seasonTrend)}seasons/2025/matches`);
    const match = page.locator(`[data-fixture-home-team="${angelCity}"]`);
    await match.last().locator(".fixture-match-link").click();
    const passing = page.locator(".match-passing");
    // Each name has the color of its part of the bars.
    const key = passing.locator(".match-pass-key");
    await expect(key.locator("span")).toHaveText([/^Angel City FC$/, / /]);
    const colors = (parts: string) =>
      passing
        .locator(parts)
        .evaluateAll((all) => all.map((part) => getComputedStyle(part).backgroundColor));
    const named = await colors(".match-pass-key i");
    expect(named[0]).not.toBe(named[1]);
    expect(await colors(".fixture-outcome-segment")).toEqual([...named, ...named]);
    for (const shares of await passing.locator(".match-pass-share").all()) {
      const sides = await shares.locator("strong").allTextContents();
      expect(sides).toHaveLength(2);
      const [home, away] = sides.map((side) => Number.parseFloat(side));
      expect(home! + away!).toBeCloseTo(100, 0);
    }
    const rows = passing.locator("tbody tr");
    await expect(rows.locator("th")).toHaveText([
      "All passes",
      "Own third",
      "Middle third",
      "Final third",
    ]);
    const tried = await rows
      .locator("td:first-child")
      .evaluateAll((cells) => cells.map((cell) => Number(cell.textContent.replace(",", ""))));
    expect(tried[0]).toBeGreaterThan(0);
    expect(tried[1]! + tried[2]! + tried[3]!, "the thirds are all of them").toBe(tried[0]);
    // Every column fits, so nothing needs to be scrolled.
    const table = passing.locator(".table-scroll");
    expect(await table.evaluate((box) => box.scrollWidth - box.clientWidth)).toBeLessThanOrEqual(0);
  });

  // Its charts are switched by styles alone.
  test(`a match's timeline has three charts, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport, noScript: true });
    const season = `${await openSite(scenarios.seasonTrend)}seasons/2025`;
    await page.goto(`${season}/matches`);
    const match = page.locator(`[data-fixture-home-team="${angelCity}"]`);
    await match.last().locator(".fixture-match-link").click();
    const timeline = page.locator(".match-timeline");
    const plot = timeline.locator(".match-timeline-plot").filter({ visible: true });
    const cells = timeline.locator("tbody tr").filter({ visible: true }).last().locator("td");
    const shown = cells.filter({ visible: true });
    const choose = (name: string) => timeline.getByRole("radio", { name }).check();

    await expect(timeline.getByRole("radio", { name: "Goals" })).toBeChecked();
    await expect(plot).toHaveAccessibleName(/^The lead through the match/);
    await expect(timeline.locator("tbody tr").filter({ visible: true })).toHaveCount(2);
    // Two goals by one team, the second of which was set up.
    await expect(shown).toHaveText(["2–0", "Scorer 2from Playmaker One"]);
    await expect(shown.last().locator("img")).toHaveAttribute("alt", "Angel City FC");
    await expectNoHorizontalOverflow(page);

    // Two goals of 0.4 xG, and three misses.
    await choose("xG");
    await expect(plot).toHaveAccessibleName(/Angel City FC 1\.09, .* 0\.29\.$/);
    await expect(plot.locator(".match-timeline-goal")).toHaveText(["1–0", "2–0"]);
    const dots = plot.locator("path");
    expect((await dots.first().getAttribute("d"))!.match(/M/g)).toHaveLength(3);
    expect((await dots.last().getAttribute("d"))!.match(/M/g)).toHaveLength(3);
    await expect(shown).toHaveText(["2–0", /./, "0.40"]);
    await expectNoHorizontalOverflow(page);

    await choose("Win chance");
    await expect(plot).toHaveAccessibleName(/^The chance of each result/);
    await expect(timeline.locator("tbody tr").filter({ visible: true })).toHaveCount(3);
    await expect(shown).toHaveText(["2–0", /./, /%$/, /%$/, /%$/]);
    await expect(timeline.locator(".note").filter({ visible: true })).toContainText("time left");
    await expect(plot.locator(".match-timeline-goal")).toHaveCount(2);
    const reading = timeline.locator(".match-timeline-reading");
    await expect(reading.locator("strong")).toHaveText("Kickoff, 0–0");
    const kickoff = timeline.locator("tbody tr").filter({ visible: true }).first().locator("td");
    const chances = await kickoff.filter({ hasText: "%" }).allTextContents();
    await expect(reading.locator("b")).toHaveText(chances);
    await expectNoHorizontalOverflow(page);
  });

  test(`a match's chances can be read at any time, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const season = `${await openSite(scenarios.seasonTrend)}seasons/2025`;
    await visit(page, `${season}/matches`);
    const match = page.locator(`[data-fixture-home-team="${angelCity}"]`);
    await match.last().locator(".fixture-match-link").click();
    const timeline = page.locator(".match-timeline");
    await timeline.getByRole("radio", { name: "Win chance" }).check();
    const plot = timeline.locator(".match-timeline-chances");
    const reading = timeline.locator(".match-timeline-reading");
    const when = reading.locator("strong");
    const values = reading.locator("b");
    const marker = plot.locator("[data-timeline-marker]");
    const atKickoff = await values.allTextContents();
    await expect(marker).toBeHidden();

    // At a goal, it says what the table does.
    const mark = (await plot.locator(".match-timeline-goal").last().boundingBox())!;
    const box = (await plot.boundingBox())!;
    const height = (await reading.boundingBox())!.height;
    await plot.click({ position: { x: mark.x + mark.width / 2 - box.x, y: box.height / 2 } });
    await expect(marker).toBeVisible();
    await expect(when).toHaveText(/′, 2–0$/);
    const row = timeline.locator("tbody tr").filter({ visible: true }).last();
    const after = await row.locator("td").filter({ hasText: "%" }).allTextContents();
    await expect(values).toHaveText(after);
    // The chart stays where it is.
    expect((await reading.boundingBox())!.height).toBe(height);
    await expectNoHorizontalOverflow(page);

    await plot.press("End");
    await expect(when).toHaveText("Full time, 2–0");
    await expect(values).toHaveText(["100%", "0%", "0%"]);
    await expect(timeline.getByRole("status")).toContainText("Full time, 2–0. Angel City FC 100%");
    await plot.press("Escape");
    await expect(when).toHaveText("Kickoff, 0–0");
    await expect(values).toHaveText(atKickoff);
    await expect(marker).toBeHidden();
  });
}

for (const viewport of viewports) {
  test(`a match without goals opens on its xG, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport, noScript: true });
    const season = `${await openSite(scenarios.seasonTrend)}seasons/2025`;
    await page.goto(`${season}/matches`);
    const score = page.locator(".fixture-match-link").filter({ hasText: /^0–0$/ });
    await score.first().click();
    const timeline = page.locator(".match-timeline");
    await expect(timeline.getByRole("radio", { name: "xG" })).toBeChecked();
    await expect(timeline.locator('[data-timeline-view="xg"] path').first()).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test(`a match leads to each team's others, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const season = `${await openSite(scenarios.seasonTrend)}seasons/2025`;
    await visit(page, `${season}/matches`);
    const match = page.locator(`[data-fixture-home-team="${angelCity}"]`);
    await match.last().locator(".fixture-match-link").click();
    await page.waitForURL("**/matches/*");
    const address = page.url();
    const team = page.locator(".match-links p").filter({ hasText: "Angel City FC" });
    await team.getByRole("link", { name: "Next match" }).click();
    await page.waitForURL((url) => url.href !== address);
    await expect(page.locator("h1")).toContainText("Angel City FC");
    await team.getByRole("link", { name: "Previous match" }).click();
    await page.waitForURL(address);
    await expectNoHorizontalOverflow(page);
    const id = new URL(address).pathname.split("/").at(-1);
    await expect(
      page.locator(".match-links").getByRole("link", { name: /goalsadded/ }),
    ).toHaveAttribute("href", `https://goalsadded.com/matches/${id}?league=nwsl&season=2025`);
    await team.getByRole("link", { name: "2025 season" }).click();
    await expect(page.locator("[data-trend-team-name]")).toHaveText("Angel City FC");
    await expect(page.locator("[data-trend-season]")).toHaveValue("2025");
  });
}
