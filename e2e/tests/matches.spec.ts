import type { Page } from "@playwright/test";
import { chooseOption, expectAddress, openDetails, reload } from "../support/explore.ts";
import {
  expectInPlace,
  expectNoHorizontalOverflow,
  mobile,
  settle,
  viewports,
  visit,
} from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/matches";
const seasonSelect = "[data-matches-season]";
const measureControl = "[data-segmented=matches-measure]";
const list = "[data-matches-list] > li";
const penalties = "[data-panel=matches] [name=penalties]";

type Measure = "edge" | "any-edge" | "xg" | "wins" | "goals" | "points";

/** The measures that need xG, so penalties change them. */
const xgMeasures: Measure[] = ["edge", "any-edge", "xg"];

/** A match in the data that Explore loads. */
interface Fixture {
  id: string;
  season: number;
  score: [number, number];
  xg: [number | null, number | null];
  npxg: [number | null, number | null];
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
function valuesOf(match: Match, measure: Measure, basis: "xg" | "npxg"): number[] | null {
  const [home, away] = match.score;
  if (measure === "goals") return [home + away];
  if (measure === "wins") {
    return home === away ? null : [Math.abs(home - away), Math.max(home, away)];
  }
  if (measure === "points") {
    const [homeXPoints, awayXPoints] = match.xpoints;
    if (homeXPoints === null || awayXPoints === null) return null;
    const points = (margin: number) => (margin > 0 ? 3 : margin < 0 ? 0 : 1);
    const gaps = [points(home - away) - homeXPoints, points(away - home) - awayXPoints];
    return [Number(Math.max(...gaps.map(Math.abs)).toFixed(6))];
  }
  const [homeXG, awayXG] = match[basis];
  if (homeXG === null || awayXG === null) return null;
  if (measure === "xg") return [Number((homeXG + awayXG).toFixed(6))];
  const margin = Number((homeXG - awayXG).toFixed(6));
  if (margin === 0) return null;
  // Only a team that had more xG and didn't win.
  if (measure === "edge" && margin * (home - away) > 0) return null;
  return [Math.abs(margin)];
}

/** The matches that the view should list, in order, with their ranks. */
function rank(matches: Match[], measure: Measure, season?: string, basis: "xg" | "npxg" = "xg") {
  const ranked = matches.flatMap((match) => {
    const values = season && match.year !== season ? null : valuesOf(match, measure, basis);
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
  const expectList = async (measure: Measure, season?: string, basis?: "npxg") => {
    const ranked = rank(matches, measure, season, basis);
    expect(ranked.length).toBeGreaterThan(0);
    const shown = (await readList(page)).map(({ id, rank: at, page: to }) => ({
      id,
      rank: at,
      page: to,
    }));
    expect(shown).toEqual(ranked.slice(0, 10));
    await expect(page.locator("[data-matches-empty]")).toBeHidden();
    // The others use official scores.
    const hasXG = xgMeasures.includes(measure);
    const hasTrack = hasXG || measure === "points";
    await expect(page.locator("[data-matches-scale]")).toBeVisible({ visible: hasTrack });
    await expect(page.locator(penalties)).toBeVisible({ visible: hasXG });
    await expect(page.locator(`${list} .explore-match-track`)).toHaveCount(
      hasTrack ? shown.length : 0,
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
    await expect(title).toHaveText("Biggest xG edges without a win, since 2016");
    await expectList("edge");

    await chooseOption(page, seasonSelect, "2025");
    await expect(title).toHaveText("Biggest xG edges without a win, 2025");
    expectAddress(page, "/explore/matches", "matches-season=2025");
    await expectList("edge", "2025");

    for (const [measure, heading] of [
      ["any-edge", "Biggest xG edges, 2025"],
      ["xg", "Most xG in a match, 2025"],
      ["points", "Matches furthest from xPoints, 2025"],
    ] as const) {
      await chooseOption(page, measureControl, measure);
      await expect(title).toHaveText(heading);
      await expectList(measure, "2025");
      if (measure === "points") continue;
      await page.locator(penalties).check();
      await expect(title).toHaveText(heading.replace("xG", "npxG"));
      await expectList(measure, "2025", "npxg");
      await page.locator(penalties).uncheck();
    }
    await chooseOption(page, measureControl, "edge");
    await page.locator(penalties).check();
    await expect(title).toHaveText("Biggest npxG edges without a win, 2025");
    expectAddress(page, "/explore/matches", "matches-season=2025&penalties=exclude");
    await expectList("edge", "2025", "npxg");
    await page.locator(penalties).uncheck();
    await expectList("edge", "2025");

    await chooseOption(page, measureControl, "wins");
    await expect(title).toHaveText("Biggest wins, 2025");
    expectAddress(page, "/explore/matches", "matches-season=2025&matches-measure=wins");
    await expectList("wins", "2025");

    await chooseOption(page, seasonSelect, "all");
    await expect(title).toHaveText("Biggest wins, since 2016");
    expectAddress(page, "/explore/matches", "matches-measure=wins");
    await expectList("wins");

    await chooseOption(page, measureControl, "goals");
    await expect(title).toHaveText("Most goals in a match, since 2016");
    await expectList("goals");

    await page.goBack();
    await expect(title).toHaveText("Biggest wins, since 2016");
    await page.goBack();
    await expect(title).toHaveText("Biggest wins, 2025");
    await expect(page.locator(seasonSelect)).toHaveValue("2025");
    await page.goBack();
    await expect(title).toHaveText("Biggest xG edges without a win, 2025");
    await expect(page.locator(`${measureControl} input:checked`)).toHaveValue("edge");
    await page.goForward();
    await expect(title).toHaveText("Biggest wins, 2025");
  });

  await reload(page);
  await expect(title).toHaveText("Biggest wins, 2025");
  await expectList("wins", "2025");
});

test("a row labels both teams' xG and the margin", async ({ openSite, page }) => {
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const matches = await loadMatches(page);
  const first = matches.find(({ id }) => id === rank(matches, "edge")[0]!.id)!;
  const [more, less] = (first.xg as [number, number]).toSorted((a, b) => b - a);
  const row = page.locator(list).first();
  const teams = await row.locator(".explore-match-teams .team-name").allTextContents();
  const [home, away] = teams.map((name) => name.trim());
  const [ranked, other] = first.xg[0]! > first.xg[1]! ? [home, away] : [away, home];
  const result = first.score[0] === first.score[1] ? "drew" : "lost";
  await expect(row.locator(".explore-match-value p").first()).toHaveText(
    `${ranked} ${result}: +${(more! - less!).toFixed(2)} xG margin`,
  );
  await expect(row.locator(".explore-match-key > span")).toHaveText([
    `${ranked} ${more!.toFixed(2)} xG`,
    `${other} ${less!.toFixed(2)} xG`,
  ]);
  // Every row has the same scale, which holds the most xG in the list.
  const most = Number.parseInt(await page.locator("[data-matches-most]").innerText());
  const at = (await readList(page))[0]!.marks.map(([left]) => Number(left));
  expect(at[1]).toBeCloseTo((more! / most) * 100, 1);
  expect(at[2]).toBeCloseTo((less! / most) * 100, 1);

  const text = page.locator(`${list} .explore-match-value p`);
  await expect(page.locator("[data-matches-legend]")).toBeHidden();
  await chooseOption(page, measureControl, "any-edge");
  await expect(text.first()).toHaveText(/^.+ (won|drew|lost): \+\d\.\d\d xG margin$/);
  await chooseOption(page, measureControl, "xg");
  await expect(text.first()).toHaveText(/^\d+\.\d\d total xG$/);
  await chooseOption(page, measureControl, "points");
  await expect(text.first()).toHaveText(/^.+: \d points?, \d\.\d\d xPoints, [+−]\d\.\d\d$/);
  await expect(page.locator("[data-matches-legend]")).toBeVisible();
  await chooseOption(page, measureControl, "wins");
  await expect(text.first()).toHaveText(/^Won by \d+ goals?$/);
  await chooseOption(page, measureControl, "goals");
  await expect(text.first()).toHaveText(/^\d+ goals?$/);
});

test("excluding penalties stays on past the measures it doesn't change", async ({
  openSite,
  page,
}) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}${path}#penalties=exclude`);
  const title = page.locator("[data-matches-title]");
  await expect(title).toHaveText("Biggest npxG edges without a win, since 2016");
  await chooseOption(page, measureControl, "goals");
  expectAddress(page, "/explore/matches", "matches-measure=goals");
  await expect(page.locator(penalties)).toBeHidden();
  await chooseOption(page, measureControl, "edge");
  await expect(title).toHaveText("Biggest npxG edges without a win, since 2016");
  await expect(page.locator(penalties)).toBeChecked();
});

