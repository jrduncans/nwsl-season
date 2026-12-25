import type { Page } from "@playwright/test";
import {
  chooseOption,
  expectAddress,
  exploreTabs,
  moveInPlace,
  penaltiesCheckbox,
  readChoices,
  withChoice,
} from "../support/explore.ts";
import {
  expectInPlace,
  expectNoHorizontalOverflow,
  mobile,
  settle,
  viewports,
  visit,
} from "../support/page.ts";
import { scenarios, seattle } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** Changes the open view's Exclude penalties, and waits for the page to show it. */
async function excludePenalties(page: Page, exclude: boolean): Promise<void> {
  await penaltiesCheckbox(page).setChecked(exclude);
  await expect
    .poll(async () => (await readChoices(page)).get("penalties"))
    .toBe(exclude ? "exclude" : null);
  await expect(penaltiesCheckbox(page)).toBeChecked({ checked: exclude });
  await settle(page);
}

function readLinks(page: Page, selector: string): Promise<string[]> {
  return page
    .locator(selector)
    .evaluateAll((links) => links.map((link) => link.getAttribute("href")!));
}

/** Whether an address says to exclude penalties. */
function namesPenalties(address: string): boolean {
  const { hash } = new URL(address, "http://localhost");
  return new URLSearchParams(hash.slice(1)).get("penalties") === "exclude";
}

test("excluding penalties changes Compare teams' goals and xG, and not points", async ({
  openSite,
  page,
}) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore#display=table&season=2025`);
  await expect(page.locator("label.penalties-select").filter({ visible: true })).toHaveText(
    "Exclude penalties",
  );
  await expect(penaltiesCheckbox(page)).toHaveAttribute(
    "title",
    "Excluding removes penalty kicks from both goals and xG.",
  );
  // It changes the data, so it's the first of the chart's switches, and not in navigation.
  await expect(
    page.locator("[data-team-chart-card] .explore-chart-switches label:not([hidden])").first(),
  ).toHaveClass("penalties-select switch");
  await expect(
    page.locator("nav select, nav .penalties-select, header .penalties-select"),
  ).toHaveCount(0);

  const readTable = async () => {
    const rows = await page
      .locator("[data-team-rows] tr")
      .evaluateAll((all) =>
        all.map((row) => [...row.children].map((cell) => cell.textContent.trim())),
      );
    expect(rows.length).toBeGreaterThan(0);
    return {
      goals: rows.map((row) => row[5]),
      xg: rows.map((row) => row[6]),
      points: Object.fromEntries(rows.map((row) => [row[0], row[11]])),
    };
  };
  const head = page.locator("table.explore-team-table thead");
  await expect(head).not.toContainText(/npxg|non-penalty/i, { useInnerText: true });
  const included = await readTable();

  await excludePenalties(page, true);
  // 2025 is the default season without penalties, so the address leaves it out.
  expectAddress(page, "/explore", "display=table&penalties=exclude");
  expect((await readChoices(page)).get("season")).toBe("2025");
  await expect(page.locator("[data-team-season]")).toHaveValue("2025");
  for (const heading of ["npxG", "Non-penalty goals scored", "Non-penalty goal differential"]) {
    // The page draws headings in capitals.
    await expect.soft(head).toContainText(heading, { ignoreCase: true, useInnerText: true });
  }
  const excluded = await readTable();
  expect.soft(excluded.xg).not.toEqual(included.xg);
  expect.soft(excluded.goals).not.toEqual(included.goals);
  expect.soft(excluded.points).toEqual(included.points);
  await expect(page.locator("[data-points-note=teams]")).toHaveText(
    "Points include penalties; ASA publishes no non-penalty xPoints.",
  );
});

