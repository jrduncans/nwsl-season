import type { Page } from "@playwright/test";
import { otherModel } from "../support/forecast.ts";
import {
  desktop,
  expectNoHorizontalOverflow,
  expectScrollersTakeFocus,
  viewports,
  visit,
} from "../support/page.ts";
import { currentScenarios, currentStage, scenarios } from "../support/scenarios.ts";
import { halfSeason, halfSeasonRecords, readStandings } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;

/** Checks that everything the page links to on its own site is there. */
async function expectLinksWork(page: Page): Promise<void> {
  const links = await page.evaluate(() =>
    [...document.querySelectorAll("[href], [src]")]
      .map((element) => element.getAttribute("href") ?? element.getAttribute("src")!)
      .map((address) => new URL(address, document.baseURI))
      .filter(({ origin }) => origin === location.origin)
      .map(({ origin, pathname }) => origin + pathname),
  );
  const unique = [...new Set(links)];
  expect(unique.length).toBeGreaterThan(5);
  const answers = await Promise.all(
    unique.map(async (link) => {
      const response = await fetch(link);
      await response.arrayBuffer();
      return { link, status: response.status };
    }),
  );
  expect(answers.filter(({ status }) => status !== 200)).toEqual([]);
}

/** Checks the standings against the season's results. */
async function expectStandings(page: Page): Promise<void> {
  const records = halfSeasonRecords();
  const rows = await readStandings(page);
  expect(rows).toHaveLength(records.size);
  for (const row of rows) expect(row).toEqual(records.get(row.id));
  // Every team has played as many matches, so more points come first.
  const points = rows.map((row) => row.points);
  expect(points).toEqual(points.toSorted((a, b) => b - a));
}

/** A heading isn't enough, because a page without its data can have one. */
const pages: {
  path: string;
  heading: string;
  text?: string;
  /** How many elements match a selector. */
  count?: [selector: string, count: number];
  check?: (page: Page) => Promise<void>;
}[] = [
  {
    path: "",
    heading: "NWSL standings, playoff odds, and stats",
    text: "Ranked by points per match",
    count: [".home-table tbody tr", halfSeason.teams],
  },
  // Opens the current season.
  { path: "seasons", heading: "Standings", check: expectStandings },
  { path: currentStage, heading: "Standings", check: expectStandings },
  {
    path: "explore",
    heading: "Explore",
    text: `2026: in progress through ${halfSeason.played} matches`,
  },
  {
    path: "seasons/2026/teams/team-0",
    heading: "Team 0 FC",
    text: "Projected to finish with",
    // Every other team, twice.
    count: ["[data-fixture-home-team]", 30],
  },
  {
    path: `${currentStage}/fixtures`,
    heading: "Matches",
    count: ["[data-fixture-home-team]", halfSeason.matches],
  },
  {
    path: `${currentStage}/schedule-difficulty`,
    heading: "Remaining schedule difficulty",
    text: "League baseline",
    count: ["[data-difficulty-row]", halfSeason.teams],
  },
  {
    path: `${currentStage}/forecast`,
    heading: "Forecast lab",
    count: ["table.forecast-table tbody tr", halfSeason.teams],
  },
  {
    path: `${currentStage}/forecast/${otherModel}`,
    heading: "Forecast lab",
    count: ["table.forecast-table tbody tr", halfSeason.teams],
  },
  {
    path: `${currentStage}/forecast-history`,
    heading: "Forecast history",
    count: [".history-team", halfSeason.teams],
  },
  {
    path: `${currentStage}/clinching`,
    heading: "Clinching scenarios",
    text: "Clinch without help",
  },
  {
    path: "model-evaluation",
    heading: "Forecast model evaluation",
    text: "Read this chart",
    check: async (page) => {
      await expect(page.locator("[data-evaluation-legend] button").first()).toBeAttached();
    },
  },
];

