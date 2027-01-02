import type { Page } from "@playwright/test";
import { readInspection } from "../support/charts.ts";
import { expectNoHorizontalOverflow, mobile, settle, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const byMatch = "explore/match-by-match#season=2025";
const headToHead = "explore/head-to-head";

/** Every chart of single matches: bars, lines, and Head to head's bars. */
const charts = [
  { chart: "season-margin", path: `${byMatch}&smoothing=none&trend-view=difference` },
  { chart: "season-margin-xg", path: `${byMatch}&smoothing=none&trend-view=balance` },
  { chart: "season-passes", path: `${byMatch}&trend-view=passes` },
  { chart: "season-points-gap", path: `${byMatch}&smoothing=none&trend-view=points` },
  { chart: "season-trend", path: `${byMatch}&smoothing=5&trend-view=balance` },
  { chart: "season-trend-xg", path: `${byMatch}&smoothing=5&trend-view=compare` },
  { chart: "season-trend", path: `${byMatch}&trend-view=relative` },
  { chart: "head-to-head", path: headToHead },
  { chart: "head-to-head-xg", path: `${headToHead}#h2h-series=both` },
];

const canvasOf = (page: Page, chart: string) => page.locator(`[data-chart="${chart}"]`);

/** Where a match is in a chart, and the address of its page. */
async function readMatch(page: Page, chart: string, index: number) {
  const canvas = canvasOf(page, chart);
  await canvas.scrollIntoViewIfNeeded();
  return canvas.evaluate((element, at) => {
    const drawn = Chart.getChart(element);
    const { top, bottom } = drawn.chartArea;
    const x: number = drawn.getDatasetMeta(0).data[at].x;
    const { path } = drawn.pageMatches()[at];
    return { position: { x, y: (top + bottom) / 2 }, path: path as string };
  }, index);
}

const footer = (page: Page, chart: string) =>
  canvasOf(page, chart).evaluate(
    (element) => Chart.getChart(element).tooltip.footer.join(" ") as string,
  );

async function expectMatchPage(page: Page, path: string): Promise<void> {
  expect(path).toMatch(/^\/seasons\/\d{4}\/regular-season\/matches\/[\w-]+$/);
  await page.waitForURL((url) => url.pathname === path);
  await expect(page.locator("h1").first()).toBeVisible();
}

test("a click opens a match's page, and Back returns to the chart", async ({ openSite, page }) => {
  const site = await openSite(scenarios.seasonTrend);
  for (const { chart, path } of charts) {
    await test.step(`${chart}, ${path}`, async () => {
      await visit(page, site + path);
      const address = page.url();
      const match = await readMatch(page, chart, 2);
      const canvas = canvasOf(page, chart);
      await canvas.hover({ position: match.position });
      await expect.poll(() => footer(page, chart)).toBe("Click for match page");
      await expect(canvas).toHaveCSS("cursor", "pointer");
      await canvas.click({ position: match.position });
      await expectMatchPage(page, match.path);
      await page.goBack();
      // Leaving while Explore still loads would cancel its requests.
      await settle(page);
      expect(page.url()).toBe(address);
      await expect(canvas).toBeVisible();
    });
  }
});

test("a click outside the plot opens nothing", async ({ openSite, page }) => {
  await visit(page, (await openSite(scenarios.seasonTrend)) + charts[0]!.path);
  const { chart } = charts[0]!;
  const { position } = await readMatch(page, chart, 2);
  const address = page.url();
  await canvasOf(page, chart).hover({ position });
  await canvasOf(page, chart).click({ position: { x: 5, y: position.y } });
  await page.waitForTimeout(200);
  expect(page.url()).toBe(address);
});

test("a tap shows a match, and a second one opens its page", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile, touch: true });
  const site = await openSite(scenarios.seasonTrend);
  for (const { chart, path } of charts) {
    await test.step(`${chart}, ${path}`, async () => {
      await visit(page, site + path);
      const address = page.url();
      const canvas = canvasOf(page, chart);
      // A tap on another match moves the details to it.
      for (const index of [0, 2]) {
        const { position } = await readMatch(page, chart, index);
        await canvas.tap({ position });
        const inspected = async () =>
          (await readInspection(page, `[data-chart="${chart}"]`)).active[0]?.index;
        await expect.poll(inspected).toBe(index);
        await expect.poll(() => footer(page, chart)).toBe("Tap again for match page");
        expect(page.url()).toBe(address);
      }
      await expectNoHorizontalOverflow(page);
      const match = await readMatch(page, chart, 2);
      await canvas.tap({ position: match.position });
      await expectMatchPage(page, match.path);
    });
  }
});

test("Enter opens the match that the keyboard inspects", async ({ openSite, page }) => {
  const site = await openSite(scenarios.seasonTrend);
  for (const { chart, path } of charts) {
    await test.step(`${chart}, ${path}`, async () => {
      await visit(page, site + path);
      const match = await readMatch(page, chart, 1);
      const canvas = canvasOf(page, chart);
      await canvas.focus();
      await canvas.press("Home");
      await canvas.press("ArrowRight");
      expect(await footer(page, chart)).toBe("Enter for match page");
      await canvas.press("Enter");
      await expectMatchPage(page, match.path);
    });
  }
});

test("the tables link each match, with and without JavaScript", async ({ newPage, openSite }) => {
  const site = await openSite(scenarios.seasonTrend);
  for (const noScript of [false, true]) {
    for (const { path, table } of [
      { path: "explore/match-by-match", table: "trend" },
      { path: headToHead, table: "h2h" },
    ]) {
      await test.step(`${path}, ${noScript ? "without" : "with"} JavaScript`, async () => {
        const page = await newPage({ noScript });
        await visit(page, site + path);
        await page.locator(`[data-${table}-values] summary`).click();
        const matches = page.locator(`[data-${table}-rows] tr`);
        const links = matches.locator("a");
        expect(await links.count()).toBe(await matches.count());
        const link = links.first();
        await expect(link).toHaveText(/^\d+–\d+$/);
        const address = (await link.getAttribute("href"))!;
        await link.click();
        await expectMatchPage(page, address);
      });
    }
  }
});
