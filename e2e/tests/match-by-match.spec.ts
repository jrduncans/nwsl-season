import type { Page } from "@playwright/test";
import {
  goals as goalsOf,
  leadPoints,
  leadStory,
  measure,
  shareOfPasses,
  summarizePasses,
  xg as xgOf,
} from "../../publisher/web/explore/margins.js";
import {
  expectGoalGapPanels,
  expectMarginPanels,
  expectPointsChart,
  expectTilesInRow,
  readBars,
  readInspection,
  recordDrawing,
  type Panels,
} from "../support/charts.ts";
import { chooseOption, moveInPlace, readChoices } from "../support/explore.ts";
import {
  expectInPlace,
  expectNoHorizontalOverflow,
  mobile,
  viewports,
  visit,
} from "../support/page.ts";
import { angelCity, bay, boston, scenarios, seattle } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/match-by-match";
/** Boston Legacy's 2026, where some matches have no xG. */
const incomplete = `${path}#season=2026&team=${boston}`;

/** The two bar charts of a view without smoothing. */
const panels: Panels = ["season-margin", "season-margin-xg"];
/** The two line charts of a view with smoothing. */
const lines = ["season-trend", "season-trend-xg"];
const pointsGap = "season-points-gap";
const comebacks = "season-comebacks";
const passes = "season-passes";
const pointsTiles = "[data-trend-points-tiles]";
const marginTiles = "[data-trend-margin-tiles]";
const goalGapTiles = "[data-trend-goal-gap-tiles]";
const comebackTiles = "[data-trend-comeback-tiles]";

const view = "[data-trend-view]";
const smoothing = "[data-trend-smoothing]";
const values = "[data-trend-values]";
const rows = "[data-trend-rows] tr";

const canvasOf = (page: Page, chart: string) => page.locator(`[data-chart="${chart}"]`);

/** The charts that each view shows, each match on its own and smoothed. */
const views = [
  { name: "balance", match: panels, rolling: lines },
  { name: "compare", match: panels, rolling: lines },
  { name: "difference", match: panels, rolling: ["season-trend"] },
  { name: "points", match: [...panels, pointsGap], rolling: ["season-trend"] },
  { name: "relative", match: lines, rolling: lines },
  { name: "comebacks", match: [comebacks], rolling: ["season-trend"] },
  { name: "passes", match: [passes], rolling: ["season-trend"] },
];

/** The choices of a view and its smoothing, which some views have their own of. */
const chosenView = (name: string, chosen: string) =>
  `trend-view=${name}&${["comebacks", "passes"].includes(name) ? `${name}-` : ""}smoothing=${chosen}`;

/** Checks which of the view's charts are shown. */
async function expectCharts(page: Page, charts: string[]): Promise<void> {
  for (const chart of [...panels, pointsGap, comebacks, passes, ...lines]) {
    await expect
      .soft(canvasOf(page, chart), chart)
      .toBeVisible({ visible: charts.includes(chart) });
  }
}

function readSeriesTypes(page: Page, chart: string): Promise<string[]> {
  return canvasOf(page, chart).evaluate((canvas) =>
    Chart.getChart(canvas).data.datasets.map((series: any) => series.type),
  );
}

/** A column of the table of matches, from the left or, if negative, from the right. */
function readColumn(page: Page, column: number): Promise<string[]> {
  return page
    .locator(rows)
    .evaluateAll(
      (all, at) => all.map((row) => [...row.children].at(at)!.textContent.trim()),
      column,
    );
}

/** A column's numbers, which must not all be the same. */
async function readNumbers(page: Page, column: number): Promise<number[]> {
  const numbers = (await readColumn(page, column)).map((cell) => Number(cell.replace("−", "-")));
  expect(numbers).not.toContain(NaN);
  expect(new Set(numbers).size, "different values").toBeGreaterThan(1);
  return numbers;
}

const ascending = (numbers: number[]) => numbers.toSorted((a, b) => a - b);

/** The lines of a chart's open tooltip. */
function readTooltip(page: Page, chart: string): Promise<string[]> {
  return canvasOf(page, chart).evaluate((canvas) => {
    const { opacity, title, beforeBody, body } = Chart.getChart(canvas).tooltip;
    if (!opacity) return [];
    return [...title, ...beforeBody, ...body.flatMap((part: any) => part.lines)];
  });
}

test("each view's axes have a scale", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#season=2025`);
  for (const { name, match, rolling } of views) {
    for (const { mode, charts, chosen } of [
      { mode: "match", charts: match, chosen: "none" },
      { mode: "rolling", charts: rolling, chosen: "5" },
    ]) {
      await test.step(`${name}, ${mode}`, async () => {
        await moveInPlace(page, `${path}#season=2025&${chosenView(name, chosen)}`);
        await expect.soft(page.locator(`${smoothing} input:checked`)).toHaveValue(chosen);
        await expectCharts(page, charts);
        for (const chart of charts) {
          const { min, max, ticks } = await canvasOf(page, chart).evaluate((canvas) => {
            const { y } = Chart.getChart(canvas).scales;
            return {
              min: y.min as number,
              max: y.max as number,
              ticks: y.ticks.map((tick: any) => tick.value) as number[],
            };
          });
          const outside = ticks.filter((tick) => tick < min - 1e-9 || tick > max + 1e-9);
          expect.soft(outside, `${chart}'s ticks that aren't from ${min} to ${max}`).toEqual([]);
          const nonzero = ticks.filter((tick) => tick !== 0);
          expect.soft(nonzero.length, `${chart}'s ticks except 0`).toBeGreaterThanOrEqual(2);
        }
      });
    }
  }

  await test.step("goals in a match have whole numbers", async () => {
    await moveInPlace(page, `${path}#season=2025&trend-view=balance&series=goals&smoothing=none`);
    const labels = await canvasOf(page, "season-margin").evaluate((canvas) =>
      Chart.getChart(canvas).scales.y.ticks.map((tick: any) => tick.label),
    );
    expect(labels.length).toBeGreaterThan(0);
    for (const label of labels) expect.soft(label).toMatch(/^\d+$/);
  });
});

