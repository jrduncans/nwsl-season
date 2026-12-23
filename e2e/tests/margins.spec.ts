import type { Page } from "@playwright/test";
import { expectInPlace, mobile, visit } from "../support/page.ts";
import { scenarios, seattle } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** Each tile's lines and accessible record. */
function readTiles(page: Page, selector: string) {
  return page.locator(selector).evaluate((tiles) =>
    [...tiles.children].map((tile) => ({
      lines: [...tile.children].map((line) => line.textContent?.trim()),
      record: tile.querySelector("strong")?.getAttribute("aria-label") ?? "",
    })),
  );
}

// Tiles without a penalty split are the same after a trip through the other basis, which
// is worked out from the same matches without a request.
test.describe("tiles keep a missing penalty split across bases", () => {
  for (const { name, query, tiles } of [
    { name: "goal gaps", query: "&h2h-series=both", tiles: "[data-h2h-comparison]" },
    { name: "record", query: "", tiles: "[data-h2h-record]" },
  ]) {
    test(name, async ({ newPage, openSite }) => {
      const site = await openSite(scenarios.noPenaltySplit);
      const page = await newPage({ viewport: mobile });
      await visit(
        page,
        `${site}explore/head-to-head#opponent=${seattle}${query}&penalties=exclude`,
      );
      const before = await readTiles(page, tiles);
      expect(before).toHaveLength(3);
      await expectInPlace(page, async () => {
        await page.locator("[data-h2h-penalties]").setChecked(false);
        await page.locator("[data-h2h-penalties]").setChecked(true);
      });
      expect(await readTiles(page, tiles)).toEqual(before);
    });
  }
});

test("margin totals count only matches with the numbers", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/match-by-match`);
  const totals = await page.evaluate(() =>
    NWSLMargins.summarize([
      {
        venue: "Home",
        goalsCovered: true,
        values: [{ actual: 2, expected: 1.25 }, { actual: 0, expected: 0.5 }, {}, { actual: 3 }],
      },
      {
        venue: "Away",
        goalsCovered: true,
        values: [{ actual: 0, expected: null }, { actual: 1, expected: null }, {}, { actual: 0 }],
      },
      {
        venue: "Home",
        goalsCovered: false,
        values: [{ actual: 4, expected: 0.5 }, { actual: 0, expected: 0.75 }, {}, { actual: 3 }],
      },
    ]),
  );
  expect(totals).toHaveLength(3);
  expect(totals[0]).toMatchObject({
    played: 3,
    wins: 2,
    losses: 1,
    points: 6,
    goalsCovered: 2,
    xgCovered: 2,
    goalsFor: 2,
    goalsAgainst: 1,
    xgFor: 1.75,
    xgAgainst: 1.25,
  });
});

test("goal gaps round to two decimals, and to matched", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.single)}explore`);
  const gaps = [0, -1e-10, 1e-10, -0.0049, 0.0049, -0.0051, 0.0051];
  const shown = await page.evaluate((values) => {
    const basis = { nonPenalty: false, xgLabel: "xG" };
    return values.map((gap) => {
      const side = { actual: 1, expected: 1 - gap };
      const match = { venue: "Home", goalsCovered: true, values: [side, side, {}, { actual: 1 }] };
      const [total] = NWSLMargins.summarize([match]);
      return NWSLMargins.formatGoalGap(total, basis, "match").sides.map((s: any) => s.gap);
    });
  }, gaps);
  const matched = "matched expected";
  expect(shown).toEqual(
    [matched, matched, matched, matched, matched, "0.01 below", "0.01 above"].map((gap) => [
      gap,
      gap,
    ]),
  );

  const empty = await page.evaluate(() => {
    const basis = { nonPenalty: false, xgLabel: "xG" };
    return ["match", "meeting"].map((unit) =>
      NWSLMargins.summarize([]).map((total: any) => NWSLMargins.formatGoalGap(total, basis, unit)),
    );
  });
  for (const [index, message] of ["No matches", "No meetings"].entries()) {
    expect(empty[index]).toHaveLength(3);
    for (const tile of empty[index]) {
      expect(tile).toMatchObject({ empty: message, sides: [], coverage: "", splitCoverage: "" });
    }
  }
});
