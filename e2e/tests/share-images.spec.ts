import type { Page } from "@playwright/test";
import { visit } from "../support/page.ts";
import { currentScenarios } from "../support/scenarios.ts";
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
