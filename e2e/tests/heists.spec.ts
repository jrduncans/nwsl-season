import type { Page } from "@playwright/test";
import { chooseOption, expectAddress, openDetails, reload } from "../support/explore.ts";
import { expectInPlace, expectNoHorizontalOverflow, mobile, visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = "explore/heists";
const seasonSelect = "[data-heists-season]";
const showControl = "[data-segmented=heists-show]";
const list = "[data-heists-list] > li";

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

/** The matches that the view should list, in order. */
function rank(matches: Match[], show: "wins" | "draws", season?: string) {
  const ranked = matches.flatMap((match) => {
    const [home, away] = match.xpoints;
    const margin = match.score[0] - match.score[1];
    if ((season && match.year !== season) || home === null || away === null) return [];
    if (show === "draws") return margin === 0 ? [{ ...match, value: -Math.max(home, away) }] : [];
    const [winner, loser] = margin > 0 ? [home, away] : [away, home];
    return margin !== 0 && winner < loser ? [{ ...match, value: winner }] : [];
  });
  return ranked.toSorted((a, b) => a.value - b.value || b.place - a.place);
}

/** The list as it's drawn. */
function readList(page: Page) {
  return page.locator(list).evaluateAll((items) =>
    items.map((item) => ({
      id: (item as HTMLElement).dataset.matchId,
      page: item.querySelector("a")!.getAttribute("href"),
      label: item.querySelector("a")!.getAttribute("aria-label"),
      text: item.textContent.replaceAll(/\s/g, ""),
      widths: [...item.querySelectorAll<HTMLElement>("i")].map((bar) =>
        Number.parseFloat(bar.style.width).toFixed(2),
      ),
    })),
  );
}

test("the lists follow the season and the result", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const matches = await loadMatches(page);
  const title = page.locator("[data-heists-title]");
  const expectList = async (show: "wins" | "draws", season?: string) => {
    const ranked = rank(matches, show, season);
    const shown = (await readList(page)).map((match) => ({ id: match.id, page: match.page }));
    expect(shown).toEqual(ranked.slice(0, 10).map((match) => ({ id: match.id, page: match.page })));
    await expect(page.locator("[data-heists-empty]")).toBeVisible({ visible: ranked.length === 0 });
    if (ranked.length > 0) {
      await openDetails(page, "[data-heists-values]");
      const rows = page.locator("[data-heists-rows] tr");
      await expect(rows).toHaveCount(ranked.length);
      const ids = await rows.evaluateAll((all) =>
        all.map((row) => (row as HTMLElement).dataset.matchId),
      );
      expect(ids).toEqual(ranked.map((match) => match.id));
    }
    await expectNoHorizontalOverflow(page);
    return ranked.length;
  };

  await expectInPlace(page, async () => {
    const seasons = await page.locator(`${seasonSelect} option`).allTextContents();
    const years = [...new Set(matches.map((match) => match.year))].toSorted().toReversed();
    expect(seasons).toEqual(["All seasons", ...years]);
    await expect(title).toHaveText("Heists and hard-luck losses, since 2016");
    expect(await expectList("wins")).toBeGreaterThan(0);

    await chooseOption(page, seasonSelect, "2025");
    await expect(title).toHaveText("Heists and hard-luck losses, 2025");
    expectAddress(page, "/explore/heists", "heists-season=2025");
    await expectList("wins", "2025");

    await chooseOption(page, showControl, "draws");
    await expect(title).toHaveText("Hard-luck draws, 2025");
    expectAddress(page, "/explore/heists", "heists-season=2025&heists-show=draws");
    await expectList("draws", "2025");

    await chooseOption(page, seasonSelect, "all");
    await expect(title).toHaveText("Hard-luck draws, since 2016");
    expectAddress(page, "/explore/heists", "heists-show=draws");
    await expectList("draws");

    await page.goBack();
    await expect(title).toHaveText("Hard-luck draws, 2025");
    await expect(page.locator(seasonSelect)).toHaveValue("2025");
    await page.goBack();
    await expect(title).toHaveText("Heists and hard-luck losses, 2025");
    await expect(page.locator(`${showControl} input:checked`)).toHaveValue("wins");
    await page.goForward();
    await expect(title).toHaveText("Hard-luck draws, 2025");
  });

  await reload(page);
  await expect(title).toHaveText("Hard-luck draws, 2025");
  await expectList("draws", "2025");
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
    const text = await page.locator(`[data-heists-${part}]`).textContent();
    if (part !== "missing") {
      await expect(plain.locator(`[data-heists-${part}]`)).toHaveText(text!);
    }
    await expect(plain.locator(`[data-heists-${part}]`)).toBeVisible({
      visible: await page.locator(`[data-heists-${part}]`).isVisible(),
    });
  }
});

test("matches without xPoints are counted and left out", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrendNoXPoints)}${path}`);
  const matches = await loadMatches(page);
  const lacking = matches.filter(
    ({ score, xpoints }) => score[0] !== score[1] && xpoints.includes(null),
  );
  expect(lacking.length).toBeGreaterThan(1);
  const missing = page.locator("[data-heists-missing]");
  const text = `${lacking.length} wins have no xPoints and aren’t ranked.`;
  await expect(missing).toHaveText(text);

  await chooseOption(page, seasonSelect, "2026");
  await expect(missing).toHaveText(text);
  await expect(page.locator(list)).toHaveCount(0);
  await expect(page.locator("[data-heists-chart]")).toBeHidden();
  await expect(page.locator("[data-heists-values]")).toBeHidden();
  await expect(page.locator("[data-heists-empty]")).toHaveText(
    "No team has won with fewer xPoints than its opponent in 2026.",
  );
});
