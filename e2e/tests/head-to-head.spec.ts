import type { Page } from "@playwright/test";
import { expectAccessible } from "../support/accessibility.ts";
import {
  expectGoalGapPanels,
  expectMarginPanels,
  expectPointsChart,
  expectTilesInRow,
  readBars,
  type Panels,
} from "../support/charts.ts";
import { chooseOption, expectAddress, readChoices, readTiles, reload } from "../support/explore.ts";
import {
  expectInPlace,
  matchList,
  expectNoHorizontalOverflow,
  mobile,
  viewports,
  visit,
} from "../support/page.ts";
import {
  bay,
  boston,
  gotham,
  houston,
  portland,
  scenarios,
  seattle,
} from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** Portland, the default team, against Seattle: 24 meetings. */
const path = `explore/head-to-head#opponent=${seattle}`;
const chart = '[data-chart="head-to-head"]';
const panels: Panels = ["head-to-head", "head-to-head-xg"];
const series = "[data-segmented=h2h-series]";

/** The table's meetings, as numbers where the tiles add them up. */
function readMeetings(page: Page) {
  return page.locator("[data-h2h-rows] tr").evaluateAll((rows) =>
    (rows as HTMLTableRowElement[]).map((row) => {
      const cells = [...row.cells].map((cell) => cell.textContent.trim());
      return {
        id: row.dataset.matchId!,
        venue: cells[2]!,
        score: cells[4]!,
        goals: cells[4]!.split("–").map(Number),
        result: cells[5]!,
        points: Number(cells[6]),
        nonPenaltyGoals: cells[7]!.split("–").map(Number),
        xg: cells.slice(8, 10).map(Number),
      };
    }),
  );
}

/** Checks the record's tiles for all meetings, home, and away against the table. */
async function expectRecordTiles(page: Page): Promise<void> {
  await expect(page.locator("[data-h2h-record] table, [data-h2h-tile=All] i")).toHaveCount(0);
  for (const [tile, encoding] of Object.entries({ Home: "home", Away: "away" })) {
    const swatch = page.locator(`[data-h2h-tile=${tile}] [data-h2h-encoding=${encoding}]`);
    await expect(swatch).toHaveCount(1);
  }
  await expect(page.locator("[data-h2h-direction]")).toHaveText(
    "Up: win · Zero: draw · Down: loss",
  );

  await expectTilesInRow(page, "[data-h2h-tile]");
  const spare = await page.locator("[data-h2h-tile]").evaluateAll((tiles) =>
    tiles.map((tile) => {
      const widths = [...tile.children].map((line) => {
        const probe = line.cloneNode(true) as HTMLElement;
        probe.style.cssText =
          "position:absolute;visibility:hidden;width:max-content;max-width:none";
        tile.append(probe);
        const width = probe.scrollWidth;
        probe.remove();
        return width;
      });
      return tile.clientWidth - Math.max(...widths);
    }),
  );
  expect(Math.min(...spare), "pixels beside the longest line").toBeGreaterThanOrEqual(4);

  const meetings = await readMeetings(page);
  const tiles = await readTiles(page, "[data-h2h-record]");
  expect(tiles.map(({ lines }) => lines)).toEqual(
    ["All", "Home", "Away"].map((label) => {
      const rows = meetings.filter(({ venue }) => label === "All" || venue === label);
      const count = (result: string) => rows.filter((row) => row.result === result).length;
      const sum = (read: (row: (typeof rows)[number]) => number) =>
        rows.reduce((total, row) => total + read(row), 0);
      return [
        label,
        `${count("Win")}–${count("Draw")}–${count("Loss")}`,
        `${(sum(({ points }) => points) / rows.length).toFixed(2)} pts/match`,
        `${sum(({ goals }) => goals[0]!)}–${sum(({ goals }) => goals[1]!)} goals`,
        `${sum(({ xg }) => xg[0]!).toFixed(2)}–${sum(({ xg }) => xg[1]!).toFixed(2)} xG`,
        `${rows.length} ${rows.length === 1 ? "meeting" : "meetings"}`,
      ];
    }),
  );
}

