import type { Page } from "@playwright/test";
import { chooseOption, expectAddress, openDetails, reload } from "../support/explore.ts";
import {
  expectInPlace,
  expectNoHorizontalOverflow,
  mobile,
  viewports,
  visit,
} from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/matches";
const seasonSelect = "[data-matches-season]";
const measureControl = "[data-segmented=matches-measure]";
const list = "[data-matches-list] > li";

type Measure = "points" | "margin" | "goals";

/** A match in the data that Explore loads. */
interface Fixture {
  id: string;
  season: number;
  score: [number, number];
  xpoints: [number | null, number | null];
}

/** Reads the data that the page loaded, without a request that the page would make. */
async function loadMatches(page: Page) {
  const address = await page.evaluate(() =>
    performance
      .getEntriesByType("resource")
      .map((entry) => entry.name)
      .find((name) => /\/explore\/data\/shared\./.test(name)),
  );
  const response = await fetch(address!);
  const { h2h } = (await response.json()) as {
    h2h: { seasons: { year: string; pages: string }[]; fixtures: Fixture[] };
  };
  return h2h.fixtures.map((fixture, place) => {
    const { year, pages } = h2h.seasons[fixture.season]!;
    return { ...fixture, place, year, page: pages + fixture.id };
  });
}

type Match = Awaited<ReturnType<typeof loadMatches>>[number];

/** What a measure ranks a match by, most first, or null if it leaves the match out. */
function valuesOf({ score: [home, away], xpoints }: Match, measure: Measure): number[] | null {
  if (measure === "goals") return [home + away];
  if (measure === "margin") {
    return home === away ? null : [Math.abs(home - away), Math.max(home, away)];
  }
  const [homeExpected, awayExpected] = xpoints;
  if (homeExpected === null || awayExpected === null) return null;
  const points = (margin: number) => (margin > 0 ? 3 : margin < 0 ? 0 : 1);
  const gap = Math.max(
    Math.abs(points(home - away) - homeExpected),
    Math.abs(points(away - home) - awayExpected),
  );
  return [Number(gap.toFixed(6))];
}

/** The matches that the view should list, in order, with their ranks. */
function rank(matches: Match[], measure: Measure, season?: string) {
  const ranked = matches.flatMap((match) => {
    const values = season && match.year !== season ? null : valuesOf(match, measure);
    return values ? [{ ...match, values }] : [];
  });
  const compare = (a: number[], b: number[]) => b[0]! - a[0]! || (b[1] ?? 0) - (a[1] ?? 0);
  ranked.sort((a, b) => compare(a.values, b.values) || b.place - a.place);
  return ranked.map((match) => ({
    id: match.id,
    rank: 1 + ranked.filter((other) => compare(other.values, match.values) < 0).length,
    page: match.page,
  }));
}

/** The list as it's drawn. */
function readList(page: Page) {
  return page.locator(list).evaluateAll((items) =>
    items.map((item) => ({
      id: (item as HTMLElement).dataset.matchId,
      rank: Number.parseInt(item.querySelector(".explore-archive-rank")!.textContent),
      page: item.querySelector("a")!.getAttribute("href"),
      label: item.querySelector("a")!.getAttribute("aria-label"),
      text: item.textContent.replaceAll(/\s/g, ""),
      marks: [...item.querySelectorAll<HTMLElement>(".explore-match-track > *")].map((mark) =>
        [mark.style.left, mark.style.width].map((at) => Number.parseFloat(at || "0").toFixed(2)),
      ),
    })),
  );
}

test("the list follows the measure and the season", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const matches = await loadMatches(page);
  const title = page.locator("[data-matches-title]");
  const expectList = async (measure: Measure, season?: string) => {
    const ranked = rank(matches, measure, season);
    expect(ranked.length).toBeGreaterThan(0);
    const shown = (await readList(page)).map(({ id, rank: at, page: to }) => ({
      id,
      rank: at,
      page: to,
    }));
    expect(shown).toEqual(ranked.slice(0, 10));
    await expect(page.locator("[data-matches-empty]")).toBeHidden();
    const isPoints = measure === "points";
    await expect(page.locator("[data-matches-scale]")).toBeVisible({ visible: isPoints });
    await expect(page.locator(`${list} .explore-match-track`)).toHaveCount(
      isPoints ? shown.length : 0,
    );
    await openDetails(page, "[data-matches-values]");
    const rows = page.locator("[data-matches-rows] tr");
    await expect(rows).toHaveCount(ranked.length);
    const listed = await rows.evaluateAll((all) =>
      all.map((row) => ({
        id: (row as HTMLElement).dataset.matchId,
        rank: Number(row.children[0]!.textContent),
        page: row.querySelector("a")!.getAttribute("href"),
      })),
    );
    expect(listed).toEqual(ranked);
    await expectNoHorizontalOverflow(page);
  };

  await expectInPlace(page, async () => {
    const seasons = await page.locator(`${seasonSelect} option`).allTextContents();
    const years = [...new Set(matches.map((match) => match.year))].toSorted().toReversed();
    expect(seasons).toEqual(["All seasons", ...years]);
    await expect(title).toHaveText("Matches furthest from xPoints, since 2016");
    await expectList("points");

    await chooseOption(page, seasonSelect, "2025");
    await expect(title).toHaveText("Matches furthest from xPoints, 2025");
    expectAddress(page, "/explore/matches", "matches-season=2025");
    await expectList("points", "2025");

    await chooseOption(page, measureControl, "margin");
    await expect(title).toHaveText("Biggest wins, 2025");
    expectAddress(page, "/explore/matches", "matches-season=2025&matches-measure=margin");
    await expectList("margin", "2025");

    await chooseOption(page, seasonSelect, "all");
    await expect(title).toHaveText("Biggest wins, since 2016");
    expectAddress(page, "/explore/matches", "matches-measure=margin");
    await expectList("margin");

    await chooseOption(page, measureControl, "goals");
    await expect(title).toHaveText("Most goals in a match, since 2016");
    await expectList("goals");

    await page.goBack();
    await expect(title).toHaveText("Biggest wins, since 2016");
    await page.goBack();
    await expect(title).toHaveText("Biggest wins, 2025");
    await expect(page.locator(seasonSelect)).toHaveValue("2025");
    await page.goBack();
    await expect(title).toHaveText("Matches furthest from xPoints, 2025");
    await expect(page.locator(`${measureControl} input:checked`)).toHaveValue("points");
    await page.goForward();
    await expect(title).toHaveText("Biggest wins, 2025");
  });

  await reload(page);
  await expect(title).toHaveText("Biggest wins, 2025");
  await expectList("margin", "2025");
});

