import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import {
  currentPlayoffs as playoffs,
  currentStage as standings,
  playoffScenarios,
} from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

for (const viewport of viewports) {
  for (const noScript of [false, true]) {
    test(`the site leads to the playoffs, ${viewport.name}${noScript ? " without script" : ""}`, async ({
      newPage,
      openSite,
    }) => {
      const site = await openSite(playoffScenarios.waiting, { fromToday: true });
      const page = await newPage({ viewport, noScript });
      await visit(page, site);
      await page.getByRole("link", { name: "Full bracket", exact: true }).first().click();
      await page.waitForURL(site + playoffs);
      await expect(page.getByRole("link", { name: "Forecast", exact: true })).toBeVisible();

      await visit(page, site + standings);
      await expect(page.locator(".title-note")).toHaveText("Final. The playoffs are on.");
      await page.locator(".site-nav").getByRole("link", { name: "Playoffs" }).click();
      await page.waitForURL(site + playoffs);
      await expect(page.locator(".bracket-slot")).toHaveCount(7);
      await expect(page.locator(".bracket-slot .fixture-outlook")).toHaveCount(4);
      await expect(page.locator("main")).toContainText("Extra time");
      if (!noScript) await expectNoHorizontalOverflow(page);

      await page.getByRole("link", { name: "View final standings", exact: true }).click();
      await page.waitForURL(site + standings);
    });
  }

  for (const { name, stage, state } of [
    { name: "partial", stage: "partial", state: "partial" },
    { name: "full", stage: "champion", state: "ready" },
  ] as const) {
    test(`${name} bracket, ${viewport.name}`, async ({ newPage, openSite }) => {
      const site = await openSite(playoffScenarios[stage], { fromToday: true });
      const page = await newPage({ viewport });
      await visit(page, site + playoffs);
      await expect(page.locator(`[data-bracket-state="${state}"]`)).toBeVisible();
      await expect(page.locator(".bracket-provenance")).toHaveCount(0);
      await expectNoHorizontalOverflow(page);
    });
  }
}