// A view with only points hides the checkbox, and keeps the choice out of its address and
// the links to it.
test("every view keeps the choice to exclude penalties", async ({ openSite, page }) => {
  const pointsOnly = /\/explore\/(parity|playoff-thresholds|team-seasons|heists)(#|$)/;
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore#display=table&season=2025`);
  await excludePenalties(page, true);
  for (const { group, tab } of exploreTabs) {
    await test.step(`${group}: ${tab}`, async () => {
      await page.locator("a[data-group-choice]").filter({ hasText: group }).click();
      await page
        .locator("nav.explore-subviews:not([hidden])")
        .getByRole("link", { name: tab, exact: true })
        .click();
      expect.soft((await readChoices(page)).get("penalties")).toBe("exclude");
      expect.soft(namesPenalties(page.url()), page.url()).toBe(!pointsOnly.test(page.url()));
      if (tab === "Team-seasons") {
        await expect.soft(page.locator("[data-team-seasons-penalties]")).toBeHidden();
        await expect.soft(page.locator("[data-team-seasons-points-note]")).toBeHidden();
      } else if (tab === "Parity") {
        await expect.soft(page.locator("[data-parity-controls] .penalties-select")).toBeHidden();
      } else if (tab === "Heists and hard-luck losses") {
        await expect.soft(page.locator("[data-panel=heists] [name=penalties]")).toHaveCount(0);
      } else {
        await expect.soft(penaltiesCheckbox(page)).toBeChecked();
      }
      const links = await readLinks(
        page,
        "nav.explore-views a[href], nav.explore-subviews a[href]",
      );
      expect(links.length).toBeGreaterThan(0);
      for (const link of links) {
        expect.soft(namesPenalties(link), link).toBe(!pointsOnly.test(link));
      }
    });
  }
});

test("points alone hides the choice, and keeps it for later", async ({ openSite, page }) => {
  const path = "explore#measure=for&penalties=exclude";
  await visit(page, (await openSite(scenarios.seasonTrend)) + path);
  const measure = "[data-panel=teams] [data-segmented=measure]";
  const control = page.locator("[data-panel=teams] .penalties-select");
  await expectInPlace(page, async () => {
    await chooseOption(page, measure, "points");
    await expect.poll(() => page.url()).toContain("measure=points");
    await expect(control).toBeHidden();
    expect.soft(page.url()).not.toContain("penalties");
    expect.soft((await readChoices(page)).get("penalties")).toBe("exclude");
    await expect.soft(page.locator("[data-points-note=teams]")).toBeHidden();

    await chooseOption(page, measure, "for");
    await expect.poll(() => namesPenalties(page.url())).toBe(true);
    await expect(control).toBeVisible();
    await expect(page.locator("[data-panel=teams] [data-penalties-selector]")).toBeChecked();
  });
});

test("a view with points alone doesn't affect the next view's choice", async ({
  openSite,
  page,
}) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/parity`);
  const control = (panel: string) => page.locator(`[data-panel=${panel}] .penalties-select`);
  await expect(control("parity")).toBeHidden();
  await moveInPlace(page, "explore/home-advantage");
  await expect(control("home-advantage")).toBeVisible();
  // Its panel is hidden now, so check the control's own attribute.
  await expect(control("parity")).toHaveAttribute("hidden", "");
  await moveInPlace(page, "explore#display=table");
  await expect(control("teams")).toBeVisible();
  await page.locator("[data-panel=teams] [data-penalties-selector]").check();
  await expect.poll(() => namesPenalties(page.url())).toBe(true);
  await expect(page.locator("[data-points-note=teams]")).toBeVisible();
});

test("only a selection with points alone hides Exclude penalties", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore`);
  const inPanel = (panel: string) => `[data-panel=${panel}] .penalties-select`;
  const teams = { panel: "teams", control: inPanel("teams") };
  const history = { panel: "team-history", control: inPanel("team-history") };
  const trend = {
    panel: "season-trend",
    control: "[data-trend-chart-card] .penalties-select",
  };
  const h2h = { panel: "head-to-head", control: "[data-h2h-penalties-label]" };
  const teamSeasons = { panel: "team-seasons", control: "[data-team-seasons-penalties-control]" };
  const relative = "explore/match-by-match#trend-view=relative&average-series=";
  for (const { path, panel, control, pointsAlone } of [
    { path: "explore", ...teams, pointsAlone: false },
    {
      path: "explore/scoring-trend#metric=goals",
      panel: "trend",
      control: inPanel("trend"),
      pointsAlone: false,
    },
    { path: "explore/parity", panel: "parity", control: inPanel("parity"), pointsAlone: true },
    { path: "explore#measure=points", ...teams, pointsAlone: true },
    { path: "explore#measure=points&display=gap", ...teams, pointsAlone: true },
    { path: "explore#measure=points&display=scatter", ...teams, pointsAlone: true },
    { path: "explore#measure=points&display=table", ...teams, pointsAlone: false },
    { path: "explore#measure=points&display=quadrant", ...teams, pointsAlone: false },
    { path: "explore/season-by-season#measure=points", ...history, pointsAlone: true },
    { path: "explore/season-by-season#measure=for", ...history, pointsAlone: false },
    { path: "explore/match-by-match#trend-view=points", ...trend, pointsAlone: true },
    { path: "explore/match-by-match#trend-view=comebacks", ...trend, pointsAlone: true },
    { path: `${relative}points`, ...trend, pointsAlone: true },
    { path: `${relative}xpoints`, ...trend, pointsAlone: true },
    { path: "explore/match-by-match#trend-view=compare", ...trend, pointsAlone: false },
    { path: "explore/head-to-head#h2h-series=points", ...h2h, pointsAlone: true },
    { path: "explore/head-to-head#h2h-series=actual", ...h2h, pointsAlone: false },
    { path: "explore/team-seasons", ...teamSeasons, pointsAlone: true },
    {
      path: "explore/team-seasons#team-seasons-measure=won-from-behind",
      ...teamSeasons,
      pointsAlone: true,
    },
    { path: "explore/team-seasons#team-seasons-measure=for", ...teamSeasons, pointsAlone: false },
    {
      path: "explore/home-advantage",
      panel: "home-advantage",
      control: inPanel("home-advantage"),
      pointsAlone: false,
    },
  ]) {
    await test.step(path, async () => {
      await moveInPlace(page, path);
      await expect(page.locator(`[data-panel=${panel}]`)).toBeVisible();
      await expect(page.locator(control)).toHaveCount(1);
      await expect(page.locator(control)).toBeVisible({ visible: !pointsAlone });
    });
  }
});

