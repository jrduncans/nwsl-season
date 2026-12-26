import type { Page } from "@playwright/test";
import { chooseOption, expectAddress, exploreTabs, readChoices } from "../support/explore.ts";
import { expectInPlace, matchList, settle, visit } from "../support/page.ts";
import { gotham, portland, scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** What each control shows: its value, or for a checkbox whether it's checked. */
function readValues(page: Page, selectors: string[]): Promise<Record<string, string>> {
  return page.evaluate(
    (all) =>
      Object.fromEntries(
        all.map((selector) => {
          const control = document.querySelector<HTMLInputElement>(selector);
          if (!control) return [selector, "<missing>"];
          if (control.tagName === "FIELDSET") {
            return [
              selector,
              control.querySelector<HTMLInputElement>("input:checked")?.value ?? "",
            ];
          }
          return [selector, control.type === "checkbox" ? String(control.checked) : control.value];
        }),
      ),
    selectors,
  );
}

/** Whether each of Scored vs allowed's series, goals and then xG, is shown. */
function readQuadrantSeries(page: Page): Promise<boolean[]> {
  return page.locator('[data-chart="team-quadrant"]').evaluate((canvas) => {
    const chart = Chart.getChart(canvas);
    return chart.data.datasets.map((_: unknown, index: number) => chart.isDatasetVisible(index));
  });
}

interface Step {
  control: string;
  value: string;
  /** The address once it's chosen: its path, and its choices after `#`. */
  path: string;
  choices: string;
  /** Which of Scored vs allowed's series are then shown. */
  series?: boolean[];
}

const teamSeasons = {
  measure: "[data-segmented=team-seasons-measure]",
  rankBy: "[data-segmented=team-seasons-rank-by]",
};
const quadrant = {
  season: "[data-team-season]",
  units: "[data-panel=teams] [data-segmented=units]",
  data: "[data-segmented=quadrant-data]",
};
const rankings = {
  season: "[data-team-rankings-controls] [name=season]",
  team: "[data-team-rankings-controls] [name=team]",
  units: "[data-panel=team-rankings] [data-segmented=units]",
};
const history = {
  team: "[data-history-team]",
  measure: "[data-panel=team-history] [data-segmented=measure]",
  series: "[data-panel=team-history] [data-segmented=series]",
  context: "[data-history-context]",
};
const trend = {
  season: "[data-trend-season]",
  team: "[data-trend-team]",
  view: "[data-trend-view]",
  smoothing: "[data-trend-smoothing]",
  average: "[data-trend-average-series]",
  reference: "[data-trend-reference]",
};

const roundTrips: {
  name: string;
  scenario: string;
  path: string;
  controls: Record<string, string>;
  steps: Step[];
}[] = [
  {
    name: "Team-seasons",
    scenario: scenarios.teamHistory,
    path: "explore/team-seasons",
    controls: teamSeasons,
    steps: [
      {
        control: teamSeasons.measure,
        value: "for",
        path: "/explore/team-seasons",
        choices: "team-seasons-measure=for",
      },
      {
        control: teamSeasons.rankBy,
        value: "expected",
        path: "/explore/team-seasons",
        choices: "team-seasons-measure=for&team-seasons-rank-by=expected",
      },
      {
        control: teamSeasons.measure,
        value: "points",
        path: "/explore/team-seasons",
        choices: "team-seasons-rank-by=expected",
      },
    ],
  },
  {
    name: "Scored vs allowed",
    scenario: scenarios.seasonTrend,
    path: "explore#display=quadrant",
    controls: quadrant,
    steps: [
      {
        control: quadrant.season,
        value: "2025",
        path: "/explore/2025",
        choices: "display=quadrant",
      },
      {
        control: quadrant.units,
        value: "total",
        path: "/explore/2025",
        choices: "display=quadrant&units=total",
      },
      {
        control: quadrant.data,
        value: "both",
        path: "/explore/2025",
        choices: "display=quadrant&units=total&quadrant-data=both",
        series: [true, true],
      },
      {
        control: quadrant.data,
        value: "xg",
        path: "/explore/2025",
        choices: "display=quadrant&units=total&quadrant-data=xg",
        series: [false, true],
      },
    ],
  },
  {
    name: "Rankings",
    scenario: scenarios.seasonTrend,
    path: "explore/rankings",
    controls: rankings,
    steps: [
      {
        control: rankings.season,
        value: "2025",
        path: "/explore/rankings/portland-thorns",
        choices: "season=2025",
      },
      {
        control: rankings.team,
        value: gotham,
        path: "/explore/rankings/gotham-fc",
        choices: "season=2025",
      },
      {
        control: rankings.units,
        value: "total",
        path: "/explore/rankings/gotham-fc",
        choices: "season=2025&units=total",
      },
      {
        control: rankings.team,
        value: portland,
        path: "/explore/rankings/portland-thorns",
        choices: "season=2025&units=total",
      },
    ],
  },
  {
    name: "Season by season",
    scenario: scenarios.teamHistory,
    path: "explore/season-by-season",
    controls: history,
    steps: [
      {
        control: history.team,
        value: gotham,
        path: "/explore/season-by-season/gotham-fc",
        choices: "",
      },
      {
        control: history.measure,
        value: "points",
        path: "/explore/season-by-season/gotham-fc",
        choices: "measure=points",
      },
      {
        control: history.series,
        value: "xg",
        path: "/explore/season-by-season/gotham-fc",
        choices: "measure=points&series=xg",
      },
      {
        control: history.measure,
        value: "for",
        path: "/explore/season-by-season/gotham-fc",
        choices: "measure=for&series=xg",
      },
    ],
  },
  {
    name: "Match by match",
    scenario: scenarios.seasonTrend,
    path: "explore/match-by-match",
    controls: trend,
    steps: [
      {
        control: trend.season,
        value: "2025",
        path: "/explore/match-by-match/portland-thorns/2025",
        choices: "",
      },
      {
        control: trend.team,
        value: gotham,
        path: "/explore/match-by-match/gotham-fc/2025",
        choices: "",
      },
      {
        control: trend.smoothing,
        value: "10",
        path: "/explore/match-by-match/gotham-fc/2025",
        choices: "smoothing=10",
      },
      {
        control: trend.smoothing,
        value: "none",
        path: "/explore/match-by-match/gotham-fc/2025",
        choices: "smoothing=none",
      },
      {
        control: trend.view,
        value: "relative",
        path: "/explore/match-by-match/gotham-fc/2025",
        choices: "smoothing=none&trend-view=relative",
      },
      {
        control: trend.average,
        value: "points",
        path: "/explore/match-by-match/gotham-fc/2025",
        choices: "smoothing=none&trend-view=relative&average-series=points",
      },
      {
        control: trend.reference,
        value: "best",
        path: "/explore/match-by-match/gotham-fc/2025",
        choices: "smoothing=none&trend-view=relative&average-series=points&average-reference=best",
      },
    ],
  },
];

test.describe("Back, Forward, and a shared address show the same choices", () => {
  for (const { name, scenario, path, controls, steps } of roundTrips) {
    test(name, async ({ newPage, openSite, page }) => {
      await visit(page, (await openSite(scenario)) + path);
      const read = async (from = page) => ({
        url: from.url(),
        values: await readValues(from, Object.values(controls)),
      });
      const entries = [await read()];
      for (const step of steps) {
        await chooseOption(page, step.control, step.value);
        expectAddress(page, step.path, step.choices);
        const entry = await read();
        expect(entry.values[step.control]).toBe(step.value);
        expect(entry.url).not.toBe(entries.at(-1)!.url);
        if (step.series) expect.soft(await readQuadrantSeries(page)).toEqual(step.series);
        entries.push(entry);
      }

      for (let index = entries.length - 2; index >= 0; index--) {
        await page.goBack();
        await expect.soft.poll(() => read(), `Back to step ${index}`).toEqual(entries[index]);
      }
      for (let index = 1; index < entries.length; index++) {
        await page.goForward();
        await expect.soft.poll(() => read(), `Forward to step ${index}`).toEqual(entries[index]);
      }

      // Another page has no history entry to restore from.
      const shared = await newPage();
      await visit(shared, page.url());
      expect(await read(shared)).toEqual(entries.at(-1));
    });
  }
});

test("switching views requests only the match list, and sets each view's title", async ({
  openSite,
  page,
}) => {
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, `${site}explore#display=chart`);
  // The titles that the views' own pages have, read before requests are watched.
  const titles = new Map<string, string>();
  for (const { path } of exploreTabs) {
    const html = await (await fetch(site + path)).text();
    titles.set(
      path,
      await page.evaluate((text) => new DOMParser().parseFromString(text, "text/html").title, html),
    );
  }

  await expectInPlace(
    page,
    async () => {
      for (const { group, tab, path } of exploreTabs) {
        await test.step(tab, async () => {
          await page.locator(".explore-views").getByText(group, { exact: true }).click();
          await page
            .locator(".explore-subviews:not([hidden])")
            .getByText(tab, { exact: true })
            .click();
          await settle(page);
          const [pathname, choice] = path.split("#");
          expect.soft(new URL(page.url()).pathname).toBe(`/${pathname}`);
          const display = new URLSearchParams(choice).get("display");
          if (display) expect.soft((await readChoices(page)).get("display")).toBe(display);
          await expect.soft(page).toHaveTitle(titles.get(path)!);
        });
      }
    },
    { loads: [matchList] },
  );
});