/**
 * Waits for the tooltip of a meeting, by its position, and returns its text. It must be at
 * the meeting's bar and inside the chart, and say what a screen reader hears.
 */
async function readTooltip(page: Page, index: number): Promise<string> {
  // Chart.js handles pointer events in the next animation frame.
  const canvas = page.locator(chart);
  await expect
    .poll(() =>
      canvas.evaluate((element) => {
        const { tooltip } = Chart.getChart(element);
        return tooltip.opacity > 0 ? tooltip.dataPoints?.[0]?.dataIndex : undefined;
      }),
    )
    .toBe(index);
  const { text, label, venue, left, right, fromBar, encoding } = await canvas.evaluate(
    (element, at) => {
      const drawn = Chart.getChart(element);
      const { tooltip } = drawn;
      const bar = drawn.getDatasetMeta(0).data[at];
      const mark = document.querySelectorAll<HTMLElement>("[data-h2h-mark]")[at]!;
      const lines: string[] = [
        ...tooltip.title,
        ...tooltip.body.flatMap((body: any) => body.lines),
      ];
      return {
        text: lines.join(" · "),
        label: mark.getAttribute("aria-label"),
        venue: drawn.meetings[at].venue as string,
        encoding: { venue: mark.dataset.venue, fill: mark.dataset.encoding },
        left: tooltip.x as number,
        right: drawn.width - (tooltip.x + tooltip.width),
        fromBar: Math.max(Math.abs(tooltip.caretX - bar.x), Math.abs(tooltip.caretY - bar.y)),
      };
    },
    index,
  );
  expect(text).toBe(label);
  expect(encoding).toEqual({ venue, fill: venue === "Home" ? "solid-blue" : "striped-orange" });
  expect(fromBar).toBeLessThan(1);
  expect(Math.min(left, right)).toBeGreaterThanOrEqual(0);
  return text;
}

async function expectNoTooltip(page: Page): Promise<void> {
  await expect
    .poll(() =>
      page.locator(chart).evaluate((canvas) => {
        const drawn = Chart.getChart(canvas);
        return { opacity: drawn.tooltip.opacity, active: drawn.getActiveElements().length };
      }),
    )
    .toEqual({ opacity: 0, active: 0 });
}

/** The top of a meeting's column, away from its bar unless the bar is tall. */
function readColumn(page: Page, index: number): Promise<{ x: number; y: number }> {
  return page.locator(chart).evaluate((canvas, at) => {
    const drawn = Chart.getChart(canvas);
    return { x: drawn.getDatasetMeta(0).data[at].x, y: drawn.chartArea.top + 2 };
  }, index);
}

test.describe("the record fits a phone", () => {
  for (const width of [320, 335, 360, 375, 390]) {
    test(`${width}px`, async ({ newPage, openSite }) => {
      const height = 812;
      const page = await newPage({ viewport: { name: "phone", width, height } });
      await visit(page, (await openSite(scenarios.teamHistory)) + path);
      await expectRecordTiles(page);
      await expectNoHorizontalOverflow(page);
      if (width < 390) return;
      const { tiles, plot } = await page.evaluate(() => {
        document.querySelector(".explore-h2h-controls")!.scrollIntoView({ block: "start" });
        const box = (selector: string) =>
          document.querySelector(selector)!.getBoundingClientRect().toJSON() as DOMRect;
        return { tiles: box("[data-h2h-record]"), plot: box("[data-h2h-chart]") };
      });
      expect(tiles.top).toBeGreaterThanOrEqual(0);
      expect(tiles.bottom, "the tiles show below the controls").toBeLessThanOrEqual(height);
      expect(plot.width).toBeGreaterThan(0);
      expect(plot.height).toBeLessThanOrEqual(height);
    });
  }
});

