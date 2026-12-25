import type { Page } from "@playwright/test";
import { desktop, expectNoHorizontalOverflow, mobile, viewports, visit } from "../support/page.ts";
import { currentScenarios, currentStage, forecast, scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const menu = (page: Page) => page.locator(".site-nav a");
const items = ["Standings", "Race", "Matches", "Clinching", "Forecast", "Explore"];
const pastItems = items.map((item) => (item === "Clinching" ? "Playoffs" : item));

/** The items of each row of the menu. */
async function rows(page: Page): Promise<string[][]> {
  const found = await menu(page).evaluateAll((links) =>
    links.map((link) => [Math.round(link.getBoundingClientRect().top), link.textContent] as const),
  );
  return [...Map.groupBy(found, ([top]) => top).values()].map((row) => row.map(([, text]) => text));
}

for (const { name, width, height, expected } of [
  { ...desktop, expected: [items] },
  { name: "tablet", width: 768, height: 1024, expected: [items] },
  { ...mobile, expected: [items.slice(0, 4), items.slice(4)] },
  { name: "small phone", width: 320, height: 640, expected: [items.slice(0, 4), items.slice(4)] },
]) {
  test(`the menu's rows, ${name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport: { name, width, height } });
    await visit(page, await openSite(currentScenarios.halfSeason, { fromToday: true }));
    expect(await rows(page)).toEqual(expected);
    await expectNoHorizontalOverflow(page);
  });
}

test("another season has the same page, or the nearest", async ({ openSite, page }) => {
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  const pick = (season: string) => page.locator("#season-selector").selectOption(season);
  await visit(page, `${site}${currentStage}/race`);
  await pick("2025");
  await expect(page).toHaveURL(`${site}seasons/2025/regular-season/race`);
  await expect(menu(page)).toHaveText(pastItems);
  await expect(page.locator("#season-selector")).toHaveValue("2025");

  // What can be clinched is what the Playoffs settled.
  await pick("2026");
  await page.locator(".site-nav").getByRole("link", { name: "Clinching" }).click();
  await expect(page).toHaveURL(`${site}${currentStage}/clinching`);

  // The forecast is only of this season.
  await page.locator(".site-nav").getByRole("link", { name: "Forecast" }).click();
  await expect(page).toHaveURL(site + forecast);
  await pick("2025");
  await expect(page).toHaveURL(`${site}seasons/2025/regular-season`);
});

test("Explore has the season picker too", async ({ openSite, page }) => {
  const site = await openSite(scenarios.thresholds);
  await visit(page, `${site}explore`);
  const picker = page.locator("#season-selector");
  await picker.selectOption("2024");
  await expect(page).toHaveURL(`${site}seasons/2024/regular-season`);
});

for (const viewport of viewports) {
  test(`every page is there before the first match, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const site = await openSite(currentScenarios.preseason, { fromToday: true });
    await visit(page, site + currentStage);
    await expect(menu(page)).toHaveText(items);
    await expect(page.locator(".title-note")).toHaveText(/^The season starts [A-Z]\w+ \d+\.$/);
    const teams = page.locator(".simple-table tbody tr");
    await expect(teams).toHaveCount(16);
    await expect(teams.first().locator("td").first()).toHaveText("–");
    await expect(teams.first().locator("td").last()).toHaveText("0");
    await expect(teams.first().locator("td").last()).toBeInViewport();
    await expectNoHorizontalOverflow(page);

    await visit(page, `${site}${currentStage}/race`);
    await expect(page.locator(".history-latest")).toHaveText("Latest chances: Preseason");
    await expect(page.locator(".history-team")).toHaveCount(16);
    await expect(page.locator(".history-plot polyline")).toHaveCount(0);
    await expectNoHorizontalOverflow(page);

    await visit(page, `${site}${currentStage}/clinching`);
    await expect(page.locator(".clinching-goal h2")).toHaveText([
      "The Shield",
      "A home playoff game",
      "A playoff spot",
    ]);
    await visit(page, site + forecast);
    await expect(page.locator("h1")).toHaveText("2026 preseason odds");
  });
}
