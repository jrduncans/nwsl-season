import type { Page } from "@playwright/test";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { currentScenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** Each model's line. */
function readLines(page: Page) {
  return page.locator("[data-evaluation-canvas]").evaluate((canvas) => {
    const chart = Chart.getChart(canvas);
    return (chart.data.datasets as any[]).map(({ label, borderColor }, index) => ({
      label: label as string,
      color: borderColor as string,
      shown: chart.isDatasetVisible(index) as boolean,
    }));
  });
}

for (const viewport of viewports) {
  test(`the chart compares the models, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
    await visit(page, `${site}model-evaluation`);
    const canvas = page.locator("[data-evaluation-canvas]");
    const legend = page.locator("[data-evaluation-legend] button");

    const lines = await readLines(page);
    expect(lines.length).toBeGreaterThanOrEqual(7);
    expect(lines.filter(({ shown }) => !shown)).toEqual([]);
    expect(new Set(lines.map(({ color }) => color)).size, "colors").toBe(lines.length);
    await expect(legend).toHaveText(lines.map(({ label }) => label));

    await expect(canvas).toHaveAttribute(
      "aria-label",
      "Final-points forecast error through the season, final test seasons",
    );
    await page.locator("[data-evaluation-controls] input[name=metric][value=position]").check();
    await expect(canvas).toHaveAttribute(
      "aria-label",
      "Final table-position forecast error through the season, final test seasons",
    );

    await test.step("the keyboard reads every model at a stage of the season", async () => {
      await canvas.focus();
      await page.keyboard.press("ArrowRight");
      const status = page.locator("[data-evaluation-status]");
      await expect(status).toHaveText(/^0–20% of the regular season played\./);
      for (const { label } of lines) await expect(status).toContainText(label);
    });

    await test.step("the legend hides a line, and shows it again", async () => {
      const id = "xg-poisson-npxg-strength-v1";
      const toggle = page.locator(`[data-evaluation-legend] button[data-model="${id}"]`);
      const label = (await toggle.textContent())!;
      const readHidden = async () =>
        (await readLines(page)).filter(({ shown }) => !shown).map((line) => line.label);
      await toggle.click();
      await expect(toggle).toHaveAttribute("aria-pressed", "false");
      expect(await readHidden()).toEqual([label]);
      await toggle.click();
      await expect(toggle).toHaveAttribute("aria-pressed", "true");
      expect(await readHidden()).toEqual([]);
    });
    await expectNoHorizontalOverflow(page);
  });
}

test("the chart follows the settings that Back restores", async ({ openSite, page }) => {
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  await visit(page, `${site}model-evaluation`);
  const position = page.locator("[data-evaluation-controls] input[name=metric][value=position]");
  await position.check();
  await visit(page, site);
  await page.goBack();
  await expect(position).toBeChecked();
  await expect(page.locator("[data-evaluation-canvas]")).toHaveAttribute(
    "aria-label",
    "Final table-position forecast error through the season, final test seasons",
  );
});

test("the legend keeps the keyboard's focus", async ({ openSite, page }) => {
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  await visit(page, `${site}model-evaluation`);
  const toggle = page.locator("[data-evaluation-legend] button").nth(2);
  await toggle.focus();
  for (const shown of ["false", "true"]) {
    await page.keyboard.press("Space");
    await expect(toggle).toHaveAttribute("aria-pressed", shown);
    await expect(toggle).toBeFocused();
  }
});
