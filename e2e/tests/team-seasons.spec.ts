import type { Page } from "@playwright/test";
import { chooseOption, readChoices, reload } from "../support/explore.ts";
import {
  expectInPlace,
  matchList,
  expectNoHorizontalOverflow,
  mobile,
  viewports,
  visit,
} from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/team-seasons";
const measureControl = "[data-segmented=team-seasons-measure]";
const rankByControl = "[data-segmented=team-seasons-rank-by]";
const displayControl = "[data-segmented=team-seasons-display]";
const scatter = '[data-chart="team-seasons-scatter"]';

/** A team's season in the data that Explore loads. */
interface TeamSeason {
  id: string;
  season: string;
  logo: string;
  active: boolean;
  /** One for each of `measures`, by its `index`. */
  values: {
    eligible: boolean;
    actual: number;
    expected: number | null;
    /** By actual, expected, and gap. */
    ranks: (number | null)[];
  }[];
}

const measures = [
  { measure: "points", index: 3, actual: "Points", expected: "Expected points" },
  { measure: "for", index: 0, actual: "Goals scored", expected: "Expected goals scored" },
  { measure: "against", index: 1, actual: "Goals allowed", expected: "Expected goals allowed" },
  {
    measure: "difference",
    index: 2,
    actual: "Goal differential",
    expected: "Expected goal differential",
  },
];

/** Reads the data that the page loaded, without a request that the page would make. */
async function loadTeamSeasons(page: Page): Promise<TeamSeason[]> {
  const address = await page.evaluate(() =>
    performance
      .getEntriesByType("resource")
      .map((entry) => entry.name)
      .find((name) => /\/explore\/data\/common\./.test(name)),
  );
  const response = await fetch(address!);
  const { teamSeasons } = (await response.json()) as { teamSeasons: { all: TeamSeason[] } };
  return teamSeasons.all;
}

/** The measures of who led, which have no expected value. */
const leadMeasures = [
  { measure: "won-from-behind", index: 4, label: "Points won from behind" },
  { measure: "dropped-from-ahead", index: 5, label: "Points dropped from ahead" },
];

/** The ranking's bars, each with its row in the table. */
function readRanking(page: Page, valueColumn: number) {
  return page.evaluate((column) => {
    const rows = [...document.querySelectorAll<HTMLElement>("[data-team-seasons-rows] tr")];
    return [...document.querySelectorAll<HTMLElement>("[data-team-seasons-row]")].map((bar) => {
      const { teamId: id, season } = bar.dataset;
      const row = rows.find(({ dataset }) => dataset.teamId === id && dataset.season === season);
      const logo = bar.querySelector("img");
      return {
        id,
        season,
        rank: row?.children[0]?.textContent,
        value: bar.querySelector("strong")?.textContent,
        tableValue: row?.children[column]?.textContent,
        logo: logo?.getAttribute("src"),
        logoAlt: logo?.getAttribute("alt"),
        tableLogo: row?.querySelector("img")?.getAttribute("src"),
      };
    });
  }, valueColumn);
}

