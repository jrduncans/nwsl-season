import { expectKeyboardInspection } from "../support/charts.ts";
import { chooseOption, moveInPlace } from "../support/explore.ts";
import { visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { test } from "../support/test.ts";

// compare-teams.spec.ts covers Outlier plot and Scored vs allowed, which can pin a point.
test("the keyboard walks each chart's marks", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/scoring-trend`);
  for (const { path, chart, announces } of [
    { path: "explore/scoring-trend", chart: "trend", announces: "per match" },
    { path: "explore/home-advantage", chart: "home-goals", announces: "home minus away" },
    { path: "explore/home-advantage", chart: "home-points", announces: "home minus away" },
    { path: "explore/parity", chart: "parity", announces: "chance level" },
    { path: "explore#display=chart&season=2025", chart: "teams", announces: "played" },
    { path: "explore#display=gap&season=2025", chart: "team-gap", announces: "Gap:" },
    { path: "explore/match-by-match#season=2025", chart: "season-trend", announces: "" },
    { path: "explore/season-by-season", chart: "team-history", announces: "" },
  ]) {
    await test.step(chart, async () => {
      await moveInPlace(page, path);
      await expectKeyboardInspection(page, `[data-chart="${chart}"]`, announces);
    });
  }
});

test("the keyboard walks both of Goal distribution's charts", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/goal-distribution`);
  await expectKeyboardInspection(page, '[data-chart="distribution"]', "of 182 matches");
  await chooseOption(page, "[data-segmented=distribution-bin]", "2");
  await expectKeyboardInspection(page, '[data-chart="bin-trend"]', "2 goals");
});
