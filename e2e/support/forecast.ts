import { expect, type Locator, type Page } from "@playwright/test";

export const defaultModel = "xg-poisson-schedule-load-v1";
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