test("the ranking and its table, for each measure and order", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  const title = page.locator("[data-team-seasons-title]");
  const table = page.locator("[data-team-seasons-values]");
  const penalties = page.locator("[data-team-seasons-penalties]");
  const teamSeasons = await loadTeamSeasons(page);

  await expectInPlace(page, async () => {
    await test.step("the default", async () => {
      await expect(table).not.toHaveAttribute("open");
      await expect(page.locator("[data-team-seasons-summary]")).toHaveText(
        "Table: all 102 team-seasons",
      );
      await expect(
        page.locator("[data-team-seasons-bars] a, [data-team-seasons-rows] a"),
      ).toHaveCount(0);
      await expect(penalties).toBeHidden();
      const chart = await page.locator("[data-team-seasons-chart]").boundingBox();
      expect(chart!.height).toBeLessThanOrEqual(1500);
    });

    for (const { measure, index, actual, expected } of measures) {
      const headings = { actual, expected, gap: `${actual} compared with expected,` };
      for (const [order, [by, heading]] of Object.entries(headings).entries()) {
        await test.step(`${measure}, by ${by}`, async () => {
          await chooseOption(page, measureControl, measure);
          await chooseOption(page, rankByControl, by);
          const choices = await readChoices(page);
          expect(choices.get("team-seasons-measure") ?? "points").toBe(measure);
          expect(choices.get("team-seasons-rank-by") ?? "actual").toBe(by);
          await expect(title).toHaveText(`${heading} per match, since 2016`);
          await expect(page.locator("[data-team-seasons-chart]")).toHaveAttribute(
            "aria-label",
            `${heading} per match, since 2016, ranked ${by} values with comparisons`,
          );

          const ranking = await readRanking(page, 4 + order);
          expect(ranking).toHaveLength(20);
          expect(ranking).toEqual(
            ranking.map(({ id, season, value }) => {
              const record = teamSeasons.find((row) => row.id === id && row.season === season)!;
              return {
                id,
                season,
                rank: String(record.values[index]!.ranks[order]),
                value,
                tableValue: value,
                logo: record.logo,
                logoAlt: "",
                tableLogo: record.logo,
              };
            }),
          );
          await expectNoHorizontalOverflow(page);
        });
      }
    }

    await test.step("Back and Forward restore the measure and the order", async () => {
      const chosen = (control: string) => page.locator(`${control} input:checked`);
      await chooseOption(page, measureControl, "for");
      await chooseOption(page, rankByControl, "expected");
      await page.goBack();
      await expect(chosen(rankByControl)).toHaveValue("gap");
      await page.goBack();
      await expect(chosen(measureControl)).toHaveValue("difference");
      await page.goForward();
      await expect(chosen(measureControl)).toHaveValue("for");
      await page.goForward();
      await expect(chosen(rankByControl)).toHaveValue("expected");
    });

    await test.step("without penalties, which points don't have", async () => {
      await penalties.check();
      await expect(title).toHaveText("Expected non-penalty goals scored per match, since 2016");
      await expect(page.locator("[data-team-seasons-points-note]")).toBeHidden();
      await chooseOption(page, measureControl, "points");
      expect((await readChoices(page)).has("penalties")).toBe(false);
      await expect(page.locator("[data-team-seasons-missing]")).toContainText(
        "team-seasons have xPoints incomplete",
      );
    });

    await test.step("the gap between the bars opens the table, which sorts", async () => {
      await page.locator("[data-team-seasons-break] button").press("Enter");
      await expect(table).toHaveAttribute("open");
      await expect(page.locator("[data-team-seasons-table]")).toBeFocused();
      for (const column of ["rank", "team", "season", "played", "actual", "expected", "gap"]) {
        await page.locator(`[data-team-seasons-sort="${column}"]`).click();
        expect((await readChoices(page)).get("team-seasons-sort")).toBe(column);
        await expect(table).toHaveAttribute("open");
        await expect(page.locator("[data-team-seasons-rows] tr").last()).toContainText(
          "xPoints incomplete",
        );
      }
      await expectNoHorizontalOverflow(page);
    });
  });
});

for (const viewport of viewports) {
  test(`points won from behind and dropped from ahead, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.teamHistory);
    await visit(page, `${site}${path}#team-seasons-measure=for&team-seasons-rank-by=gap`);
    const teamSeasons = await loadTeamSeasons(page);
    await expectInPlace(page, async () => {
      for (const { measure, index, label } of leadMeasures) {
        await test.step(measure, async () => {
          await chooseOption(page, measureControl, measure);
          // The choices that need expected values are hidden, and the link leaves them out.
          expect(new URL(page.url()).hash).toBe(`#team-seasons-measure=${measure}`);
          for (const control of [rankByControl, displayControl, "[data-team-seasons-penalties]"]) {
            await expect(page.locator(control)).toBeHidden();
          }
          await expect(page.locator("[data-team-seasons-title]")).toHaveText(
            `${label} per match, since 2016`,
          );
          await expect(page.locator("[data-team-seasons-lead-help]")).toBeVisible();
          await expect(page.locator("[data-team-seasons-missing]")).toContainText(
            "team-seasons have shots incomplete and are not ranked",
          );

          const value = (season: TeamSeason) => season.values[index]!.actual;
          const ranked = teamSeasons.filter(({ values }) => values[index]!.ranks[0]);
          const numbers = ranked.map(value).toSorted((a, b) => a - b);
          if (measure === "won-from-behind") numbers.reverse();
          expect(new Set(numbers).size).toBeGreaterThan(5);
          const ranking = await readRanking(page, 4);
          expect(ranking.map((bar) => bar.value)).toEqual(
            [...numbers.slice(0, 10), ...numbers.slice(-10)].map((number) => number.toFixed(2)),
          );
          for (const { rank, value: shown, tableValue, id, season } of ranking) {
            const record = teamSeasons.find((row) => row.id === id && row.season === season)!;
            expect.soft(rank).toBe(String(record.values[index]!.ranks[0]));
            expect.soft(tableValue).toBe(shown);
          }
          await expectNoHorizontalOverflow(page);
        });
      }

      await test.step("the table has no expected values", async () => {
        await page.locator("[data-team-seasons-summary]").click();
        const headings = page.locator("[data-team-seasons-table] th[scope=col]");
        await expect(headings.filter({ visible: true })).toHaveText([
          "Rank",
          "Team",
          "Season",
          "Matches",
          "Per match",
        ]);
        await expect(
          page.locator("[data-team-seasons-rows] tr").first().locator("> *"),
        ).toHaveCount(5);
        await page.locator("[data-team-seasons-sort=actual]").click();
        expect((await readChoices(page)).get("team-seasons-sort")).toBe("actual");
        await expectNoHorizontalOverflow(page);
      });

      await test.step("another measure has the earlier choices", async () => {
        await chooseOption(page, measureControl, "against");
        await expect(page.locator(`${rankByControl} input:checked`)).toHaveValue("gap");
        await expect(page.locator(displayControl)).toBeVisible();
        await expect(page.locator("[data-team-seasons-lead-help]")).toBeHidden();
        await page.locator("[data-team-seasons-sort=gap]").click();
        await chooseOption(page, measureControl, "won-from-behind");
        await expect(page.locator("th:has([data-team-seasons-sort=rank])")).toHaveAttribute(
          "aria-sort",
          "ascending",
        );
      });
    });
  });
}

