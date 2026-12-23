import {
  builder,
  engineFile,
  expectScenario,
  readScenario,
  recordFiles,
  setHash,
} from "../support/forecast.ts";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { currentScenarios, currentStage } from "../support/scenarios.ts";
import { lateSeason } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.lateSeason, { fromToday: true }] as const;
const path = `${currentStage}/clinching`;

for (const viewport of viewports) {
  test(`assuming a result, and changing teams, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(...season)}${path}/team-0`);
    const { match, add, apply } = builder(page);
    const heading = page.locator("h1");
    const team = page.locator("#clinching-team");
    const assumed = page.locator(".clinching-assumptions");
    await expect(heading).toHaveText("How Team 0 FC can finish");
    await expect(page.locator(".clinching-finish").first()).toBeVisible();
    await expect(assumed).toHaveCount(0);
    await expectNoHorizontalOverflow(page);

    await page.locator(".clinching-assume > summary").click();
    await match.selectOption(lateSeason.matchLeft);
    await add.click();
    await apply.click();
    await expectScenario(page, new RegExp(`/clinching/team-0#p=${lateSeason.matchLeft}`));
    await expect(assumed).toHaveText("Assuming: T00 loses at T14.");
    const scenario = readScenario(page).toString();
    await expectNoHorizontalOverflow(page);

    await test.step("another team keeps the assumed result", async () => {
      await team.selectOption({ label: "Team 8 FC" });
      await expectScenario(page, /\/clinching\/team-8#p=/);
      await expect(heading).toHaveText("How Team 8 FC can finish");
      await expect(assumed).toHaveText("Assuming: T14 wins vs T00.");
      expect(readScenario(page).toString()).toBe(scenario);
    });

    await test.step("Back shows the first team, and its picker says so", async () => {
      await page.goBack();
      await expect(heading).toHaveText("How Team 0 FC can finish");
      await expect(team.locator("option:checked")).toHaveText("Team 0 FC");
    });

    await test.step("This matchday and Team finishes lead to each other", async () => {
      const view = (value: string) =>
        page.locator(`.clinching-view-controls input[value="${value}"]`);
      await view("next-matchday").click();
      await page.waitForURL("**/clinching");
      await view("team").click();
      await page.waitForURL("**/clinching/team-*");
      await page.goBack();
      await page.waitForURL("**/clinching");
      await expect(view("next-matchday")).toBeChecked();
    });
  });
}

test("the browser calculates it, with the engine and the season's data", async ({
  openSite,
  page,
}) => {
  const loaded = recordFiles(page);
  await visit(page, `${await openSite(...season)}${path}/team-0`);
  const scenario = `p=${lateSeason.matchLeft}%3Ah`;
  await setHash(page, scenario);
  await expectScenario(page, new RegExp(`#${scenario}$`));
  await expect(page.locator(".clinching-assumptions")).toContainText("Assuming:");
  expect(loaded).toContainEqual(expect.stringMatching(engineFile));
  expect(loaded).toContain(`/${path}/data/team.json`);
});

test("without the engine, the page keeps its own answer, and says why", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ mayFail: /\/static\/engine\./ });
  await page.context().route("**/static/engine.*", (route) => route.fulfill({ status: 404 }));
  await visit(page, `${await openSite(...season)}${path}/team-0`);
  const finishes = page.locator(".clinching-finish");
  const before = await finishes.allTextContents();
  expect(before).not.toHaveLength(0);
  const { match, add, apply } = builder(page);
  await page.locator(".clinching-assume > summary").click();
  await match.selectOption(lateSeason.matchLeft);
  await add.click();
  await apply.click();
  await expect(page.locator("[data-scenario-message]")).toContainText(
    "Couldn't calculate this scenario",
  );
  await expect(page.locator("[data-scenario-status]")).toBeVisible();
  await expect(finishes).toHaveText(before);
  await expect(page.locator(".clinching-assumptions")).toHaveCount(0);
});
