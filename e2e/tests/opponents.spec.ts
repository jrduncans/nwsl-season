import type { Page } from "@playwright/test";
import { chooseOption, moveInPlace, readChoices, reload } from "../support/explore.ts";
import {
  desktop,
  expectInPlace,
  expectNoHorizontalOverflow,
  viewports,
  visit,
} from "../support/page.ts";
import { angelCity, scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = `explore/match-by-match#team=${angelCity}`;

/** Everything that Adjust for opponents changes outside the charts. */
function readView(page: Page) {
  return page.evaluate(() => {
    const clean = (element: Element) => element.textContent.replaceAll(/\s+/g, " ").trim();
    const find = (selector: string) => document.querySelector<HTMLElement>(selector)!;
    const shownText = (selector: string) => (find(selector).hidden ? "" : clean(find(selector)));
    const tiles = (selector: string) =>
      find(selector).hidden
        ? []
        : [...find(selector).children].map((tile) => [...tile.children].map(clean).join(" | "));
    return {
      shown: !find("[data-trend-opponents-control]").hidden,
      checked: document.querySelector<HTMLInputElement>("[data-trend-opponents]")!.checked,
      note: clean(find("[data-season-trend-note]")),
      marginTiles: tiles("[data-trend-margin-tiles]"),
      pointsTiles: tiles("[data-trend-points-tiles]"),
      official: shownText("[data-trend-margin-official]"),
      headings: [...document.querySelectorAll("[data-trend-headings] th")].map(clean),
      rows: [...document.querySelectorAll<HTMLTableRowElement>("[data-trend-rows] tr")].map((row) =>
        [...row.cells].map(clean),
      ),
    };
  });
}

/** The first series of one of the bar charts. */
function readBars(page: Page, chart: string): Promise<(number | null)[]> {
  return page
    .locator(`[data-chart="${chart}"]`)
    .evaluate((canvas) => Chart.getChart(canvas).data.datasets[0].data);
}

/** How far the plot is below the top of its card, which text above it would change. */
function readPlotTop(page: Page): Promise<number> {
  return page.evaluate(() => {
    const top = (selector: string) => document.querySelector(selector)!.getBoundingClientRect().top;
    return top("[data-season-trend-plot]") - top("[data-trend-chart-card]");
  });
}

for (const viewport of viewports) {
  test(`adjusting for opponents, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.seasonTrend)}${path}&season=2025&smoothing=none`);
    const checkbox = page.locator("[data-trend-opponents]");
    const title = page.locator("[data-trend-margin-title]");
    const officialBars = await readBars(page, "season-margin");
    const official = await readView(page);
    const top = await readPlotTop(page);
    let adjusted = official;

    await expectInPlace(page, async () => {
      await test.step("changes the bars, tiles, and table", async () => {
        await checkbox.check();
        expect((await readChoices(page)).get("opponents")).toBe("adjusted");
        adjusted = await readView(page);
        expect(adjusted.note).toContain("Adjust for opponents rescales values");
        expect(adjusted.note).toBe(official.note);
        expect(adjusted.marginTiles).not.toEqual(official.marginTiles);
        expect(adjusted.official).toBe("W–D–L and points use official results.");
        expect(adjusted.headings.join("|")).toContain("Adjusted xG against");
        await expect(page.locator('[data-trend-basis="opponents"]')).toBeVisible();
        expect(await readBars(page, "season-margin")).not.toEqual(officialBars);
        if (viewport === desktop) expect(await readPlotTop(page)).toBe(top);
        await expect(title).toHaveText("Adjusted goals");
      });

      await test.step("applies to margins, and not to Goals vs xG", async () => {
        await chooseOption(page, "[data-trend-view]", "difference");
        await expect(title).toHaveText("Adjusted goal margin");
        // An adjusted margin can change sign, so it no longer reads as the result.
        await expect(page.locator("[data-trend-margin-direction]")).toHaveText("Zero: level");
        await chooseOption(page, "[data-trend-view]", "compare");
        await expect(page.locator("[data-trend-opponents-control]")).toBeHidden();
        expect((await readChoices(page)).get("opponents")).toBe("adjusted");
        expect((await readView(page)).headings.join("|")).not.toContain("Adjusted");
      });

      await test.step("Back and Forward restore it", async () => {
        await page.goBack();
        await expect(title).toHaveText("Adjusted goal margin");
        await page.goBack();
        await page.goBack();
        await expect(checkbox).not.toBeChecked();
        expect(await readBars(page, "season-margin")).toEqual(officialBars);
        await page.goForward();
        await expect(checkbox).toBeChecked();
      });
    });

    await test.step("a reload draws the same", async () => {
      await reload(page);
      expect(await readView(page)).toEqual(adjusted);
      await checkbox.uncheck();
      expect((await readChoices(page)).has("opponents")).toBe(false);
    });
  });
}