// Season by season can show only goals or only xG. Match by match always shows both, and
// keeps the choice for when the visitor goes back.
test.describe("goals and xG are both shown, whatever Season by season shows", () => {
  for (const { name, carried, selection } of [
    { name: "default", carried: null, selection: "both" },
    { name: "goals", carried: "goals", selection: "goals" },
    { name: "xG", carried: "xg", selection: "xg" },
  ]) {
    test(name, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport: mobile });
      const start = `${path}#season=2025${carried ? `&series=${carried}` : ""}`;
      await visit(page, (await openSite(scenarios.seasonTrend)) + start);
      await expectCharts(page, lines);
      await expect(page.locator("[data-trend-data-control]")).toHaveCount(0);
      await expect(page.locator("[data-trend-carried-series]")).toHaveValue(selection);
      await moveInPlace(page, `${start}&smoothing=none`);
      await expectCharts(page, panels);

      await page.locator("[data-view-choice=team-history]").click();
      await expect(page).toHaveURL(/\/explore\/season-by-season/);
      expect((await readChoices(page)).get("series")).toBe(carried);
      const shown = page.locator("[data-panel=team-history] [data-segmented=series]");
      await expect(shown).toBeVisible();
      await expect(shown.locator("input:checked")).toHaveValue(selection);
    });
  }
});

/**
 * Checks what the keyboard inspects at a match in each chart, and the match's numbers in
 * the table, from Points on. `inspected` has lines that must be in one of the charts.
 */
async function expectMatch(
  page: Page,
  {
    index,
    result,
    charts,
    inspected,
    cells,
  }: { index: number; result: string; charts: string[]; inspected: string[]; cells: string[] },
): Promise<void> {
  await expectCharts(page, charts);
  await page.locator(`${values} summary`).click();
  // Otherwise the next scroll can bring a chart under the mouse, which closes its tooltip.
  await page.mouse.move(0, 0);
  const row = page.locator(rows).nth(index);
  await expect.soft(row).toBeVisible();
  expect
    .soft(await row.locator("th, td").allTextContents())
    .toEqual([...Array.from({ length: 6 }, () => expect.any(String)), ...cells]);

  const said: string[] = [];
  for (const chart of charts) {
    await canvasOf(page, chart).focus();
    await page.keyboard.press("Home");
    for (let at = 0; at < index; at++) await page.keyboard.press("ArrowRight");
    const { status } = await readInspection(page, `[data-chart="${chart}"]`);
    expect.soft(status, chart).toMatch(new RegExp(`^Match ${index + 1} · .* · ${result}\\b`));
    // The tooltip says the same, on lines that fit the chart.
    const tooltip = (await readTooltip(page, chart)).join(" ");
    expect.soft(tooltip.replaceAll(" · ", " "), chart).toBe(status.replaceAll(/ · |\. /g, " "));
    said.push(...status.split(/ · |\. /));
  }
  expect.soft(said).toEqual(expect.arrayContaining(inspected));
}

// Angel City's first match is a 2–0 win with 1.10–0.70 xG and 1.54 xPoints.
test("a match's numbers, in the charts and the table", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const start = `${path}#season=2025&team=${angelCity}`;
  await visit(page, (await openSite(scenarios.seasonTrend)) + start);
  const official = ["3", "1.10", "0.70", "1.54"];
  const numbers = {
    balance: {
      match: { cells: [], inspected: ["xG for: 1.10", "xG against: 0.70"] },
      rolling: {
        cells: ["2.00", "0.00", "1.10", "0.70"],
        inspected: [
          "Goals scored: 2.00 per match",
          "Goals allowed: 0.00 per match",
          "xG scored: 1.10 per match",
          "xG allowed: 0.70 per match",
        ],
      },
    },
    compare: {
      match: {
        cells: ["+0.90", "−0.70"],
        inspected: [
          "Goals: 2–0",
          "xG for: 1.10",
          "xG against: 0.70",
          "Goals for − xG for: +0.90",
          "Goals against − xG against: −0.70",
        ],
      },
      rolling: {
        cells: ["+0.90", "−0.70", "2.00", "1.10", "0.00", "0.70"],
        inspected: [
          "Goals scored: 2.00 per match",
          "xG scored: 1.10 per match",
          "Goals allowed: 0.00 per match",
          "xG allowed: 0.70 per match",
        ],
      },
    },
    difference: {
      match: { cells: ["2", "0.40"], inspected: ["Goal margin: +2", "xG margin: +0.40"] },
      rolling: {
        cells: ["2", "0.40", "2.00", "0.40"],
        inspected: ["Goal margin: +2.00 per match", "xG margin: +0.40 per match"],
      },
    },
    points: {
      match: {
        cells: ["+1.46"],
        inspected: ["Points: 3", "xPoints: 1.54", "Points − xPoints: +1.46"],
      },
      rolling: {
        cells: ["+1.46", "3.00", "1.54"],
        inspected: ["Points: 3.00 per match", "xPoints: 1.54 per match"],
      },
    },
    relative: {
      match: { cells: [], inspected: ["Goals scored: 2", "Goals allowed: 0"] },
      rolling: {
        cells: ["2.00", "0.00"],
        inspected: ["Goals scored: 2.00 per match", "Goals allowed: 0.00 per match"],
      },
    },
    comebacks: {
      match: { cells: ["0", "0"], inspected: ["Led and won"] },
      rolling: {
        cells: ["0", "0", "0.00", "0.00"],
        inspected: [
          "This match: led and won",
          "Won from behind: 0.00 per match",
          "Dropped from ahead: 0.00 per match",
        ],
      },
    },
    passes: {
      match: {
        cells: ["45.4%"],
        inspected: ["Share of passes: 45.4%", "Passes tried: 454–546"],
      },
      rolling: {
        cells: ["45.4%", "45.4%"],
        inspected: ["Share of passes: 45.4%", "Passes tried: 454–546"],
      },
    },
  };
  for (const { name, ...charts } of views) {
    for (const mode of ["match", "rolling"] as const) {
      await test.step(`${name}, ${mode}`, async () => {
        const chosen = mode === "match" ? "none" : "5";
        await moveInPlace(page, `${start}&${chosenView(name, chosen)}`);
        const { cells, inspected } = numbers[name as keyof typeof numbers][mode];
        await expectMatch(page, {
          index: 0,
          result: "2–0 · Win",
          charts: charts[mode],
          inspected,
          cells: [...official, ...cells],
        });
      });
    }
  }
});

test("an adjusted average's tooltip gives the official result", async ({ openSite, page }) => {
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, `${site}${path}#season=2025&smoothing=5&opponents=adjusted`);
  await expect(page.locator("[data-trend-basis=opponents]")).toBeVisible();
  const canvas = canvasOf(page, "season-trend");
  await canvas.focus();
  await canvas.press("Home");
  await expect(page.locator("[data-chart-status]")).toContainText(/ · \d+–\d+ · (Win|Draw|Loss)\./);
});