test("the league and team views say when penalties are excluded", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore`);
  await moveInPlace(page, "explore/scoring-trend#penalties=exclude");
  await expect
    .soft(page.locator("#explore-trend-title"))
    .toHaveText("Non-penalty goals and chances per match");
  await moveInPlace(page, "explore/goal-distribution#penalties=exclude");
  await expect.soft(page.locator("#explore-distribution-title")).toContainText("non-penalty goals");

  // The options' names don't change, because the checkbox says it.
  await moveInPlace(page, "explore/season-by-season#penalties=exclude&measure=for");
  const options = (name: string) =>
    page.locator(`[data-panel=team-history] [data-segmented=${name}] .segmented-options`);
  expect.soft(await options("series").innerText()).toBe("Goals and xG\nGoals\nxG");
  const measures = await options("measure").innerText();
  expect.soft(measures).toContain("Goal differential");
  expect.soft(measures).not.toMatch(/non-penalty/i);

  await excludePenalties(page, false);
  expectAddress(page, "/explore/season-by-season", "measure=for");
  await expect(page.locator('[data-explore][data-basis="non-penalty"]')).toHaveCount(0);
});

test("links in a view shown later exclude penalties too", async ({ openSite, page }) => {
  await visit(page, `${await openSite(scenarios.teamHistory)}explore/scoring-table`);
  await excludePenalties(page, true);
  await page.locator("[data-view-choice=home-advantage]").click();
  const links = await readLinks(page, '[data-panel="home-advantage"] a[data-home-sort]');
  expect(links.length).toBeGreaterThan(0);
  for (const link of links) {
    expect.soft(link).toContain("/explore/home-advantage#");
    expect.soft(link).toContain("penalties=exclude");
  }
});

for (const viewport of viewports) {
  test(`fixtures show npxG only for matches with a penalty, ${viewport.name}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport });
    const site = await openSite(scenarios.seasonTrend);
    await visit(page, `${site}seasons/2025/regular-season/fixtures`);
    const withXG = await page.locator('.stat-line[data-stat="xG"]').count();
    // The lines use `display: contents`, so measure their cells.
    const lines = await page.locator('.stat-line[data-stat="npxG"]').evaluateAll((all) =>
      all.map((line) => {
        const cells = (parent: Element) => {
          const box = (selector: string) => {
            const { top, bottom, left, right } = parent
              .querySelector(selector)!
              .getBoundingClientRect();
            return { top, bottom, left, right };
          };
          return { home: box(".stat-home"), label: box("dt"), away: box(".stat-away") };
        };
        const above = line.previousElementSibling as HTMLElement | null;
        return {
          title: line.querySelector("dt")!.title,
          npxG: cells(line),
          xG: above?.dataset.stat === "xG" ? cells(above) : undefined,
        };
      }),
    );
    expect(lines.length).toBeGreaterThan(0);
    expect(lines.length).toBeLessThan(withXG);
    // Each is on its own row below its match's xG, with the values in the same columns.
    for (const { title, npxG, xG } of lines) {
      expect.soft(title).toBe("Non-penalty expected goals");
      expect(xG, "the line above is xG").toBeDefined();
      expect.soft(npxG.home.top).toBeGreaterThanOrEqual(xG!.home.bottom - 1);
      expect.soft(npxG.home.right).toBeLessThanOrEqual(npxG.label.left + 1);
      expect.soft(npxG.label.right).toBeLessThanOrEqual(npxG.away.left + 1);
      expect.soft(Math.abs(npxG.home.right - xG!.home.right)).toBeLessThanOrEqual(1);
      expect.soft(Math.abs(npxG.away.left - xG!.away.left)).toBeLessThanOrEqual(1);
    }
    await expectNoHorizontalOverflow(page);
  });
}

