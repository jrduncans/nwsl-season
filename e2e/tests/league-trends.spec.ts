import type { Page } from "@playwright/test";
import { chooseOption, openDetails, readChoices, readColumn, reload } from "../support/explore.ts";
import { expectInPlace, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** Every year from 2016 to 2025. */
const years = Array.from({ length: 10 }, (_, index) => String(2016 + index));

/** A chart's labels, and each of its series' name, values, and whether it's shown. */
function readChart(page: Page, chart: string) {
  return page.locator(`[data-chart="${chart}"]`).evaluate((canvas) => {
    const drawn = Chart.getChart(canvas);
    return {
      labels: drawn.data.labels as string[],
      names: drawn.data.datasets.map((series: any) => series.label) as string[],
      values: drawn.data.datasets.map((series: any) => series.data) as (number | null)[][],
      shown: drawn.data.datasets.map((_: unknown, index: number) =>
        drawn.isDatasetVisible(index),
      ) as boolean[],
      y: { min: drawn.scales.y.min as number, max: drawn.scales.y.max as number },
    };
  });
}

test("the Scoring table sorts by matches both ways, in place", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/scoring-table`);
  const rows = '[data-panel="table"] .explore-table tbody tr';
  await expectInPlace(page, async () => {
    // 2025 has 182 completed matches, and 2026 has 232.
    for (const matches of [
      ["232", "182"],
      ["182", "232"],
    ]) {
      await page.locator('[data-sort="1"]').click();
      await expect.poll(() => readColumn(page, rows, 1)).toEqual(matches);
    }
  });
});

test("each gap from goals to xG has the pill of its sign", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/scoring-table`);
  const gaps = await page.locator('[data-panel="table"] .explore-gap').evaluateAll((cells) =>
    cells
      .map((cell) => {
        const { value, direction } = (cell as HTMLElement).dataset;
        return { value: value!, direction, visible: cell.checkVisibility() };
      })
      .filter(({ value }) => value !== ""),
  );
  // The hidden rows are the other basis's, with or without penalties. This season has only
  // gaps above zero, so the other pills aren't tried here.
  expect(gaps.filter(({ value, visible }) => visible && Number(value) > 0).length).toBeGreaterThan(
    0,
  );
  for (const { value, direction } of gaps) {
    const number = Number(value);
    expect.soft(direction, value).toBe(number > 0 ? "positive" : number < 0 ? "negative" : "zero");
  }
});

test.describe("Goal distribution", () => {
  const path = "explore/goal-distribution";
  const table = "[data-distribution-values]";
  const rows = "[data-distribution-rows] tr";
  const bin = "[data-segmented=distribution-bin]";

  test("the chart's shares are the table's counts", async ({ openSite, page }) => {
    const address = `${path}#distribution-sort=season&distribution-order=asc`;
    await visit(page, (await openSite(scenarios.seasonTrend)) + address);
    await openDetails(page, table);
    const chart = await readChart(page, "distribution");
    const played = (await readColumn(page, rows, 1)).map(Number);
    expect(played).toHaveLength(2);
    expect(chart.labels).toHaveLength(2);
    expect(chart.values).toHaveLength(5);
    const totals = [0, 0];
    for (const [goals, shares] of chart.values.entries()) {
      // A cell reads "20 (8.3%)": the count, and its share.
      const cells = await readColumn(page, rows, 2 + goals);
      for (const [season, cell] of cells.entries()) {
        const [count, share] = cell.split(" (");
        const drawn = shares[season]!;
        expect.soft(drawn, cell).toBeCloseTo((Number(count) / played[season]!) * 100, 9);
        expect.soft(share).toBe(`${drawn.toFixed(1)}%)`);
        totals[season]! += drawn;
      }
    }
    for (const total of totals) expect.soft(total).toBeCloseTo(100, 9);
  });

  test("a bin reaches the address, and Back and Forward restore it", async ({ openSite, page }) => {
    await visit(page, (await openSite(scenarios.seasonTrend)) + path);
    const stacked = page.locator("[data-distribution-stacked-panel]");
    const choice = () => expect.poll(async () => (await readChoices(page)).get("distribution-bin"));
    const checked = page.locator(`${bin} input:checked`);

    await expectInPlace(page, async () => {
      await chooseOption(page, bin, "3");
      await choice().toBe("3");
      await expect.soft(page.locator("[data-distribution-trend-panel]")).toBeVisible();
      await expect.soft(stacked).toBeHidden();
      const title = page.locator("#explore-distribution-title");
      await expect.soft(title).toContainText("3 goals");
      await expect.soft(title).toBeVisible();
      // The 3-goal bin is 45 of 182 matches in 2025, and 56 of 232 in 2026.
      const [shares] = (await readChart(page, "bin-trend")).values;
      expect
        .soft(shares!.filter((share) => share !== null))
        .toEqual([expect.closeTo((45 / 182) * 100, 9), expect.closeTo((56 / 232) * 100, 9)]);

      await chooseOption(page, bin, "0");
      await page.goBack();
      await choice().toBe("3");
      await expect.soft(checked).toHaveValue("3");
      await page.goBack();
      await expect.soft(stacked).toBeVisible();
      await page.goForward();
      await expect.soft(checked).toHaveValue("3");
    });
  });

  test("the table sorts, and a reload of a sorted one opens it", async ({ openSite, page }) => {
    await visit(page, (await openSite(scenarios.seasonTrend)) + path);
    const header = page.locator('th:has([data-distribution-sort="matches"])');
    const expectSeasons = (seasons: string[]) =>
      expect.poll(() => readColumn(page, rows, 0)).toEqual(seasons);

    await expectInPlace(page, async () => {
      await openDetails(page, table);
      for (const { order, seasons } of [
        { order: "descending", seasons: ["2026", "2025"] },
        { order: "ascending", seasons: ["2025", "2026"] },
      ]) {
        await page.locator('[data-distribution-sort="matches"]').click();
        await expectSeasons(seasons);
        await expect.soft(header).toHaveAttribute("aria-sort", order);
      }
      const choices = await readChoices(page);
      expect.soft(choices.get("distribution-sort")).toBe("matches");
      expect.soft(choices.get("distribution-order")).toBe("asc");
      await page.goBack();
      await expectSeasons(["2026", "2025"]);
    });

    await page.goForward();
    await reload(page);
    await expect(page.locator(table)).toHaveAttribute("open", "");
    await expectSeasons(["2025", "2026"]);
  });
});