// Pressing the mouse takes the focus from the chart, which hides the line about its keys. If
// that moves the table before the mouse is released, the table doesn't open.
for (const { name, options, charts } of [
  { name: "line", options: "smoothing=5", charts: lines },
  { name: "bar", options: "smoothing=none&trend-view=points", charts: [...panels, pointsGap] },
]) {
  test(`a click below a ${name} chart that has the focus`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport: mobile });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${path}#season=2025&${options}`);
    const summary = page.locator(`${values} summary`);
    const firstRow = page.locator(rows).first();
    for (const chart of charts) {
      await test.step(chart, async () => {
        const canvas = canvasOf(page, chart);
        const hint = page.locator(`:has(> [data-chart="${chart}"]) + .explore-keyboard-hint`);
        await expect(hint).toBeHidden();
        await canvas.focus();
        await page.keyboard.press("Home");
        await expect(hint).toBeVisible();

        await summary.click();
        await expect(canvas).not.toBeFocused();
        await expect(hint).toBeHidden();
        await expect(firstRow).toBeVisible();
        await summary.click();
        await expect(firstRow).toBeHidden();
      });
    }
  });
}

// Angel City's second match is a 1–0 win from a penalty. Without it, the goals are level,
// and the result is still a win.
test("a match won by a penalty, without penalties", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const start = `${path}#season=2025&team=${angelCity}&penalties=exclude&smoothing=none`;
  await visit(page, `${await openSite(scenarios.seasonTrend)}${start}&trend-view=difference`);
  await expectMatch(page, {
    index: 1,
    result: "1–0 · Win",
    charts: panels,
    inspected: ["Non-penalty goal margin: 0", "npxG margin: −0.40"],
    cells: ["3", "0–0", "0.50", "0.90", "1.54", "0", "−0.40"],
  });

  await moveInPlace(page, `${start}&trend-view=balance`);
  const canvas = canvasOf(page, "season-margin");
  await canvas.press("Home");
  await canvas.press("ArrowRight");
  const status = page.locator("[data-chart-status]");
  await expect(status).toContainText("1–0 · Win · Non-penalty goals: 0–0 · npxG for: ");
  const note = page.locator("[data-trend-margin-official]");
  await expect(note).toBeVisible();
  await expect(note).toHaveText("W–D–L and points use official results, including penalties.");
});

for (const viewport of viewports) {
  test(`Points vs xPoints, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${path}#season=2025&trend-view=points&smoothing=none`);
    await expectPointsChart(page, pointsGap, pointsTiles);

    await page.locator(`${values} summary`).click();
    await page.locator("[data-trend-sort=points-gap]").click();
    expect((await readChoices(page)).get("trend-order")).toBe("desc");
    const gaps = await readNumbers(page, -1);
    expect(gaps).toEqual(ascending(gaps).toReversed());

    await chooseOption(page, smoothing, "5");
    const choices = await readChoices(page);
    expect(choices.get("trend-sort")).toBe("points-gap");
    expect(choices.get("trend-order")).toBe("desc");
    await expect(page.locator(pointsTiles)).toBeHidden();
    await expectCharts(page, ["season-trend"]);
    expect(await readSeriesTypes(page, "season-trend")).toEqual(["line", "line"]);

    await page.goBack();
    await expect(page.locator("[data-trend-points-panel]")).toBeVisible();
    await expectPointsChart(page, pointsGap, pointsTiles);
  });

  test(`a season without xPoints, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrendNoXPoints);
    await visit(page, `${site}${path}#season=2026&trend-view=points&smoothing=none`);
    const empty = page.locator("[data-trend-points-empty]");
    const expectEmpty = async () => {
      await expect(empty).toBeVisible();
      await expect(empty).toHaveText("No xPoints is available for these matches.");
      await expect(page.locator("[data-trend-points-wrap]")).toBeHidden();
      await expect(page.locator("[data-trend-points-hint]")).toBeHidden();
      await expectNoHorizontalOverflow(page);
    };
    await expectEmpty();

    await test.step("another season, where no stadium has a time zone", async () => {
      await chooseOption(page, "[data-trend-season]", "2025");
      await expect(empty).toBeHidden();
      await expectPointsChart(page, pointsGap, pointsTiles);
      await expect(page.locator("[data-trend-venue-date-unavailable]")).toBeVisible();
      const matches: { venue: string; undated: boolean }[] = await canvasOf(
        page,
        pointsGap,
      ).evaluate((canvas) =>
        Chart.getChart(canvas).meetings.map(({ venue, venueDateUnavailable }: any) => ({
          venue,
          undated: venueDateUnavailable,
        })),
      );
      expect(matches.filter(({ undated }) => !undated)).toEqual([]);
      expect(new Set(matches.map(({ venue }) => venue))).toEqual(new Set(["Home", "Away"]));
    });

    await chooseOption(page, "[data-trend-season]", "2026");
    await expectEmpty();
  });

  test(`Margins, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${incomplete}&trend-view=difference&smoothing=none`);
    const tiles = page.locator(marginTiles);
    await expectInPlace(page, async () => {
      await expectMarginPanels(page, panels);
      await expect(tiles).toBeVisible();
      await expect(tiles).toContainText("xG incomplete");
      await expectTilesInRow(page, `${marginTiles} [data-h2h-tile]`);

      const margins = await readBars(page, "season-margin-xg");
      expect(margins).toContain(null);
      const venues: string[] = await canvasOf(page, "season-margin-xg").evaluate((canvas) =>
        Chart.getChart(canvas).meetings.map((match: any) => match.venue),
      );
      for (const venue of ["All", "Home", "Away"]) {
        const played = margins.filter((_, index) => venue === "All" || venues[index] === venue);
        const covered = played.filter((margin) => margin !== null);
        const coverage = `xG ${covered.length}/${played.length} matches`;
        const tile = page.locator(`${marginTiles} [data-h2h-tile="${venue}"]`);
        if (covered.length < played.length) await expect.soft(tile).toContainText(coverage);
        else await expect.soft(tile).not.toContainText(coverage);
      }

      for (const chart of panels) {
        await canvasOf(page, chart).press("Home");
        const status = page.locator("[data-chart-status]");
        await expect(status).toContainText("Goal margin:");
        await expect(status).toContainText("xG margin:");
      }

      await chooseOption(page, view, "points");
      await expect(page.locator(pointsTiles)).toBeVisible();
      await chooseOption(page, view, "difference");
      await expect(page.locator(pointsTiles)).toBeHidden();
      await chooseOption(page, smoothing, "5");
      await expect(tiles).toBeHidden();
      const title = page.locator("[data-trend-goals-title]");
      await expect(title).toBeVisible();
      await expect(title).toHaveText("Margins · 5-match average");
      await chooseOption(page, smoothing, "none");
      await expectMarginPanels(page, panels);
    });
  });

  test(`Goals vs xG, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${incomplete}&trend-view=compare&smoothing=none`);
    await expectGoalGapPanels(page, panels);
    await expect(page.locator(goalGapTiles)).toBeVisible();
    await page.locator(`${values} summary`).click();
    await page.locator("[data-trend-sort=allowed-gap]").click();
    expect((await readChoices(page)).get("trend-sort")).toBe("allowed-gap");

    await chooseOption(page, smoothing, "5");
    await expect(page.locator(goalGapTiles)).toBeHidden();
    expect((await readChoices(page)).get("trend-sort")).toBe("allowed-gap");

    await chooseOption(page, smoothing, "none");
    await expectGoalGapPanels(page, panels);
    await canvasOf(page, "season-margin-xg").press("End");
    await expect(page.locator("[data-chart-status]")).toContainText("Goals against − xG against:");
  });
}

