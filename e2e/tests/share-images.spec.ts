import type { Page } from "@playwright/test";
import { expectScenario, setHash } from "../support/forecast.ts";
import { visit } from "../support/page.ts";
import { currentScenarios, currentStage, playoffScenarios } from "../support/scenarios.ts";
import { lateSeason } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;

/** Clicks a button, and reads the image that it put on the clipboard. */
async function copyImage(page: Page, button = page.locator("[data-share]:visible").first()) {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  // The sheet is gone by the time its image is ready, so look at it as it is added and painted.
  await page.evaluate(() => {
    new MutationObserver((_, observer) => {
      const sheet = document.querySelector(".share-sheet");
      if (!sheet) return;
      observer.disconnect();
      const { right } = sheet.getBoundingClientRect();
      document.body.dataset.sheetTop = sheet.querySelector(".share-top p")!.textContent!;
      document.body.dataset.sheetCut = String(
        [...sheet.querySelectorAll("table")].some(
          (table) => table.getBoundingClientRect().right > right,
        ),
      );
    }).observe(document.body, { childList: true });
  });
  await button.click();
  await expect(button).toHaveAttribute("data-shared", "Copied");
  await expect(page.locator(".share-sheet"), "the sheet is gone").toHaveCount(0);
  await expect(page.locator("body"), "no column is cut off").toHaveAttribute(
    "data-sheet-cut",
    "false",
  );
  const top = await page.locator("body").getAttribute("data-sheet-top");
  const image = await readImage(page);
  return { ...image, top };
}

function readImage(page: Page) {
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
    const digest = await crypto.subtle.digest("SHA-256", data);
    return {
      pixels: [...new Uint8Array(digest)].map((byte) => byte.toString(16)).join(""),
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
  expectReadable(await copyImage(page), 0.8);
});

test("an image of assumed results says so", async ({ newPage, openSite }) => {
  const page = await newPage();

  await test.step("the forecast, before the season's first result", async () => {
    await visit(page, `${await openSite(currentScenarios.preseason, { fromToday: true })}forecast`);
    await setHash(page, "p=game-001%3Ah");
    await expectScenario(page, /#p=game-001%3Ah$/);
    const { top } = await copyImage(page);
    expect(top).toMatch(/if .* win$/);
    expect(top).not.toContain("fixed result");
  });

  await test.step("how a team can finish", async () => {
    const site = await openSite(currentScenarios.lateSeason, { fromToday: true });
    await visit(page, `${site}${currentStage}/clinching/team-0`);
    await setHash(page, `p=${lateSeason.matchLeft}%3Ah`);
    await expectScenario(page, new RegExp(`#p=${lateSeason.matchLeft}%3Ah$`));
    const text = page.evaluate(
      () =>
        new Promise((resolve) => {
          new MutationObserver(() => {
            const sheet = document.querySelector(".share-sheet");
            if (sheet) resolve(sheet.textContent);
          }).observe(document.body, { childList: true });
        }),
    );
    await copyImage(page);
    expect(await text).toContain("Assuming:");
  });
});

test("a copy that fails leaves nothing on the page", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}explore`);
  await page.evaluate(() => {
    (globalThis as any).Chart.getChart = () => undefined;
  });
  const button = page.locator('[data-share="explore"]');
  await button.click();
  await expect(button).toHaveText("Couldn’t copy");
  await expect(page.locator(".share-sheet")).toHaveCount(0);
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
  ["explore/scoring-trend", 0.95],
  ["explore/goal-distribution", 0.9],
  ["explore/home-advantage", 0.9],
  ["explore/parity", 0.95],
  ["explore/playoff-thresholds", 0.95],
  ["explore/scoring-table", 0.95],
  ["explore/team-seasons", 0.7],
  ["explore/matches", 0.6],
] as const;

for (const [view, smallest] of views) {
  test(`${view}, the same from either theme`, async ({ newPage, openSite }) => {
    const site = await openSite(...season);
    const images: string[] = [];
    for (const dark of [false, true]) {
      const page = await newPage({ dark });
      await visit(page, `${site}${view}`);
      const panel = page.locator("[data-panel]:not([hidden])");
      const state = () =>
        panel.evaluate((element) => [
          element.outerHTML,
          ...[...element.querySelectorAll("canvas")].map((canvas) => canvas.toDataURL()),
        ]);
      const before = await state();
      const image = await copyImage(page);
      expectReadable(image, smallest);
      images.push(image.pixels);
      const after = await state();
      expect(after.map((part, at) => part === before[at])).toEqual(before.map(() => true));
    }
    expect(images[1]).toBe(images[0]);
  });
}
