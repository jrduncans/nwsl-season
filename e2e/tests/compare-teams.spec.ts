import type { Page } from "@playwright/test";
import { readInspection, recordDrawing, type Spot } from "../support/charts.ts";
import { moveInPlace, readChoices } from "../support/explore.ts";
import { desktop, expectInPlace, mobile, settle, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** How many teams `season-trend` has in 2026, and in 2025. */
const teams = { 2026: 16, 2025: 14 };

/** The two square plots, which share their logos, guides, and pinned details. */
const outlierPlot = {
  name: "Outlier plot",
  display: "scatter",
  canvas: '[data-chart="team-scatter"]',
  wrap: "[data-team-scatter-chart-wrap]",
  missing: "[data-team-scatter-missing]",
  selection: "[data-team-scatter-selection]",
  clear: "[data-team-scatter-clear]",
  logos: "[data-team-scatter-logos]",
  /** The height that the page's styles keep free around the plot. */
  around: 72,
};
const scoredVsAllowed = {
  name: "Scored vs allowed",
  display: "quadrant",
  canvas: '[data-chart="team-quadrant"]',
  wrap: "[data-team-quadrant-chart-wrap]",
  missing: "[data-team-quadrant-missing]",
  selection: "[data-team-quadrant-selection]",
  clear: "[data-team-quadrant-clear]",
  logos: "[data-team-quadrant-logos]",
  around: 32,
};
const plots = [outlierPlot, scoredVsAllowed];
type Plot = Omit<typeof outlierPlot, "around">;
/** As wide as its card, so not one of the square plots. */
const shareOfPasses: Plot = {
  name: "Share of passes",
  display: "passes",
  canvas: '[data-chart="team-passes"]',
  wrap: ".explore-team-passes-wrap",
  missing: "[data-team-passes-missing]",
  selection: "[data-team-passes-selection]",
  clear: "[data-team-passes-clear]",
  logos: "[data-team-passes-logos]",
};
const pointPlots: Plot[] = [...plots, shareOfPasses];

interface Box {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/** The table's columns that the tests read. Each measure has Actual, Expected, and Gap. */
const columns = { team: 0, goals: 5, xG: 6 };

function readColumn(page: Page, column: keyof typeof columns): Promise<string[]> {
  return page
    .locator("[data-team-rows] tr")
    .evaluateAll(
      (rows, index) => rows.map((row) => row.children[index]!.textContent.trim()),
      columns[column],
    );
}

/** A column's numbers, with null for each team that has none. */
async function readNumbers(page: Page, column: "goals" | "xG"): Promise<(number | null)[]> {
  const cells = await readColumn(page, column);
  return cells.map((cell) => {
    if (cell === "Unavailable") return null;
    expect(cell).toMatch(/^\d+\.\d\d$/);
    return Number(cell);
  });
}

test("each header sorts the table both ways, in place", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore#display=table&season=2026`);
  const link = (key: string) => page.locator(`[data-team-sort="${key}"]`);
  const expectOrder = (key: string, order: string) =>
    expect(page.locator(`th:has([data-team-sort="${key}"])`)).toHaveAttribute("aria-sort", order);
  const expectSorted = async (
    column: "goals" | "xG",
    order: "ascending" | "descending",
    unavailable: number,
  ) => {
    const values = await readNumbers(page, column);
    const numbers = values.filter((value) => value !== null);
    expect(numbers).toHaveLength(teams[2026] - unavailable);
    expect(new Set(numbers).size, "different values").toBeGreaterThan(1);
    const sorted = numbers.toSorted((a, b) => (order === "ascending" ? a - b : b - a));
    // A team without a value is last, whichever way the column runs.
    expect(values).toEqual([...sorted, ...Array.from({ length: unavailable }, () => null)]);
  };

  await expectInPlace(page, async () => {
    await link("for-actual").click();
    await expectOrder("for-actual", "descending");
    await expectSorted("goals", "descending", 0);
    const choices = await readChoices(page);
    expect(choices.get("team-sort")).toBe("for-actual");
    expect(choices.get("team-order")).toBe("desc");

    await link("for-actual").click();
    await expectOrder("for-actual", "ascending");
    await expectOrder("name", "none");
    await expectSorted("goals", "ascending", 0);

    await link("name").click();
    await expectOrder("name", "ascending");
    const names = await readColumn(page, "team");
    expect(names).toHaveLength(teams[2026]);
    expect(names).toEqual(names.toSorted());

    for (const order of ["descending", "ascending"] as const) {
      await link("for-expected").click();
      await expectOrder("for-expected", order);
      await expectSorted("xG", order, 2);
    }
  });
});

/** Where a plot, and each of its points, are in the window. */
function readPlaces(page: Page, plot: Plot) {
  return page.locator(plot.canvas).evaluate((element) => {
    element.scrollIntoView({ block: "center" });
    const chart = Chart.getChart(element);
    const { x, y } = element.getBoundingClientRect();
    const { left, right, top, bottom } = chart.chartArea;
    return {
      area: { left: x + left, right: x + right, top: y + top, bottom: y + bottom },
      /** Those of each series that is shown. */
      points: chart.data.datasets.map((_: unknown, series: number) =>
        chart.isDatasetVisible(series)
          ? chart
              .getDatasetMeta(series)
              .data.map((point: any) => (point.skip ? null : { x: x + point.x, y: y + point.y }))
          : [],
      ) as (Spot | null)[][],
      names: chart.teamRows.map((row: any) => row.name) as string[],
      radius: chart.scatterPointRadius as number,
    };
  });
}

const distance = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.y - b.y);