/** What Comebacks and leads has for each match, and the bars that it draws. */
function readComebacks(page: Page) {
  return canvasOf(page, comebacks).evaluate((canvas, pointsAt) => {
    const { data, meetings } = Chart.getChart(canvas);
    return meetings.map((match: any, index: number) => ({
      venue: match.venue,
      points: match.values[pointsAt].actual,
      led: match.led ?? null,
      bars: data.datasets.map((series: any) => series.data[index]),
    })) as {
      venue: string;
      points: number;
      led: [boolean, boolean] | null;
      bars: (number | null)[];
    }[];
  }, measure.points);
}

for (const viewport of viewports) {
  test(`Comebacks and leads, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${path}#season=2025&team=${angelCity}&trend-view=comebacks`);
    const tiles = page.locator(comebackTiles);
    await expectInPlace(page, async () => {
      // It opens unsmoothed, while the other charts open with an average of 5.
      await expect(page.locator(`${smoothing} input:checked`)).toHaveValue("none");
      await expectCharts(page, [comebacks]);
      await expect(page.locator("[data-trend-opponents-control]")).toBeHidden();
      await expect(
        page.locator("[data-panel=season-trend] [data-penalties-selector]"),
      ).toBeHidden();
      await expect(page.locator("[data-trend-shots-warning]")).toBeHidden();

      const matches = await readComebacks(page);
      const count = (venue: string) => {
        const played = matches.filter((match) => venue === "All" || match.venue === venue);
        const sum = (numbers: number[]) => numbers.reduce((total, number) => total + number, 0);
        const behind = played.filter(({ led }) => led![1]);
        const ahead = played.filter(({ led }) => led![0]);
        const won = sum(behind.map(({ points }) => points));
        const dropped = sum(ahead.map(({ points }) => 3 - points));
        return { won, dropped, trailed: behind.length, led: ahead.length };
      };
      for (const venue of ["All", "Home", "Away"]) {
        const { won, dropped, trailed, led } = count(venue);
        await expect
          .soft(page.locator(`[data-lead-tile=${venue}] > div`))
          .toHaveText([
            venue,
            `${won} won from behind`,
            `${dropped} dropped from ahead`,
            `Trailed in ${trailed}, led in ${led}`,
          ]);
      }
      const all = count("All");
      expect(all.won, "a comeback").toBeGreaterThan(0);
      expect(all.dropped, "a lost lead").toBeGreaterThan(0);
      for (const { points, led, bars } of matches) {
        const won = led![1] ? points : 0;
        const dropped = led![0] ? 3 - points : 0;
        expect.soft(bars).toEqual([won || null, -dropped || null]);
      }
      // A dot for each deficit and lead that changed no points.
      const dots = await canvasOf(page, comebacks).evaluate(
        (canvas) => Chart.getChart(canvas).leadMarks as [boolean, boolean][],
      );
      expect(dots).toEqual(
        matches.map(({ points, led }) => [led![1] && points === 0, led![0] && points === 3]),
      );
      expect(dots.flat()).toContain(true);
      await expectTilesInRow(page, `${comebackTiles} [data-lead-tile]`);
      await expectNoHorizontalOverflow(page);

      await chooseOption(page, smoothing, "5");
      await expectCharts(page, ["season-trend"]);
      await expect(tiles).toBeHidden();
      await expect(page.locator("[data-trend-goals-title]")).toHaveText(
        "Points won from behind and dropped from ahead · 5-match average",
      );
      expect(await readSeriesTypes(page, "season-trend")).toEqual(["line", "line"]);
      await expectNoHorizontalOverflow(page);
      await chooseOption(page, smoothing, "none");
    });
  });
}

test("Comebacks and leads sorts by each of its columns", async ({ openSite, page }) => {
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, `${site}${path}#season=2025&team=${angelCity}&trend-view=comebacks`);
  await page.locator(`${values} summary`).click();
  for (const { key, column } of [
    { key: "won-from-behind", column: -2 },
    { key: "dropped-from-ahead", column: -1 },
  ]) {
    await page.locator(`[data-trend-sort=${key}]`).click();
    expect((await readChoices(page)).get("trend-sort")).toBe(key);
    const numbers = await readNumbers(page, column);
    expect(numbers).toEqual(ascending(numbers).toReversed());
  }
});

test("Comebacks and leads keeps its smoothing apart", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#season=2025&smoothing=10`);
  const chosen = page.locator(`${smoothing} input:checked`);
  await chooseOption(page, view, "comebacks");
  await expect(chosen).toHaveValue("none");
  expect(new URL(page.url()).hash).toBe("#trend-view=comebacks");
  await chooseOption(page, smoothing, "3");
  await chooseOption(page, view, "difference");
  await expect(chosen).toHaveValue("10");
  await chooseOption(page, view, "comebacks");
  await expect(chosen).toHaveValue("3");

  // A shared link has only the smoothing that it shows.
  const { hash } = new URL(page.url());
  expect(Object.fromEntries(new URLSearchParams(hash.slice(1)))).toEqual({
    "comebacks-smoothing": "3",
    "trend-view": "comebacks",
  });
  const shared = await newPage({ viewport: mobile });
  await visit(shared, page.url());
  await expect(shared.locator(`${smoothing} input:checked`)).toHaveValue("3");
  await chooseOption(shared, view, "balance");
  await expect(shared.locator(`${smoothing} input:checked`)).toHaveValue("5");
});

