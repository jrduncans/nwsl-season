import { expect, type Locator, type Page } from "@playwright/test";

export const defaultModel = "xg-poisson-schedule-load-carry-over-v1";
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
  return {
    team: page.locator("#forecast-team"),
    match: page.locator("#forecast-fixture"),
    matches: page.locator("#forecast-fixture option"),
    result: (value: "h" | "d" | "a") => page.locator(`input[name=outcome][value=${value}]`),
    add: page.getByRole("button", { name: "Add result", exact: true }),
    added: page.locator("#forecast-pending-list li"),
    status: page.locator("#forecast-pending-status"),
    apply: page.locator("#forecast-update-button"),
    applied: page.locator(".forecast-scenario .forecast-assumptions li"),
  };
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