for (const viewport of viewports) {
  test(`the team pickers show logos, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, (await openSite(scenarios.teamHistory)) + path);
    const opponent = page.locator("[data-h2h-opponent]");
    const shown = opponent.locator("selectedcontent");
    await expect(shown).toHaveText(/^Seattle Reign FC \(24\)$/);
    const closed = await opponent.boundingBox();
    await opponent.click();
    await expect(opponent.locator("option").first()).toBeVisible();
    expect(await opponent.locator("option:not(:has(img[alt='']))").count()).toBe(0);
    await expectAccessible(page);
    await expectNoHorizontalOverflow(page);
    await opponent.locator(`option[value="${gotham}"]`).click();
    await expect(page).toHaveTitle(/^Portland Thorns FC vs .*Gotham/);
    await expect(shown).toContainText("Gotham FC");
    await expect(shown.locator("img")).toHaveAttribute("src", new RegExp(gotham));
    expect((await opponent.boundingBox())!.width).toBe(closed!.width);
  });
}

test("teams, sorts, and Back and Forward", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  const marks = page.locator("[data-h2h-mark]");
  const title = page.locator("[data-h2h-title]");
  const table = page.locator("[data-h2h-values]");
  const opponent = page.locator("[data-h2h-opponent]");

  await expectInPlace(page, async () => {
    await test.step("the chart's labels agree with the table", async () => {
      await expect(page.locator("[data-h2h-summary]")).toHaveText("Table: all 24 meetings");
      await expect(table).not.toHaveAttribute("open");
      await expect(title.locator("img[alt='']")).toHaveCount(2);
      await expect(
        page.locator("[data-h2h-rows] img, [data-h2h-chart] a, [data-h2h-chart] button"),
      ).toHaveCount(0);
      await expect(page.locator("[data-h2h-penalties]")).toBeVisible();
      await expect(marks).toHaveCount(24);
      await expectRecordTiles(page);
      const meetings = new Map((await readMeetings(page)).map((row) => [row.id, row]));
      const labels = await marks.evaluateAll((items) =>
        (items as HTMLElement[]).map(({ ariaLabel, dataset }) => ({
          id: dataset.h2hMark!,
          margin: Number(dataset.margin),
          label: ariaLabel,
        })),
      );
      for (const { id, margin, label } of labels) {
        const { goals, score, venue } = meetings.get(id)!;
        expect.soft(margin).toBe(goals[0]! - goals[1]!);
        expect.soft(label).toContain(` · ${venue} · `);
        expect.soft(label).toContain(` · ${score} · `);
      }
      await expectNoHorizontalOverflow(page);
    });

    await test.step("another opponent", async () => {
      await chooseOption(page, "[data-h2h-opponent]", gotham);
      expectAddress(page, "/explore/head-to-head/portland-thorns/gotham-fc", "");
      await expect(page).toHaveTitle(/^Portland Thorns FC vs .*Gotham/);
      await expect(title).toContainText("Gotham FC");
      await expectRecordTiles(page);
      await page.goBack();
      await expect(opponent).toHaveValue(seattle);
      await expect(marks).toHaveCount(24);
      await page.goForward();
      await expect(opponent).toHaveValue(gotham);
      await page.goBack();
      await expect(opponent).toHaveValue(seattle);
    });

    await test.step("a sorted table stays open", async () => {
      await page.locator("[data-h2h-summary]").click();
      await page.locator("[data-h2h-sort=margin]").click();
      await expect(table).toHaveAttribute("open");
      expect((await readChoices(page)).get("h2h-sort")).toBe("margin");
      await expectNoHorizontalOverflow(page);
    });

    await test.step("another team has its own default opponent", async () => {
      await chooseOption(page, "[data-h2h-team]", bay);
      await expect(title).toContainText("Bay FC");
      expectAddress(page, "/explore/head-to-head/bay-fc", "");
      await page.goBack();
      await expect(page.locator("[data-h2h-team]")).toHaveValue(portland);
      await expect(opponent).toHaveValue(seattle);
    });
  });
});

test.describe("without JavaScript", () => {
  for (const viewport of [...viewports, { name: "small phone", width: 335, height: 812 }]) {
    test(viewport.name, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport, noScript: true });
      const site = await openSite(scenarios.firstMeeting);
      await visit(page, `${site}explore/head-to-head/portland-thorns/seattle-reign`);
      await expect(page.locator("[data-h2h-fallback] li")).toHaveCount(24);
      await expectRecordTiles(page);
      const table = page.locator("[data-h2h-values]");
      await expect(table).not.toHaveAttribute("open");
      await page.locator("[data-h2h-summary]").click();
      await expect(table).toHaveAttribute("open");
      await expectNoHorizontalOverflow(page);
    });
  }
});

test("teams that haven't met", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(scenarios.firstMeeting);
  await visit(page, `${site}explore/head-to-head/portland-thorns/boston-legacy`);
  await expect(page.locator("[data-h2h-empty]")).toHaveText(
    "Portland Thorns FC and Boston Legacy FC have not met in a regular-season match.",
  );
  await expect(page.locator("[data-h2h-opponent]")).toHaveValue(boston);
  await expect(page.locator("[data-h2h-chart-wrap]")).toBeHidden();
  await expectNoHorizontalOverflow(page);
});

test("Season by season links to it", async ({ openSite, page }) => {
  const site = await openSite(scenarios.teamHistory);
  await visit(page, `${site}explore/season-by-season#penalties=exclude`);
  await expectInPlace(
    page,
    async () => {
      await page.locator("[data-view-choice=head-to-head]").click();
      await expect(page.locator("[data-panel=head-to-head]")).toBeVisible();
    },
    { loads: [matchList] },
  );
  expectAddress(page, "/explore/head-to-head", "penalties=exclude");
});