test("Back and Forward restore Compare teams' displays", async ({ openSite, page }) => {
  const plots = {
    chart: "[data-team-plot]",
    gap: "[data-team-gap-plot]",
    scatter: "[data-team-scatter-plot]",
    quadrant: "[data-team-quadrant-plot]",
    table: "[data-team-table]",
  };
  const order = ["chart", "gap", "scatter", "quadrant", "table"] as const;
  const expectDisplay = async (display: (typeof order)[number]) => {
    await expect.poll(async () => (await readChoices(page)).get("display")).toBe(display);
    const current = page.locator("[data-team-display][aria-current=page]").first();
    await expect.soft(current).toHaveAttribute("data-team-display", display);
    await expect.soft(current).toBeVisible();
    for (const [name, plot] of Object.entries(plots)) {
      await expect
        .soft(page.locator(`[data-team-results] ${plot}`).first(), `the ${name} plot`)
        .toBeVisible({ visible: name === display });
    }
  };

  await visit(page, `${await openSite(scenarios.seasonTrend)}explore#display=chart&season=2025`);
  await expectInPlace(page, async () => {
    await expectDisplay("chart");
    for (const display of order.slice(1)) {
      await page.locator(`.explore-subviews:not([hidden]) [data-team-display=${display}]`).click();
      await expectDisplay(display);
    }
    for (const display of order.slice(0, -1).toReversed()) {
      await page.goBack();
      await expectDisplay(display);
    }
    for (const display of order.slice(1)) {
      await page.goForward();
      await expectDisplay(display);
    }
  });
});

test("without script, each path shows its default", async ({ newPage, openSite }) => {
  const page = await newPage({ noScript: true });
  const site = await openSite(scenarios.seasonTrend);

  await visit(page, `${site}explore/2025`);
  await expect.soft(page.locator("[data-team-season]")).toHaveValue("2025");
  await expect.soft(page).toHaveTitle(/^2025 NWSL/);

  await visit(page, `${site}explore/season-by-season`);
  await page.locator("details[data-history-values] > summary").click();
  const seasons = page.locator("[data-team-history-rows] tr th");
  await expect.soft(seasons).toHaveText(["2026", "2025"]);
  await expect.soft(seasons.first()).toBeVisible();

  await visit(page, `${site}explore/parity`);
  const strip = page.locator("[data-parity-strip-title]");
  await expect.soft(strip).toHaveText("Teams in 2025");
  await expect.soft(strip).toBeVisible();
  const teams = page.locator(".explore-parity-list li");
  await expect.soft(teams).toHaveCount(14);
  await expect.soft(teams.first()).toBeVisible();
  // The site ignores a query, so no control may submit one.
  await expect(page.locator("form button[type=submit]")).toHaveCount(0);
});