/** A point of the first series that no other is near. */
function findIsolatedPoint(points: (Spot | null)[]): number {
  const index = points.findIndex(
    (point) =>
      point && points.every((other) => !other || other === point || distance(point, other) >= 20),
  );
  expect(index, "a point that no other is near").toBeGreaterThanOrEqual(0);
  return index;
}

/** A place in the plot that is far from every point, and from the diagonal, which has guides. */
function findEmptyPlace({ area, points }: { area: Box; points: (Spot | null)[][] }): Spot {
  const marks = points.flat().filter((point) => point !== null);
  const width = area.right - area.left;
  const height = area.bottom - area.top;
  for (let y = area.top + 4; y < area.bottom - 4; y += 6) {
    for (let x = area.left + 4; x < area.right - 4; x += 6) {
      const cross = (x - area.left) * height + (y - area.bottom) * width;
      const fromDiagonal = Math.abs(cross) / Math.hypot(width, height);
      if (fromDiagonal >= 30 && marks.every((mark) => distance(mark, { x, y }) >= 30)) {
        return { x, y };
      }
    }
  }
  throw new Error("the plot has no empty place");
}

for (const plot of pointPlots) {
  test(`${plot.name}: the keyboard and the pointer inspect points, and a click pins one`, async ({
    openSite,
    page,
  }) => {
    await visit(
      page,
      `${await openSite(scenarios.seasonTrend)}explore#display=${plot.display}&season=2025`,
    );
    const canvas = page.locator(plot.canvas);
    const inspect = () => readInspection(page, plot.canvas);
    const { area } = await inspect();
    const nothing = { active: [], tooltip: 0, status: "", area };

    await test.step("the keyboard", async () => {
      await canvas.focus();
      const press = async (key: string) => {
        await page.keyboard.press(key);
        const inspected = await inspect();
        expect(inspected).toMatchObject({ tooltip: 1, area });
        expect(inspected.active).toHaveLength(1);
        expect(inspected.status).not.toBe("");
        return inspected;
      };
      const first = await press("Home");
      const second = await press("ArrowRight");
      expect(second.active).not.toEqual(first.active);
      expect(second.status).not.toBe(first.status);
      const last = await press("End");
      expect(last.active).not.toEqual(first.active);
      expect(last.active).not.toEqual(second.active);
      expect(await press("ArrowRight"), "no point is after the last").toEqual(last);
      await page.keyboard.press("Escape");
      expect(await inspect()).toEqual(nothing);
    });

    const before = await readPlaces(page, plot);
    const index = findIsolatedPoint(before.points[0]!);
    const name = before.names[index]!;

    await test.step("the pointer", async () => {
      const { x, y } = before.points[0]![index]!;
      await page.mouse.move(x, y);
      await expect
        .poll(inspect, `the pointer is over ${name}`)
        .toMatchObject({ active: [{ index }], tooltip: 1, area });
      await page.mouse.move(2, 2);
      await expect.poll(inspect).toEqual(nothing);
    });

    for (const { how, clear } of [
      { how: "Clear selection", clear: () => page.locator(plot.clear).click() },
      { how: "Escape", clear: () => page.keyboard.press("Escape") },
      {
        how: "a click on an empty place",
        clear: async () => {
          const { x, y } = findEmptyPlace(await readPlaces(page, plot));
          await page.mouse.click(x, y);
        },
      },
    ]) {
      await test.step(`${how} clears the pinned point`, async () => {
        const selection = page.locator(plot.selection);
        const readPinned = () =>
          canvas.evaluate((element) => {
            const chart = Chart.getChart(element);
            return (
              chart.scatterPinnedIndexes ?? chart.quadrantPinnedIndexes ?? chart.passesPinnedIndexes
            );
          });
        const { x, y } = (await readPlaces(page, plot)).points[0]![index]!;
        await page.mouse.click(x, y);
        await expect(selection).toBeVisible();
        await expect(selection.locator("h4")).toHaveText([name]);
        expect(await readPinned()).toEqual([index]);
        await clear();
        await expect(selection).toBeHidden();
        expect(await readPinned()).toEqual([]);
      });
    }
  });
}