for (const viewport of viewports) {
  test(`Share of passes, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${path}#season=2025&team=${angelCity}&smoothing=10`);
    await expectInPlace(page, async () => {
      await chooseOption(page, view, "passes");
      // It opens unsmoothed, whatever the other charts' smoothing is.
      await expect(page.locator(`${smoothing} input:checked`)).toHaveValue("none");
      expect(new URL(page.url()).hash).toBe("#trend-view=passes");
      await expectCharts(page, [passes]);
      await expect(page.locator("[data-trend-opponents-control]")).toBeHidden();
      await expect(page.locator("[data-trend-passes-warning]")).toBeHidden();

      const { matches, bars, base, middle } = await canvasOf(page, passes).evaluate((canvas) => {
        const chart = Chart.getChart(canvas);
        const { top, bottom } = chart.chartArea;
        return {
          matches: chart.meetings as { venue: string; passes: [number, number] }[],
          bars: chart.data.datasets[0].data as number[],
          base: chart.scales.y.getPixelForValue(50) as number,
          middle: (top + bottom) / 2,
        };
      });
      expect(base, "half of the passes is in the middle").toBeCloseTo(middle, 0);
      const shares = matches.map(({ passes: [own, other] }) => (100 * own) / (own + other));
      expect(bars).toEqual(shares.map((share) => expect.closeTo(share, 9)));
      for (const venue of ["All", "Home", "Away"]) {
        const played = matches.filter((match) => venue === "All" || match.venue === venue);
        const more = played.filter(({ passes: [own, other] }) => own > other).length;
        await expect
          .soft(page.locator(`[data-passes-tile=${venue}] > div`))
          .toHaveText([
            venue,
            `${shareOfPasses(played)!.toFixed(1)}% of passes`,
            `More than the opponent in ${more} of ${played.length}`,
          ]);
      }
      await expectTilesInRow(page, "[data-trend-passes-tiles] [data-passes-tile]");
      await expectNoHorizontalOverflow(page);

      await chooseOption(page, smoothing, "3");
      await expectCharts(page, ["season-trend"]);
      await expect(page.locator("[data-trend-goals-title]")).toHaveText(
        "Share of passes · 3 matches",
      );
      const points = await readBars(page, "season-trend");
      expect(points).toEqual(
        matches.map((_, at) =>
          expect.closeTo(shareOfPasses(matches.slice(Math.max(0, at - 2), at + 1))!, 9),
        ),
      );
      await expectNoHorizontalOverflow(page);
      await chooseOption(page, view, "difference");
      await expect(page.locator(`${smoothing} input:checked`)).toHaveValue("10");
    });
  });
}

test("Share of passes sorts by its column, and leaves a gap for a match without", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, `${site}${path}#season=2025&team=${angelCity}&trend-view=passes`);
  await page.locator(`${values} summary`).click();
  await page.locator("[data-trend-sort=share-of-passes]").click();
  const column = (await readColumn(page, -1)).map((cell) => Number.parseFloat(cell));
  expect(new Set(column).size, "different shares").toBeGreaterThan(1);
  expect(column).toEqual(ascending(column).toReversed());

  await visit(page, `${site}${incomplete}&trend-view=passes`);
  const bars = await readBars(page, passes);
  const missing = bars.indexOf(null);
  expect(missing).toBeGreaterThanOrEqual(0);
  const warning = page.locator("[data-trend-passes-warning]");
  await expect(warning).toContainText(`Passes are unavailable for match ${missing + 1}. `);
  await expect(page.locator("[data-passes-tile=All]")).toContainText("Incomplete: ");
  await expectNoHorizontalOverflow(page);
});

test("a share of passes counts each pass once, and needs every match", () => {
  expect(shareOfPasses([{ passes: [300, 100] }])).toBe(75);
  expect(shareOfPasses([{ passes: [300, 100] }, { passes: [100, 500] }])).toBe(40);
  for (const matches of [[], [{}], [{ passes: [300, 100] }, {}], [{ passes: [0, 0] }]]) {
    expect(shareOfPasses(matches)).toBeNull();
  }
  const nobody = [{ venue: "Home", passes: [0, 0] }];
  expect(summarizePasses(nobody)[0]).toMatchObject({ played: 1, known: 0, share: null });
});

test("a match without shots leaves a gap in Comebacks and leads", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, `${await openSite(scenarios.seasonTrend)}${incomplete}&trend-view=comebacks`);
  const matches = await readComebacks(page);
  const missing = matches.findIndex(({ led }) => led === null);
  expect(missing).toBeGreaterThanOrEqual(0);
  expect(matches[missing]!.bars).toEqual([null, null]);
  const warning = page.locator("[data-trend-shots-warning]");
  await expect(warning).toBeVisible();
  await expect(warning).toContainText(`match ${missing + 1}, because the shots are unavailable`);
  await expect(page.locator("[data-lead-tile=All]")).toContainText(
    `Incomplete: ${matches.length - 1} of ${matches.length} matches`,
  );
  await canvasOf(page, comebacks).press("Home");
  for (let at = 0; at < missing; at++) await canvasOf(page, comebacks).press("ArrowRight");
  await expect(page.locator("[data-chart-status]")).toContainText("Who led isn’t known yet");
  await expectNoHorizontalOverflow(page);
});

// Kansas City's 2–2 with San Diego in 2026, where each team led, is both.
test("what a match counts for in Comebacks and leads", () => {
  const told = (
    [
      [3, [true, true]],
      [1, [true, true]],
      [0, [true, true]],
      [1, [false, true]],
      [1, [true, false]],
      [0, [false, true]],
      [1, [false, false]],
      [3, null],
    ] as const
  ).map(([points, led]) => [...leadPoints(points, led), ...leadStory(points, led)]);
  expect(told).toEqual([
    [3, 0, "Fell behind, then won: 3 points won from behind"],
    [
      1,
      2,
      "Fell behind, then drew: 1 point won from behind",
      "Led, then drew: 2 points dropped from ahead",
    ],
    [0, 3, "Led, then lost: 3 points dropped from ahead"],
    [1, 0, "Fell behind, then drew: 1 point won from behind"],
    [0, 2, "Led, then drew: 2 points dropped from ahead"],
    [0, 0, "Fell behind and lost"],
    [0, 0, "Never led or trailed"],
    [null, null, "Who led isn’t known yet"],
  ]);
});

