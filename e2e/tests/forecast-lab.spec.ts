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

/** The teams in the match that the builder has chosen. */
function readChosenMatch(page: Page) {
  return page.locator("#forecast-fixture").evaluate((select: HTMLSelectElement) => {
    const { homeTeam, homeCode, awayTeam, awayCode } = select.selectedOptions[0]!.dataset;
    return { homeTeam, homeCode, awayTeam, awayCode } as Record<string, string>;
  });
}

for (const viewport of viewports) {
  test(`building a scenario, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${path}`);
    const { team, match, matches, result, add, added, status, apply, applied } = builder(page);
    await expect(fixedResults(page)).toHaveText("0");
    await expect(matches).toHaveCount(halfSeason.matches - halfSeason.played);
    await expect(page.locator("#forecast-pending")).toBeHidden();
    await expect(apply).toBeDisabled();

    await test.step("a team's matches say where they are", async () => {
      await team.selectOption("team-0");
      await expect(matches).toHaveCount(matchesLeft);
      const options = await matches.evaluateAll((all) =>
        (all as HTMLOptionElement[]).map(({ dataset, textContent }) => ({
          home: dataset.homeTeamId,
          away: dataset.awayTeamId,
          names: [dataset.homeTeam, dataset.awayTeam],
          text: textContent,
        })),
      );
      for (const { home, away, names, text } of options) {
        expect([home, away]).toContain("team-0");
        expect(text).toContain(
          home === "team-0" ? ` · Home vs ${names[1]}` : ` · Away at ${names[0]}`,
        );
      }
    });

    await test.step("the results name the match's teams", async () => {
      const before = await readChosenMatch(page);
      await match.selectOption({ index: 1 });
      const chosen = await readChosenMatch(page);
      expect(chosen).not.toEqual(before);
      const home = page.locator('[data-forecast-outcome="h"]');
      const away = page.locator('[data-forecast-outcome="a"]');
      await expect(home.locator(".team-full")).toHaveText(chosen.homeTeam!);
      await expect(home.locator(".team-code")).toHaveText(chosen.homeCode!);
      await expect(away.locator(".team-full")).toHaveText(chosen.awayTeam!);
      await expect(away.locator(".team-code")).toHaveText(chosen.awayCode!);
    });

    await test.step("a match with a result leaves the list", async () => {
      await result("d").check();
      await add.click();
      await expect(added).toHaveCount(1);
      await expect(added).toContainText("Draw");
      await expect(matches).toHaveCount(matchesLeft - 1);
      await expect(status).toHaveText("1 new assumption ready to apply.");
      await expect(apply).toHaveText("Apply scenario (1)");
      await expect(apply).toBeEnabled();
    });

    const kept = await readChosenMatch(page);
    await result("a").check();
    await add.click();
    await expect(added).toHaveCount(2);
    await expect(matches).toHaveCount(matchesLeft - 2);
    await expect(status).toHaveText("2 new assumptions ready to apply.");
    await expect(apply).toHaveText("Apply scenario (2)");

    await test.step("removing a result puts its match back", async () => {
      await added.first().getByRole("button", { name: "Remove" }).click();
      await expect(added).toHaveCount(1);
      await expect(added).toContainText(`${kept.awayTeam} win`);
      await expect(matches).toHaveCount(matchesLeft - 1);
    });

    await test.step("applying it fixes the result that's left", async () => {
      await apply.click();
      await expectScenario(page, withFixedResults);
      expect(new URL(page.url()).pathname).toBe(`/${path}`);
      await expect(page.locator("h1")).toHaveText("2026 playoff and Shield odds");
      await expect(fixedResults(page)).toHaveText("1");
      await expect(applied).toHaveCount(1);
      await expect(applied).toContainText(`${kept.awayTeam} win`);
      await expect(page.getByRole("button", { name: "Reset all assumptions" })).toBeVisible();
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
    const { add, added } = builder(page);
    await expect(table).toBeVisible();
    await expect(heatmap).toBeHidden();
    const distribution = table.locator(".forecast-distribution").first();
    await distribution.locator("summary").click();
    await add.click();
    await expect(added).toHaveCount(1);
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
    await expect(added).toHaveCount(1);
    expect(page.url()).toBe(address);
  });
}

test("a scenario's address opens it again", async ({ newPage, openSite, page }) => {
  await visit(page, `${await openSite(...season)}${path}`);
  const { team, result, add, apply, applied } = builder(page);
  await team.selectOption("team-0");
  await result("d").check();
  await add.click();
  await apply.click();
  await expectScenario(page, withFixedResults);
  await expect(applied).toHaveCount(1);
  await expect(applied).toContainText("Draw");
  const fixed = await applied.allTextContents();

  const reopened = await newPage();
  await visit(reopened, page.url());
  await expect(builder(reopened).applied).toHaveText(fixed);
  await expect(fixedResults(reopened)).toHaveText("1");
});

test("the browser calculates a scenario, with the engine and the season's data", async ({
  openSite,
  page,
}) => {
  const loaded = recordFiles(page);
  await visit(page, `${await openSite(...season)}${path}`);
  const match = await builder(page).match.inputValue();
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
  const { team, add, apply } = builder(page);
  await team.selectOption("team-0");
  await add.click();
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
  await expect(page.locator("#forecast-pending")).toBeHidden();
  await expect(page.locator("#forecast-update-button")).toHaveJSProperty("disabled", true);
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

  test("the builder offers the results of the match it names", async ({ openSite, page }) => {
    const site = await openSite(...season);
    await visit(page, `${site}${path}`);
    await openSettings(page);
    const { team, match, matches } = builder(page);
    await team.selectOption("team-3");
    await match.selectOption({ index: 4 });
    const chosen = await readChosenMatch(page);
    await visit(page, `${site}model-evaluation`);
    await page.goBack();
    await expect(team).toHaveValue("team-3");
    await expect(matches).toHaveCount(matchesLeft);
    expect(await readChosenMatch(page)).toEqual(chosen);
    await expect(page.locator('[data-forecast-outcome="h"] .team-full')).toHaveText(
      chosen.homeTeam!,
    );
    await expect(page.locator('[data-forecast-outcome="a"] .team-full')).toHaveText(
      chosen.awayTeam!,
    );
  });
});