for (const viewport of viewports) {
  test(`a team-season leads to its comebacks and leads, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const measure = "team-seasons-measure=won-from-behind";
    // The first link's matches load after the click, and the heading waits for them.
    await page.route("**/explore/data/matches.*.json", async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 500));
      await route.continue();
    });
    await visit(page, `${await openSite(scenarios.teamHistory)}${path}#${measure}`);
    const address = page.url();
    const expectSeason = async (name: string, season: string) => {
      await expect(page.locator("[data-trend-team-name]")).toHaveText(name);
      await expect(page.locator("[data-trend-season]")).toHaveValue(season);
      await expect(page.locator('[data-chart="season-comebacks"]')).toBeVisible();
      await expect(page.locator("[data-panel=season-trend] h2").first()).toBeFocused();
      expect(await page.evaluate(() => window.scrollY)).toBe(0);
      await expectNoHorizontalOverflow(page);
    };
    await expectInPlace(
      page,
      async () => {
        const bar = page.locator("[data-team-seasons-row]").last();
        const season = (await bar.getAttribute("data-season"))!;
        const name = await bar.locator(".team-name").innerText();
        await bar.locator("a").click();
        await expectSeason(name, season);
        await page.goBack();
        await expect(page).toHaveURL(address);

        await page.locator("[data-team-seasons-summary]").click();
        const row = page.locator("[data-team-seasons-rows] tr").nth(30);
        const other = (await row.getAttribute("data-season"))!;
        const link = row.locator("a");
        await expect(link).toHaveAccessibleName(`${await link.innerText()}, ${other}`);
        const team = await link.innerText();
        await link.click();
        await expectSeason(team, other);
      },
      { loads: [matchList] },
    );
  });
}

test("a link to a scatter plot of who led shows the ranking", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const choices = "team-seasons-measure=dropped-from-ahead&team-seasons-display=scatter";
  await visit(page, `${await openSite(scenarios.teamHistory)}${path}#${choices}`);
  await expect(page.locator("[data-team-seasons-chart]")).toBeVisible();
  await expect(page.locator(scatter)).toBeHidden();
  await chooseOption(page, measureControl, "points");
  await expect(page.locator(scatter)).toBeVisible();
});

test("team-seasons without script", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile, noScript: true });
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  await expect(page.locator("[data-team-seasons-values]")).not.toHaveAttribute("open");
  await expect(
    page.locator(
      "[data-team-seasons-break] button, [data-team-seasons-bars] a, [data-team-seasons-rows] a",
    ),
  ).toHaveCount(0);
  await expect(page.locator("[data-team-seasons-row] img")).toHaveCount(20);
  await expect(page.locator("[data-team-seasons-rows] img")).toHaveCount(102);
  await expect(page.locator("[data-team-seasons-points-note]")).toBeHidden();
  await expect(page.locator("[data-team-seasons-penalties]")).toBeHidden();
  await expectNoHorizontalOverflow(page);
});

