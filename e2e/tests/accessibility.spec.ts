import { expectAccessible } from "../support/accessibility.ts";
import { viewports, visit } from "../support/page.ts";
import {
  currentPlayoffs,
  currentScenarios,
  currentStage,
  playoffScenarios,
  scenarios,
} from "../support/scenarios.ts";
import { test } from "../support/test.ts";

/** One page of each kind, and the views of Explore, by the site that shows the most on them. */
const sites: { scenario?: string; fromToday?: boolean; paths: string[] }[] = [
  {
    scenario: currentScenarios.halfSeason,
    fromToday: true,
    paths: [
      currentStage,
      `${currentStage}/fixtures`,
      `${currentStage}/schedule-difficulty`,
      `${currentStage}/forecast`,
      `${currentStage}/forecast-history`,
      "seasons/2026/teams/team-0",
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
    paths: [currentPlayoffs, `${currentPlayoffs}/forecast`],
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
      "explore/parity",
      "explore/team-seasons",
      "explore/scoring-table",
      "explore/head-to-head",
    ],
  },
];

for (const viewport of viewports) {
  test.describe(viewport.name, () => {
    for (const { scenario, fromToday, paths } of sites) {
      for (const path of paths) {
        test(`/${path}`, async ({ newPage, openSite }) => {
          const page = await newPage({ viewport });
          await visit(page, (await openSite(scenario, { fromToday })) + path);
          // axe skips what is hidden.
          await page.locator("details").evaluateAll((all) => {
            for (const details of all as HTMLDetailsElement[]) details.open = true;
          });
          await expectAccessible(page);
        });
      }
    }
  });
}
