import { readdir } from "node:fs/promises";
import path from "node:path";
import type { Page } from "@playwright/test";
import { readTiles, readTrend } from "../support/explore.ts";
import { expectNoHorizontalOverflow, mobile, visit } from "../support/page.ts";
import {
  angelCity,
  bay,
  boston,
  houston,
  scenarios,
  seattle,
  washington,
} from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

// What Explore shows for some choices, in testdata/explore-reference. The Go server once drew
// these too, and all but goal-gaps-h2h-no-away-meetings match what it last drew. So a
// difference is a mistake, unless the numbers or the scenarios were meant to change. Then
// add --update-snapshots to write the files again, and review the diff.

interface Reference {
  /** The file's name. */
  name: string;
  scenario: string;
  path: string;
  read: (page: Page) => Promise<unknown>;
}

const { seasonTrend, teamHistory, teams, noPenaltySplit, portlandHosts } = scenarios;

const goalGapsBySeason = [
  { name: "goal-gaps-season", choices: `season=2025&team=${angelCity}` },
  { name: "goal-gaps-season-incomplete", choices: `season=2026&team=${boston}` },
].map(({ name, choices }) => ({
  name,
  scenario: seasonTrend,
  path: `explore/match-by-match#${choices}&trend-view=compare&smoothing=none`,
  read: (page: Page) => readTiles(page, "[data-trend-goal-gap-tiles]"),
}));

const marginsBySeason = [
  { name: "margins-season", choices: `season=2025&team=${angelCity}` },
  { name: "margins-season-incomplete", choices: `season=2026&team=${boston}` },
  {
    name: "margins-season-non-penalty",
    choices: `season=2025&team=${angelCity}&penalties=exclude`,
  },
].map(({ name, choices }) => ({
  name,
  scenario: seasonTrend,
  path: `explore/match-by-match#${choices}&trend-view=difference&smoothing=none`,
  read: (page: Page) => readTiles(page, "[data-trend-margin-tiles]"),
}));

const adjustedForOpponents = [
  { name: "2025-goals", choices: "season=2025&smoothing=none" },
  { name: "2025-goals-average-of-5", choices: "season=2025&smoothing=5" },
  { name: "2025-goal-gaps", choices: "season=2025&trend-view=compare" },
  {
    name: "2025-margins-non-penalty",
    choices: "season=2025&trend-view=difference&smoothing=none&penalties=exclude",
  },
  { name: "2026-margins", choices: "season=2026&trend-view=difference&smoothing=none" },
  { name: "2025-points", choices: "season=2025&trend-view=points&smoothing=none" },
  { name: "2026-points-average-of-3", choices: "season=2026&trend-view=points&smoothing=3" },
].map(({ name, choices }) => ({
  name: `opponents-${name}`,
  scenario: seasonTrend,
  path: `explore/match-by-match#team=${angelCity}&${choices}&opponents=adjusted`,
  read: readTrend,
}));

const againstSeattle = `opponent=${seattle}`;
const againstWashington = `opponent=${washington}`;
const bayAgainstHouston = `team=${bay}&opponent=${houston}`;

const goalGapsByMeeting = [
  { name: "goal-gaps-h2h", scenario: teamHistory, choices: againstSeattle },
  { name: "goal-gaps-h2h-no-away-meetings", scenario: portlandHosts, choices: againstWashington },
  { name: "goal-gaps-h2h-incomplete", scenario: teams, choices: bayAgainstHouston },
  {
    name: "goal-gaps-h2h-missing-split",
    scenario: noPenaltySplit,
    choices: `${againstSeattle}&penalties=exclude`,
  },
].map(({ name, scenario, choices }) => ({
  name,
  scenario,
  path: `explore/head-to-head#${choices}&h2h-series=both`,
  read: (page: Page) => readTiles(page, "[data-h2h-comparison]"),
}));

const marginsByMeeting = [
  { name: "margins-h2h", scenario: teamHistory, choices: againstSeattle },
  { name: "margins-h2h-incomplete", scenario: teams, choices: bayAgainstHouston },
  {
    name: "margins-h2h-missing-split",
    scenario: noPenaltySplit,
    choices: `${againstSeattle}&penalties=exclude`,
  },
].map(({ name, scenario, choices }) => ({
  name,
  scenario,
  path: `explore/head-to-head#${choices}`,
  read: (page: Page) => readTiles(page, "[data-h2h-record]"),
}));

const pointsByMeeting = [
  { name: "points-h2h", choices: againstSeattle },
  { name: "points-h2h-no-away-meetings", choices: againstWashington },
].map(({ name, choices }) => ({
  name,
  scenario: portlandHosts,
  path: `explore/head-to-head#${choices}&h2h-series=points`,
  read: (page: Page) => readTiles(page, "[data-h2h-points-tiles]"),
}));

const references: Reference[] = [
  ...goalGapsBySeason,
  ...marginsBySeason,
  ...adjustedForOpponents,
  ...goalGapsByMeeting,
  ...marginsByMeeting,
  ...pointsByMeeting,
  {
    name: "points-season",
    scenario: portlandHosts,
    path: `explore/match-by-match#season=2026&team=${bay}&trend-view=points&smoothing=none`,
    read: (page) => readTiles(page, "[data-trend-points-tiles]"),
  },
];

test.describe("the numbers match testdata/explore-reference", () => {
  for (const { name, scenario, path: address, read } of references) {
    test(name, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport: mobile });
      await visit(page, (await openSite(scenario)) + address);
      const numbers = `${JSON.stringify(await read(page), null, 2)}\n`;
      expect(numbers).toMatchSnapshot(["explore-reference", `${name}.json`]);
      await expectNoHorizontalOverflow(page);
    });
  }
});

test("every file in testdata/explore-reference has a test", async () => {
  const files = await readdir(path.join(import.meta.dirname, "../testdata/explore-reference"));
  const names = new Set(references.map(({ name }) => `${name}.json`));
  expect(files.filter((file) => !names.has(file))).toEqual([]);
});