for (const noScript of [false, true]) {
  const name = `one season shows every team${noScript ? ", without script" : ""}`;
  test(name, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport: mobile, noScript });
    await visit(page, (await openSite(scenarios.oneSeason)) + path);
    await expect(page.locator("[data-team-seasons-row]")).toHaveCount(14);
    await expect(page.locator("[data-team-seasons-high]")).toBeVisible();
    await expect(page.locator("[data-team-seasons-low]")).toBeVisible();
    await expect(page.locator("[data-team-seasons-break]")).toBeHidden();
    await expectNoHorizontalOverflow(page);
  });
}

test("a season that has just started isn't ranked", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, (await openSite(scenarios.early)) + path);
  await expect(page.locator("[data-team-seasons-rows] tr")).toHaveCount(86);
  await chooseOption(page, measureControl, "against");
  await chooseOption(page, rankByControl, "gap");
  await expect(page.locator('[data-team-seasons-rows] tr[data-season="2026"]')).toHaveCount(0);
});

interface Axis {
  min: number;
  max: number;
  title: string;
}

interface ScatterPlot {
  x: Axis;
  y: Axis;
  points: { id: string; season: string; x: number; y: number; hollow: boolean }[];
}

function readScatter(page: Page): Promise<ScatterPlot> {
  return page.locator(scatter).evaluate((canvas) => {
    const chart = Chart.getChart(canvas);
    const { x, y } = chart.scales;
    const marks = chart.getDatasetMeta(0).data;
    return {
      x: { min: x.min, max: x.max, title: chart.options.scales.x.title.text },
      y: { min: y.min, max: y.max, title: chart.options.scales.y.title.text },
      points: chart.data.datasets[0].data.map((point: any, index: number) => {
        const { id, season } = chart.teamRows[index];
        const { backgroundColor, borderColor } = marks[index].options;
        const hollow = backgroundColor !== borderColor;
        return { id, season, x: point.x, y: point.y, hollow };
      }),
    };
  });
}

/** Finds team-seasons that the scatter plot draws in the same place. */
function findOverlap(page: Page) {
  return page.locator(scatter).evaluate((canvas) => {
    const marks: { x: number; y: number }[] = Chart.getChart(canvas).getDatasetMeta(0).data;
    const near = (mark: { x: number; y: number }) =>
      marks.filter(({ x, y }) => Math.hypot(x - mark.x, y - mark.y) <= 0.25);
    const index = marks.findIndex((mark) => near(mark).length > 1);
    if (index < 0) throw new Error("no team-seasons overlap");
    const { x, y } = marks[index]!;
    return { index, count: near(marks[index]!).length, position: { x, y } };
  });
}