test("a meeting's tooltip, by mouse, touch, and keyboard", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile, touch: true });
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  const canvas = page.locator(chart);
  await canvas.scrollIntoViewIfNeeded();

  await expectInPlace(page, async () => {
    // The first meeting was a draw, so its mark is far below this.
    const position = await readColumn(page, 0);
    await canvas.hover({ position });
    const hovered = await readTooltip(page, 0);
    await canvas.press("Escape");
    await expectNoTooltip(page);

    await canvas.tap({ position });
    expect(await readTooltip(page, 0)).toBe(hovered);
    await page.locator("[data-h2h-scope]").tap();
    await expectNoTooltip(page);

    await canvas.tap({ position });
    expect(await readTooltip(page, 0), "a second tap in the same place").toBe(hovered);
    await canvas.press("Escape");
    await expectNoTooltip(page);
    await canvas.hover({ position });
    expect(await readTooltip(page, 0), "the mouse in the same place").toBe(hovered);

    await page.locator("[data-h2h-summary]").focus();
    await canvas.focus();
    expect(await readTooltip(page, 0)).toBe(hovered);
    for (const [key, index] of [
      ["ArrowRight", 1],
      ["ArrowLeft", 0],
      ["End", 23],
      ["Home", 0],
    ] as const) {
      await canvas.press(key);
      await readTooltip(page, index);
    }
    await canvas.press("Escape");
    await expectNoTooltip(page);
  });
  await expectNoHorizontalOverflow(page);
});

test("the years below the chart don't touch", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  const { labels, seasons } = await page.locator(chart).evaluate((canvas) => {
    const { meetings, yearLabels } = Chart.getChart(canvas);
    return {
      labels: yearLabels as { text: string; center: number; width: number }[],
      seasons: meetings.map(({ season }: any) => season) as string[],
    };
  });
  expect(labels[0]!.text).toBe(seasons[0]);
  expect(labels.at(-1)!.text).toBe(seasons.at(-1));
  for (const [index, { text, center, width }] of labels.entries()) {
    const before = labels[index - 1];
    if (!before) continue;
    const gap = center - width / 2 - (before.center + before.width / 2);
    expect.soft(gap, `${before.text} to ${text}`).toBeGreaterThanOrEqual(8);
  }
});

