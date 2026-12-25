import {
  expectBracketLayout,
  expectCardColumns,
  expectOutlooks,
  expectUpcomingMatchLayout,
} from "../support/bracket.ts";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import {
  currentMatches,
  currentPlayoffs,
  forecast,
  playoffScenarios,
} from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

for (const viewport of viewports) {
  for (const { stage, outlooks, finalists } of [
    { stage: "waiting", outlooks: 4, finalists: false },
    { stage: "partial", outlooks: 4, finalists: false },
    { stage: "quarterfinal", outlooks: 3, finalists: false },
    { stage: "unresolved", outlooks: 0, finalists: false },
    { stage: "semifinal", outlooks: 1, finalists: true },
    { stage: "champion", outlooks: 0, finalists: true },
  ] as const) {
    test(`the bracket, ${stage}, ${viewport.name}`, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport });
      const site = await openSite(playoffScenarios[stage], { fromToday: true });
      await visit(page, site + currentPlayoffs);
      await expectNoHorizontalOverflow(page);
      await expectBracketLayout(page, "bracket", [4, 2, 1]);
      await expectCardColumns(page);
      // Only a match whose teams are both known has an outlook, or headings for its numbers.
      await expectOutlooks(page, outlooks);
      await expect(page.locator('[data-bracket-node="final"] .bracket-match-header')).toHaveCount(
        finalists ? 1 : 0,
      );
    });
  }

  test(`a match decided by a shootout, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(playoffScenarios.quarterfinal, { fromToday: true });
    await visit(page, site + currentPlayoffs);
    const card = page.locator('[data-bracket-node="quarterfinal-1"]');
    await expect(card.locator(".bracket-winner .bracket-team-score")).toHaveText("2 (5)");
    await expect(card.locator(".bracket-loser .bracket-team-score")).toHaveText("2 (4)");
    await expect(card.locator(".bracket-match")).toHaveAttribute(
      "aria-label",
      /Match decided on penalties:.*5,.*4/,
    );
    await expect(card.locator(".bracket-facts")).toHaveText("After extra time · Penalties 5–4");
    // It has no xG.
    await expect(card.locator(".bracket-team-xg")).toHaveCount(0);
    await expect(card.locator(".bracket-match-header [role=columnheader]")).toHaveText([
      "Team",
      "Goals",
    ]);

    await visit(page, `${site}${currentMatches}`);
    await expect(page.locator(".fixture-team-identity .bracket-seed")).toHaveText(["1", "8"]);
    // The regular season's matches are below it.
    await expect(page.locator(".fixture-group h2").first()).toContainText("Playoffs");
    await expect(page.locator(".fixture-result").first()).toHaveText("2–2");
    const tags = page.locator(".scheduled .fixture-meta-tag");
    await expect(tags).toHaveText(["Knockout match", "After extra time", "Penalties 5–4"]);
    await expect(tags.last()).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test(`a match to come, in Matches, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(playoffScenarios.partial, { fromToday: true });
    await visit(page, `${site}${currentMatches}`);
    // It is today, so it leads the results, and there is nothing else to come.
    await expect(page.locator("[data-fixture-view-toggle]")).toBeHidden();
    const upcoming = page.locator(".fixture-group").first();
    await expect(upcoming.locator("h2")).toContainText("Playoffs");
    await expect(upcoming.locator(".fixture-match-team")).toHaveCount(2);
    await expect(upcoming.locator(".fixture-result")).toHaveText("vs");
    await expect(page.locator(".fixture-team-advance")).toHaveCount(2);
    await expect(page.locator(".fixture-team-identity .bracket-seed")).toHaveText(["3", "6"]);
    await expectOutlooks(page, 1);
    await expectUpcomingMatchLayout(page, upcoming.locator(".fixtures li"));
    await expectNoHorizontalOverflow(page);
  });

  // The final's match page has its outlook at each venue, and shows one.
  test(`the final's venue can change, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(playoffScenarios.final, { fromToday: true });
    const address = `${site}${currentPlayoffs}/matches/postseason-6`;
    await visit(page, address);
    const venue = (value: string) => page.locator(`[data-venue-control] input[value="${value}"]`);
    // The card and the sections below it each have a part for every venue.
    const parts = page.locator("[data-venue-variant]").filter({ visible: true });
    const expectShown = async (value: string) => {
      await expect(parts).toHaveCount(2);
      for (const part of await parts.all()) {
        await expect(part).toHaveAttribute("data-venue-variant", value);
      }
    };
    const actual = (await page
      .locator("[data-venue-control] input[data-actual]")
      .getAttribute("value"))!;
    const other = actual === "home" ? "neutral" : "home";
    await expectShown(actual);

    await venue(other).check();
    await expect(page).toHaveURL(`${address}#venue=${other}`);
    await expectShown(other);
    await expectNoHorizontalOverflow(page);

    await test.step("a shared link opens on the chosen venue", async () => {
      await visit(page, site + currentPlayoffs);
      await visit(page, `${address}#venue=${other}`);
      await expect(venue(other)).toBeChecked();
      await expectShown(other);
    });

    await test.step("the actual venue isn't in the address", async () => {
      await venue(actual).check();
      await expect(page).toHaveURL(address);
      await expectShown(actual);
    });
  });
}

for (const viewport of [...viewports, { name: "tablet", width: 800, height: 1000 }]) {
  for (const { name, path, isForecast } of [
    { name: "the bracket", path: currentPlayoffs, isForecast: false },
    { name: "the forecast's bracket", path: forecast, isForecast: true },
  ]) {
    test(`${name} has buttons for its rounds if it doesn't fit, ${viewport.name}`, async ({
      newPage,
      openSite,
    }) => {
      const page = await newPage({ viewport });
      const site = await openSite(playoffScenarios.waiting, { fromToday: true });
      await visit(page, site + path);
      if (isForecast) await page.locator('input[name="forecast-view"][value="bracket"]').check();
      else await expectCardColumns(page);
      const bracket = page.locator("[data-bracket-layout]");
      await expect(bracket).toBeVisible();
      const buttons = page.locator(".bracket-round-nav");
      if (viewport.width > 1000) {
        await expect(buttons).toBeHidden();
        return;
      }
      await expect(buttons).toBeVisible();
      const final = bracket.locator("[data-bracket-round] h2").last();
      await expect(final).not.toBeInViewport({ ratio: 1 });
      await buttons.locator("button").last().click();
      await expect(final).toBeInViewport({ ratio: 1 });
      await expectNoHorizontalOverflow(page);
    });
  }
}
