import { expect, type Page } from "@playwright/test";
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