test("only the views that can adjust for opponents offer it", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/match-by-match`);
  const control = page.locator("[data-trend-opponents-control]");
  for (const { choices, shown } of [
    { choices: "", shown: true },
    { choices: "#trend-view=balance&smoothing=5", shown: true },
    { choices: "#trend-view=difference&opponents=adjusted", shown: true },
    { choices: "#trend-view=compare&opponents=adjusted", shown: false },
    { choices: "#trend-view=points", shown: true },
    { choices: "#trend-view=points&smoothing=none&opponents=adjusted", shown: true },
    { choices: "#trend-view=relative", shown: false },
  ]) {
    await moveInPlace(page, `explore/match-by-match${choices}`);
    await expect(control, choices).toBeVisible({ visible: shown });
  }
});

/** A value as the table shows it, with a true minus sign. */
function format(value: number | null): string {
  if (value === null) return "Unavailable";
  if (Math.abs(value) < 0.005) return "0.00";
  return value.toFixed(2).replace("-", "\u2212");
}

// Points vs xPoints without smoothing has charts of points, xPoints, and the gap between
// them. Adjusting for opponents moves the first two, and can't change the gap.
test("points adjusted for opponents", async ({ openSite, page }) => {
  await visit(
    page,
    `${await openSite(scenarios.seasonTrend)}${path}&season=2025&trend-view=points&smoothing=none&opponents=adjusted`,
  );
  const titles = page.locator("[data-trend-margin-title], [data-trend-second-title]");
  await expect(page.locator("[data-trend-margins-panel]")).not.toHaveAttribute("hidden");
  await expect(page.locator("[data-trend-points-panel]")).not.toHaveAttribute("hidden");
  await expect(titles).toHaveText(["Adjusted points", "Adjusted xPoints"]);

  const points = await readBars(page, "season-margin");
  const xpoints = await readBars(page, "season-margin-xg");
  const gap = await readBars(page, "season-points-gap");
  const { headings, rows } = await readView(page);
  expect(points.length).toBeGreaterThan(0);
  const columns = ["Adjusted points", "Adjusted xPoints"].map((name) => headings.indexOf(name));
  expect(rows.map((row) => columns.map((column) => row[column]))).toEqual(
    points.map((value, index) => [format(value), format(xpoints[index]!)]),
  );

  const { axis, inspection } = await page
    .locator('[data-chart="season-margin"]')
    .evaluate((canvas) => {
      const chart = Chart.getChart(canvas);
      const { min, max } = chart.options.scales.y;
      const lines: string[] = chart.inspection(chart.meetings[0], 0).lines;
      return { axis: { min, max }, inspection: lines.join(" · ") };
    });
  expect.soft(axis.min).toBeLessThanOrEqual(-1);
  expect.soft(axis.max).toBeGreaterThanOrEqual(4);
  for (const text of [
    "Points: ",
    " · adjusted ",
    "xPoints: ",
    "Average team's expected points: ",
    "(season average ",
  ]) {
    expect.soft(inspection).toContain(text);
  }

  await page.locator("[data-trend-opponents]").uncheck();
  await expect(titles).toHaveText(["Points", "xPoints"]);
  const officialPoints = await readBars(page, "season-margin");
  expect(officialPoints).not.toEqual(points);
  expect(await readBars(page, "season-margin-xg")).not.toEqual(xpoints);
  expect(officialPoints.filter((value) => ![0, 1, 3].includes(value!))).toEqual([]);
  const officialGap = await readBars(page, "season-points-gap");
  expect(officialGap).toEqual(
    gap.map((value) => (value === null ? null : expect.closeTo(value, 9))),
  );
  await expectNoHorizontalOverflow(page);
});

// The note and tiles keep their lines.
test.describe("adjusting for opponents leaves the chart where it was", () => {
  for (const view of ["balance", "difference", "points"]) {
    for (const smoothing of ["none", "5"]) {
      test(`${view}, smoothing ${smoothing}`, async ({ openSite, page }) => {
        const site = await openSite(scenarios.seasonTrend);
        await visit(page, `${site}${path}&season=2026&trend-view=${view}&smoothing=${smoothing}`);
        const top = await readPlotTop(page);
        await page.locator("[data-trend-opponents]").check();
        expect(await readPlotTop(page)).toBe(top);
      });
    }
  }
});
