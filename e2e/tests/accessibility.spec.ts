import { expectAccessible } from "../support/accessibility.ts";
import { settle, viewports, visit } from "../support/page.ts";
import {
  currentPlayoffs,
  currentScenarios,
  currentStage,
  playoffScenarios,
  scenarios,
  seattle,
} from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** One page of each kind, and the views of Explore, by the site that shows the most on them. */
const sites: { scenario?: string; fromToday?: boolean; paths: string[] }[] = [
  {
    scenario: currentScenarios.halfSeason,
    fromToday: true,
    paths: [
      "",
      currentStage,
      `${currentStage}/fixtures`,
      `${currentStage}/schedule-difficulty`,
      `${currentStage}/forecast`,
      `${currentStage}/forecast-history`,
      "seasons/2026/teams/team-0",
      // The first match has been played, and the last hasn't.
      `${currentStage}/matches/game-001`,
      `${currentStage}/matches/game-240`,
      "model-evaluation",
      "community",
      "privacy",
    ],
  },
  {
    scenario: currentScenarios.lateSeason,
    fromToday: true,
    paths: [`${currentStage}/clinching`, `${currentStage}/clinching/team-0`],
  },
  {
    scenario: playoffScenarios.quarterfinal,
    fromToday: true,
    paths: ["", currentPlayoffs, `${currentPlayoffs}/forecast`],
  },
  {
    scenario: playoffScenarios.final,
    fromToday: true,
    paths: [`${currentPlayoffs}/matches/postseason-6`],
  },
  {
    scenario: scenarios.thresholds,
    paths: ["", "seasons/2024/playoffs", "explore/playoff-thresholds"],
  },
  {
    scenario: scenarios.seasonTrend,
    paths: [
      "explore#display=chart",
      "explore#display=gap",
      "explore#display=scatter",
      "explore#display=quadrant",
      "explore#display=table",
      "explore/rankings",
      "explore/match-by-match",
      "explore/season-by-season",
      "explore/scoring-trend",
      "explore/goal-distribution",
      "explore/home-advantage",
      // Its sort links have other names.
      "explore/home-advantage#penalties=exclude",
      "explore/parity",
      "explore/team-seasons",
      "explore/scoring-table",
      `explore/head-to-head#opponent=${seattle}`,
    ],
  },
];

for (const viewport of viewports) {
  test.describe(viewport.name, () => {
    for (const { scenario, fromToday, paths } of sites) {
      for (const path of paths) {
        // Several sites have their home page here.
        test(path === "" ? `/, ${scenario}` : `/${path}`, async ({ newPage, openSite }) => {
          const page = await newPage({ viewport });
          await visit(page, (await openSite(scenario, { fromToday })) + path);
          // axe skips what is hidden.
          await page.locator("details").evaluateAll((all) => {
            for (const details of all as HTMLDetailsElement[]) details.open = true;
          });
          await settle(page);
          await expectAccessible(page);
        });
      }
    }

    test("Forecast lab's heatmap", async ({ newPage, openSite }) => {
      const page = await newPage({ viewport });
      const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
      await visit(page, `${site}${currentStage}/forecast`);
      await page.locator('input[name="forecast-view"][value="heatmap"]').check();
      await expect(page.locator('[data-forecast-view-panel="heatmap"]')).toBeVisible();
      await expectAccessible(page);
    });

    test("an unknown address", async ({ newPage, openSite }) => {
      const page = await newPage({ viewport, mayFail: /\/no\/such\/page$/ });
      await page.goto(`${await openSite()}no/such/page`);
      await expect(page.locator("h1")).toHaveText("Page not found");
      await expectAccessible(page);
    });
  });
}
