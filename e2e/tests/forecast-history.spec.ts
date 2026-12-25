import type { Page } from "@playwright/test";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { currentScenarios, currentStage } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;
const address = `${currentStage}/forecast-history`;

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

for (const viewport of viewports) {
  test(`the slider and the charts pick a matchday, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${address}`);
    const slider = page.locator("[data-history-slider]");
    const last = Number(await slider.getAttribute("max"));
    expect(last).toBeGreaterThan(5);
    const latest = await inTables(page, last);
    expect(await shown(page)).toEqual(latest);

    await slider.focus();
    await page.keyboard.press("Home");
    await expect(slider).toHaveAttribute("aria-valuetext", /^Matchday 1, /);
    await expect(page.locator("[data-history-label]")).toHaveText(/^Matchday 1, /);
    const first = await inTables(page, 0);
    expect(first).not.toEqual(latest);
    expect(await shown(page)).toEqual(first);

    // The latest point is in the middle of the chart, because half the season is left.
    const plot = page.locator("[data-history-plot]").first();
    const box = (await plot.boundingBox())!;
    await plot.click({ position: { x: box.width - 2, y: box.height / 2 } });
    await expect(slider).toHaveValue(String(last));
    expect(await shown(page)).toEqual(latest);

    await page.locator(".history-details summary").first().click();
    await expect(page.locator("[data-history-table]").first()).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });
}

test("without script, the latest chances are there, and no slider", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ noScript: true });
  await visit(page, `${await openSite(...season)}${address}`);
  await expect(page.locator("[data-history-control]")).toBeHidden();
  await expect(page.locator("[data-history-latest]")).toBeVisible();
  const last = (await page.locator("[data-history-table] thead").first().locator("th").count()) - 2;
  expect(await shown(page)).toEqual(await inTables(page, last));
});
