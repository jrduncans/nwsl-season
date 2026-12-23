import type { Page } from "@playwright/test";
import { chooseOption, reload } from "../support/explore.ts";
import { expectNoHorizontalOverflow, mobile, viewports, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/playoff-thresholds";
const chart = '[data-chart="thresholds"]';

/** Where a chart draws a point, from the canvas's corner. */
function pointPosition(
  page: Page,
  dataset: number,
  index: number,
): Promise<{ x: number; y: number }> {
  return page.locator(chart).evaluate(
    (canvas, at) => {
      const { x, y } = Chart.getChart(canvas).getDatasetMeta(at.dataset).data[at.index];
      return { x, y };
    },
    { dataset, index },
  );
}

for (const viewport of viewports) {
  const touch = viewport === mobile;

  test(`thresholds by season, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport, touch });
    await visit(page, `${await openSite(scenarios.thresholds)}${path}#threshold-season=2023`);
    const canvas = page.locator(chart);
    const detail = (season: string) => page.locator(`[data-threshold-detail="${season}"]`);

    await test.step("2020 has no thresholds, and lines don't cross it", async () => {
      const drawn = await canvas.evaluate((element) => {
        const { data } = Chart.getChart(element);
        return {
          labels: data.labels as string[],
          values: data.datasets.map((set: any) => set.data) as (number | null)[][],
          spans: data.datasets.map((set: any) => Boolean(set.spanGaps)) as boolean[],
        };
      });
      expect(drawn.labels).toHaveLength(10);
      expect(drawn.labels[4]).toBe("2020");
      expect(drawn.values.map((values) => values[4])).toEqual([null, null, null, null]);
      expect(drawn.spans).toEqual([false, false, false, false]);
      // The data has six decimals, and the chart shows two.
      expect(drawn.values[3]![7]).toBeCloseTo(31 / 22, 6);
      await expect(detail("2023")).toContainText("Equal-points tie across the boundary");
    });

    await test.step("the tooltip names teams whose points are in one place", async () => {
      const original = await canvas.evaluate((element) => {
        const drawn = Chart.getChart(element);
        const value: number = drawn.data.datasets[1].data[7];
        drawn.data.datasets[1].data[7] = drawn.data.datasets[3].data[7];
        drawn.update("none");
        return value;
      });
      await canvas.hover({ position: await pointPosition(page, 3, 7) });
      await page.waitForFunction(
        (selector) => Chart.getChart(document.querySelector(selector)).tooltip.opacity > 0,
        chart,
      );
      const tooltip = await canvas.evaluate((element) => {
        const { tooltip: tip, width } = Chart.getChart(element);
        const lines: string[] = tip.body.flatMap((row: any) => row.lines);
        return { title: tip.title, lines, fits: tip.x >= 0 && tip.x + tip.width <= width };
      });
      expect(tooltip.title).toEqual(["2023 · 6 playoff places · 2 byes"]);
      expect(tooltip.lines).toHaveLength(4);
      const lines = tooltip.lines.join(" ");
      expect(lines).toContain("Home game: Seattle Reign FC");
      expect(lines).toContain("Playoffs: NJ/NY Gotham");
      expect(lines).not.toMatch(/played| points/);
      expect(tooltip.fits).toBe(true);
      await canvas.evaluate((element, value) => {
        const drawn = Chart.getChart(element);
        drawn.data.datasets[1].data[7] = value;
        drawn.update("none");
      }, original);
    });

    await test.step("the keyboard picks a season, which history keeps", async () => {
      await canvas.focus();
      await canvas.press("Home");
      await canvas.press("Enter");
      await expect(detail("2016")).toBeVisible();
      await expect(page).toHaveURL(/#(.*&)?threshold-season=2016(&|$)/);
      await page.goBack();
      await expect(detail("2023")).toBeVisible();
      await page.goForward();
      await expect(detail("2016")).toBeVisible();
      await reload(page);
      await expect(detail("2016")).toBeVisible();
    });

    await test.step("the menu and the chart pick a season", async () => {
      await page.locator("[data-threshold-season]").selectOption("2021");
      await expect(detail("2021")).toContainText("41 earned points / 23 played");
      const position = await pointPosition(page, 0, 8);
      if (touch) await canvas.tap({ position });
      else await canvas.click({ position });
      await expect(detail("2024")).toBeVisible();
      await expectNoHorizontalOverflow(page);
    });

    await test.step("the table filters, sorts, and fits", async () => {
      const rows = page.locator("[data-threshold-table-rows] tr").filter({ visible: true });
      await page.locator("[data-threshold-table] > summary").click();
      await expectNoHorizontalOverflow(page);
      await chooseOption(
        page,
        "[data-threshold-controls] [data-segmented=threshold-outcome]",
        "bye",
      );
      await expect(rows).toHaveCount(3);
      await page.locator('[data-threshold-sort="ppg"]').click();
      const values = await page
        .locator("[data-threshold-table-rows] tr:not([hidden])")
        .evaluateAll((all) => all.map((row) => Number((row as HTMLElement).dataset.ppg)));
      expect(values).toHaveLength(3);
      expect(values).toEqual(values.toSorted((a, b) => b - a));

      await reload(page);
      await expect(page.locator("[data-segmented=threshold-outcome] input:checked")).toHaveValue(
        "bye",
      );
      await expect(rows).toHaveCount(3);
      const table = page.locator(".threshold-table");
      const hidden = await table.evaluate((element) => element.scrollWidth - element.clientWidth);
      expect(hidden).toBeLessThanOrEqual(1);
      await expectNoHorizontalOverflow(page);
    });
  });
}

test("thresholds without script", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile, noScript: true });
  await visit(page, (await openSite(scenarios.thresholds)) + path);
  await page.locator("[data-threshold-table] > summary").click();
  await expect(page.locator('[data-panel="thresholds"] table')).toBeVisible();
  await expectNoHorizontalOverflow(page);
});
