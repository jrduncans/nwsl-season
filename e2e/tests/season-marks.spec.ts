import { visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

// The one rule for line charts with seasons along the x-axis: the season in progress is
// hollow with a dashed line into it, and finished seasons are solid.
test.describe("season charts mark the season in progress", () => {
  for (const { path, chart } of [
    { path: "explore/scoring-trend", chart: "trend" },
    { path: "explore/goal-distribution#distribution-bin=2", chart: "bin-trend" },
    { path: "explore/home-advantage", chart: "home-goals" },
    { path: "explore/home-advantage", chart: "home-points" },
    { path: "explore/season-by-season", chart: "team-history" },
    { path: "explore/parity", chart: "parity" },
  ]) {
    test(chart, async ({ openSite, page }) => {
      await visit(page, (await openSite(scenarios.teamHistory)) + path);
      const marks = await page.evaluate((name) => {
        const canvas = document.querySelector(`[data-chart="${name}"]`)!;
        const drawn = Chart.getChart(canvas);
        const panel = getComputedStyle(canvas.closest("[data-panel]")!)
          .getPropertyValue("--panel")
          .trim();
        const meta = drawn.getDatasetMeta(0);
        return meta.data.flatMap((point: any, index: number) =>
          drawn.data.datasets[0].data[index] === null
            ? []
            : [
                {
                  year: drawn.data.labels[index],
                  hollow: point.options.backgroundColor === panel,
                  dashed: meta.dataset.segments.some(
                    (segment: any) =>
                      segment.start < index &&
                      index <= segment.end &&
                      segment.style?.borderDash?.length > 0,
                  ),
                },
              ],
        ) as { year: string; hollow: boolean; dashed: boolean }[];
      }, chart);
      expect(marks.length).toBeGreaterThanOrEqual(2);
      expect(marks.at(-1)?.year).toBe("2026");
      expect(marks).toEqual(
        marks.map(({ year }) => ({ year, hollow: year === "2026", dashed: year === "2026" })),
      );
    });
  }
});
