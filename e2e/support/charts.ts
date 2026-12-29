import { expect, type Page } from "@playwright/test";
import * as margins from "../../publisher/web/explore/margins.js";
import { expectNoHorizontalOverflow } from "./page.ts";

/** The first series of one of the bar charts. */
export function readBars(page: Page, chart: string): Promise<(number | null)[]> {
  return page
    .locator(`[data-chart="${chart}"]`)
    .evaluate((canvas) => Chart.getChart(canvas).data.datasets[0].data);
}

/** The charts of goals (or goals for) and of xG (or goals against), one above the other. */
export type Panels = [first: string, second: string];

/**
 * Checks a pair of bar charts: each match has the same place in both, on one scale with
 * zero in the middle, and its bars show its margins, or its gaps from goals to xG.
 */
async function expectPanels(page: Page, charts: Panels, show: "margins" | "gaps"): Promise<void> {
  const drawn = await page.evaluate(
    (names) =>
      names.map((name) => {
        const chart = Chart.getChart(document.querySelector(`[data-chart="${name}"]`));
        const { min, max } = chart.scales.y;
        return {
          type: chart.config.type,
          scale: { min, max },
          years: chart.yearLabels as object[],
          centers: chart.getDatasetMeta(0).data.map((bar: any) => bar.x) as number[],
          bars: chart.data.datasets[0].data as (number | null)[],
          meetings: chart.meetings.map(({ goalsCovered, values }: any) => ({
            goalsCovered,
            values,
          })) as object[],
        };
      }),
    charts,
  );
  const panels = drawn.map(({ meetings, ...panel }, side) => {
    const gap = ({ goalsCovered, values }: any): number | null => {
      const { actual, expected } = values[side];
      return goalsCovered && actual !== null && expected !== null ? actual - expected : null;
    };
    const margin = side === 0 ? margins.goalMargin : margins.xgMargin;
    return { ...panel, matches: meetings.map(show === "gaps" ? gap : margin) };
  });
  const [first, second] = panels;
  expect.soft(second!.scale).toEqual(first!.scale);
  expect.soft(first!.scale.min).toBe(-first!.scale.max);
  expect.soft(first!.years.length).toBeGreaterThan(0);
  expect.soft(second!.years).toEqual(first!.years);
  expect.soft(second!.centers).toEqual(first!.centers.map((x) => expect.closeTo(x, 1)));
  for (const { type, bars, matches } of panels) {
    expect.soft(type).toBe("bar");
    expect.soft(bars.length).toBeGreaterThan(0);
    expect
      .soft(bars)
      .toEqual(matches.map((value) => (value === null ? null : expect.closeTo(value, 9))));
  }
  await expectNoHorizontalOverflow(page);
}

/** Checks the two charts of Margins. */
export function expectMarginPanels(page: Page, charts: Panels): Promise<void> {
  return expectPanels(page, charts, "margins");
}

/** Checks the two charts of Goals vs xG. */
export function expectGoalGapPanels(page: Page, charts: Panels): Promise<void> {
  return expectPanels(page, charts, "gaps");
}

/** Whether tiles are in one row, equally wide, and hold their text. */
export async function expectTilesInRow(page: Page, tiles: string): Promise<void> {
  const boxes = await page.locator(tiles).evaluateAll((elements) =>
    elements.map((tile) => {
      const { top, width } = tile.getBoundingClientRect();
      return { top, width, overflow: Math.max(0, tile.scrollWidth - tile.clientWidth) };
    }),
  );
  expect(boxes).toHaveLength(3);
  const { top, width } = boxes[0]!;
  const same = { top: expect.closeTo(top, 0), width: expect.closeTo(width, 0), overflow: 0 };
  expect.soft(boxes, `${tiles} are in three equal columns`).toEqual([same, same, same]);
}

/**
 * Checks the chart of points minus xPoints, and its tiles for all matches, home, and away,
 * against the matches that the chart holds.
 */
