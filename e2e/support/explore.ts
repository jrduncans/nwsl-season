import { expect, type Locator, type Page } from "@playwright/test";
import { settle } from "./page.ts";

/** Picks a value in the select or segmented control that a selector matches. */
export async function chooseOption(page: Page, selector: string, value: string): Promise<void> {
  const segment = page.locator(`${selector} input[type=radio][value="${value}"]`);
  if ((await segment.count()) > 0) await segment.check();
  else await page.locator(selector).selectOption(value);
}

/**
 * Checks an address's path, and its choices after `#` in any order. It must have no query.
 */
export function expectAddress(page: Page, path: string, choices: string): void {
  const { pathname, hash, search } = new URL(page.url());
  const sorted = (text: string) => {
    const params = new URLSearchParams(text);
    params.sort();
    return params.toString();
  };
  expect.soft({ pathname, choices: sorted(hash.slice(1)), search }, page.url()).toEqual({
    pathname: path,
    choices: sorted(choices),
    search: "",
  });
}

/** Reloads the page, and waits for Explore to draw it. */
export async function reload(page: Page): Promise<void> {
  await page.reload();
  await settle(page);
}

/**
 * The choices in the address after `#`, and those that Explore keeps only in the history
 * entry: table sorts, and choices that the open view doesn't use.
 */
export async function readChoices(page: Page): Promise<URLSearchParams> {
  const { hash, state } = await page.evaluate(() => ({
    hash: location.hash.slice(1),
    state: String(history.state?.explore ?? ""),
  }));
  const choices = new URLSearchParams(hash);
  for (const [name, value] of new URLSearchParams(state)) {
    if (!choices.has(name)) choices.append(name, value);
  }
  return choices;
}

/** Adds a choice to a path that may already have some after `#`. */
export function withChoice(path: string, choice: string): string {
  return path + (path.includes("#") ? "&" : "#") + choice;
}

/**
 * Moves an open Explore page to another of its addresses as Back and Forward do, without
 * a reload.
 */
export async function moveInPlace(page: Page, path: string): Promise<void> {
  await page.evaluate((target) => {
    history.pushState(null, "", target);
    window.dispatchEvent(new PopStateEvent("popstate"));
  }, `/${path}`);
  await settle(page);
}

/** Opens the `<details>` that a selector matches, unless it's open already. */
export async function openDetails(page: Page, selector: string): Promise<void> {
  const details = page.locator(selector);
  if ((await details.getAttribute("open")) === null) await details.locator("> summary").click();
  await expect(details).toHaveAttribute("open", "");
}

/** The text of a column's cell in each row that is visible. */
export function readColumn(page: Page, rows: string, column: number): Promise<string[]> {
  return page
    .locator(rows)
    .evaluateAll(
      (all, at) =>
        all
          .filter((row) => row.checkVisibility())
          .map((row) => row.children[at]!.textContent.trim()),
      column,
    );
}

/** The Exclude penalties checkbox of the open view. */
export function penaltiesCheckbox(page: Page): Locator {
  return page.locator("input[data-penalties-selector]").filter({ visible: true });
}

/** Each tile's lines and accessible record. */
export function readTiles(page: Page, selector: string) {
  return page.locator(selector).evaluate((tiles) =>
    [...tiles.children].map((tile) => ({
      lines: [...tile.children].map((line) => line.textContent?.trim()),
      record: tile.querySelector("strong")?.getAttribute("aria-label") ?? "",
    })),
  );
}

/** Everything that Adjust for opponents changes in Match by match outside the charts. */
export function readTrend(page: Page) {
  return page.evaluate(() => {
    const clean = (element: Element) => element.textContent.replaceAll(/\s+/g, " ").trim();
    const find = (selector: string) => document.querySelector<HTMLElement>(selector)!;
    const shownText = (selector: string) => (find(selector).hidden ? "" : clean(find(selector)));
    const tiles = (selector: string) =>
      find(selector).hidden
        ? []
        : [...find(selector).children].map((tile) => [...tile.children].map(clean).join(" | "));
    return {
      shown: !find("[data-trend-opponents-control]").hidden,
      checked: document.querySelector<HTMLInputElement>("[data-trend-opponents]")!.checked,
      note: clean(find("[data-season-trend-note]")),
      marginTiles: tiles("[data-trend-margin-tiles]"),
      pointsTiles: tiles("[data-trend-points-tiles]"),
      official: shownText("[data-trend-margin-official]"),
      headings: [...document.querySelectorAll("[data-trend-headings] th")].map(clean),
      rows: [...document.querySelectorAll<HTMLTableRowElement>("[data-trend-rows] tr")].map((row) =>
        [...row.cells].map(clean),
      ),
    };
  });
}

/** Every Explore view and display: its group, its link's text, and its path. */
export const exploreTabs = [
  { group: "Compare teams", tab: "Actual vs expected", path: "explore#display=chart" },
  { group: "Compare teams", tab: "Gap to expected", path: "explore#display=gap" },
  { group: "Compare teams", tab: "Outlier plot", path: "explore#display=scatter" },
  { group: "Compare teams", tab: "Scored vs allowed", path: "explore#display=quadrant" },
  { group: "Compare teams", tab: "Share of passes", path: "explore#display=passes" },
  { group: "Compare teams", tab: "Table", path: "explore#display=table" },
  { group: "Team profile", tab: "Rankings", path: "explore/rankings" },
  { group: "Team profile", tab: "Match by match", path: "explore/match-by-match" },
  { group: "Team profile", tab: "Season by season", path: "explore/season-by-season" },
  { group: "League trends", tab: "Scoring trend", path: "explore/scoring-trend" },
  { group: "League trends", tab: "Goal distribution", path: "explore/goal-distribution" },
  { group: "League trends", tab: "Home advantage", path: "explore/home-advantage" },
  { group: "League trends", tab: "Parity", path: "explore/parity" },
  { group: "League trends", tab: "Scoring table", path: "explore/scoring-table" },
  { group: "Records", tab: "Team-seasons", path: "explore/team-seasons" },
  { group: "Records", tab: "Matches", path: "explore/matches" },
];
