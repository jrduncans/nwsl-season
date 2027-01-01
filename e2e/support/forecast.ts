import { expect, type Locator, type Page } from "@playwright/test";

export const defaultModel = "xg-poisson-schedule-load-carry-over-v2";
export const otherModel = "results-poisson-home-two-seasons-v1";

/** Waits for the address, and for the browser to calculate the scenario after its `#`. */
export async function expectScenario(page: Page, address: RegExp): Promise<void> {
  // Choosing a model opens another page.
  await expect(page).toHaveURL(address);
  await page.waitForLoadState();
  // Simulating a season takes a while when other tests are using the CPU.
  await expect(page.locator("[data-scenario-root][aria-busy]")).toHaveCount(0, { timeout: 30_000 });
  await expect(page.locator("[data-scenario-status]")).toBeHidden();
}

/** An address whose scenario fixes results. */
export const withFixedResults = /#(.*&)?p=/;

/** The choices after `#` in the page's address. */
export function readScenario(page: Page): URLSearchParams {
  return new URLSearchParams(new URL(page.url()).hash.slice(1));
}

/** How many results the scenario fixes, in Forecast settings. Matches played don't count. */
export function fixedResults(page: Page): Locator {
  return page.locator(".forecast-meta div", { hasText: "Fixed results" }).locator("dd");
}

/** The scenario builder's parts, in the forecast and on a team's clinching page. */
export function builder(page: Page) {
  const matches = page.locator("[data-scenario-match]");
  return {
    team: page.locator("#forecast-team"),
    matchdays: page.locator("[data-scenario-matchday]"),
    /** Every match left, whether its matchday is open or not. */
    matches,
    /** One of a match's results: a home win, a draw, or an away win. */
    result: (match: Locator, value: "h" | "d" | "a") => match.locator(`button[value=${value}]`),
    picked: matches.filter({ has: page.locator('button[aria-pressed="true"]') }),
    /** The matches whose results the page already assumes. */
    applied: page.locator("[data-scenario-match][data-assumed]"),
    status: page.locator(".scenario-bar [role=status]"),
    clear: page.getByRole("button", { name: "Clear all", exact: true }),
    apply: page.getByRole("button", { name: "Apply scenario", exact: true }),
  };
}

/** A match in the builder, by its ID. */
export function matchLeft(page: Page, id: string): Locator {
  return page.locator(`[data-scenario-match="${id}"]`);
}

/** Changes what's after `#` in the page's address, as a link on the page would. */
export async function setHash(page: Page, hash: string): Promise<void> {
  await page.evaluate((value) => {
    location.hash = value;
  }, hash);
}

/** Notes the path of each file that a page loads from now on, its worker's included. */
export function recordFiles(page: Page): string[] {
  const files: string[] = [];
  page.on("response", (response) => files.push(new URL(response.url()).pathname));
  return files;
}

/** The season engine's file, which has its version in its name. */
export const engineFile = /^\/static\/engine\.[0-9a-f]{12}\.wasm$/;