for (const plot of pointPlots) {
  test(`${plot.name}: clearing a pin takes its marks off the plot`, async ({ openSite, page }) => {
    await visit(
      page,
      `${await openSite(scenarios.seasonTrend)}explore#display=${plot.display}&season=2025&quadrant-data=both`,
    );
    const drawing = () =>
      page.locator(plot.canvas).evaluate((element) => (element as HTMLCanvasElement).toDataURL());
    const { points } = await readPlaces(page, plot);
    const index = findIsolatedPoint(points[0]!);
    const leave = async () => {
      await page.mouse.move(2, 2);
      await expect
        .poll(async () => (await readInspection(page, plot.canvas)).active, "nothing is hovered")
        .toEqual([]);
    };
    await leave();
    const unpinned = await drawing();
    for (const { how, clear } of [
      { how: "Clear selection", clear: () => page.locator(plot.clear).click() },
      { how: "Escape", clear: () => page.keyboard.press("Escape") },
    ]) {
      await test.step(how, async () => {
        // Clearing can scroll the page, so the point may have moved.
        const { x, y } = (await readPlaces(page, plot)).points[0]![index]!;
        await page.mouse.click(x, y);
        await expect(page.locator(plot.selection)).toBeVisible();
        // The pin outlasts the pointer, so the chart has no active point when it's cleared.
        await leave();
        expect((await drawing()) === unpinned, "the pin is drawn").toBe(false);
        await clear();
        await expect(page.locator(plot.selection)).toBeHidden();
        await expect
          .poll(async () => (await drawing()) === unpinned, "the pin's marks are gone")
          .toBe(true);
      });
    }
  });
}

/** A plot's axes and data. */
function readPlot(page: Page, plot: Plot) {
  return page.locator(plot.canvas).evaluate((element) => {
    const chart = Chart.getChart(element);
    const readAxis = (axis: any) => ({
      min: axis.min as number,
      max: axis.max as number,
      /** Where its ends are in the canvas. */
      from: axis.getPixelForValue(axis.min) as number,
      to: axis.getPixelForValue(axis.max) as number,
    });
    return {
      x: readAxis(chart.scales.x),
      y: readAxis(chart.scales.y),
      names: chart.teamRows.map((row: any) => row.name) as string[],
      series: chart.data.datasets.map((dataset: any, index: number) => ({
        shown: chart.isDatasetVisible(index),
        points: dataset.data.map((point: any) => (point ? { x: point.x, y: point.y } : null)),
      })) as { shown: boolean; points: (Spot | null)[] }[],
    };
  });
}