for (const viewport of viewports) {
  test.describe(`has its data, ${viewport.name}`, () => {
    for (const { path, heading, text, count, check } of pages) {
      test(`/${path}`, async ({ newPage, openSite }) => {
        const page = await newPage({ viewport });
        await visit(page, `${await openSite(...season)}${path}`);
        await expect(page.locator("h1").first()).toHaveText(heading);
        if (text) await expect(page.locator("body")).toContainText(text);
        if (count) await expect(page.locator(count[0])).toHaveCount(count[1]);
        await check?.(page);
        // Whether a result is late depends on the time of day.
        const warnings = page.locator(
          ".data-warning:not([data-results-due-in]), .explore-data-warning",
        );
        await expect(warnings.filter({ visible: true })).toHaveCount(0);
        await expectNoHorizontalOverflow(page);
        await expectScrollersTakeFocus(page);
        // The links are the same at both widths.
        if (viewport === desktop) await expectLinksWork(page);
      });
    }
  });

  test(`Matches can show one team's, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${currentStage}/fixtures`);
    const team = page.locator("#fixture-team");
    const summary = page.locator("[data-fixture-filter-summary]");
    const listed = page.locator("[data-fixture-home-team]:not([hidden])");
    await expect(listed).toHaveCount(halfSeason.matches);
    await team.selectOption("team-0");
    await expect(summary).toHaveText("Showing 30 matches for Team 0 FC.");
    await expect(listed).toHaveCount(30);
    const theirs = page.locator(
      '[data-fixture-home-team="team-0"], [data-fixture-away-team="team-0"]',
    );
    await expect(listed.and(theirs)).toHaveCount(30);
    await expectNoHorizontalOverflow(page);
    await team.selectOption("");
    await expect(summary).toHaveText("");
    await expect(listed).toHaveCount(halfSeason.matches);
    await expectNoHorizontalOverflow(page);
  });

  test(`a team's name opens its page, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${currentStage}`);
    await page.locator('tr[data-team-id="team-3"] .team-link').click();
    await expect(page).toHaveURL(/\/seasons\/2026\/teams\/team-3$/);
    await expect(page.locator("h1")).toHaveText("Team 3 FC");
    await page.locator("#team-page-team").selectOption({ label: "Team 5 FC" });
    await expect(page).toHaveURL(/\/seasons\/2026\/teams\/team-5$/);
    await expect(page.locator("h1")).toHaveText("Team 5 FC");
  });

  test(`a result's whole row opens its match, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${currentStage}/fixtures`);
    // Matches that start today come before the results.
    const row = page
      .locator("li.fixture-linked")
      .filter({ has: page.locator(".fixture-score"), visible: true })
      .first();
    const link = await row.locator(".fixture-match-link").getAttribute("href");
    // The score's link covers the kickoff, so nothing can click the time itself.
    await row.locator("time").click({ force: true });
    await page.waitForURL(`**${link}`);
    await expect(page.locator(".match-factors")).toHaveCount(2);
    await expect(page.locator(".match-before h2")).toHaveText("Before kickoff");
    await expect(page.locator(".match-rank-table .match-rank-xg")).toHaveCount(3);
    await expectNoHorizontalOverflow(page);
  });

  test(`Schedule difficulty changes its measure in place, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const address = `${await openSite(...season)}${currentStage}/schedule-difficulty`;
    const page = await newPage({ viewport });
    await visit(page, address);
    const rows = page.locator("[data-difficulty-row]");
    await rows.first().locator("summary").click();
    await expect(rows.first().locator(".fixture-detail")).toBeVisible();
    await expectNoHorizontalOverflow(page);
    await expectScrollersTakeFocus(page);

    // Each row has its numbers for every measure.
    const read = (from: Page, measure: "raw" | "adjusted") =>
      from.locator("[data-difficulty-row]").evaluateAll(
        (all, key) =>
          (all as HTMLElement[]).map((row) => {
            const [value, change, label, , , sort] = row.dataset[key]!.split("|");
            const shown = (name: string) =>
              row.querySelector(`[data-difficulty-${name}]`)!.textContent;
            return {
              team: row.querySelector(".team-name")!.textContent.trim(),
              shown: [shown("value"), shown("label")],
              expected: [value, `${change} · ${label}`],
              sort: Number(sort),
            };
          }),
        measure,
      );
    const expectSorted = (all: Awaited<ReturnType<typeof read>>) => {
      expect(all.map(({ shown }) => shown)).toEqual(all.map(({ expected }) => expected));
      const sorts = all.map(({ sort }) => sort);
      expect(sorts).toEqual(sorts.toSorted((a, b) => b - a));
    };
    const adjusted = await read(page, "adjusted");
    expectSorted(adjusted);

    const measure = (name: string) =>
      page.locator("[data-difficulty-controls]").getByRole("radio", { name, exact: true });
    await measure("None").check();
    await expect(page).toHaveURL(`${address}#difficulty=raw`);
    const raw = await read(page, "raw");
    expectSorted(raw);
    expect(raw.map(({ shown }) => shown)).not.toEqual(adjusted.map(({ shown }) => shown));

    const shared = await newPage({ viewport });
    await visit(shared, `${address}#difficulty=raw`);
    await expect(shared.locator('[data-difficulty-controls] input[value="raw"]')).toBeChecked();
    expect(await read(shared, "raw")).toEqual(raw);

    await page.locator('[data-difficulty-controls] input[value="adjusted"]').check();
    await expect(page).toHaveURL(address);
    expect(await read(page, "adjusted")).toEqual(adjusted);
  });

  test(`a past Playoffs' bracket, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.thresholds)}seasons/2024/playoffs`);
    await expect(page.locator("[data-bracket-state]")).toBeVisible();
    for (const round of ["Quarterfinals", "Semifinals", "Final"]) {
      const heading = page.locator(".bracket-round").getByRole("heading", { name: round });
      await expect(heading.first()).toBeVisible();
    }
    await expect(page.locator(".bracket-match").first()).toContainText("Orlando Pride");
    await expectNoHorizontalOverflow(page);
  });
}

