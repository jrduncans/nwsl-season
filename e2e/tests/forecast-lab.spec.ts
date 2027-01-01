import type { Page } from "@playwright/test";
import {
  builder,
  defaultModel,
  engineFile,
  expectScenario,
  fixedResults,
  otherModel,
  readScenario,
  recordFiles,
  setHash,
  withFixedResults,
} from "../support/forecast.ts";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { currentScenarios } from "../support/scenarios.ts";
import { halfSeason } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;
const path = "forecast";

/** Each team has a match left against every other. */
const matchesLeft = halfSeason.teams - 1;

for (const viewport of viewports) {
  test(`building a scenario, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${path}`);
    const { team, matchdays, matches, result, picked, applied, status, apply } = builder(page);
    await expect(fixedResults(page)).toHaveText("0");
    await expect(matches).toHaveCount(halfSeason.matches - halfSeason.played);
    await expect(picked).toHaveCount(0);
    await expect(status).toHaveText("No results picked Every remaining match is simulated.");
    await expect(apply).toBeDisabled();

    await test.step("only the next matchday is open", async () => {
      await expect(matchdays).toHaveCount(halfSeason.matchdaysLeft);
      await expect(matchdays.first()).toHaveJSProperty("open", true);
      await expect(matchdays.nth(1)).toHaveJSProperty("open", false);
      await expect(matches.filter({ visible: true })).toHaveCount(halfSeason.teams / 2);
    });

    await test.step("a team's matches all show", async () => {
      await team.selectOption("team-0");
      const shown = matches.filter({ visible: true });
      await expect(shown).toHaveCount(matchesLeft);
      for (const teams of await shown.evaluateAll((all) =>
        (all as HTMLElement[]).map((match) => match.dataset.teamIds!.split(" ")),
      )) {
        expect(teams).toContain("team-0");
      }
      await expectNoHorizontalOverflow(page);
    });

    await test.step("a match has one result, and picking it again clears it", async () => {
      const match = matches.filter({ visible: true }).first();
      await result(match, "h").click();
      await expect(result(match, "h")).toHaveAttribute("aria-pressed", "true");
      await result(match, "d").click();
      await expect(result(match, "h")).toHaveAttribute("aria-pressed", "false");
      await expect(result(match, "d")).toHaveAttribute("aria-pressed", "true");
      await expect(status).toHaveText("1 of 12 picked Apply to update the odds.");
      await expect(apply).toBeEnabled();
      await result(match, "d").click();
      await expect(picked).toHaveCount(0);
      await expect(apply).toBeDisabled();
    });

    await test.step("a closed matchday lists its picks", async () => {
      await team.selectOption("");
      const matchday = matchdays.first();
      const today = matchday.locator("[data-scenario-match]");
      const codes = (at: number) => today.nth(at).locator(".team-code").allTextContents();
      const [first, second, third] = [await codes(0), await codes(1), await codes(2)];
      await result(today.nth(0), "h").click();
      await result(today.nth(1), "d").click();
      await result(today.nth(2), "a").click();
      const list = matchday.locator("[data-scenario-picks]");
      const count = matchday.locator("[data-scenario-count]");
      await expect(list).toBeHidden();
      await expect(count).toHaveText("3 picked");
      await matchday.locator("summary").click();
      await expect(count).toBeHidden();
      await expect(list).toHaveText(
        `${first[0]} win vs ${first[1]}, ${second[0]}–${second[1]} draw, ${third[1]} win at ${third[0]}`,
      );
      await expect(list).toBeVisible();
      await expectNoHorizontalOverflow(page);
    });

    await test.step("applying them fixes those results", async () => {
      await apply.click();
      await expectScenario(page, withFixedResults);
      expect(new URL(page.url()).pathname).toBe(`/${path}`);
      await expect(page.locator("h1")).toHaveText("2026 playoff and Shield odds");
      await expect(fixedResults(page)).toHaveText("3");
      await expect(applied).toHaveCount(3);
      await expect(picked).toHaveCount(3);
      await expect(status).toHaveText("3 of 12 picked The odds include these results.");
      await expect(apply).toBeDisabled();
      // It stays closed.
      await expect(matchdays.first()).toHaveJSProperty("open", false);
    });

    await test.step("applying a change replaces them", async () => {
      await matchdays.first().locator("summary").click();
      await result(matches.nth(0), "h").click();
      await result(matches.nth(1), "a").click();
      await expect(applied).toHaveCount(3);
      await apply.click();
      await expect(fixedResults(page)).toHaveText("2");
      await expectScenario(page, withFixedResults);
      await expect(applied).toHaveCount(2);
      await expect(result(matches.nth(1), "a")).toHaveAttribute("aria-pressed", "true");
    });
    await expectNoHorizontalOverflow(page);
  });

  // Changing the view must not lose what's open or not applied yet.
  test(`the table and heatmap show the same forecast, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${path}`);

    await test.step("Forecast settings opens everything at once", async () => {
      const settings = page.locator("[data-forecast-controls]");
      await expect(settings).toHaveJSProperty("open", false);
      await expect(page.locator("#forecast-model")).toBeHidden();
      await settings.locator("summary").click();
      for (const part of [
        "#forecast-model",
        "#forecast-comparison",
        ".forecast-model-detail",
        ".forecast-evaluation-link",
        ".forecast-meta",
      ]) {
        await expect(settings.locator(part)).toBeVisible();
      }
      await expectNoHorizontalOverflow(page);
      await settings.locator("summary").click();
    });

    const table = page.locator('[data-forecast-view-panel="table"]');
    const heatmap = page.locator('[data-forecast-view-panel="heatmap"]');
    const view = (value: string) => page.locator(`input[name="forecast-view"][value="${value}"]`);
    const { matches, result, picked } = builder(page);
    await expect(table).toBeVisible();
    await expect(heatmap).toBeHidden();
    const distribution = table.locator(".forecast-distribution").first();
    await distribution.locator("summary").click();
    await result(matches.first(), "h").click();
    await expect(picked).toHaveCount(1);
    const address = page.url();
    const forecast = await table.textContent();

    await view("heatmap").check();
    await expect(heatmap).toBeVisible();
    await expect(table).toBeHidden();
    await expect(heatmap.locator("tbody tr")).toHaveCount(halfSeason.teams);
    // A chance of each place.
    await expect(heatmap.locator("tbody tr").first().locator("td")).toHaveCount(halfSeason.teams);
    await expectNoHorizontalOverflow(page);

    await view("table").check();
    await expect(table).toBeVisible();
    await expect(heatmap).toBeHidden();
    await expect(distribution).toHaveJSProperty("open", true);
    expect(await table.textContent()).toBe(forecast);
    await expect(picked).toHaveCount(1);
    expect(page.url()).toBe(address);
  });
}

