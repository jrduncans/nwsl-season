import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { expect, test } from "../support/test.ts";

const standings = "seasons/2026/regular-season";
const playoffs = "seasons/2026/playoffs";

for (const viewport of viewports) {
  for (const noScript of [false, true]) {
    test(`the site leads to the playoffs, ${viewport.name}${noScript ? " without script" : ""}`, async ({
      newPage,
      openSite,
    }) => {
      const site = await openSite("playoffs-waiting", { fromToday: true });
      const page = await newPage({ viewport, noScript });
      await visit(page, site);
      await page.waitForURL(site + playoffs);
      await expect(page.getByRole("link", { name: "Forecast lab", exact: true })).toBeVisible();

      await visit(page, site + standings);
      await expect(page.locator(".season-handoff")).toBeVisible();
      await page.locator(".season-handoff a").first().click();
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
  ]) {
    test(`${name} bracket, ${viewport.name}`, async ({ newPage, openSite }) => {
      const site = await openSite(`playoffs-${stage}`, { fromToday: true });
      const page = await newPage({ viewport });
      await visit(page, site + playoffs);
      await expect(page.locator(`[data-bracket-state="${state}"]`)).toBeVisible();
      await expect(page.locator(".bracket-provenance")).toHaveCount(0);
      await expectNoHorizontalOverflow(page);
    });
  }
}
