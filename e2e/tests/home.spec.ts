import type { Page } from "@playwright/test";
import {
  expectNoHorizontalOverflow,
  expectScrollersTakeFocus,
  mobile,
  viewports,
  visit,
} from "../support/page.ts";
import { currentScenarios, currentStage, playoffScenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** The headings that show, in order. */
const headings = (page: Page) => page.locator("main h2:visible").allTextContents();

const common = [/^Explore every season since /, "Past seasons"];

for (const { phase, scenario, wide, narrow } of [
  {
    phase: "mid-season",
    scenario: currentScenarios.halfSeason,
    wide: ["Standings and playoff odds", /^Next: Matchday /, "The Shield race"],
  },
  {
    phase: "before the playoffs",
    scenario: playoffScenarios.waiting,
    wide: ["Playoff bracket", "Championship odds", "Final regular-season standings"],
    narrow: ["Quarterfinals", "Championship odds", "Final regular-season standings"],
  },
  {
    phase: "with only the final left",
    scenario: playoffScenarios.final,
    wide: ["Playoff bracket", "Championship odds", "Final regular-season standings"],
    narrow: [
      "Final",
      "Championship odds",
      "Semifinal results",
      "Quarterfinal results",
      "Final regular-season standings",
    ],
  },
  {
    phase: "after the season",
    scenario: playoffScenarios.champion,
    wide: ["2026 final standings", / won the title$/, /^How .* won the Shield$/],
  },
]) {
  for (const viewport of viewports) {
    test(`leads with what matters ${phase}, ${viewport.name}`, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport });
      await visit(page, await openSite(scenario, { fromToday: true }));
      const expected = [...((viewport === mobile && narrow) || wide), ...common];
      const shown = await headings(page);
      expect(shown).toHaveLength(expected.length);
      for (const [at, heading] of expected.entries()) expect(shown[at]).toMatch(heading);
      await expectNoHorizontalOverflow(page);
      await expectScrollersTakeFocus(page);
    });
  }
}

test("agrees with the standings mid-season", async ({ openSite, page }) => {
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  await visit(page, site);
  const teams = page.locator(".home-table tbody .team-link");
  await expect(teams).toHaveCount(16);
  const order = await teams.evaluateAll((all) => all.map((link) => link.getAttribute("href")));
  await visit(page, site + currentStage);
  const links = page.locator("main table").first().locator('tbody a[href*="/teams/"]');
  const standings = await links.evaluateAll((all) => all.map((link) => link.getAttribute("href")));
  expect(order).toEqual([...new Set(standings)]);
});

test("works without script", async ({ newPage, openSite }) => {
  const site = await openSite(playoffScenarios.quarterfinal, { fromToday: true });
  const page = await newPage({ noScript: true });
  await visit(page, site);
  await expect(page.locator("[data-bracket-node]")).toHaveCount(7);
  await expect(page.locator(".home-contenders li")).not.toHaveCount(0);
});
