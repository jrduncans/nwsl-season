import type { Page } from "@playwright/test";
import { expectNoHorizontalOverflow, mobile, viewports, visit } from "../support/page.ts";
import { currentScenarios, currentStage } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;
const address = `${currentStage}/race`;

/** Each team's playoff and Shield chances on the cards, by team. */
function shown(page: Page): Promise<Record<string, string[]>> {
  return page
    .locator(".history-team")
    .evaluateAll((cards) =>
      Object.fromEntries(
        (cards as HTMLElement[]).map((card) => [
          card.dataset.team!,
          [...card.querySelectorAll("[data-history-value]")].map((value) => value.textContent),
        ]),
      ),
    );
}

/** The same, from a column of the tables. */
function inTables(page: Page, point: number): Promise<Record<string, string[]>> {
  return page.evaluate((at) => {
    const teams: Record<string, string[]> = {};
    for (const row of document.querySelectorAll<HTMLElement>("[data-history-table] tbody tr"))
      (teams[row.dataset.team!] ??= []).push(row.querySelectorAll("td")[at]!.textContent);
    return teams;
  }, point);
}

const pointCount = (page: Page) =>
  page.locator("[data-history-table]").first().locator("thead th[title]").count();

/** Expects one card to show a point, marked on its chart, and the others the latest. */
async function expectInspected(page: Page, team: string, point: number) {
  const latest = await inTables(page, (await pointCount(page)) - 1);
  const label = page.locator("[data-history-table] thead th[title]").nth(point);
  const card = page.locator(`.history-team[data-team="${team}"]`);
  await expect(card.locator("[data-history-when]")).toHaveText(
    (await label.getAttribute("title"))!,
  );
  expect(await shown(page)).toEqual({ ...latest, [team]: (await inTables(page, point))[team] });
  await expect(card.locator("[data-history-marker]")).toBeVisible();
  await expect(page.locator("[data-history-marker]:visible")).toHaveCount(1);
}

async function expectLatest(page: Page) {
  await expect(page.locator("[data-history-marker]:visible")).toHaveCount(0);
  await expect(page.locator("[data-history-when]:not(:empty)")).toHaveCount(0);
  expect(await shown(page)).toEqual(await inTables(page, (await pointCount(page)) - 1));
}

const heights = (page: Page) =>
  page
    .locator(".history-team")
    .evaluateAll((cards) => cards.map((card) => card.getBoundingClientRect().height));

for (const viewport of viewports) {
  test(`each chart is inspected by itself, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${address}`);
    const last = (await pointCount(page)) - 1;
    expect(last).toBeGreaterThan(5);
    const label = await page
      .locator("[data-history-table] thead th[title]")
      .nth(last)
      .getAttribute("title");
    await expect(page.locator(".history-latest")).toHaveText(`Latest chances: ${label}`);
    await expectLatest(page);
    const before = await heights(page);

    const cards = page.locator(".history-team");
    const teams = await cards.evaluateAll((all) =>
      (all as HTMLElement[]).map((card) => card.dataset.team!),
    );
    const plots = page.locator("[data-history-plot]");

    await test.step("the mouse", async () => {
      await plots.first().hover({ position: { x: 1, y: 40 } });
      await expectInspected(page, teams[0]!, 0);
      expect(await heights(page)).toEqual(before);
      // The latest point is in the middle of the chart, because half the season is left.
      const box = (await plots.nth(1).boundingBox())!;
      await plots.nth(1).hover({ position: { x: box.width - 2, y: 40 } });
      await expectInspected(page, teams[1]!, last);
      await page.locator("h1").hover();
      await expectLatest(page);
    });

    await test.step("the keyboard", async () => {
      const status = page.locator("[data-history-status]");
      await plots.first().focus();
      await expectLatest(page);
      // From the latest chances, back starts at the latest point.
      await page.keyboard.press("ArrowLeft");
      await expectInspected(page, teams[0]!, last);
      await page.keyboard.press("ArrowLeft");
      await expectInspected(page, teams[0]!, last - 1);
      await page.keyboard.press("Home");
      await expectInspected(page, teams[0]!, 0);
      const [playoffs, shield] = (await shown(page))[teams[0]!]!;
      await expect(status).toHaveText(
        new RegExp(`^Matchday 1, .*\\. Playoffs: ${playoffs}\\. Shield: ${shield}$`),
      );
      await page.keyboard.press("ArrowRight");
      await expectInspected(page, teams[0]!, 1);
      await page.keyboard.press("End");
      await expectInspected(page, teams[0]!, last);
      expect(await heights(page)).toEqual(before);
      await page.keyboard.press("Escape");
      await expectLatest(page);
      await expect(status).toBeEmpty();
      await page.keyboard.press("Home");
      await page.keyboard.press("Tab");
      // Each card's button to copy its image comes before its chart.
      await expect(cards.nth(1).locator("[data-share]")).toBeFocused();
      await page.keyboard.press("Tab");
      await expect(plots.nth(1)).toBeFocused();
      await expectLatest(page);
      await expect(status).toBeEmpty();
    });

    await page.locator(".history-details summary").first().click();
    await expect(page.locator("[data-history-table]").first()).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });
}

test("a tap inspects a chart until another place is tapped", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile, touch: true });
  await visit(page, `${await openSite(...season)}${address}`);
  const plots = page.locator("[data-history-plot]");
  const teams = await page
    .locator(".history-team")
    .evaluateAll((all) => (all as HTMLElement[]).map((card) => card.dataset.team!));
  await plots.first().tap({ position: { x: 1, y: 40 } });
  await expectInspected(page, teams[0]!, 0);
  await plots.nth(1).tap({ position: { x: 1, y: 40 } });
  await expectInspected(page, teams[1]!, 0);
  await page.locator("h1").tap();
  await expectLatest(page);
});

test("dragging a finger over a chart scrolls the page and inspects nothing", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ viewport: mobile, touch: true });
  await visit(page, `${await openSite(...season)}${address}`);
  const box = (await page.locator("[data-history-plot]").nth(1).boundingBox())!;
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  const touch = await page.context().newCDPSession(page);
  const send = (type: "touchStart" | "touchMove" | "touchEnd", up: number) =>
    touch.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: type === "touchEnd" ? [] : [{ x, y: y - up }],
    });
  await send("touchStart", 0);
  for (const up of [20, 60, 100, 150]) await send("touchMove", up);
  await send("touchEnd", 150);
  // How far depends on how many of the moves a busy browser handles.
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(0);
  await expectLatest(page);
});

test("without script, the latest chances are there, and nothing to inspect", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ noScript: true });
  await visit(page, `${await openSite(...season)}${address}`);
  await expect(page.locator(".history-latest")).toBeVisible();
  await expect(page.locator(".history-hint")).toBeHidden();
  await expect(page.locator("[data-history-plot][tabindex]")).toHaveCount(0);
  await expectLatest(page);
});