for (const penalties of ["", "penalties=exclude"]) {
  test(`every view fits a phone${penalties && " without penalties"}`, async ({
    newPage,
    openSite,
  }) => {
    const page = await newPage({ viewport: mobile });
    const address = (path: string) => (penalties ? withChoice(path, penalties) : path);
    await visit(page, (await openSite(scenarios.seasonTrend)) + address("explore#display=table"));
    for (const { tab, path } of exploreTabs) {
      await test.step(tab, async () => {
        await moveInPlace(page, address(path));
        await expect(
          page.locator("nav.explore-subviews:not([hidden]) [aria-current=page]"),
        ).toHaveText(tab);
        await expectNoHorizontalOverflow(page);
      });
    }
  });
}

/**
 * The boxes of the open view's controls that choose its data, from the bottom of its
 * heading, whose text changes with penalties and can wrap. Switches that only change how
 * the chart looks aren't included.
 */
function readControls(page: Page) {
  return page.evaluate(() => {
    const heading = document.querySelector(".explore [data-panel]:not([hidden]) h2")!;
    const { bottom } = heading.getBoundingClientRect();
    const controls = document.querySelectorAll<HTMLInputElement>(
      'main select, .explore select, form select, .explore input[type="checkbox"][name], .explore fieldset.segmented',
    );
    return [...controls]
      .filter((control) => control.checkVisibility({ visibilityProperty: true }))
      .map((control) => {
        // The line above Match by match's chart says when penalties are excluded, and can
        // wrap on phones. So measure the controls in the chart's card from the card.
        const card = control.closest("[data-trend-chart-card]");
        const start = card ? card.getBoundingClientRect().top : bottom;
        const box = (element: Element) => {
          const { left, top, width, height } = element.getBoundingClientRect();
          return { left: left + scrollX, top: top - start, width, height };
        };
        const { segmented, penaltiesSelector } = control.dataset;
        const kind = penaltiesSelector === undefined ? control.id : "penalties";
        return {
          name: control.name || segmented || kind,
          control: box(control),
          label: box(control.closest("label") ?? control),
        };
      });
  });
}