test("Outlier plot has equal axes, and a dashed line where actual equals expected", async ({
  openSite,
  page,
}) => {
  const path = "explore#display=scatter&season=2025";
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  for (const measure of ["for", "against", "difference", "points"]) {
    for (const units of ["per-match", "total"]) {
      await test.step(`${measure}, ${units}`, async () => {
        await moveInPlace(page, `${path}&measure=${measure}&units=${units}`);
        const { x, y, series } = await readPlot(page, outlierPlot);
        const { min, max } = x;
        expect.soft({ min: y.min, max: y.max }).toEqual({ min, max });
        expect.soft(x.to, "higher values are on the right").toBeGreaterThan(x.from);
        expect.soft(y.to, "higher values are at the top").toBeLessThan(y.from);
        if (measure === "difference") expect.soft(min).toBeLessThan(0);
        else expect.soft(min).toBeGreaterThanOrEqual(0);

        expect(series).toHaveLength(1);
        const values = series[0]!.points.flatMap((point) => [point?.x, point?.y]);
        expect(values).toHaveLength(2 * teams[2025]);
        const outside = values.filter((v) => typeof v !== "number" || v < min || v > max);
        expect.soft(outside, `values that aren't from ${min} to ${max}`).toEqual([]);

        const { dashed } = await recordDrawing(page, outlierPlot.canvas);
        const near = (spot: Spot) => ({
          x: expect.closeTo(spot.x, 0),
          y: expect.closeTo(spot.y, 0),
        });
        expect.soft(dashed).toContainEqual({
          from: near({ x: x.from, y: y.from }),
          to: near({ x: x.to, y: y.to }),
        });
      });
    }
  }
});

test("Scored vs allowed has fewer allowed on the right, on equal axes", async ({
  openSite,
  page,
}) => {
  const path = "explore#display=quadrant&season=2025";
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  for (const { data, shown } of [
    { data: "goals", shown: [true, false] },
    { data: "xg", shown: [false, true] },
    { data: "both", shown: [true, true] },
  ]) {
    await test.step(data, async () => {
      await moveInPlace(page, `${path}&quadrant-data=${data}`);
      const { x, y, series } = await readPlot(page, scoredVsAllowed);
      expect.soft(x.to, "more allowed is on the left").toBeLessThan(x.from);
      expect.soft(y.to, "more scored is at the top").toBeLessThan(y.from);
      expect.soft({ min: y.min, max: y.max }).toEqual({ min: x.min, max: x.max });
      expect.soft(series.map((one) => one.shown)).toEqual(shown);

      const { texts } = await recordDrawing(page, scoredVsAllowed.canvas);
      const places = (label: string) => texts.filter(({ text }) => text === label).map((t) => t.x);
      const more = places("More allowed");
      const fewer = places("Fewer allowed");
      // One in each corner.
      expect(more).toHaveLength(2);
      expect(fewer).toHaveLength(2);
      expect.soft(Math.max(...more)).toBeLessThan(Math.min(...fewer));
    });
  }
});

