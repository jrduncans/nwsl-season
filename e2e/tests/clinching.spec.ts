import type { Page } from "@playwright/test";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { currentScenarios, currentStage } from "../support/scenarios.ts";
import { readStandings } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";
import { localParts, type Zone } from "../support/times.ts";

const path = `${currentStage}/clinching`;

/** Opens and closes a closed disclosure with each key that must work on one. */
async function expectKeyboardDisclosure(page: Page, selector: string): Promise<void> {
  const details = page.locator(selector).first();
  const summary = details.locator("> summary");
  const content = details.locator("> :not(summary)").first();
  await expect(details).toHaveJSProperty("open", false);
  await summary.focus();
  await expect(summary).toBeFocused();
  for (const key of ["Enter", "Space"]) {
    await page.keyboard.press(key);
    await expect(details).toHaveJSProperty("open", true);
    await expect(content).toBeVisible();
    await page.keyboard.press(key);
    await expect(details).toHaveJSProperty("open", false);
    await expect(content).toBeHidden();
  }
}

// The next match is always an hour away. Whatever the time is now, its date in one of these
// zones isn't its date in UTC.
const farZones: Zone[] = [
  { id: "Pacific/Kiritimati", minutes: 14 * 60, label: "GMT+14" },
  { id: "Pacific/Pago_Pago", minutes: -11 * 60, label: "GMT-11" },
];
for (const zone of farZones) {
  test(`the matchday's date is in the visitor's zone, ${zone.id}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ timezone: zone.id });
    const site = await openSite(currentScenarios.lateSeason, { fromToday: true });
    await visit(page, site + path);
    const date = page.locator(".clinching-matchday time").first();
    const instant = (await date.getAttribute("data-local-date"))!;
    await expect(date).toHaveText(localParts(instant, zone).day);
  });
}

for (const viewport of viewports) {
  test(`a team that can clinch, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(currentScenarios.lateSeason, { fromToday: true });
    await visit(page, site + path);
    const card = page
      .locator("article.clinching-opportunity")
      .filter({ has: page.getByRole("heading", { name: "Team 0 FC", exact: true }) });
    await expect(card).toHaveCount(1);
    await expect(
      card.locator(".clinching-outcome h4", { hasText: "Can clinch a playoff spot" }),
    ).toBeVisible();
    await expect(card.locator(".clinching-answer-yes").first()).toContainText("Clinches");

    await expectNoHorizontalOverflow(page);
  });

  test(`a team that needs a rival to slip up, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(currentScenarios.lateSeasonNeeds, { fromToday: true });
    await visit(page, site);
    const points = new Map((await readStandings(page)).map((row) => [row.id, row.points]));
    expect(["team-0", "team-8", "team-9"].map((id) => points.get(id))).toEqual([47, 46, 44]);

    await visit(page, site + path);
    const needs = page.locator(
      ".clinching-opportunity .clinching-answer-open .clinching-result-state",
    );
    await expect(needs.first()).toContainText("Clinches if");
    await expect(needs.first()).toBeVisible();
    await expectKeyboardDisclosure(page, "details.clinching-score-disclosure");
    await expectNoHorizontalOverflow(page);
  });

  // Too early in the season for a matchday to settle anything.
  test(`the matches that clinch without help, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
    await visit(page, site + path);
    await expectKeyboardDisclosure(page, "details.clinching-statement");
    await expectNoHorizontalOverflow(page);
  });
}
