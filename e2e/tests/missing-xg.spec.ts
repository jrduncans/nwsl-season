import { expectNoHorizontalOverflow, mobile, visit } from "../support/page.ts";
import { currentMatches, currentScenarios, currentStage, forecast } from "../support/scenarios.ts";
import { halfSeason, lateSeason, readStandings } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";

// Every team has some matches with xG, and some without. The text is the same at both
// widths, and the long notices are likelier to overflow on a phone.
const season = [currentScenarios.lateSeasonHalfXG, { fromToday: true }] as const;

test("Compare teams says why it has no xG", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(...season);
  for (const display of ["gap", "scatter"]) {
    await test.step(display, async () => {
      await visit(page, `${site}explore#display=${display}`);
      const warning = page.locator("[data-team-warning]");
      await expect(warning).toBeVisible();
      await expect(warning).toHaveText(
        "Some match xG data is missing. Affected teams have no xG comparison yet.",
      );
      const empty = page.locator(`[data-team-${display}-empty]`);
      await expect(empty).toBeVisible();
      await expect(empty).toHaveText(
        "No teams have complete xG differential for this measure yet.",
      );
      await expectNoHorizontalOverflow(page);
    });
  }

  await visit(page, `${site}explore#display=quadrant&quadrant-data=xg`);
  const missing = page.locator("[data-team-quadrant-missing]");
  await expect(missing).toBeVisible();
  await expect(missing).toContainText("Incomplete xG for Team 0 FC, Team 1 FC, ");
  await expectNoHorizontalOverflow(page);
});

test("the season's pages work, and the standings say how much xG is missing", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(...season);

  await visit(page, site + currentStage);
  const { played } = lateSeason;
  await expect(page.locator(".data-warning", { hasText: "Incomplete xG data" })).toContainText(
    `xG is unavailable for ${played / 2} of ${played} completed matches`,
  );
  expect(await readStandings(page)).toHaveLength(halfSeason.teams);
  await expectNoHorizontalOverflow(page);

  await visit(page, site + forecast);
  await expect(page.locator("[data-forecast-controls] > summary")).toContainText(
    "Forecast settings",
  );
  await expect(page.locator(".forecast-table tbody tr")).toHaveCount(halfSeason.teams);
  await expectNoHorizontalOverflow(page);

  await visit(page, site + currentMatches);
  await expect(page.locator("[data-fixture-home-team]")).toHaveCount(halfSeason.matches);
  await expectNoHorizontalOverflow(page);
});
