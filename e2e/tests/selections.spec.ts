import { nonPenaltyLabel, tableLabel } from "../../publisher/web/explore/labels.js";
import { fixed, numberText, signed } from "../../publisher/web/explore/numbers.js";
import { createSelections } from "../../publisher/web/explore/selections.js";
import { angelCity, bay, scenarios, seattle } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

// These call Explore's modules with the site's own data file, without a browser. The other
// tests of links check that a page uses them.

const season = "2026";

async function selectionsOf(site: string) {
  const versions = new URL("explore/data/current.json", site);
  const load = async (address: URL) => (await fetch(address)).json();
  const { common } = await load(versions);
  const data = await load(new URL(common, versions));
  return { data, ...createSelections(data, () => season) };
}

/** A selection's parameters, in order of name. */
const sorted = (params: URLSearchParams) => [...params].map((pair) => pair.join("=")).toSorted();

test("a selection's link names only what isn't a default", async ({ openSite }) => {
  const { linkParts } = await selectionsOf(await openSite(scenarios.seasonTrend));
  for (const [selection, href, kept] of [
    ["", "/explore", undefined],
    ["view=teams&measure=difference", "/explore", "measure=difference"],
    ["view=teams&measure=for&penalties=exclude", "/explore#measure=for&penalties=exclude"],
    ["view=teams&season=2026", "/explore", "season=2026"],
    ["view=teams&season=2025", "/explore/2025", undefined],
    ["view=parity&parity-sort=gap", "/explore/parity", "parity-sort=gap"],
    // Another view's table sort is dropped, but its other choices stay for a return to it.
    ["view=trend&parity-sort=gap", "/explore/scoring-trend", undefined],
    ["view=trend&measure=for", "/explore/scoring-trend", "measure=for"],
    // Points have no basis, so the choice waits for a view that has one.
    ["view=teams&measure=points&penalties=exclude", "/explore#measure=points", "penalties=exclude"],
    ["view=unknown", "/explore", undefined],
  ] as const) {
    const { href: linked, state } = linkParts(selection);
    expect.soft(linked, selection).toBe(href);
    if (kept) expect.soft(state?.explore, selection).toBe(kept);
  }
});

test("a selection comes back from its address and history", async ({ openSite }) => {
  const { data, linkParts, paramsOf, views } = await selectionsOf(
    await openSite(scenarios.seasonTrend),
  );
  const choices = [
    "",
    `team=${angelCity}`,
    `team=${angelCity}&season=2025`,
    `team=${angelCity}&opponent=${seattle}`,
    `team=${bay}&team=${seattle}`,
    "season=2025&penalties=exclude",
    "measure=points&penalties=exclude",
    "trend-view=comebacks&smoothing=3&comebacks-smoothing=5",
    "team=a%2Fb&measure=for",
  ];
  const all: string[] = [...views.keys()];
  expect(all.length).toBeGreaterThan(5);
  for (const view of all) {
    for (const choice of choices) {
      const selection = new URLSearchParams(`view=${view}&${choice}`);
      const { href, state } = linkParts(selection);
      const back = paramsOf(new URL(href, "https://example.com"), state);
      // An address with a team's season always names the team.
      const { teamSegments, seasonSegment } = views.get(view)!;
      if (teamSegments && seasonSegment && selection.has("season") && !selection.has("team")) {
        selection.set("team", data.defaults.defaultHistoryTeam);
      }
      expect.soft(sorted(back), `${selection} by ${href}`).toEqual(sorted(selection));
    }
  }
});

test("only Explore's own pages are its addresses", async ({ openSite }) => {
  const { isExplorePath } = await selectionsOf(await openSite(scenarios.seasonTrend));
  for (const [path, own] of [
    ["/explore", true],
    ["/explore/parity", true],
    ["/explore/data/current.json", false],
    ["/explorer", false],
    ["/", false],
  ] as const) {
    expect.soft(isExplorePath(path), path).toBe(own);
  }
});

test("numbers have a true minus sign, and zero has none", () => {
  expect([fixed(-1.234), fixed(-0.001), fixed(2)]).toEqual(["−1.23", "0.00", "2.00"]);
  expect([signed(1), signed(-1), signed(0.001), signed(-0.001)]).toEqual([
    "+1.00",
    "−1.00",
    "0.00",
    "0.00",
  ]);
  expect(numberText(-3)).toBe("−3");
});

test("labels name the basis once", () => {
  for (const [label, without] of [
    ["Goals − xG per match", "Non-penalty goals − npxG per match"],
    ["4+ goals", "4+ non-penalty goals"],
    ["1 goal", "1 non-penalty goal"],
    ["xG differential", "npxG differential"],
    ["Points", "Points"],
  ] as const) {
    expect.soft(nonPenaltyLabel(label)).toBe(without);
    expect.soft(nonPenaltyLabel(without)).toBe(without);
  }
  expect(tableLabel(1, "match")).toBe("Table: 1 match");
  expect(tableLabel(12, "match")).toBe("Table: all 12 matches");
  expect(tableLabel(12, "season")).toBe("Table: all 12 seasons");
});