test("a match page says where its match ranks, as the view does", async ({ openSite, page }) => {
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, site + path);
  const matches = await loadMatches(page);
  for (const measure of ["edge", "any-edge", "xg", "wins", "goals"] as const) {
    const ranked = rank(matches, measure);
    // On a match page, wins by the same margin are tied, whatever the winner's goals.
    const marginOf = ({ id }: { id: string }) =>
      valuesOf(
        matches.find((match) => match.id === id)!,
        measure,
        "xg",
      )![0];
    const best = ranked.filter((match) => marginOf(match) === marginOf(ranked[0]!));
    const address = best[0]!.page;
    await visit(page, new URL(address, site).href);
    const lines = page.locator(".match-board-record a");
    expect(await lines.count()).toBeLessThanOrEqual(2);
    const hrefs = await lines.evaluateAll((all) => all.map((line) => line.getAttribute("href")));
    // A match has its best two, and an edge without a win stands for the same edge.
    const own = `/explore/matches${measure === "edge" ? "" : `#matches-measure=${measure}`}`;
    if (best.length > 10) {
      // A tie that runs past tenth place has no line.
      expect(hrefs).not.toContain(own);
      continue;
    }
    if (!hrefs.includes(own)) {
      expect(hrefs.length === 2 || hrefs.includes("/explore/matches")).toBe(true);
      continue;
    }
    await page.locator(`.match-board-record a[href="${own}"]`).click();
    await expect(page.locator("[data-explore]")).toBeAttached();
    await settle(page);
    await expect(page.locator(`${measureControl} input:checked`)).toHaveValue(measure);
    await expect(page.locator(`${list} a[href="${address}"]`)).toHaveCount(1);
  }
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

test("matches without xG are counted and left out", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrendNoXG)}${path}`);
  const matches = await loadMatches(page);
  expect(matches.every(({ xg }) => xg.includes(null))).toBe(true);
  const missing = page.locator("[data-matches-missing]");
  await expect(missing).toHaveText(`${matches.length} matches have no xG and aren’t ranked.`);
  await expect(page.locator(list)).toHaveCount(0);
  await expect(page.locator("[data-matches-chart]")).toBeHidden();
  await expect(page.locator("[data-matches-values]")).toBeHidden();
  await expect(page.locator("[data-matches-empty]")).toHaveText(
    "No team with more xG has drawn or lost since 2016.",
  );

  // A score is enough for the other measures.
  await chooseOption(page, measureControl, "goals");
  await expect(missing).toBeHidden();
  await expect(page.locator(list)).toHaveCount(10);
});

test("matches without xPoints are counted and left out", async ({ openSite, page }) => {
  const site = await openSite(scenarios.seasonTrendNoXPoints);
  await visit(page, `${site}${path}#matches-measure=points`);
  const matches = await loadMatches(page);
  const lacking = matches.filter(({ xpoints }) => xpoints.includes(null));
  expect(lacking.length).toBeGreaterThan(1);
  const missing = page.locator("[data-matches-missing]");
  await expect(missing).toHaveText(`${lacking.length} matches have no xPoints and aren’t ranked.`);
  await chooseOption(page, seasonSelect, "2026");
  await expect(page.locator(list)).toHaveCount(0);
  await expect(page.locator("[data-matches-empty]")).toHaveText("No match has xPoints in 2026.");
  await chooseOption(page, measureControl, "wins");
  await expect(missing).toBeHidden();
});