test("a row labels the ranked team's numbers", async ({ openSite, page }) => {
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const text = page.locator(`${list} .explore-match-value p`);
  await expect(text.first()).toHaveText(/^.+: 3 points, \d\.\d\d xPoints, \+\d\.\d\d$/);
  await expect(page.locator("[data-matches-chart]")).not.toContainText("xG");
  await chooseOption(page, measureControl, "margin");
  await expect(text.first()).toHaveText(/^Won by \d+ goals?$/);
  await chooseOption(page, measureControl, "goals");
  await expect(text.first()).toHaveText(/^\d+ goals?$/);
});

test("a draw shows how far a team was below its xPoints", async ({ openSite, page }) => {
  // The draw is a match of 2025's that's further from expected than its others.
  await page.route("**/explore/data/shared.*", async (route) => {
    const response = await fetch(route.request().url());
    const data = await response.json();
    const season = data.h2h.seasons.findIndex(({ year }: { year: string }) => year === "2025");
    const fixtures = data.h2h.fixtures.filter((fixture: Fixture) => fixture.season === season);
    for (const fixture of fixtures) fixture.xpoints = [1.4, 1.4];
    Object.assign(fixtures[0], { score: [1, 1], xpoints: [0.05, 2.88] });
    await route.fulfill({ json: data });
  });
  await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#matches-season=2025`);
  const row = page.locator(list).first();
  const away = await row.locator(".explore-match-teams .team-name").last().textContent();
  await expect(row.locator(".explore-match-value p")).toHaveText(
    `${away!.trim()}: 1 point, 2.88 xPoints, −1.88`,
  );
  // The line runs from points, on the left, to xPoints.
  const [line, expected, actual] = (await readList(page))[0]!.marks;
  expect(line).toEqual(["33.33", "62.67"]);
  expect(expected![0]).toBe("96.00");
  expect(actual![0]).toBe("33.33");
  await openDetails(page, "[data-matches-values]");
  await expect(page.locator("[data-matches-rows] tr").first().locator("td").nth(5)).toHaveText(
    "−1.88",
  );
});

test("every section tab fits", async ({ newPage, openSite }) => {
  const site = await openSite(scenarios.seasonTrend);
  for (const viewport of viewports) {
    const page = await newPage({ viewport });
    await visit(page, site + path);
    const tabs = page.locator("nav.explore-views a");
    await expect(tabs).toHaveText(["Compare teams", "Team profile", "League trends", "Records"]);
    for (const tab of await tabs.all()) await expect(tab).toBeInViewport({ ratio: 1 });
    await expect(page.locator("nav.explore-views [aria-current]")).toHaveText("Records");
    await expectNoHorizontalOverflow(page);
  }
});

test("a match leads to its page", async ({ openSite, page }) => {
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const link = page.locator(`${list} a`).first();
  const address = await link.getAttribute("href");
  await link.click();
  await expect(page).toHaveURL((url) => url.pathname === address);
  await page.goBack();
  await expect(page.locator(list).first()).toBeVisible();
});

test("the page has the same list without JavaScript", async ({ newPage, openSite }) => {
  const site = await openSite(scenarios.seasonTrend);
  const page = await newPage();
  await visit(page, site + path);
  const plain = await newPage({ noScript: true });
  await visit(plain, site + path);
  const expected = await readList(page);
  expect(expected.length).toBeGreaterThan(0);
  expect(await readList(plain)).toEqual(expected);
  for (const part of ["title", "rule", "missing"]) {
    const text = await page.locator(`[data-matches-${part}]`).textContent();
    if (part !== "missing") {
      await expect(plain.locator(`[data-matches-${part}]`)).toHaveText(text!);
    }
    await expect(plain.locator(`[data-matches-${part}]`)).toBeVisible({
      visible: await page.locator(`[data-matches-${part}]`).isVisible(),
    });
  }
});

test("matches without xPoints are counted and left out", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrendNoXPoints)}${path}`);
  const matches = await loadMatches(page);
  const lacking = matches.filter(({ xpoints }) => xpoints.includes(null));
  expect(lacking.length).toBeGreaterThan(1);
  const missing = page.locator("[data-matches-missing]");
  const text = `${lacking.length} matches have no xPoints and aren’t ranked.`;
  await expect(missing).toHaveText(text);

  await chooseOption(page, seasonSelect, "2026");
  await expect(missing).toHaveText(text);
  await expect(page.locator(list)).toHaveCount(0);
  await expect(page.locator("[data-matches-chart]")).toBeHidden();
  await expect(page.locator("[data-matches-values]")).toBeHidden();
  await expect(page.locator("[data-matches-empty]")).toHaveText("No match has xPoints in 2026.");

  // A score is enough for the other measures.
  await chooseOption(page, measureControl, "goals");
  await expect(missing).toBeHidden();
  await expect(page.locator(list)).toHaveCount(10);
});
