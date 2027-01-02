import type { Page } from "@playwright/test";
import { expectBracketLayout, expectForecastTableReadable } from "../support/bracket.ts";
import {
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
import { currentStage, forecast, playoffScenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const path = forecast;

/** The page's parts. */
function parts(page: Page) {
  const summary = page.locator(".playoff-scenario-summary");
  return {
    table: page.locator(".playoffs-forecast-table"),
    heatmap: page.locator(".playoffs-heatmap"),
    bracket: page.locator(".playoff-forecast-bracket"),
    view: (value: "table" | "heatmap" | "bracket") =>
      page.locator(`input[name="forecast-view"][value="${value}"]`),
    match: page.locator("#playoff-match"),
    winner: page.locator("#playoff-selection"),
    winners: page.locator("#playoff-selection option"),
    apply: page.locator(".playoff-scenario-form button"),
    summary,
    applied: page.locator(".forecast-assumptions li"),
    remove: page.locator(".forecast-assumptions button"),
    reset: summary.locator("> button"),
  };
}

for (const viewport of viewports) {
  // `out` is how many teams have lost.
  for (const { stage, out } of [
    { stage: "waiting", out: 0 },
    { stage: "partial", out: 0 },
    { stage: "quarterfinal", out: 1 },
    { stage: "semifinal", out: 6 },
    { stage: "unresolved", out: 0 },
  ] as const) {
    test(`each view of the forecast, ${stage}, ${viewport.name}`, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport });
      const site = await openSite(playoffScenarios[stage], { fromToday: true });
      await visit(page, site + path);
      const { table, heatmap, bracket, view } = parts(page);
      await expect(table).toBeVisible();
      const champion = await table.locator("tbody tr td:nth-child(2)").allTextContents();
      expect(champion).toHaveLength(8);
      if (stage === "unresolved") {
        expect(new Set(champion)).toEqual(new Set(["—"]));
      } else {
        expect(champion.slice(8 - out)).toEqual(Array(out).fill("0%"));
        for (const chance of champion.slice(0, 8 - out)) {
          expect(Number.parseFloat(chance), chance).toBeGreaterThan(0);
        }
      }
      await expect(table.locator("tbody tr.playoff-team-out")).toHaveCount(out);
      await expectNoHorizontalOverflow(page);
      await expectForecastTableReadable(page);

      await view("heatmap").check();
      await expect(heatmap).toBeVisible();
      await expect(table).toBeHidden();
      await expectNoHorizontalOverflow(page);

      await view("bracket").check();
      await expect(bracket).toBeVisible();
      await expect(heatmap).toBeHidden();
      await expectNoHorizontalOverflow(page);
      // The rounds that aren't decided: from the semifinals, or only the final, and the winner.
      await expectBracketLayout(page, "forecast", stage === "semifinal" ? [1, 1] : [2, 1, 1]);
    });
  }

  test(`once there's a champion, the forecast has an early look at next season, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const site = await openSite(playoffScenarios.champion, { fromToday: true });
    await visit(page, site + path);
    await expect(page.locator("h1")).toHaveText("An early look at 2027");
    await expect(page.getByRole("link", { name: "NWSL Elo Projections" })).toHaveAttribute(
      "href",
      "https://tlarner1.github.io/nwsl-predictions/",
    );
    await expectNoHorizontalOverflow(page);
    await expect(page.locator(".data-warning:visible")).toContainText(
      "Roster changes aren’t included.",
    );
    const table = page.locator(".forecast-table");
    await expect(table.locator("tbody tr")).toHaveCount(16);
    const notes = table.locator(".forecast-note");
    await expect(notes).toHaveCount(16);
    await expect(notes.first()).toBeVisible();
    await expect(notes.first()).toHaveText(/^2026: \d+(st|nd|rd|th)/);
    // Each fits its column, so no team's name is cut off by it.
    const cells = await table
      .locator("tbody th")
      .evaluateAll((all) => all.map((cell) => cell.scrollWidth - cell.clientWidth));
    expect(Math.max(...cells)).toBeLessThanOrEqual(0);
    await expectNoHorizontalOverflow(page);

    await page.locator('input[name="forecast-view"][value="heatmap"]').check();
    await expect(page.locator(".forecast-heatmap")).toBeVisible();
    await expect(table).toBeHidden();
    await expectNoHorizontalOverflow(page);

    await page.getByRole("link", { name: "How 2026 played out" }).click();
    await expect(page).toHaveURL(`${site}${currentStage}/race`);
  });

  test(`a scenario stays as the view and comparison change, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const site = await openSite(playoffScenarios.waiting, { fromToday: true });
    await visit(page, site + path);
    const { table, view, match, winner, winners, apply, summary, applied, remove, reset } =
      parts(page);

    await test.step("the winners are the chosen match's teams", async () => {
      await match.selectOption("quarterfinal-2");
      // The fourth and fifth seeds.
      const teams = ["team-11", "team-12"];
      await expect(winners).toHaveCount(2);
      expect(
        await winners.evaluateAll((all) => all.map((each) => (each as HTMLOptionElement).value)),
      ).toEqual(teams.map((team) => `quarterfinal-2:${team}:${teams.join(":")}`));
      await expect(winner).toHaveValue("quarterfinal-2:team-11:team-11:team-12");
      await view("bracket").check();
      await expect(match).toHaveValue("quarterfinal-2");
    });

    // A later step needs a result that contradicts this one.
    await match.selectOption("quarterfinal-1");
    await apply.click();
    await expectScenario(page, withFixedResults);
    await expect(applied).toHaveCount(1);
    await expect(view("bracket")).toBeChecked();
    const assumed = readScenario(page).getAll("p");
    expect(assumed).toEqual(["quarterfinal-1:team-0:team-0:team-15"]);
    // Measured together, because the page can still move between two measurements.
    const gap = await summary.evaluate((above) => {
      const toolbar = document.querySelector(".forecast-view-toolbar")!;
      return toolbar.getBoundingClientRect().top - above.getBoundingClientRect().bottom;
    });
    expect(gap).toBeGreaterThanOrEqual(0);

    await test.step("choosing a comparison", async () => {
      await page.locator("[data-forecast-controls] > summary").click();
      await page.locator("#forecast-comparison").selectOption(otherModel);
      await expectScenario(page, new RegExp(`#c=${otherModel}&`));
      expect(readScenario(page).getAll("p")).toEqual(assumed);
      await expect(table.locator("thead")).toContainText("Results Poisson");
      await view("table").check();
      await expectForecastTableReadable(page);
      await view("heatmap").check();
      await expectNoHorizontalOverflow(page);
    });
    const shared = new URL(page.url()).hash;

    await test.step("removing the assumption, or all of them", async () => {
      await remove.click();
      await expect(applied).toHaveCount(0);
      await expect(view("heatmap")).toBeChecked();
      await apply.click();
      await expect(summary).toBeVisible();
      await reset.click();
      await expect(summary).toHaveCount(0);
      await expect(view("heatmap")).toBeChecked();
      expect(readScenario(page).has("p")).toBe(false);
    });

    await test.step("a link from before the match says it's out of date", async () => {
      const played = await openSite(playoffScenarios.played, { fromToday: true });
      await visit(page, played + currentStage);
      await visit(page, played + path + shared);
      const status = page.locator("[data-scenario-status]");
      await expect(status).toContainText("out of date", { timeout: 30_000 });
      await expect(table).toBeVisible();
      await expect(applied).toHaveCount(0);
      await status.getByRole("button", { name: "Clear assumptions", exact: true }).click();
      await expectScenario(page, new RegExp(`#c=${otherModel}$`));
      await expect(table.locator("thead")).toContainText("Results Poisson");
      await expectNoHorizontalOverflow(page);
    });
  });

  test(`without script, there's a forecast, and nothing that needs a server, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport, noScript: true });
    await visit(page, (await openSite(playoffScenarios.waiting, { fromToday: true })) + path);
    await expect(parts(page).table).toBeVisible();
    await expect(page.locator("main form[action], main a[href*='?']")).toHaveCount(0);
    await expectNoHorizontalOverflow(page);
  });
}

test("the browser calculates a scenario, with the engine and the Playoffs' data", async ({
  openSite,
  page,
}) => {
  const loaded = recordFiles(page);
  const address = (await openSite(playoffScenarios.waiting, { fromToday: true })) + path;
  await visit(page, address);
  const { table, match, winner, winners, apply, applied, reset } = parts(page);

  await test.step("the form still works after a reset", async () => {
    await apply.click();
    await expectScenario(page, withFixedResults);
    await expect(applied).toHaveCount(1);
    await reset.click();
    await expect(page).toHaveURL(address);
    await match.selectOption("quarterfinal-2");
    await expect(winners).toHaveCount(2);
  });

  const scenario = `c=${otherModel}&p=${encodeURIComponent(await winner.inputValue())}`;
  await setHash(page, scenario);
  await expectScenario(page, new RegExp(`#${scenario}$`));
  await expect(table.locator("thead")).toContainText("Results Poisson");
  await expect(applied).toHaveCount(1);
  await expect(fixedResults(page)).toHaveText("1");
  expect(loaded).toContainEqual(expect.stringMatching(engineFile));
  expect(loaded).toContain("/forecast/data/2026-playoffs.json");
});