test("a scenario's address opens it again", async ({ newPage, openSite, page }) => {
  await visit(page, `${await openSite(...season)}${path}`);
  const { matches, result, apply } = builder(page);
  await result(matches.first(), "d").click();
  await apply.click();
  await expectScenario(page, withFixedResults);

  const reopened = await newPage();
  await visit(reopened, page.url());
  await expect(fixedResults(reopened)).toHaveText("1");
  const { matches: same, picked } = builder(reopened);
  await expect(picked).toHaveCount(1);
  await expect(builder(reopened).result(same.first(), "d")).toHaveAttribute("aria-pressed", "true");
});

test("a scenario has up to twelve results, and they can all be cleared", async ({
  openSite,
  page,
}) => {
  await visit(page, `${await openSite(...season)}${path}`);
  const { team, matches, result, status, clear, apply } = builder(page);
  await team.selectOption("team-0");
  const shown = matches.filter({ visible: true });
  for (let at = 0; at < 12; at++) await result(shown.nth(at), "h").click();
  await expect(status).toContainText("12 of 12 picked");
  await expect(status).toContainText("Clear one to pick another match.");
  await expect(result(shown.nth(12), "h")).toBeDisabled();

  await test.step("clearing one makes room for another", async () => {
    await result(shown.nth(0), "h").click();
    await result(shown.nth(12), "a").click();
    await expect(result(shown.nth(0), "h")).toBeDisabled();
  });

  await apply.click();
  await expectScenario(page, withFixedResults);
  await expect(fixedResults(page)).toHaveText("12");
  await expect(team).toHaveValue("team-0");
  await expect(shown).toHaveCount(matchesLeft);

  await test.step("clearing them all goes back to the plain page", async () => {
    await clear.click();
    await expect(apply).toBeFocused();
    await expect(status).toHaveText("No results picked Apply to update the odds.");
    await apply.click();
    await expect(fixedResults(page)).toHaveText("0");
    await expect(status).toHaveText("No results picked Every remaining match is simulated.");
    expect(readScenario(page).size).toBe(0);
  });
});