// Bay's 2026 has a home match with xG but no xPoints.
test("a match without xPoints keeps its place", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, `${site}${path}#season=2026&team=${bay}&trend-view=points&smoothing=none`);
  await expectPointsChart(page, pointsGap, pointsTiles);
  await expect(page.locator(`${pointsTiles} [data-points-tile=All]`)).toContainText(
    "xPoints incomplete",
  );
  expect(await readBars(page, pointsGap)).toContain(null);
  const { matches, places } = await canvasOf(page, pointsGap).evaluate((canvas) => {
    const chart = Chart.getChart(canvas);
    return { matches: chart.meetings.length, places: chart.getDatasetMeta(0).data.length };
  });
  expect(places).toBe(matches);
});

/** A bar chart's row of opponents' logos, which only charts with wide enough bars have. */
function readLogos(page: Page, chart: string) {
  return canvasOf(page, chart).evaluate((canvas) => {
    const drawn = Chart.getChart(canvas);
    const { bottom, height } = drawn.chartArea;
    return {
      /** Whether the chart, and the box around it, have room for the row. */
      room: [drawn.opponentLogoRow, canvas.parentElement!.matches(".has-opponent-logos")],
      opponents: drawn.meetings.map((match: any) => match.opponentId) as string[],
      logos: (drawn.opponentLogoRects ?? []).map((logo: any) => ({
        index: logo.index,
        fromCenter: logo.x + logo.width / 2 - drawn.scales.x.getPixelForValue(logo.index),
        top: logo.y,
        bottom: logo.y + logo.height,
        size: Math.max(logo.width, logo.height),
      })) as { index: number; fromCenter: number; top: number; bottom: number; size: number }[],
      plot: { bottom, height },
      /** The bottom of the match numbers. */
      numbers: drawn.yearLabelBaseline as number,
      height: drawn.height as number,
    };
  });
}

/** Checks that each logo is under its match, between the plot and the match's number. */
function expectLogosInPlace({
  logos,
  numbers,
  plot,
  height,
}: Awaited<ReturnType<typeof readLogos>>) {
  for (const { index, fromCenter, top, bottom, size } of logos) {
    const logo = `match ${index + 1}'s logo`;
    expect.soft(Math.abs(fromCenter), `${logo} is under it`).toBeLessThanOrEqual(0.5);
    expect.soft(top, `${logo} is under the plot`).toBeGreaterThanOrEqual(plot.bottom);
    expect.soft(size, `${logo}'s size`).toBeLessThanOrEqual(20);
    expect.soft(bottom, `${logo} is above its number`).toBeLessThanOrEqual(numbers - 11);
  }
  expect.soft(numbers, "the match numbers are in the chart").toBeLessThanOrEqual(height);
}

test.describe("opponents' logos", () => {
  const start = `${path}#season=2025&team=${angelCity}&smoothing=none&trend-view=`;
  const barViews = views.filter(({ match }) => match !== lines);

  test("are under each match on a wide screen", async ({ openSite, page }) => {
    await visit(page, `${await openSite(scenarios.seasonTrend)}${start}balance`);
    for (const { name, match } of barViews) {
      await test.step(name, async () => {
        await moveInPlace(page, start + name);
        const heights = new Set<number>();
        for (const chart of match) {
          // Each is drawn once it loads.
          await expect
            .poll(async () => {
              const { logos, opponents } = await readLogos(page, chart);
              return opponents.length > 0 && logos.length === opponents.length;
            }, `${chart} has a logo for each match`)
            .toBe(true);
          const row = await readLogos(page, chart);
          expect.soft(row.room, chart).toEqual([true, true]);
          expectLogosInPlace(row);
          heights.add(row.plot.height);
        }
        expect.soft([...heights], "one height for the plots").toHaveLength(1);
      });
    }

    await test.step("Head to head, with one opponent, has none", async () => {
      await moveInPlace(page, "explore/head-to-head");
      for (const chart of ["head-to-head", "head-to-head-xg"]) {
        await expect(canvasOf(page, chart)).toBeAttached();
        const { room, logos } = await readLogos(page, chart);
        expect.soft({ room, logos }, chart).toEqual({ room: [false, false], logos: [] });
      }
    });
  });

  test("don't fit a phone", async ({ newPage, openSite }) => {
    const page = await newPage({ viewport: mobile });
    await visit(page, `${await openSite(scenarios.seasonTrend)}${start}balance`);
    for (const { name, match } of barViews) {
      await moveInPlace(page, start + name);
      for (const chart of match) {
        const row = await readLogos(page, chart);
        const { room, logos } = row;
        expect.soft({ room, logos }, `${name}, ${chart}`).toEqual({
          room: [false, false],
          logos: [],
        });
        expectLogosInPlace(row);
      }
    }
  });

  test("leave a gap for one that can't load", async ({ openSite, page }) => {
    await page.route(`**/${seattle}.*`, (route) =>
      route.fulfill({ contentType: "image/png", body: "not an image" }),
    );
    await visit(page, `${await openSite(scenarios.seasonTrend)}${start}points`);
    const { opponents } = await readLogos(page, pointsGap);
    const others = [...opponents.keys()].filter((index) => opponents[index] !== seattle);
    expect(others.length).toBeGreaterThan(0);
    expect(others.length).toBeLessThan(opponents.length);
    await expect
      .poll(async () => (await readLogos(page, pointsGap)).logos.map(({ index }) => index))
      .toEqual(others);
    const row = await readLogos(page, pointsGap);
    expect(row.room).toEqual([true, true]);
    expectLogosInPlace(row);
  });
});

/** Both series of a chart with bars up for a team and down for its opponents. */
async function readMirroredBars(page: Page, chart: string) {
  const read = await canvasOf(page, chart).evaluate((canvas) => {
    const drawn = Chart.getChart(canvas);
    const { y } = drawn.scales;
    return {
      axis: { min: y.min as number, max: y.max as number },
      ticks: y.ticks.map(({ value, label }: any) => ({ value, label })) as {
        value: number;
        label: string;
      }[],
      zero: y.getPixelForValue(0) as number,
      series: drawn.data.datasets.length as number,
      matches: drawn.meetings.map((match: any, index: number) => ({
        venue: match.venue,
        goalsCovered: match.goalsCovered,
        values: match.values,
        bars: drawn.data.datasets.map((series: any, side: number) => {
          const bar = drawn.getDatasetMeta(side).data[index];
          const { backgroundColor, borderColor, borderWidth } = bar.options;
          const striped = backgroundColor instanceof CanvasPattern;
          return {
            value: series.data[index],
            place: { x: bar.x, width: bar.width },
            from: bar.base,
            to: bar.y,
            style: striped ? `striped, ${borderWidth}px ${borderColor}` : backgroundColor,
            border: borderWidth,
          };
        }),
      })) as {
        venue: string;
        goalsCovered: boolean;
        values: { actual: number | null; expected: number | null }[];
        bars: {
          value: number | null;
          place: { x: number; width: number };
          from: number;
          to: number;
          style: string;
          border: number;
        }[];
      }[],
    };
  });
  const numbers = chart === "season-margin-xg" ? xgOf : goalsOf;
  return {
    ...read,
    matches: read.matches.map((match) => ({
      ...match,
      numbers: numbers(match) as (number | null)[],
    })),
  };
}

