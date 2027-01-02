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

for (const { measure, name, column } of [
  { measure: "share", name: "Share of passes", column: 3 },
  { measure: "final-third", name: "Share of final-third passes", column: 2 },
  { measure: "completion", name: "Pass completion", column: 1 },
]) {
  test(`${name} is one line in percent, without the choices that don't change it`, async ({
    openSite,
    page,
  }) => {
    await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#series=xg`);
    const show = page.locator('input[name="series"][value="goals"]');
    const penalties = page.locator("[data-panel]:not([hidden]) input[name='penalties']");
    await expect(show).toBeVisible();
    await expect(penalties).toBeVisible();
    await expectInPlace(page, async () => {
      await page.locator(`input[name="measure"][value="${measure}"]:visible`).check();
      await expect(show).toBeHidden();
      await expect(penalties).toBeHidden();
      // The choice of series waits in the history for a measure that has one.
      expect(new URL(page.url()).hash).toBe(`#measure=${measure}`);
      expect((await readChoices(page)).get("series")).toBe("xg");
    });
    await expect(page.locator("[data-history-passing-note]")).toContainText(name);

    const value = page.locator(
      `[data-team-history-rows] tr:first-child td:nth-last-child(${column})`,
    );
    await openDetails(page, "details[data-history-values]");
    await expect(value).toHaveText(/^\d+\.\d%$/);
  });
}

test("without any passes, each view of share of passes says so", async ({ openSite, page }) => {
  const site = await openSite(scenarios.noXG);
  await visit(page, `${site}explore#display=passes`);
  await expect(page.locator("[data-team-passes-empty]")).toBeVisible();
  await expect(page.locator("[data-team-passes-results]")).toBeHidden();
  const shares = page.locator("[data-team-passes-rows] tr td:nth-child(3)");
  expect(new Set(await shares.allTextContents())).toEqual(new Set(["Unavailable"]));

  await visit(page, `${site}explore/rankings`);
  await expect(page.locator("[data-rankings-passes-warning]")).toBeVisible();

  await visit(page, `${site}${path}#measure=share&context=on`);
  await expect(page.locator("[data-team-history-warning]")).toContainText("incomplete passes");
  await expect(page.locator("[data-history-context-note]")).toContainText(
    "Some seasons show no league context because some matches’ passes are missing",
  );
  await openDetails(page, "[data-history-context-details]");
  await expect(page.locator("[data-history-context-details]")).not.toContainText("er match");
});
