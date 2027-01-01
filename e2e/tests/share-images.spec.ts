import type { Page } from "@playwright/test";
import { visit } from "../support/page.ts";
import { currentScenarios, currentStage, playoffScenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;

/** Clicks a button, and reads the image that it put on the clipboard. */
async function copyImage(page: Page, button = page.locator("[data-share]:visible").first()) {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await button.click();
  await expect(button).toHaveAttribute("data-shared", "Copied");
  await expect(page.locator(".share-sheet"), "the sheet is gone").toHaveCount(0);
  return page.evaluate(async () => {
    const [item] = await navigator.clipboard.read();
    const image = await createImageBitmap(await item!.getType("image/png"));
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext("2d")!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    const colors = new Set<number>();
    let inked = 0;
    for (let at = 0; at < data.length; at += 4) {
      const color = (data[at]! << 16) | (data[at + 1]! << 8) | data[at + 2]!;
      colors.add(color);
      if (color !== 0xffffff) inked += 1;
    }
    const corner = Array.from(data.slice(-4));
    return {
      width: image.width / 3,
      height: image.height / 3,
      colors: colors.size,
      inked: inked / (data.length / 4),
      corner,
    };
  });
}

/** What every image has: a size that Discord shrinks little, ink, and a white page. */
function expectReadable(image: Awaited<ReturnType<typeof copyImage>>, smallest = 0.6) {
  const shown = Math.min(550 / image.width, 350 / image.height);
  expect(shown, `${image.width} by ${image.height}`).toBeGreaterThan(smallest);
  expect(image.colors).toBeGreaterThan(50);
  expect(image.inked).toBeGreaterThan(0.1);
  expect(image.corner, "light in either theme").toEqual([255, 255, 255, 255]);
}

for (const dark of [false, true]) {
  test(`the forecast's table, ${dark ? "dark" : "light"}`, async ({ newPage, openSite }) => {
    const page = await newPage({ dark });
    await visit(page, `${await openSite(...season)}forecast`);
    expectReadable(await copyImage(page), 0.95);
  });
}

test("an early forecast, with every column", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(playoffScenarios.champion, { fromToday: true })}forecast`);
  // The sheet is gone by the time its image is ready, so look at it as it is taken away.
  await page.evaluate(() => {
    const remove = Object.getOwnPropertyDescriptor(Element.prototype, "remove")!
      .value as () => void;
    Element.prototype.remove = function () {
      if (this.matches(".share-sheet")) {
        const table = this.querySelector("table")!.getBoundingClientRect();
        document.body.dataset.cut = String(table.right > this.getBoundingClientRect().right);
      }
      remove.call(this);
    };
  });
  expectReadable(await copyImage(page), 0.8);
  await expect(page.locator("body")).toHaveAttribute("data-cut", "false");
});

test("the forecast's button is for the table", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}forecast`);
  const button = page.locator('[data-share="forecast"]');
  await expect(button).toBeVisible();
  await page.getByRole("radio", { name: "Heatmap" }).check();
  await expect(button).toBeHidden();
});

test("an image is downloaded where the clipboard is closed", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}forecast`);
  await page.evaluate(() => {
    navigator.clipboard.write = () => Promise.reject(new DOMException("No", "NotAllowedError"));
  });
  const button = page.locator('[data-share="forecast"]');
  const [download] = await Promise.all([page.waitForEvent("download"), button.click()]);
  expect(download.suggestedFilename()).toMatch(/forecast.*\.png$/);
  await expect(button).toHaveText("Downloaded");
});

test("a match's card, before and after it is played", async ({ newPage, openSite }) => {
  const page = await newPage({ dark: true });
  const site = await openSite(...season);
  await visit(page, `${site}seasons/2026/matches`);
  const matches = page.locator('a[href*="/regular-season/matches/"]');
  const addresses = await matches.evaluateAll((links) =>
    (links as HTMLAnchorElement[]).map((link) => link.href),
  );
  for (const address of [addresses[0]!, addresses.at(-1)!]) {
    await visit(page, address);
    expectReadable(await copyImage(page), 0.95);
  }
});

test("the race, for every team and for one", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}seasons/2026/regular-season/race`);
  expectReadable(await copyImage(page), 0.8);
  const card = page.locator(".history-team").nth(2);
  await card.hover();
  expectReadable(await copyImage(page, card.locator("[data-share]")), 0.95);
});

test("clinching, for the matchday and for a team", async ({ newPage, openSite }) => {
  const page = await newPage();
  const site = await openSite(currentScenarios.lateSeasonNeeds, { fromToday: true });
  const path = `${site}${currentStage}/clinching`;
  await visit(page, path);
  for (const kind of ["clinching", "clinching-team"]) {
    const button = page.locator(`[data-share="${kind}"]:visible`).first();
    expectReadable(await copyImage(page, button), 0.5);
  }
  await visit(page, `${path}/team-0`);
  expectReadable(await copyImage(page), 0.4);
});

const views = [
  ["explore", 0.9],
  ["explore#display=gap", 0.9],
  ["explore#display=scatter", 0.8],
  ["explore#display=quadrant", 0.8],
  ["explore#display=table", 0.7],
  ["explore/rankings", 0.95],
  ["explore/match-by-match", 0.95],
  ["explore/season-by-season", 0.95],
  ["explore/head-to-head", 0.6],
  ["explore/goal-distribution", 0.9],
  ["explore/home-advantage", 0.9],
  ["explore/team-seasons", 0.7],
  ["explore/matches", 0.6],
] as const;

for (const [view, smallest] of views) {
  test(`${view}, without changing the page`, async ({ newPage, openSite }) => {
    const page = await newPage({ dark: true });
    await visit(page, `${await openSite(...season)}${view}`);
    const charts = page.locator("[data-panel]:not([hidden]) canvas:visible");
    const drawn = () =>
      charts.evaluateAll((canvases) =>
        (canvases as HTMLCanvasElement[]).map((canvas) => canvas.toDataURL()),
      );
    const before = await drawn();
    expectReadable(await copyImage(page), smallest);
    expect((await drawn()).map((chart, at) => chart === before[at])).toEqual(
      before.map(() => true),
    );
  });
}