/** Checks the bars of Scoring balance, for a team with matches that have no xG. */
async function expectMirroredBars(page: Page): Promise<void> {
  const charts = await Promise.all(panels.map((chart) => readMirroredBars(page, chart)));
  for (const [index, { axis, ticks, zero, series, matches }] of charts.entries()) {
    const chart = panels[index]!;
    expect(series).toBe(2);
    expect(matches.length).toBeGreaterThan(0);
    expect.soft(axis, "both charts have one scale").toEqual(charts[0]!.axis);
    expect.soft(axis.min).toBe(-axis.max);
    expect.soft(ticks.length).toBeGreaterThan(0);
    // Below zero too, as those are also goals.
    expect
      .soft(ticks.map(({ label }) => Number(label)))
      .toEqual(ticks.map(({ value }) => Math.abs(value)));
    for (const [at, { venue, numbers, bars }] of matches.entries()) {
      const match = `${chart}, match ${at + 1}`;
      expect(bars).toHaveLength(2);
      expect.soft(bars[1]!.place, match).toEqual(bars[0]!.place);
      for (const [side, { value, from, to, style, border }] of bars.entries()) {
        const number = numbers[side]!;
        const bar = `${match}, ${side ? "allowed" : "scored"}`;
        const home = venue === "Home";
        expect.soft(style, bar).toBe(home ? "#1F6FA8" : "striped, 1px #CF7424");
        expect.soft(border, bar).toBe(home ? 0 : 1);
        if (number === null) {
          expect.soft(value, bar).toBeNull();
          continue;
        }
        // 0 is a mark across the line, so that it isn't taken for a missing number.
        expect.soft(Math.abs(value!), bar).toBe(number);
        expect.soft(number * 1.15, `${bar} has room`).toBeLessThanOrEqual(axis.max + 1e-9);
        if (number === 0) {
          expect.soft(Math.abs(to - from), bar).toBeGreaterThanOrEqual(2);
          expect.soft(Math.abs((to + from) / 2 - zero), bar).toBeLessThanOrEqual(1);
        } else {
          expect.soft(Math.sign(value!), bar).toBe(side ? -1 : 1);
          expect.soft(Math.abs(from - zero), bar).toBeLessThanOrEqual(1);
          expect.soft(Math.sign(zero - to), bar).toBe(side ? -1 : 1);
        }
      }
    }
  }
  const [goals, xg] = charts.map(({ matches }) => matches.flatMap(({ numbers }) => numbers));
  expect(goals, "a match without a goal").toContain(0);
  expect(goals).not.toContain(null);
  expect(xg, "a match without xG").toContain(null);
}

for (const viewport of viewports) {
  test(`Scoring balance, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.seasonTrend)}${incomplete}&smoothing=none`);
    await expectInPlace(page, async () => {
      for (const [selector, text] of Object.entries({
        "[data-trend-margin-title]": "Goals",
        "[data-trend-second-title]": "xG",
        "[data-trend-margin-direction]": "Up: scored · Down: allowed",
        "[data-trend-second-direction]": "Up: xG for · Down: xG allowed",
      })) {
        await expect(page.locator(selector)).toBeVisible();
        await expect(page.locator(selector)).toHaveText(text);
      }
      await expectCharts(page, panels);
      await expectMirroredBars(page);
      await expect(page.locator(marginTiles)).toBeVisible();
      await expectTilesInRow(page, `${marginTiles} [data-h2h-tile]`);
      await expect(page.locator(marginTiles)).toContainText("xG incomplete");
      await expectNoHorizontalOverflow(page);

      await test.step("the keyboard inspects each match once", async () => {
        const status = page.locator("[data-chart-status]");
        for (const chart of panels) {
          await canvasOf(page, chart).press("Home");
          await expect(status).toHaveText(
            /^Match 1 · .* · (Win|Draw|Loss) · xG for: .* · xG against: /,
          );
          await canvasOf(page, chart).press("ArrowRight");
          await expect(status).toHaveText(/^Match 2 · /);
        }
      });

      await test.step("the pointer inspects a match without xG, far below zero", async () => {
        const missing = (await readBars(page, "season-margin-xg")).indexOf(null);
        expect(missing).toBeGreaterThanOrEqual(0);
        const canvas = canvasOf(page, "season-margin-xg");
        const position = await canvas.evaluate((element, index) => {
          const chart = Chart.getChart(element);
          return {
            x: chart.getDatasetMeta(0).data[index].x as number,
            y: (chart.scales.y.getPixelForValue(0) + chart.chartArea.bottom) / 2,
          };
        }, missing);
        await canvas.hover({ position });
        await expect
          .poll(async () => (await readTooltip(page, "season-margin-xg")).join(" · "))
          .toMatch(
            new RegExp(
              `^Match ${missing + 1} · .* · xG for: Unavailable · xG against: Unavailable`,
            ),
          );
      });

      await chooseOption(page, smoothing, "5");
      await expect(page.locator(marginTiles)).toBeHidden();
      await expectCharts(page, lines);
      for (const chart of lines) {
        expect(await readSeriesTypes(page, chart)).toEqual(["line", "line"]);
      }

      await chooseOption(page, smoothing, "none");
      for (const { name, series } of [
        { name: "difference", series: 1 },
        { name: "compare", series: 1 },
        { name: "balance", series: 2 },
      ]) {
        await chooseOption(page, view, name);
        expect(await readSeriesTypes(page, "season-margin"), name).toHaveLength(series);
      }
    });
  });
}

test("a season without xG still has both charts", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(scenarios.seasonTrendNoXG);
  await visit(page, `${site}${path}#season=2025&team=${angelCity}&smoothing=none`);
  await expectCharts(page, panels);
  const canvas = canvasOf(page, "season-margin-xg");
  const nothing = Array.from({ length: 26 }, () => null);
  const bars = await canvas.evaluate((element) =>
    Chart.getChart(element).data.datasets.map((series: any) => series.data),
  );
  expect(bars).toEqual([nothing, nothing]);
  await canvas.press("End");
  await expect(page.locator("[data-chart-status]")).toHaveText(
    /^Match 26 · .* · xG for: Unavailable/,
  );
});