test("without the engine, the page keeps its own forecast, and says why", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ mayFail: /\/static\/engine\./ });
  await page.context().route("**/static/engine.*", (route) => route.fulfill({ status: 404 }));
  await visit(page, (await openSite(playoffScenarios.waiting, { fromToday: true })) + path);
  const { table, apply, applied } = parts(page);
  const before = (await table.textContent())!;
  await apply.click();
  await expect(page.locator("[data-scenario-message]")).toContainText(
    "Couldn't calculate this scenario",
  );
  await expect(page.locator("[data-scenario-status]")).toBeVisible();
  await expect(applied).toHaveCount(0);
  expect(await table.textContent()).toBe(before);
});

test("after Back, the winners offered are the chosen match's", async ({ openSite, page }) => {
  const site = await openSite(playoffScenarios.waiting, { fromToday: true });
  await visit(page, site + path);
  const loaded = [/\/engine\.[0-9a-f]+\.wasm$/, /\/data\/[^/]+\.json$/].map((file) =>
    page.waitForEvent("requestfinished", (request) => file.test(request.url())),
  );
  const match = page.locator("[data-playoff-match]");
  await match.selectOption({ index: 1 });
  await match.focus();
  await Promise.all(loaded);
  const slot = await match.inputValue();
  await visit(page, `${site}model-evaluation`);
  await page.goBack();
  await expect(match).toHaveValue(slot);
  const winners = page.locator("[data-playoff-scenario] [name=selection] option");
  await expect(winners).toHaveCount(2);
  for (const winner of await winners.all()) {
    await expect(winner).toHaveAttribute("value", new RegExp(`^${slot}:`));
  }
});