test("Goals vs xG, with and without penalties", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile, touch: true });
  await visit(page, (await openSite(scenarios.teamHistory)) + path);
  const canvas = page.locator(chart);
  const penalties = page.locator("[data-h2h-penalties]");
  const record = page.locator("[data-h2h-record]");
  const comparison = page.locator("[data-h2h-comparison]");
  const chosen = page.locator(`${series} input:checked`);

  await expectInPlace(page, async () => {
    await test.step("Goals vs xG replaces the record", async () => {
      await chooseOption(page, series, "both");
      await expect(penalties).toBeVisible();
      await expect(page.locator("[data-h2h-title]")).toHaveText(
        "Portland Thorns FC vs Seattle Reign FC",
      );
      await expect(page.locator("[data-h2h-values]")).not.toHaveAttribute("open");
      await expect(record).toBeHidden();
      await expect(comparison).toBeVisible();
      await expectGoalGapPanels(page, panels);
    });

    await test.step("its tooltip, by mouse, touch, and keyboard", async () => {
      await canvas.scrollIntoViewIfNeeded();
      const position = await readColumn(page, 0);
      await canvas.hover({ position });
      const hovered = await readTooltip(page, 0);
      for (const text of ["xG for:", "Goals for − xG for:", "Goals against − xG against:"]) {
        expect.soft(hovered).toContain(text);
      }
      await page.keyboard.press("Escape");
      await canvas.tap({ position });
      expect(await readTooltip(page, 0)).toBe(hovered);
      await page.locator("[data-h2h-summary]").focus();
      await canvas.focus();
      expect(await readTooltip(page, 0)).toBe(hovered);
    });

    await test.step("without penalties", async () => {
      await penalties.check();
      await expect(comparison).toContainText("npxG");
      await expect(page.locator("[data-h2h-mark]")).toHaveCount(24);
      await expectNoHorizontalOverflow(page);
      await chooseOption(page, series, "actual");
      expect((await readChoices(page)).has("h2h-series")).toBe(false);
      await expect(penalties).toBeVisible();
      await expect(record).toBeVisible();
      await expect(comparison).toBeHidden();
      // The table's newest meeting is first, and the chart's is last.
      const meetings = (await readMeetings(page)).toReversed();
      const margins = meetings.map(({ nonPenaltyGoals: [scored, allowed] }) => scored! - allowed!);
      expect(margins).not.toEqual(meetings.map(({ goals }) => goals[0]! - goals[1]!));
      expect(await readBars(page, "head-to-head")).toEqual(margins);
    });

    await test.step("Back and Forward", async () => {
      await page.goBack();
      await expect(chosen).toHaveValue("both");
      await page.goBack();
      await expect(penalties).not.toBeChecked();
      await page.goForward();
      await expect(penalties).toBeChecked();
    });
  });
});

test("a meeting without xG", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  const site = await openSite(scenarios.meetingWithoutXG);
  await visit(page, `${site}explore/head-to-head#team=${bay}&opponent=${houston}&h2h-series=both`);
  const coverage = page.locator("[data-h2h-coverage]");
  const comparison = page.locator("[data-h2h-comparison]");
  const penalties = page.locator("[data-h2h-penalties]");
  await expect(coverage).toHaveText("1 meeting lacks xG.");
  await expect(penalties).toBeVisible();
  await expect(comparison).toContainText("xG incomplete");
  await expect(comparison).not.toContainText("xPoints");
  await expect(comparison.locator("[data-goal-gap-tile]")).toHaveCount(3);
  await expect(page.locator("[data-h2h-fallback]")).toContainText("Unavailable");
  await expectNoHorizontalOverflow(page);

  await test.step("the keyboard reaches it", async () => {
    const missing = (await readBars(page, "head-to-head")).indexOf(null);
    expect(missing).toBeGreaterThanOrEqual(0);
    const canvas = page.locator(chart);
    await canvas.press("Home");
    for (let index = 0; index < missing; index++) await canvas.press("ArrowRight");
    const tooltip = await readTooltip(page, missing);
    expect(tooltip).toContain("xG for: Unavailable");
    expect(tooltip).toContain("Goals for − xG for: Unavailable");
  });

  await test.step("without penalties", async () => {
    await penalties.check();
    await expect(coverage).toContainText("1 of 2 meetings");
    await expect(page.locator("[data-h2h-rows] tr")).toHaveCount(2);
    await chooseOption(page, series, "actual");
    await expect(penalties).toBeVisible();
    await expect(page.locator("[data-h2h-record]")).toBeVisible();
    await expect(comparison).toBeHidden();
    await expectNoHorizontalOverflow(page);
  });
});