for (const { show, name, rank } of [
  { show: "share", name: "Share of passes", rank: 2 },
  { show: "final-third", name: "Share of final-third passes", rank: 3 },
  { show: "completion", name: "Pass completion", rank: 4 },
]) {
  test(`${name} is plotted and ranked for each team, with its xG or xG allowed`, async ({
    openSite,
    page,
  }) => {
    const path = `explore#display=passes&passes-show=${show}&season=2025`;
    await visit(page, (await openSite(scenarios.seasonTrend)) + path);
    await expect(page.locator(`input[name="passes-show"][value="${show}"]`)).toBeChecked();
    await expect(page.locator("[data-team-passes-note]")).toContainText(name);
    const readTable = (selector: string) =>
      page
        .locator(`${selector} tr`)
        .evaluateAll((rows) =>
          rows.map((row) => [...row.children].map((cell) => cell.textContent.trim())),
        );
    const table = await readTable("[data-team-passes-rows]");
    expect(table).toHaveLength(teams[2025]);
    const values = table.map((row) => {
      expect(row[rank]).toMatch(/^\d+\.\d%$/);
      return Number.parseFloat(row[rank]!);
    });
    expect(values, "the highest is first").toEqual(values.toSorted((a, b) => b - a));
    expect(new Set(values).size, "different values").toBeGreaterThan(1);
    expect(table[0]![1]).toBe("1st");

    const thirds = await readTable("[data-team-passes-third-rows]");
    expect(thirds.map(([team]) => team)).toEqual(table.map(([team]) => team));
    for (const [, ...cells] of thirds) {
      expect(cells).toHaveLength(6);
      const started = cells.slice(0, 3).map((cell) => Number.parseFloat(cell));
      const all = started.reduce((sum, part) => sum + part, 0);
      expect(Math.abs(all - 100), "the thirds are all of its passes").toBeLessThan(0.2);
    }

    for (const { option, column, reversed } of [
      { option: "xg", column: 5, reversed: false },
      { option: "allowed", column: 6, reversed: true },
    ]) {
      await test.step(option, async () => {
        await expectInPlace(page, async () => {
          await page.locator(`input[name="passes-data"][value="${option}"]`).check({ force: true });
          await expect
            .poll(async () => (await readChoices(page)).get("passes-data") ?? "xg")
            .toBe(option);
        });
        const { x, y, names, series } = await readPlot(page, shareOfPasses);
        expect.soft(x.to, "a higher value is on the right").toBeGreaterThan(x.from);
        expect.soft(y.to > y.from, "less xG allowed is at the top").toBe(reversed);
        // The plot and the table show the same numbers.
        const drawn = series[0]!.points.map((point, index) => [
          names[index],
          `${point!.x.toFixed(1)}%`,
          point!.y.toFixed(2),
        ]);
        expect.soft(drawn).toEqual(table.map((row) => [row[0], row[rank], row[column]]));
      });
    }
  });
}