// The options' names never change with penalties, so nothing may resize.
test.describe("controls stay in place when penalties are excluded", () => {
  for (const viewport of [
    { name: "1280x900", width: 1280, height: 900 },
    { name: "1024x768", width: 1024, height: 768 },
    { name: "390x844", width: 390, height: 844 },
  ]) {
    test(viewport.name, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport });
      const site = await openSite(scenarios.seasonTrend);
      for (const { tab, path } of exploreTabs) {
        await test.step(tab, async () => {
          await visit(page, site + path);
          const included = await readControls(page);
          await visit(page, site + withChoice(path, "penalties=exclude"));
          const excluded = await readControls(page);
          expect(included.length).toBeGreaterThan(0);
          expect(excluded.map(({ name }) => name)).toEqual(included.map(({ name }) => name));
          for (const [index, { name, control, label }] of included.entries()) {
            for (const [before, after] of [
              [control, excluded[index]!.control],
              [label, excluded[index]!.label],
            ] as const) {
              for (const side of ["left", "top", "width", "height"] as const) {
                const change = Math.abs(after[side] - before[side]);
                expect.soft(change, `${name}'s ${side}`).toBeLessThanOrEqual(1);
              }
            }
            expect.soft(label.top, `${name} is below the heading`).toBeGreaterThanOrEqual(-1);
          }
        });
      }
    });
  }
});

/**
 * What a reader sees of the open view, with its disclosures open: text, accessible
 * labels, links, and the charts' data.
 */
async function readView(page: Page): Promise<string[]> {
  const closed = await page
    .locator("[data-panel]:not([hidden]) details:not([open])")
    .elementHandles();
  const setOpen = async (open: boolean) => {
    for (const details of closed) {
      await details.evaluate((element, value) => {
        (element as HTMLDetailsElement).open = value;
      }, open);
    }
    await settle(page);
  };
  await setOpen(true);
  const view = await page.evaluate(() => {
    const panel = document.querySelector<HTMLElement>("[data-panel]:not([hidden])")!;
    const labels = [...panel.querySelectorAll("[aria-label]")]
      .filter((element) => !element.closest("[hidden]"))
      .map((element) => `label ${element.getAttribute("aria-label")}`);
    const links = [...document.querySelectorAll<HTMLAnchorElement>("[data-explore] a[href]")]
      .filter((link) => link.offsetParent)
      .map((link) => {
        const { pathname, hash } = new URL(link.href);
        const choices = new URLSearchParams(hash.slice(1));
        choices.sort();
        return `link ${link.textContent.trim()} ${pathname}#${choices}`;
      });
    const charts = [...panel.querySelectorAll("canvas")]
      .map((canvas) => Chart.getChart(canvas))
      .filter(Boolean)
      .map(({ data }) => {
        const sets = data.datasets.map((set: any) => [set.label, set.data, Boolean(set.hidden)]);
        return `chart ${JSON.stringify([data.labels, sets])}`;
      });
    return [
      `title ${document.title}`,
      ...panel.innerText.split("\n").map((line) => `text ${line}`),
      ...labels,
      ...links,
      ...charts,
    ];
  });
  await setOpen(false);
  return view;
}

test.describe("penalties changed in Head to head carry to the next view", () => {
  for (const exclude of [true, false]) {
    test(exclude ? "exclude" : "include", async ({ newPage, openSite, page }) => {
      const path = `explore/head-to-head#opponent=${seattle}`;
      const site = await openSite(scenarios.teamHistory);
      await visit(page, site + (exclude ? path : withChoice(path, "penalties=exclude")));
      await expectInPlace(page, async () => {
        await page.locator("[data-h2h-penalties]").setChecked(exclude);
        await page.locator('[data-view-choice="team-rankings"]').click();
        await expect(page.locator('[data-panel="team-rankings"]')).toBeVisible();
      });
      expect((await readChoices(page)).get("penalties")).toBe(exclude ? "exclude" : null);
      await expect(penaltiesCheckbox(page)).toBeChecked({ checked: exclude });

      const fresh = await newPage();
      await visit(fresh, page.url());
      // Only the page that came from Head to head knows its opponent.
      const pair = "/head-to-head/portland-thorns/seattle-reign#";
      const expected = await readView(fresh);
      expect(await readView(page)).toEqual(
        expected.map((line) => line.replace("/head-to-head/portland-thorns#", pair)),
      );
    });
  }
});

