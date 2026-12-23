import { openDetails, readChoices } from "../support/explore.ts";
import { expectInPlace, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/season-by-season";

test("the table sorts by season both ways, in place", async ({ openSite, page }) => {
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const seasons = page.locator("[data-team-history-rows] tr th");
  await expectInPlace(page, async () => {
    await openDetails(page, "details[data-history-values]");
    for (const order of [
      ["2025", "2026"],
      ["2026", "2025"],
    ]) {
      await page.locator('[data-history-sort="season"]').click();
      await expect(seasons).toHaveText(order);
      await expect(seasons.first()).toBeVisible();
    }
  });
  const choices = await readChoices(page);
  expect(choices.get("history-sort")).toBe("season");
  expect(choices.get("history-order")).toBe("desc");
});

test("League context adds its details, legend, and chart", async ({ openSite, page }) => {
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  const checkbox = page.locator("[data-history-context]");
  const expectContext = async (on: boolean) => {
    // Off is the default, so the choice is "off" or absent.
    await expect.poll(async () => (await readChoices(page)).get("context") === "on").toBe(on);
    await expect.soft(checkbox).toBeChecked({ checked: on });
    for (const part of ["context-details", "context-legend", "xg-panel"]) {
      await expect.soft(page.locator(`[data-history-${part}]`)).toBeVisible({ visible: on });
    }
  };

  await expectInPlace(page, async () => {
    await expectContext(false);
    await checkbox.check();
    await expectContext(true);
    await checkbox.uncheck();
    await expectContext(false);
    await page.goBack();
    await expectContext(true);
    await page.goBack();
    await expectContext(false);
  });
});