test("teams with incomplete xG or xPoints are named, and have no point or bar", async ({
  openSite,
  page,
}) => {
  const withoutXG = ["Boston Legacy FC", "Seattle Reign FC"];
  const withoutXPoints = ["Bay FC", "Boston Legacy FC", "Seattle Reign FC", "Utah Royals FC"];
  const path = "explore#season=2026";
  const expectNamed = async (selector: string, names: string[]) => {
    const note = page.locator(selector);
    await expect.soft(note).toBeVisible();
    for (const name of names) await expect.soft(note).toContainText(name);
  };
  await visit(page, `${await openSite(scenarios.seasonTrend)}${path}&display=gap`);

  for (const { measure, label, missing } of [
    { measure: "difference", label: "xG incomplete", missing: withoutXG },
    { measure: "for", label: "xG incomplete", missing: withoutXG },
    { measure: "points", label: "xPoints incomplete", missing: withoutXPoints },
  ]) {
    await test.step(`Gap to expected, ${measure}`, async () => {
      await moveInPlace(page, `${path}&measure=${measure}&display=gap`);
      await expectNamed("[data-team-gap-missing]", missing);
      const canvas = '[data-chart="team-gap"]';
      const { texts } = await recordDrawing(page, canvas);
      const labels = texts.map(({ text }) => text).filter((text) => text.includes("incomplete"));
      expect.soft(labels).toEqual(missing.map(() => label));
      const withoutBars = await page.locator(canvas).evaluate((element) => {
        const { labels: names, datasets } = Chart.getChart(element).data;
        return {
          teams: names.length as number,
          names: names.filter((_: string, i: number) => datasets[0].data[i] === null) as string[],
        };
      });
      expect.soft(withoutBars.teams).toBe(teams[2026]);
      expect.soft(withoutBars.names.toSorted()).toEqual(missing);
    });

    await test.step(`Outlier plot, ${measure}`, async () => {
      await moveInPlace(page, `${path}&measure=${measure}&display=scatter`);
      await expectNamed(outlierPlot.missing, missing);
      const { names, series } = await readPlot(page, outlierPlot);
      expect.soft(series[0]!.points).toHaveLength(teams[2026] - missing.length);
      expect.soft(names).toHaveLength(teams[2026] - missing.length);
      expect.soft(names.filter((name) => missing.includes(name))).toEqual([]);
    });
  }

  await test.step("Table", async () => {
    await moveInPlace(page, `${path}&display=table`);
    const warning = page.locator("[data-team-warning]");
    await expect.soft(warning).toBeVisible();
    await expect.soft(warning).toContainText("xG and xPoints");
    const xG = await readNumbers(page, "xG");
    expect.soft(xG.filter((value) => value === null)).toHaveLength(withoutXG.length);
  });

  await test.step("Share of passes", async () => {
    await moveInPlace(page, `${path}&display=passes`);
    await expectNamed(shareOfPasses.missing, withoutXG);
    const { names } = await readPlot(page, shareOfPasses);
    expect.soft(names).toHaveLength(teams[2026] - withoutXG.length);
  });

  await test.step("Scored vs allowed", async () => {
    await moveInPlace(page, `${path}&display=quadrant&quadrant-data=both`);
    await expectNamed(scoredVsAllowed.missing, withoutXG);
    const { names, series } = await readPlot(page, scoredVsAllowed);
    const withoutPoint = series.map(({ points }) =>
      names.filter((_, index) => typeof points[index]?.x !== "number").toSorted(),
    );
    expect.soft(names).toHaveLength(teams[2026]);
    // They still have a point for their goals.
    expect.soft(withoutPoint).toEqual([[], withoutXG]);
  });
});

test("Outlier plot says when no team has complete xG", async ({ openSite, page }) => {
  await visit(
    page,
    `${await openSite(scenarios.noXG)}explore#season=2026&measure=for&display=scatter`,
  );
  const empty = page.locator("[data-team-scatter-empty]");
  await expect(empty).toBeVisible();
  await expect(empty).toHaveText("No teams have complete xG for this measure yet.");
  await expect(page.locator(outlierPlot.wrap)).toBeHidden();
});

test("a season without matches says so", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore#season=2024&display=chart`);
  for (const display of ["chart", "gap", "scatter", "quadrant", "passes", "table"]) {
    await test.step(display, async () => {
      await moveInPlace(page, `explore#season=2024&display=${display}`);
      const empty = page.locator("[data-team-empty]");
      await expect.soft(empty).toBeVisible();
      await expect.soft(empty).toHaveText("No team comparison is available for this season yet.");
      await expect.soft(page.locator("[data-team-results]")).toBeHidden();
    });
  }
  await test.step("Rankings", async () => {
    await moveInPlace(page, "explore/rankings#season=2024");
    await expect.soft(page.locator("[data-rankings-empty]")).toBeVisible();
    await expect.soft(page.locator("[data-rankings-results]")).toBeHidden();
  });
  await test.step("Match by match", async () => {
    await moveInPlace(page, "explore/match-by-match#season=2024");
    await expect.soft(page.locator("[data-season-trend-empty]")).toBeVisible();
  });
});