test("Home advantage has two charts on the same years, and a table that sorts in place", async ({
  openSite,
  page,
}) => {
  await visit(page, `${await openSite(scenarios.overview)}explore/home-advantage`);
  // The overview's 20 matches of 2026 aren't a full season, so it isn't plotted.
  for (const { chart, names } of [
    { chart: "home-goals", names: ["Goals", "xG"] },
    { chart: "home-points", names: ["Points", "xPoints"] },
  ]) {
    const drawn = await readChart(page, chart);
    expect.soft(drawn.labels).toEqual(years);
    expect.soft(drawn.names).toEqual(names);
    expect.soft(drawn.y.min, `${chart} has its zero line`).toBeLessThanOrEqual(0);
    expect.soft(drawn.y.max, `${chart} has its zero line`).toBeGreaterThanOrEqual(0);
    // 2020 has no season, so each series has a gap there and nowhere else.
    for (const values of drawn.values) {
      expect
        .soft(values.map((value) => value === null))
        .toEqual(years.map((year) => year === "2020"));
    }
  }

  const rows = "[data-home-rows] tr";
  const expectGaps = async (direction: "ascending" | "descending") => {
    const cells = await readColumn(page, rows, 2);
    const gaps = cells.map((cell) => (cell === "" ? NaN : Number(cell)));
    expect(gaps).not.toContain(NaN);
    expect(new Set(gaps).size, "different values").toBeGreaterThan(1);
    const sorted = gaps.toSorted((a, b) => (direction === "ascending" ? a - b : b - a));
    expect.soft(gaps).toEqual(sorted);
  };

  await expectInPlace(page, async () => {
    await openDetails(page, "details[data-home-values]");
    const seasons = await readColumn(page, rows, 0);
    expect.soft(seasons).toEqual(years.filter((year) => year !== "2020").toReversed());
    for (const direction of ["descending", "ascending"] as const) {
      await page.locator('[data-home-sort="goals"]').click();
      await expectGaps(direction);
    }
    const choices = await readChoices(page);
    expect.soft(choices.get("home-sort")).toBe("goals");
    expect.soft(choices.get("home-order")).toBe("asc");
    await page.goBack();
    await expectGaps("descending");
    await page.goForward();
    await expectGaps("ascending");
  });
});

test("Parity selects a season in place, from its table, list, and chart", async ({
  openSite,
  page,
}) => {
  await visit(page, `${await openSite(scenarios.overview)}explore/parity`);
  const chart = await readChart(page, "parity");
  const [spread, , chance] = chart.values;
  expect(chart.labels).toEqual(years);
  expect.soft(chart.names).toEqual(["PPG spread", "xPPG spread", "Chance level"]);
  expect.soft(chart.shown).toEqual([true, false, true]);
  const gap = years.map((year) => year === "2020");
  expect.soft(spread!.map((value) => value === null)).toEqual(gap);
  expect.soft(chance!.map((value) => value === null)).toEqual(gap);
  // The overview's 2018 has two teams far behind, so its spread is above chance.
  const in2018 = years.indexOf("2018");
  expect.soft(spread![in2018]).toBeGreaterThan(chance![in2018]!);

  const strip = page.locator("[data-parity-strip-title]");
  const expectSeason = async (year: string) => {
    await expect(strip).toHaveText(`Teams in ${year}`);
    await expect(strip).toBeVisible();
  };
  // The newest completed season.
  await expectSeason("2025");
  const marks = page.locator("[data-parity-strip] svg circle");
  await expect.soft(marks).toHaveCount(14);
  await expect.soft(marks.first()).toBeVisible();

  await expectInPlace(page, async () => {
    await openDetails(page, "details[data-parity-values]");
    await page.locator('[data-parity-season-link="2018"]').click();
    await expectSeason("2018");
    expect.soft((await readChoices(page)).get("season")).toBe("2018");
    await chooseOption(page, "[data-parity-season]", "2024");
    await expectSeason("2024");
    // 2024 has two teams tied on the best PPG, and the summary names both.
    const summary = page.locator("[data-parity-summary]");
    await expect.soft(summary).toContainText(/from [^()]+, [^()]+ \(2\.85\) down to/);
    await expect.soft(summary).toBeVisible();

    // Home inspects the first season, and Enter selects it.
    const canvas = page.locator('[data-chart="parity"]');
    await canvas.press("Home");
    await canvas.press("Enter");
    await expectSeason("2016");

    await chooseOption(page, "[data-segmented=parity-series]", "both");
    const expected = page.locator("[data-parity-strip] svg .explore-parity-expected");
    await expect.soft(expected).toHaveCount(10);
    await expect.soft(expected.first()).toBeVisible();

    for (const { move, year } of [
      { move: "goBack", year: "2016" },
      { move: "goBack", year: "2024" },
      { move: "goBack", year: "2018" },
      { move: "goForward", year: "2024" },
    ] as const) {
      await page[move]();
      await expectSeason(year);
    }
  });
});