export async function expectPointsChart(page: Page, chart: string, tiles: string): Promise<void> {
  const canvas = page.locator(`[data-chart="${chart}"]`);
  const { matches, bars, ...drawn } = await canvas.evaluate((element) => {
    const drawnChart = Chart.getChart(element);
    const { config, data, meetings, scales } = drawnChart;
    const { min, max, ticks } = scales.y;
    const drawnBars = drawnChart.getDatasetMeta(0).data;
    return {
      type: config.type,
      series: data.datasets.length,
      axis: { min, max, labels: ticks.map((tick: any) => tick.label).join(" ") },
      bars: data.datasets[0].data as (number | null)[],
      matches: meetings.map(({ venue, points, xpoints }: any, index: number) => {
        const { backgroundColor } = drawnBars[index].options;
        const fill = backgroundColor instanceof CanvasPattern ? "striped" : backgroundColor;
        return { venue, points, xpoints: xpoints ?? null, fill };
      }) as { venue: string; points: number; xpoints: number | null; fill: string }[],
    };
  });
  expect.soft(drawn).toEqual({
    type: "bar",
    series: 1,
    axis: { min: -3, max: 3, labels: "−3 −2 −1 0 +1 +2 +3" },
  });
  expect(matches.length).toBeGreaterThan(0);
  expect
    .soft(bars)
    .toEqual(
      matches.map(({ points, xpoints }) =>
        xpoints === null ? null : expect.closeTo(points - xpoints, 8),
      ),
    );
  expect
    .soft(matches.map(({ fill }) => fill))
    .toEqual(matches.map(({ venue }) => (venue === "Home" ? "#1F6FA8" : "striped")));

  await expectTilesInRow(page, `${tiles} [data-points-tile]`);
  for (const venue of ["All", "Home", "Away"]) {
    const tile = page.locator(`${tiles} [data-points-tile="${venue}"]`);
    const played = matches.filter((match) => venue === "All" || match.venue === venue);
    const expected = played.flatMap(({ xpoints }) => xpoints ?? []);
    const total = (values: number[]) => values.reduce((sum, value) => sum + value, 0);
    const complete = expected.length === played.length;
    const xpoints = complete ? `${total(expected).toFixed(2)} xPoints` : "xPoints incomplete";
    await expect
      .soft(tile.locator("strong"))
      .toHaveText(
        played.length > 0
          ? `${total(played.map(({ points }) => points))} vs ${xpoints}`
          : "No meetings",
      );
    if (complete) await expect.soft(tile.locator(".note")).toHaveCount(0);
    else await expect.soft(tile).toContainText(`${expected.length} of ${played.length}`);
  }
  await expectNoHorizontalOverflow(page);

  await canvas.focus();
  await canvas.press("Home");
  for (const part of ["Points:", "xPoints:", "Points − xPoints:", " · "]) {
    await expect.soft(page.locator("[data-chart-status]")).toContainText(part);
  }
  await canvas.press("End");
  await canvas.press("Escape");
}

/** What the keyboard or the pointer inspects in a chart. */
export function readInspection(page: Page, canvas: string) {
  return page.locator(canvas).evaluate((element) => {
    const chart = Chart.getChart(element);
    const { left, right, top, bottom } = chart.chartArea;
    return {
      active: chart
        .getActiveElements()
        .map(({ datasetIndex, index }: any) => ({ datasetIndex, index })) as {
        datasetIndex: number;
        index: number;
      }[],
      /** How many points the tooltip describes. */
      tooltip: chart.tooltip.getActiveElements().length as number,
      /** What a screen reader hears. */
      status: document.querySelector("[data-chart-status]")!.textContent,
      /** Where the plot is in the canvas, which mustn't change when a tooltip opens. */
      area: { left, right, top, bottom },
    };
  });
}

/**
 * Focuses a chart and walks it with Home, ArrowRight, End, and Escape: a mark becomes
 * active, with an open tooltip and an announcement that contains some text, and Escape
 * clears all three.
 */
export async function expectKeyboardInspection(
  page: Page,
  canvas: string,
  announces: string,
): Promise<void> {
  await expect(page.locator(canvas)).toBeVisible();
  await page.locator(canvas).focus();
  const press = async (key: string) => {
    await page.keyboard.press(key);
    return readInspection(page, canvas);
  };
  const first = await press("Home");
  expect(first.active, `${canvas} after Home`).not.toEqual([]);
  expect(first.tooltip, `${canvas}'s tooltip after Home`).toBeGreaterThan(0);
  expect(first.status).not.toBe("");
  expect(first.status).toContain(announces);
  const second = await press("ArrowRight");
  expect(second.active, `${canvas} after ArrowRight`).not.toEqual([]);
  expect.soft(second.active[0]).not.toEqual(first.active[0]);
  const last = await press("End");
  expect(last.active, `${canvas} after End`).not.toEqual([]);
  expect.soft(last.active[0]).not.toEqual(first.active[0]);
  // Nothing is after the last mark, so ArrowRight must leave it active.
  const beyond = await press("ArrowRight");
  expect.soft(beyond.active[0], `${canvas} beyond its last mark`).toEqual(last.active[0]);
  expect.soft(beyond.status).toBe(last.status);
  expect.soft(await press("Escape")).toMatchObject({ active: [], tooltip: 0, status: "" });
}

export interface Spot {
  x: number;
  y: number;
}

/** Draws a chart again, and returns its text and its dashed lines, by where they are in it. */
export function recordDrawing(page: Page, canvas: string) {
  return page.locator(canvas).evaluate((element) => {
    const chart = Chart.getChart(element);
    const { ctx } = chart;
    const texts: { text: string; x: number; right: number }[] = [];
    const dashed: { from: Spot; to: Spot }[] = [];
    let path: { from: Spot; to: Spot }[] = [];
    let from = { x: NaN, y: NaN };
    const notes: Record<string, (...args: any[]) => void> = {
      beginPath: () => (path = []),
      moveTo: (x, y) => (from = { x, y }),
      lineTo: (x, y) => {
        path.push({ from, to: { x, y } });
        from = { x, y };
      },
      stroke: () => {
        if (ctx.getLineDash().length > 0) dashed.push(...path);
      },
      fillText: (text, x) => {
        // Measured in the font and the alignment that it's drawn in.
        const { actualBoundingBoxRight } = ctx.measureText(text);
        texts.push({ text, x, right: x + actualBoundingBoxRight });
      },
    };
    for (const [name, note] of Object.entries(notes)) {
      const original = ctx[name];
      ctx[name] = (...args: any[]) => {
        note(...args);
        return original.apply(ctx, args);
      };
    }
    try {
      chart.draw();
    } finally {
      for (const name of Object.keys(notes)) delete ctx[name];
    }
    return { texts, dashed };
  });
}