test("the browser calculates a scenario, with the engine and the season's data", async ({
  openSite,
  page,
}) => {
  const loaded = recordFiles(page);
  await visit(page, `${await openSite(...season)}${path}`);
  const match = await builder(page).matches.first().getAttribute("data-scenario-match");
  const scenario = `c=${otherModel}&p=${match}%3Aa`;
  await setHash(page, scenario);
  await expectScenario(page, new RegExp(`#${scenario}$`));
  await expect(page.locator(".forecast-comparison")).toBeVisible();
  await expect(fixedResults(page)).toHaveText("1");
  expect(loaded).toContainEqual(expect.stringMatching(engineFile));
  expect(loaded).toContain("/forecast/data/2026-regular-season.json");
});

test("a scenario that can't be calculated leaves the page's own forecast", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ mayFail: /\/static\/engine\./ });
  let missing = true;
  await page
    .context()
    .route("**/static/engine.*", (route) =>
      missing ? route.fulfill({ status: 404 }) : route.continue(),
    );
  await visit(page, `${await openSite(...season)}${path}`);
  const status = page.locator("[data-scenario-status]");
  const message = page.locator("[data-scenario-message]");
  const comparison = page.locator(".forecast-comparison");

  await test.step("without the engine, it says so", async () => {
    await page.locator("[data-forecast-controls] > summary").click();
    await page.locator("#forecast-comparison").selectOption(otherModel);
    await expect(message).toContainText("Couldn't calculate this scenario");
    await expect(status).toBeVisible();
    await expect(page.locator("[data-scenario-clear]")).toHaveText("Clear scenario");
    await expect(comparison).toHaveCount(0);
    await expect(page.locator(".forecast-table tbody tr")).toHaveCount(halfSeason.teams);
  });

  await test.step("Try again calculates it", async () => {
    missing = false;
    await page.locator("[data-scenario-retry]").click();
    await expectScenario(page, new RegExp(`#c=${otherModel}$`));
    await expect(comparison).toBeVisible();
  });

  await test.step("one that the engine refuses doesn't leave the last one", async () => {
    await setHash(page, "p=not-a-match%3Ah");
    await expect(message).toContainText("Showing the page without your scenario.");
    await expect(status).toBeVisible();
    await expect(comparison).toHaveCount(0);
    await page.locator("[data-scenario-clear]").click();
    await expect(status).toBeHidden();
    expect(readScenario(page).size).toBe(0);
  });
});