test("Margins", async ({ newPage, openSite }) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, `${await openSite(scenarios.teamHistory)}${path}`);
  const canvas = page.locator(chart);
  const chosen = page.locator(`${series} input:checked`);
  const record = page.locator("[data-h2h-record]");
  const comparison = page.locator("[data-h2h-comparison]");

  await expectInPlace(page, async () => {
    for (const exclude of [false, true]) {
      await test.step(exclude ? "without penalties" : "with penalties", async () => {
        await page.locator("[data-h2h-penalties]").setChecked(exclude);
        await expect(record).toBeVisible();
        await expect(chosen).toHaveValue("actual");
        await expect(comparison).toBeHidden();
        await expect(page.locator("[data-h2h-fallback]")).toContainText(/goal margin:/i);
        expect((await readChoices(page)).has("h2h-series")).toBe(false);
        await expectMarginPanels(page, panels);
        await canvas.press("Home");
        expect(await readTooltip(page, 0)).toContain(exclude ? "npxG margin:" : " xG margin:");
      });
    }

    await chooseOption(page, series, "both");
    await expect(comparison).toBeVisible();
    await chooseOption(page, series, "actual");
    await expect(record).toBeVisible();
    await page.goBack();
    await expect(chosen).toHaveValue("both");
    await page.goForward();
    await expect(chosen).toHaveValue("actual");
    await expectMarginPanels(page, panels);
  });
});

for (const viewport of viewports) {
  test(`Points vs xPoints, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.teamHistory)}${path}&penalties=exclude`);
    const tiles = page.locator("[data-h2h-points-tiles]");
    await chooseOption(page, series, "points");
    await expect(page).toHaveURL(/h2h-series=points/);
    await expectPointsChart(page, "head-to-head", "[data-h2h-points-tiles]");
    await expect(page.locator("[data-h2h-penalties-label]")).toBeHidden();
    await expect(page.locator("[data-h2h-comparison]")).toBeHidden();

    await chooseOption(page, series, "both");
    await expect(tiles).toBeHidden();
    await page.goBack();
    await expect(page.locator(`${series} input:checked`)).toHaveValue("points");
    await expectPointsChart(page, "head-to-head", "[data-h2h-points-tiles]");
    await reload(page);
    await expect(tiles).toBeVisible();
  });

  test(`Goals vs xG's charts, ${viewport.name}`, async ({ newPage, openSite }) => {
    const page = await newPage({ viewport });
    await visit(page, `${await openSite(scenarios.teamHistory)}${path}&h2h-series=both`);
    await expectInPlace(page, async () => {
      await expectGoalGapPanels(page, panels);
      await page.locator("[data-h2h-penalties]").check();
      await expectGoalGapPanels(page, panels);
      await chooseOption(page, series, "actual");
      await chooseOption(page, series, "both");
      await page.locator('[data-chart="head-to-head-xg"]').press("End");
      await expect(page.locator("[data-chart-status]")).toContainText(
        "Non-penalty goals against − npxG against:",
      );
    });
  });
}

// Focusing the chart can scroll the page, and then Chart.js gets an older mouse event.
test("an old mouse event doesn't close a tooltip from the keyboard", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ viewport: mobile });
  await visit(page, `${await openSite(scenarios.teamHistory)}${path}&h2h-series=both`);
  const canvas = page.locator(chart);
  await canvas.scrollIntoViewIfNeeded();
  const old = await canvas.evaluateHandle((element) => {
    const { left, top } = element.getBoundingClientRect();
    return new MouseEvent("mousemove", { bubbles: true, clientX: left + 2, clientY: top + 2 });
  });
  await canvas.press("Home");
  const inspecting = await canvas.evaluate(async (element, event) => {
    element.dispatchEvent(event);
    element.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    await new Promise((resolve) => {
      requestAnimationFrame(() => requestAnimationFrame(resolve));
    });
    return Chart.getChart(element).keyboardInspecting;
  }, old);
  expect(inspecting).toBe(true);
  await readTooltip(page, 0);
  await canvas.hover({ position: await readColumn(page, 1) });
  await readTooltip(page, 1);
});