// A plot fills the window's height, but is never narrower than 608 pixels unless the page is.
test.describe("the square plots fit the window", () => {
  for (const viewport of [
    { name: "short", width: 1280, height: 500 },
    desktop,
    { name: "tall", width: 1280, height: 1000 },
    mobile,
  ]) {
    test(viewport.name, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport });
      await visit(page, `${await openSite(scenarios.seasonTrend)}explore#season=2025`);
      for (const { name, display, canvas, wrap, around } of plots) {
        await test.step(name, async () => {
          await moveInPlace(page, `explore#display=${display}&season=2025`);
          const plot = await page.locator(canvas).evaluate((element) => {
            const { width, height } = element.getBoundingClientRect();
            return { width, height };
          });
          expect.soft(plot.height, "the plot is square").toBeCloseTo(plot.width, 0);
          const { width, available } = await page.locator(wrap).evaluate((element) => ({
            width: element.getBoundingClientRect().width,
            available: element.parentElement!.getBoundingClientRect().width,
          }));
          if (viewport === mobile) {
            // The card reaches the screen's edges, and its padding is the plot's margin.
            expect.soft(width).toBeLessThanOrEqual(viewport.width - 24);
            expect.soft(width).toBeGreaterThanOrEqual(280);
          } else {
            const fitting = Math.max(608, viewport.height - around);
            expect.soft(width).toBeCloseTo(Math.min(available, 1200, fitting), 0);
          }
        });
      }
    });
  }
});

test("switching views doesn't move the page sideways", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: { name: "wide", width: 1440, height: 900 } });
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore#display=chart&season=2025`);
  const readPlace = () =>
    page.locator("main.page").evaluate((element) => {
      const { left, width } = element.getBoundingClientRect();
      return { left, width };
    });
  const { left, width } = await readPlace();
  for (const display of ["gap", "scatter", "quadrant", "passes", "table", "chart"]) {
    await moveInPlace(page, `explore#display=${display}&season=2025`);
    expect
      .soft(await readPlace(), display)
      .toEqual({ left: expect.closeTo(left, 0), width: expect.closeTo(width, 0) });
  }
});

/** Checks that logos are in the plot, and cover neither each other nor a point. */
async function expectLogosApart(page: Page, plot: Plot): Promise<void> {
  // This scrolls the plot into view, so read it before the logos.
  const { area, points, radius } = await readPlaces(page, plot);
  const logos = await page.locator(`${plot.wrap} .explore-scatter-logo`).evaluateAll((images) =>
    images
      .filter((image) => image.checkVisibility({ visibilityProperty: true }))
      .map((image) => {
        const { left, right, top, bottom } = image.getBoundingClientRect();
        return { name: (image as HTMLImageElement).title, left, right, top, bottom };
      }),
  );
  expect(logos.length, "logos that are shown").toBeGreaterThanOrEqual(4);

  const slack = 0.6;
  const marks = points.flat().filter((point) => point !== null);
  const problems = logos.flatMap((logo, index) => {
    const { name, left, right, top, bottom } = logo;
    const width = right - left;
    const height = bottom - top;
    const found: string[] = [];
    if (width < 22 - slack || width > 48 + slack || Math.abs(width - height) > slack) {
      found.push(`${name} is ${width} by ${height}`);
    }
    if (
      left < area.left - slack ||
      right > area.right + slack ||
      top < area.top - slack ||
      bottom > area.bottom + slack
    ) {
      found.push(`${name} is partly outside the plot`);
    }
    for (const other of logos.slice(index + 1)) {
      const apart =
        left >= other.right || other.left >= right || top >= other.bottom || other.top >= bottom;
      if (!apart) found.push(`${name} and ${other.name} overlap`);
    }
    const reach = radius - slack;
    for (const { x, y } of marks) {
      if (x > left - reach && x < right + reach && y > top - reach && y < bottom + reach) {
        found.push(`${name} covers the point at ${x}, ${y}`);
      }
    }
    return found;
  });
  expect.soft(problems).toEqual([]);
}

for (const plot of pointPlots) {
  test(`${plot.name}: logos cover neither each other nor a point`, async ({ openSite, page }) => {
    await visit(
      page,
      `${await openSite(scenarios.seasonTrend)}explore#display=${plot.display}&season=2025&quadrant-data=both`,
    );
    const layer = page.locator(`${plot.wrap} [data-team-scatter-logo-layer]`);
    await expect(layer).toBeVisible();
    await expectLogosApart(page, plot);

    await page.setViewportSize({ width: 960, height: 700 });
    await settle(page);
    await expectLogosApart(page, plot);

    await page.locator(plot.logos).uncheck();
    await expect(layer).toBeHidden();
  });
}