test.describe("changing penalties in place draws what a fresh load does", () => {
  for (const path of [
    "explore",
    "explore#display=gap",
    "explore#display=scatter",
    "explore#display=quadrant",
    "explore#display=quadrant&quadrant-data=both",
    "explore#display=table",
    "explore#display=table&units=total&team-sort=for-expected",
    "explore/rankings",
    "explore/match-by-match",
    "explore/match-by-match#trend-view=compare&smoothing=none",
    "explore/match-by-match#trend-view=difference&smoothing=none",
    "explore/match-by-match#trend-view=relative",
    "explore/match-by-match#trend-view=balance&smoothing=none&opponents=adjusted",
    "explore/season-by-season",
    "explore/season-by-season#context=on&measure=for",
    "explore/scoring-trend",
    "explore/goal-distribution",
    "explore/goal-distribution#distribution-bin=2",
    "explore/home-advantage",
    "explore/scoring-table",
  ]) {
    test(path, async ({ newPage, openSite }) => {
      const site = await openSite(scenarios.seasonTrend);
      const open = async (address: string) => {
        const page = await newPage();
        await visit(page, site + address);
        return { page, fresh: await readView(page) };
      };
      const included = await open(path);
      const excluded = await open(withChoice(path, "penalties=exclude"));
      expect(excluded.fresh).not.toEqual(included.fresh);

      await expectInPlace(included.page, () => excludePenalties(included.page, true));
      expect.soft(await readView(included.page)).toEqual(excluded.fresh);
      await expectInPlace(excluded.page, () => excludePenalties(excluded.page, false));
      expect.soft(await readView(excluded.page)).toEqual(included.fresh);
    });
  }
});

test.describe("while the data without penalties loads", () => {
  /** Opens a page whose data without penalties waits until the test asks for it. */
  const openHeld = async (page: Page, address: string) => {
    const held = Promise.withResolvers<void>();
    await page.route("**/explore/data/non-penalty.*", async (route) => {
      await held.promise;
      await route.continue();
    });
    await page.goto(address);
    await expect(page.locator("[data-explore]")).not.toHaveAttribute("data-loading");
    return async () => {
      held.resolve();
      await expect(page.locator("[data-explore]")).toHaveAttribute("data-other-basis", "ready");
    };
  };

  test("a later choice isn't undone", async ({ openSite, page }) => {
    const load = await openHeld(page, `${await openSite(scenarios.seasonTrend)}explore`);
    await penaltiesCheckbox(page).check();
    await page.locator('[data-panel="teams"] input[name=measure][value=for]').check();
    await load();
    await expect(page.locator("[data-explore]")).toHaveAttribute("data-basis", "non-penalty");
    await expect(penaltiesCheckbox(page)).toBeChecked();
    const choices = await readChoices(page);
    expect(choices.get("measure")).toBe("for");
    expect(choices.get("penalties")).toBe("exclude");
  });

  test("unchecking it again includes penalties", async ({ openSite, page }) => {
    const load = await openHeld(page, `${await openSite(scenarios.seasonTrend)}explore`);
    await penaltiesCheckbox(page).check();
    await penaltiesCheckbox(page).uncheck();
    await load();
    await expect(page.locator("[data-explore]")).toHaveAttribute("data-basis", "all");
    await expect(penaltiesCheckbox(page)).not.toBeChecked();
    expect((await readChoices(page)).get("penalties")).toBeNull();
  });

  test("another view keeps the choice", async ({ openSite, page }) => {
    const site = await openSite(scenarios.seasonTrend);
    const load = await openHeld(page, `${site}explore/team-seasons#team-seasons-measure=for`);
    await page.locator("[data-team-seasons-penalties]").check();
    await page.locator("[data-group-choice]").first().click();
    await load();
    await expect(page.locator('[data-panel="teams"]')).toBeVisible();
    await expect(penaltiesCheckbox(page)).toBeChecked();
    expect((await readChoices(page)).get("penalties")).toBe("exclude");
  });
});