for (const viewport of viewports) {
  test(`the table's sort, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${path}#season=2025&trend-view=points&smoothing=5`);
    const sortBy = (key: string) => page.locator(`[data-trend-sort="${key}"]`);
    const gapColumn = 10;
    // The largest shortfall is first, in the matches' own numbers and not the average's.
    const expectShortfall = async () => {
      const choices = await readChoices(page);
      expect(choices.get("trend-sort")).toBe("points-gap");
      expect(choices.has("trend-order")).toBe(false);
      await expect(page.locator(rows).first()).toBeVisible();
      const gaps = await readNumbers(page, gapColumn);
      expect(gaps[0]).toBeLessThan(0);
      expect(gaps).toEqual(ascending(gaps));
      const exact: number[] = await canvasOf(page, "season-trend").evaluate((canvas) =>
        Chart.getChart(canvas).matchRows.flatMap(({ values: { 3: points } }: any) =>
          points.expected === null ? [] : points.actual - points.expected,
        ),
      );
      const matches = await readColumn(page, 0);
      expect(exact).toHaveLength(matches.length);
      expect(exact[Number(matches[0]) - 1]).toBe(Math.min(...exact));
      return matches;
    };

    await page.locator(`${values} summary`).click();
    await sortBy("points-gap").click();
    await sortBy("points-gap").click();
    const before = await expectShortfall();
    await page.goBack();
    await expect.poll(async () => (await readChoices(page)).get("trend-order")).toBe("desc");
    await page.goForward();
    await expect.poll(async () => (await readChoices(page)).has("trend-order")).toBe(false);
    expect(await expectShortfall()).toEqual(before);

    if (viewport === mobile) {
      await expect(page.locator(`${values} .explore-table-scroll-hint`)).toBeVisible();
      const scrolled = await page.locator(`${values} .table-scroll`).evaluate((box) => {
        box.scrollLeft = box.scrollWidth;
        return box.scrollLeft;
      });
      expect(scrolled, "the table scrolls sideways").toBeGreaterThan(0);
    }
    await expectNoHorizontalOverflow(page);

    await test.step("a view without the column drops it", async () => {
      await chooseOption(page, view, "difference");
      const choices = await readChoices(page);
      expect(choices.has("trend-sort")).toBe(false);
      expect(choices.has("trend-order")).toBe(false);
    });

    await test.step("smoothing keeps it", async () => {
      await page.locator(`${values} summary`).click();
      await sortBy("goal-margin").click();
      await chooseOption(page, smoothing, "none");
      expect((await readChoices(page)).get("trend-sort")).toBe("goal-margin");
      await expect(page.locator("th", { has: sortBy("goal-margin") })).toHaveAttribute(
        "aria-sort",
        "descending",
      );
    });
  });

  // The controls can't choose one, but a history entry or an edited address can have it.
  test(`a sort by a column that isn't there, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const start = `${path}#season=2025&trend-order=desc`;
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}${start}&trend-view=points&trend-sort=points-gap`);
    const played = (await readColumn(page, 0)).map(Number);
    expect(played, "sorted before").not.toEqual(ascending(played));
    for (const key of [
      "points-gap",
      "scored-gap",
      "allowed-gap",
      "goal-margin",
      "xg-margin",
      "unknown",
    ]) {
      await test.step(key, async () => {
        await moveInPlace(page, `${start}&trend-view=balance&trend-sort=${key}`);
        await expect(page.locator(rows).first()).toBeVisible();
        expect((await readColumn(page, 0)).map(Number)).toEqual(ascending(played));
        await expect(
          page.locator("th", { has: page.locator("[data-trend-sort=match]") }),
        ).toHaveAttribute("aria-sort", "ascending");
        for (const name of ["trend-sort", "trend-order"]) {
          await expect(
            page.locator(`[data-season-trend-controls] input[name=${name}]`),
          ).toBeDisabled();
        }
      });
    }
  });

  test(`the keyboard changes the chart, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#season=2025`);
    for (const { control, from, choice, to } of [
      { control: view, from: "balance", choice: "trend-view", to: "compare" },
      { control: smoothing, from: "5", choice: "smoothing", to: "10" },
    ]) {
      await page.locator(`${control} input[value="${from}"]`).focus();
      await page.keyboard.press("ArrowRight");
      expect((await readChoices(page)).get(choice)).toBe(to);
    }
    const nonPenalty = page.locator('[data-trend-basis="non-penalty"]');
    await expect(nonPenalty).toBeHidden();
    await page.locator("[data-trend-chart-card] [data-penalties-selector]").focus();
    await page.keyboard.press("Space");
    await expect(nonPenalty).toBeVisible();
    const choices = await readChoices(page);
    expect(choices.get("penalties")).toBe("exclude");
    expect(choices.get("trend-view")).toBe("compare");
    expect(choices.get("smoothing")).toBe("10");
    await expectNoHorizontalOverflow(page);
  });

  test(`benchmarks' labels fit beside the plot, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const start = `${path}#season=2025&trend-view=relative&average-reference=`;
    await visit(page, `${await openSite(scenarios.seasonTrend)}${start}league`);
    for (const [reference, label] of Object.entries({
      league: "League",
      playoff: "Playoffs",
      "top-four": "Home playoff",
      shield: "Shield",
      best: "Best",
    })) {
      await test.step(label, async () => {
        await moveInPlace(page, start + reference);
        for (const chart of lines) {
          const canvas = `[data-chart="${chart}"]`;
          const { area } = await readInspection(page, canvas);
          const width = await page
            .locator(canvas)
            .evaluate((element) => Chart.getChart(element).width as number);
          const { texts } = await recordDrawing(page, canvas);
          const labels = texts.filter(({ x }) => x > area.right);
          expect(labels.map(({ text }) => text).toSorted()).toEqual(
            ["Team", label]
              .toSorted()
              .map((name) => expect.stringMatching(`^${name} \\d\\.\\d\\d$`)),
          );
          for (const { text, right } of labels) {
            expect.soft(right, `the end of ${text} in ${chart}`).toBeLessThanOrEqual(width);
          }
        }
      });
    }
  });
}

test("sorting the table keeps the keyboard's focus", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#season=2025`);
  await page.locator("[data-trend-values] summary").click();
  const venue = page.locator('[data-trend-sort="venue"]');
  await venue.focus();
  for (const order of ["ascending", "descending"]) {
    await page.keyboard.press("Enter");
    await expect(page.locator("th", { has: venue })).toHaveAttribute("aria-sort", order);
    await expect(venue).toBeFocused();
  }
});
