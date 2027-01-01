import type { Locator, Page } from "@playwright/test";
import { expectNoHorizontalOverflow, viewports, visit } from "../support/page.ts";
import { currentScenarios, currentStage, scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** Each row's place and points: what it shows, and what it can show. */
function readRows(page: Page) {
  return page.locator("table.standings tbody tr").evaluateAll((rows) =>
    (rows as HTMLElement[]).map((row) => {
      const position = row.querySelector<HTMLElement>("[data-standings-position]")!;
      const points = row.querySelector<HTMLElement>("[data-standings-points]")!;
      return {
        name: row.dataset.teamName!,
        position: Number(position.textContent),
        points: points.querySelector("[data-standings-value]")!.textContent.trim(),
        positions: { perMatch: position.dataset.perGame!, total: position.dataset.total! },
        goals: { perMatch: points.dataset.perGame!, total: points.dataset.total! },
        xg: { perMatch: points.dataset.xgPerGame!, total: points.dataset.xgTotal! },
      };
    }),
  );
}

type Row = Awaited<ReturnType<typeof readRows>>[number];
const names = (rows: Row[]) => rows.map(({ name }) => name);

/** Checks that the rows are numbered from 1, and show the chosen points in the right order. */
function expectOrder(rows: Row[], stat: "goals" | "xg", values: "perMatch" | "total"): void {
  expect(rows.map(({ position }) => position)).toEqual(rows.map((_, index) => index + 1));
  expect(rows.map(({ points }) => points)).toEqual(rows.map((row) => row[stat][values]));
  const points = (row: Row) => Number(row[stat][values]);
  const sorted = rows.toSorted((a, b) =>
    stat === "goals"
      ? Number(a.positions[values]) - Number(b.positions[values])
      : points(b) - points(a) || (a.name < b.name ? -1 : 1),
  );
  expect(names(rows)).toEqual(names(sorted));
  // Ties keep the official order, which the site works out, but more points come first.
  expect(rows.map(points)).toEqual(rows.map(points).toSorted((a, b) => b - a));
}

// In the half season every team has played the same number of matches, so its totals have
// the same order as its values per match. The other season has teams that swap places.
for (const { season, scenario, fromToday, start, changes } of [
  {
    season: "half season",
    scenario: currentScenarios.halfSeason,
    fromToday: true,
    start: "perMatch",
    changes: "xg perMatch",
  },
  {
    season: "uneven season",
    scenario: scenarios.overview,
    fromToday: false,
    start: "total",
    changes: "goals total",
  },
] as const) {
  test(`the ${season}'s Stats and Values sort the standings`, async ({ openSite, page }) => {
    await visit(page, `${await openSite(scenario, { fromToday })}${currentStage}`);
    const choice = (name: string) => page.getByRole("radio", { name, exact: true });
    const caption = page.locator("[data-standings-caption]");
    const values = page.locator("[data-standings-mode-label]");
    const heading = page.locator("th[data-standings-points-label]");
    const goalsCaption = (await caption.getAttribute("data-goals-label"))!;
    const xgCaption = (await caption.getAttribute("data-xg-label"))!;
    expect(xgCaption).not.toBe(goalsCaption);

    const orders = new Map<string, string[]>();
    for (const { choose, stat, per } of [
      { choose: "", stat: "goals", per: start },
      { choose: "Totals", stat: "goals", per: "total" },
      { choose: "Per match", stat: "goals", per: "perMatch" },
      { choose: "xG", stat: "xg", per: "perMatch" },
      { choose: "Totals", stat: "xg", per: "total" },
      { choose: "Goals", stat: "goals", per: "total" },
      { choose: "Per match", stat: "goals", per: "perMatch" },
    ] as const) {
      await test.step(choose || "as the page came", async () => {
        if (choose) await choice(choose).check();
        await expect(values).toHaveText(per === "total" ? "totals" : "per match");
        await expect(caption).toHaveText(stat === "xg" ? xgCaption : goalsCaption);
        await expect(heading).toHaveText(stat === "xg" ? "xPts" : "Pts");
        await expect(choice(stat === "xg" ? "xG" : "Goals")).toBeChecked();
        await expect(choice(stat === "xg" ? "Goals" : "xG")).not.toBeChecked();
        await expect(choice(per === "total" ? "Totals" : "Per match")).toBeChecked();
        await expect(choice(per === "total" ? "Per match" : "Totals")).not.toBeChecked();
        // The new values come a frame later.
        await expect(page.locator(".standings-display")).not.toHaveClass(/is-switching/);
        const rows = await readRows(page);
        expectOrder(rows, stat, per);
        const key = `${stat} ${per}`;
        // A choice always gives the same order.
        expect(names(rows)).toEqual(orders.get(key) ?? names(rows));
        orders.set(key, names(rows));
      });
    }
    // Otherwise this season couldn't show that the script sorted anything.
    expect(orders.get(changes)).not.toEqual(orders.get("goals perMatch"));
    await expectNoHorizontalOverflow(page);
  });
}

test("without script, the standings are per match and can't change", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ noScript: true });
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  await visit(page, site + currentStage);
  const rows = await readRows(page);
  expect(rows).toHaveLength(16);
  expectOrder(rows, "goals", "perMatch");
  for (const name of ["Goals", "xG", "Per match", "Totals"]) {
    await expect(page.getByRole("radio", { name, exact: true })).toBeDisabled();
  }
  await expect(page.getByRole("radio", { name: "Per match", exact: true })).toBeChecked();
  await expect(page.locator("th[data-standings-points-label]")).toHaveText("Pts");
});