test("a scenario stays when the model or its comparison changes", async ({ openSite, page }) => {
  await visit(page, `${await openSite(...season)}${path}`);
  const settings = page.locator("[data-forecast-controls]");
  const model = page.locator("#forecast-model");
  const compared = page.locator("#forecast-comparison");
  const comparison = page.locator(".forecast-comparison");
  await expect(comparison).toHaveCount(0);
  const { matches, result, apply } = builder(page);
  await result(matches.first(), "h").click();
  await apply.click();
  await expectScenario(page, withFixedResults);
  const fixed = readScenario(page).getAll("p");
  expect(fixed).toHaveLength(1);

  await test.step("choosing a comparison", async () => {
    // A model can't be compared with itself.
    const itself = compared.locator(`option[value="${defaultModel}"]`);
    await expect(itself).toHaveJSProperty("disabled", true);
    await settings.locator("summary").click();
    await compared.selectOption(otherModel);
    await expectScenario(page, new RegExp(`#c=${otherModel}&`));
    expect(readScenario(page).getAll("p")).toEqual(fixed);
    await expect(comparison.locator("h2")).toHaveText(/^.+ vs Results Poisson$/);
    await expect(comparison.locator("table tbody tr")).toHaveCount(halfSeason.teams);
    await expect(model).toHaveValue(defaultModel);
    await expect(compared).toHaveValue(otherModel);
    await expect(fixedResults(page)).toHaveText("1");
    await expect(settings).toHaveJSProperty("open", true);
    await expectNoHorizontalOverflow(page);
  });

  await test.step("choosing the compared model ends the comparison", async () => {
    await model.selectOption(otherModel);
    await expectScenario(page, new RegExp(`/forecast/${otherModel}#p=`));
    await expect(model).toHaveValue(otherModel);
    await expect(comparison).toHaveCount(0);
    expect(readScenario(page).getAll("p")).toEqual(fixed);
    await expect(fixedResults(page)).toHaveText("1");
  });
});

test("without script, there's a forecast, and nothing that needs a server", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ noScript: true });
  await visit(page, `${await openSite(...season)}${path}`);
  await expect(page.locator('[data-forecast-view-panel="table"]')).toBeVisible();
  await expect(page.locator('[data-forecast-view-panel="heatmap"]')).toBeHidden();
  await expect(page.locator('input[name="forecast-view"][value="heatmap"]')).toBeDisabled();
  const { team, matches, result, apply } = builder(page);
  await expect(team).toBeDisabled();
  await expect(result(matches.first(), "h")).toBeDisabled();
  await expect(apply).toBeDisabled();
  await expect(page.locator("main form[action], main a[href*='?']")).toHaveCount(0);
  // Forecast settings is closed.
  await expect(fixedResults(page)).toHaveText("0");
});

test.describe("after Back loads the page again", () => {
  /** Opens Forecast settings, which also loads the engine, so leaving doesn't cancel that. */
  const openSettings = async (page: Page) => {
    const loaded = [/\/engine\.[0-9a-f]+\.wasm$/, /\/2026-regular-season\.json$/].map((file) =>
      page.waitForEvent("requestfinished", (request) => file.test(request.url())),
    );
    await page.locator(".forecast-controls summary").click();
    await Promise.all(loaded);
  };

  test("the settings name the page's own model", async ({ openSite, page }) => {
    await visit(page, `${await openSite(...season)}${path}`);
    await openSettings(page);
    const model = page.locator("#forecast-model");
    await model.selectOption(otherModel);
    await page.waitForURL(new RegExp(otherModel));
    await expect(model).toHaveValue(otherModel);
    await page.goBack();
    await expect(page).toHaveURL(new RegExp(`${path}$`));
    await expect(model).toHaveValue(defaultModel);
    const comparison = page.locator("#forecast-comparison");
    await expect(comparison).toHaveValue("");
    await expect(comparison.locator("option:disabled")).toHaveAttribute("value", defaultModel);
  });

  test("the builder shows the matches of the team it names", async ({ openSite, page }) => {
    const site = await openSite(...season);
    await visit(page, `${site}${path}`);
    await openSettings(page);
    const { team, matches } = builder(page);
    await team.selectOption("team-3");
    await visit(page, `${site}model-evaluation`);
    await page.goBack();
    await expect(team).toHaveValue("team-3");
    await expect(matches.filter({ visible: true })).toHaveCount(matchesLeft);
  });
});