// Its listed date has passed, so the script could take it for a match that's on now.
test("a postponed match without a new date is still to come", async ({ openSite, page }) => {
  const site = await openSite(currentScenarios.halfSeasonPostponed, { fromToday: true });
  await visit(page, `${site}${currentStage}/fixtures`);
  const upcoming = page.locator('[data-fixture-view="upcoming"]');
  const row = page.locator("li.fixture-linked", {
    has: page.locator('[href$="/matches/game-001"]'),
  });
  await expect(row).toHaveCount(1);
  await expect(row).toBeHidden();
  await page.locator('[data-fixture-view-button="upcoming"]').check();
  await expect(row).toBeVisible();
  await expect(row.locator(".fixture-meta-tag")).toHaveText("Postponed");
  // It comes after the matches with a date.
  await expect(upcoming.locator("li.fixture-linked").last()).toContainText("Postponed");
  await expect(upcoming.locator("[data-fixture-group-status]:visible")).toHaveCount(0);
  // Its own page says so too.
  await row.locator(".fixture-match-link").click();
  await expect(page).toHaveURL(/\/matches\/game-001$/);
  await expect(page.locator(".match-board-tags")).toHaveText("Postponed");
});

// Back can load a page again. The browser then restores its forms after the scripts have
// run, without a change event.
test("a page follows the choices that the browser restores", async ({ openSite, page }) => {
  await visit(page, `${await openSite(...season)}${currentStage}/fixtures`);
  await page.evaluate(() => {
    const picker = document.querySelector<HTMLSelectElement>("[data-season-selector]")!;
    const team = document.querySelector<HTMLSelectElement>("[data-fixture-team-filter]")!;
    const view = document.querySelector<HTMLInputElement>('[data-fixture-view-button="upcoming"]')!;
    picker.value = "2025";
    team.value = "team-0";
    view.checked = true;
    window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: false }));
  });
  // The season picker says which page this is.
  await expect(page.locator("[data-season-selector]")).toHaveValue("2026");
  await expect(page.locator("[data-fixture-home-team]:not([hidden])")).toHaveCount(30);
  await expect(page.locator("[data-fixture-filter-summary]")).toHaveText(/Team 0 FC/);
  await expect(page.locator('[data-fixture-view="upcoming"]')).toBeVisible();
  await expect(page.locator('[data-fixture-view="results"]')).toBeHidden();
});

test("without script, Matches lists every match, and offers no choices", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ noScript: true });
  await visit(page, `${await openSite(...season)}${currentStage}/fixtures`);
  await expect(page.locator("[data-fixture-home-team]")).toHaveCount(halfSeason.matches);
  await expect(page.locator('[data-fixture-view="upcoming"]')).toBeVisible();
  await expect(page.locator("[data-fixture-view-toggle]")).toBeHidden();
  // Chrome doesn't display it when a test turns JavaScript off.
  const note = page.locator("noscript p", { hasText: "Team filtering requires JavaScript" });
  await expect(note).toBeAttached();
});