for (const viewport of viewports) {
  const touch = viewport === mobile;

  test(`the scatter plot, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport, touch });
    await visit(page, `${await openSite(scenarios.teamHistory)}${path}#team-seasons-rank-by=gap`);
    const canvas = page.locator(scatter);
    const selection = page.locator("[data-team-seasons-identification]");
    const teamSeasons = await loadTeamSeasons(page);

    await expectInPlace(page, async () => {
      await chooseOption(page, displayControl, "scatter");
      await expect(page.locator(rankByControl)).toBeHidden();
      await expect(page.locator("[data-team-seasons-values]")).not.toHaveAttribute("open");
      await expect(selection).toBeHidden();

      for (const { measure, index } of measures) {
        await test.step(`${measure} match the data`, async () => {
          await chooseOption(page, measureControl, measure);
          const { x, y, points } = await readScatter(page);
          expect(x.title).toContain("(expected)");
          expect(y.title).toContain("(actual)");
          expect([x.min, x.max]).toEqual([y.min, y.max]);
          if (measure === "points") expect([x.min, x.max]).toEqual([0, 3]);

          const byTeamSeason = (a: TeamSeason | (typeof points)[0], b: typeof a) =>
            a.id.localeCompare(b.id) || a.season.localeCompare(b.season);
          const plotted = teamSeasons
            .filter(({ values }) => values[index]!.eligible && values[index]!.expected !== null)
            .toSorted(byTeamSeason);
          expect(points.toSorted(byTeamSeason)).toEqual(
            plotted.map(({ id, season, active, values }) => ({
              id,
              season,
              x: values[index]!.expected,
              y: values[index]!.actual,
              hollow: active,
            })),
          );
          expect(points.some(({ hollow }) => hollow)).toBe(true);
          await expect(page.locator("[data-team-seasons-missing]")).toContainText(
            "cannot be plotted",
          );
          await expectNoHorizontalOverflow(page);
        });
      }

      await page.locator("[data-team-seasons-penalties]").check();
      expect((await readScatter(page)).x.title).toBe("npxGD per match (expected)");
      await chooseOption(page, measureControl, "points");

      const overlap = await findOverlap(page);
      const found = `${overlap.count} team-seasons at this point`;
      await test.step("the keyboard identifies team-seasons in the same place", async () => {
        await canvas.focus();
        await canvas.press("Home");
        for (let i = 0; i < overlap.index; i++) await canvas.press("ArrowRight");
        await expect(page.locator("[data-team-seasons-scatter-hint]")).toBeVisible();
        await canvas.press("Enter");
        await expect(selection).toContainText(found);
        await expect(selection.locator("img")).toHaveCount(overlap.count);
        await expect(selection).toContainText("Actual");
        await expect(canvas).toHaveAttribute("aria-label", /Actual: .*Expected: .*Gap:/);
        expect((await readChoices(page)).has("team-season")).toBe(false);
        await canvas.press("Escape");
        await expect(selection).toBeHidden();
      });

      await test.step(`${touch ? "a tap" : "a click"} identifies them too`, async () => {
        if (touch) await canvas.tap({ position: overlap.position });
        else await canvas.click({ position: overlap.position });
        await expect(selection).toContainText(found);
      });

      await test.step("history keeps the display, and not the identification", async () => {
        await chooseOption(page, displayControl, "ranking");
        expect((await readChoices(page)).has("team-seasons-display")).toBe(false);
        await expect(page.locator(`${rankByControl} input:checked`)).toHaveValue("gap");
        await page.goBack();
        await expect(canvas).toBeVisible();
        await expect(selection).toBeHidden();
        await page.goForward();
        await expect(canvas).toBeHidden();
      });

      await test.step("sorting the table keeps the display", async () => {
        await chooseOption(page, displayControl, "scatter");
        await page.locator("[data-team-seasons-summary]").click();
        await page.locator('[data-team-seasons-sort="expected"]').click();
        expect((await readChoices(page)).get("team-seasons-display")).toBe("scatter");
        await expectNoHorizontalOverflow(page);
      });
    });
  });
}

test("Escape takes the identification's marks off the scatter plot", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.teamHistory)}${path}#team-seasons-display=scatter`);
  const canvas = page.locator(scatter);
  const selection = page.locator("[data-team-seasons-identification]");
  const drawing = () => canvas.evaluate((element) => (element as HTMLCanvasElement).toDataURL());
  const unidentified = await drawing();
  await canvas.press("Home");
  await canvas.press("Enter");
  await expect(selection).toBeVisible();
  // Leaving the chart ends the inspection, but not the identification.
  await canvas.blur();
  await expect(selection).toBeVisible();
  expect((await drawing()) === unidentified, "the identification is drawn").toBe(false);
  await page.keyboard.press("Escape");
  await expect(selection).toBeHidden();
  await expect
    .poll(async () => (await drawing()) === unidentified, "its marks are gone")
    .toBe(true);
});

test("a reload keeps the scatter plot, and not the identification", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, `${await openSite(scenarios.teamHistory)}${path}#team-seasons-display=scatter`);
  const canvas = page.locator(scatter);
  const selection = page.locator("[data-team-seasons-identification]");
  await canvas.press("Home");
  await canvas.press("Enter");
  await expect(selection).toBeVisible();
  await reload(page);
  await expect(selection).toBeHidden();
  await expect(canvas).toBeVisible();
});

test("the scatter plot without any team-seasons", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, `${await openSite(scenarios.empty)}${path}#team-seasons-display=scatter`);
  await expect(page.locator("[data-team-seasons-scatter-empty]")).toBeVisible();
  await expect(page.locator("[data-team-seasons-scatter-wrap]")).toBeHidden();
  await expectNoHorizontalOverflow(page);
});

test("choices that don't exist show the defaults", async ({ openSite, page }) => {
  const choices = "#team-seasons-measure=wins&team-seasons-rank-by=luck";
  await visit(page, `${await openSite(scenarios.teamHistory)}${path}${choices}`);
  await expect(page.locator("[data-team-seasons-title]")).toHaveText(
    "Points per match, since 2016",
  );
  await expect(page.locator("input[name=team-seasons-measure][value=points]")).toBeChecked();
  await expect(page.locator("[data-team-seasons-row]").first()).toBeVisible();
});