// Back can load a page again. The browser then restores the controls after the script has
// run, without a change event.
test("the standings follow the choices that Back restores", async ({ openSite, page }) => {
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  await visit(page, `${site}${currentStage}`);
  await page.locator("[data-standings-stat-value=xg]").check();
  await page.locator("[data-standings-mode-value=total]").check();
  const standings = page.locator("[data-standings]");
  await expect(standings).toHaveAttribute("data-standings-mode", "total");
  const chosen = await readRows(page);
  expectOrder(chosen, "xg", "total");

  await visit(page, `${site}model-evaluation`);
  await page.goBack();
  await expect(page.locator("[data-standings-stat-value=xg]")).toBeChecked();
  await expect(page.locator("[data-standings-mode-value=total]")).toBeChecked();
  await expect(standings).toHaveAttribute("data-standings-stat", "xg");
  await expect(standings).toHaveAttribute("data-standings-mode", "total");
  expect(await readRows(page)).toEqual(chosen);
  await expect(page.locator("[data-standings-mode-label]")).toHaveText("totals");
});

for (const viewport of viewports) {
  test(`schedule difficulty explains itself, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
    await visit(page, site + currentStage);
    const buttons = page.locator(".schedule-cell .schedule-button");
    const open = page.locator(".schedule-explanation:popover-open");
    await expect(buttons).toHaveCount(16);

    const expectBeside = async (button: Locator) => {
      await expect(open).toHaveCount(1);
      const [note, mark] = [(await open.boundingBox())!, (await button.boundingBox())!];
      expect(note.x).toBeGreaterThanOrEqual(0);
      expect(note.x + note.width).toBeLessThanOrEqual(viewport.width);
      const gap = Math.max(note.y - mark.y - mark.height, mark.y - note.y - note.height);
      expect(gap).toBeGreaterThanOrEqual(0);
      expect(gap).toBeLessThan(12);
    };

    await test.step("for a team, one at a time", async () => {
      await buttons.first().click();
      await expectBeside(buttons.first());
      await expect(open).toContainText("15 remaining matches");
      await buttons.last().click();
      await expectBeside(buttons.last());
      await expectNoHorizontalOverflow(page);
    });

    await test.step("until Escape, or a click elsewhere", async () => {
      await page.keyboard.press("Escape");
      await expect(open).toHaveCount(0);
      await expect(buttons.last()).toBeFocused();
      await buttons.last().press("Enter");
      await expect(open).toHaveCount(1);
      await page.locator("h1").click();
      await expect(open).toHaveCount(0);
    });

    await test.step("for the column, with a link to the whole comparison", async () => {
      const help = page.getByRole("button", { name: "SD: how schedule difficulty works" });
      await help.click();
      await expectBeside(help);
      await open.getByRole("link").click();
      await expect(page).toHaveURL(/\/schedule-difficulty$/);
    });
  });
}
