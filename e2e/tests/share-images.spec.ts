import type { Page } from "@playwright/test";
import { expectScenario, setHash } from "../support/forecast.ts";
import { visit } from "../support/page.ts";
import {
  currentMatches,
  currentPlayoffs,
  currentScenarios,
  currentStage,
  angelCity,
  playoffScenarios,
  scenarios,
} from "../support/scenarios.ts";
import { lateSeason } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";

const season = [currentScenarios.halfSeason, { fromToday: true }] as const;

/** Clicks a button, and reads the image that it put on the clipboard. */
async function copyImage(page: Page, button = page.locator("[data-share]:visible").first()) {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  // The sheet is gone by the time its image is ready, so look at it as it is added and painted.
  await page.evaluate(() => {
    new MutationObserver((_, observer) => {
      const sheet = document.querySelector(".share-sheet");
      if (!sheet) return;
      observer.disconnect();
      const { right } = sheet.getBoundingClientRect();
      document.body.dataset.sheetTop = sheet.querySelector(".share-top p")!.textContent!;
      document.body.dataset.sheetCut = String(
        [...sheet.querySelectorAll("table, .share-bottom > *, .share-body .team-name")].some(
          (part) => part.getBoundingClientRect().right > right,
        ),
      );
      document.body.dataset.sheetFigures = [
        ...new Set(
          [...sheet.querySelectorAll("*")].map((part) => getComputedStyle(part).fontVariantNumeric),
        ),
      ].join();
      // The painter draws neither gradients nor ::before and ::after. An arrow that sorts a
      // table on the page has no use in an image, and a link's larger target can't be seen.
      const isSeen = (part: Element, pseudo: string) => {
        const { content, borderTopWidth, borderLeftWidth, backgroundColor } = getComputedStyle(
          part,
          pseudo,
        );
        if (["none", "normal"].includes(content)) return false;
        return (
          content !== '""' ||
          borderTopWidth !== "0px" ||
          borderLeftWidth !== "0px" ||
          backgroundColor !== "rgba(0, 0, 0, 0)"
        );
      };
      document.body.dataset.sheetUndrawn = [...sheet.querySelectorAll("*")]
        .filter(
          (part) =>
            part.getClientRects().length &&
            !part.closest(".visually-hidden, [aria-sort], th") &&
            (getComputedStyle(part).backgroundImage !== "none" ||
              ["::before", "::after"].some((pseudo) => isSeen(part, pseudo))),
        )
        .map((part) => `${part.localName}.${part.className}`)
        .join();
      const keyEnd = sheet.querySelector(".match-timeline-key")?.getBoundingClientRect().bottom;
      document.body.dataset.sheetCovered = String(
        [...sheet.querySelectorAll(".match-timeline-goal")].some(
          (goal) =>
            goal.getClientRects().length && goal.getBoundingClientRect().top < (keyEnd ?? 0),
        ),
      );
    }).observe(document.body, { childList: true });
  });
  // It says so for a while, so a second copy could find the first one's.
  await button.evaluate((element) => element.removeAttribute("data-shared"));
  await button.click();
  await expect(button).toHaveAttribute("data-shared", "Copied");
  await expect(page.locator(".share-sheet"), "the sheet is gone").toHaveCount(0);
  await expect(page.locator("body"), "nothing is cut off").toHaveAttribute(
    "data-sheet-cut",
    "false",
  );
  // A canvas can't draw equal-width figures, so a place measured with them is wrong.
  await expect(page.locator("body")).toHaveAttribute("data-sheet-figures", "normal");
  await expect(page.locator("body"), "all of it is drawn").toHaveAttribute(
    "data-sheet-undrawn",
    "",
  );
  await expect(page.locator("body"), "a goal is not over the key").toHaveAttribute(
    "data-sheet-covered",
    "false",
  );
  const top = await page.locator("body").getAttribute("data-sheet-top");
  const image = await readImage(page);
  return { ...image, top };
}

function readImage(page: Page) {
  return page.evaluate(async () => {
    const [item] = await navigator.clipboard.read();
    const image = await createImageBitmap(await item!.getType("image/png"));
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext("2d")!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    const colors = new Set<number>();
    let inked = 0;
    for (let at = 0; at < data.length; at += 4) {
      const color = (data[at]! << 16) | (data[at + 1]! << 8) | data[at + 2]!;
      colors.add(color);
      if (color !== 0xffffff) inked += 1;
    }
    const corner = Array.from(data.slice(-4));
    // The average color of each square, where the edges of lines and letters don't matter.
    const side = 15;
    const across = Math.ceil(image.width / side);
    const squares = new Float64Array(across * Math.ceil(image.height / side) * 3);
    for (let at = 0; at < data.length; at += 4) {
      const pixel = at / 4;
      const row = Math.floor(pixel / image.width / side);
      const square = (row * across + Math.floor((pixel % image.width) / side)) * 3;
      for (let channel = 0; channel < 3; channel += 1)
        squares[square + channel]! += data[at + channel]! / side ** 2;
    }
    const digest = await crypto.subtle.digest("SHA-256", data);
    return {
      squares: [...squares],
      pixels: [...new Uint8Array(digest)].map((byte) => byte.toString(16)).join(""),
      width: image.width / 3,
      height: image.height / 3,
      colors: colors.size,
      inked: inked / (data.length / 4),
      corner,
    };
  });
}

/** What every image has: a size that Discord shrinks little, ink, and a white page. */
function expectReadable(image: Awaited<ReturnType<typeof copyImage>>, smallest = 0.6) {
  const shown = Math.min(550 / image.width, 350 / image.height);
  expect(shown, `${image.width} by ${image.height}`).toBeGreaterThan(smallest);
  expect(image.colors).toBeGreaterThan(50);
  expect(image.inked).toBeGreaterThan(0.1);
  expect(image.corner, "light in either theme").toEqual([255, 255, 255, 255]);
}

for (const dark of [false, true]) {
  test(`the forecast's table, ${dark ? "dark" : "light"}`, async ({ newPage, openSite }) => {
    const page = await newPage({ dark });
    await visit(page, `${await openSite(...season)}forecast`);
    expectReadable(await copyImage(page), 0.95);
  });
}

test("an early forecast, with every column", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(playoffScenarios.champion, { fromToday: true })}forecast`);
  expectReadable(await copyImage(page), 0.8);
});

test("an image of assumed results says so", async ({ newPage, openSite }) => {
  const page = await newPage();

  await test.step("the forecast, before the season's first result", async () => {
    await visit(page, `${await openSite(currentScenarios.preseason, { fromToday: true })}forecast`);
    await setHash(page, "p=game-001%3Ah");
    await expectScenario(page, /#p=game-001%3Ah$/);
    const { top } = await copyImage(page);
    expect(top).toMatch(/if .* win$/);
    expect(top).not.toContain("fixed result");
  });

  await test.step("how a team can finish", async () => {
    const site = await openSite(currentScenarios.lateSeason, { fromToday: true });
    await visit(page, `${site}${currentStage}/clinching/team-0`);
    await setHash(page, `p=${lateSeason.matchLeft}%3Ah`);
    await expectScenario(page, new RegExp(`#p=${lateSeason.matchLeft}%3Ah$`));
    const text = page.evaluate(
      () =>
        new Promise((resolve) => {
          new MutationObserver(() => {
            const sheet = document.querySelector(".share-sheet");
            if (sheet) resolve(sheet.textContent);
          }).observe(document.body, { childList: true });
        }),
    );
    await copyImage(page);
    expect(await text).toContain("Assuming:");
  });
});

test("a copy that fails leaves nothing on the page", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}explore`);
  await page.evaluate(() => {
    (globalThis as any).Chart.getChart = () => undefined;
  });
  const button = page.locator('[data-share="explore"]');
  await button.click();
  await expect(button).toHaveText("Couldn’t copy");
  await expect(page.locator(".share-sheet")).toHaveCount(0);
});

test("the playoffs' forecast, when its winners are assumed", async ({ newPage, openSite }) => {
  const page = await newPage();
  const site = await openSite(playoffScenarios.waiting, { fromToday: true });
  await visit(page, `${site}forecast`);
  expect((await copyImage(page)).top).not.toContain("if ");
  await page.getByRole("button", { name: "Apply scenario" }).click();
  await expect(page.getByText("Forecast assumes these winners:")).toBeVisible();
  expect((await copyImage(page)).top).toMatch(/if \S.* advances$/);
  await page.getByRole("radio", { name: "By match" }).check();
  await expect(page.locator('[data-share="forecast"]'), "each match has its own").toBeHidden();
  const match = page.locator('[data-share="forecast-match"]').first();
  expect((await copyImage(page, match)).top).toMatch(/ vs .*, if \S.* advances$/);
});

test("how a forecast differs from another model's", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}forecast`);
  await page.getByText("Forecast settings").click();
  await page.getByLabel("Compare with (optional)").selectOption({ label: "Results Poisson" });
  const button = page.locator('[data-share="forecast-comparison"]');
  const image = await copyImage(page, button);
  expectReadable(image, 0.5);
  expect(image.top).toContain("Results Poisson → xG Poisson");
});

test("a matchday of one team says whose matches they are", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}${currentMatches}`);
  await page.getByLabel("Show matches for").selectOption("Team 3 FC");
  const { top } = await copyImage(page, page.locator('[data-share="matchday"]:visible').first());
  expect(top).toMatch(/^Matchday \d+2026 matches · Team 3 FC$/);
});

test("an image is downloaded where the clipboard is closed", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}forecast`);
  await page.evaluate(() => {
    navigator.clipboard.write = () => Promise.reject(new DOMException("No", "NotAllowedError"));
  });
  const button = page.locator('[data-share="forecast"]');
  const [download] = await Promise.all([page.waitForEvent("download"), button.click()]);
  expect(download.suggestedFilename()).toMatch(/forecast.*\.png$/);
  await expect(button).toHaveText("Downloaded");
});

test("a match's card, before and after it is played", async ({ newPage, openSite }) => {
  const page = await newPage({ dark: true });
  const site = await openSite(...season);
  await visit(page, `${site}seasons/2026/matches`);
  const matches = page.locator('a[href*="/regular-season/matches/"]');
  const addresses = await matches.evaluateAll((links) =>
    (links as HTMLAnchorElement[]).map((link) => link.href),
  );
  for (const address of [addresses[0]!, addresses.at(-1)!]) {
    await visit(page, address);
    expectReadable(await copyImage(page), 0.95);
  }
});

test("how a match went, and what was expected", async ({ newPage, openSite }) => {
  const page = await newPage({ dark: true });
  const site = await openSite(scenarios.seasonTrend);
  await visit(page, `${site}seasons/2025/matches`);
  const played = page.locator(`[data-fixture-home-team="${angelCity}"]`).last();
  await played.locator(".fixture-match-link").click();
  const timeline = page.locator(".match-timeline");
  const images = new Set<string>();
  for (const chart of await timeline.getByRole("radio").all()) {
    await chart.check();
    const image = await copyImage(page, page.locator('[data-share="match-timeline"]'));
    expectReadable(image, 0.9);
    expect(image.height, "has its chart").toBeGreaterThan(220);
    expect(image.top).toMatch(/^Angel City FC 2–0 /);
    images.add(image.pixels);
  }
  expect(images.size).toBe(3);
  const before = page.locator('[data-share="match-before"]');
  expectReadable(await copyImage(page, before), 0.9);
});

test("how a match's passes went, the same from a phone", async ({ newPage, openSite }) => {
  const site = await openSite(scenarios.seasonTrend);
  const images: number[][] = [];
  for (const options of [
    {},
    { dark: true, viewport: { name: "phone", width: 390, height: 844 } },
  ]) {
    const page = await newPage(options);
    await visit(page, `${site}seasons/2025/matches`);
    const played = page.locator(`[data-fixture-home-team="${angelCity}"]`).last();
    await played.locator(".fixture-match-link").click();
    const image = await copyImage(page, page.locator('[data-share="match-passing"]'));
    expectReadable(image, 0.95);
    expect(image.top).toMatch(/^Angel City FC 2–0 .*Passing · /);
    images.push([image.width, image.height, ...image.squares]);
  }
  const [desktop, phone] = images as [number[], number[]];
  expect(phone).toHaveLength(desktop.length);
  const apart = Math.max(...phone.map((value, at) => Math.abs(value - desktop[at]!)));
  expect(apart, "the same but for the edges of its marks").toBeLessThan(12);
});

test("the race, for every team and for one", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}seasons/2026/regular-season/race`);
  expectReadable(await copyImage(page), 0.8);
  const card = page.locator(".history-team").nth(2);
  await card.hover();
  expectReadable(await copyImage(page, card.locator("[data-share]")), 0.95);
});

test("clinching, for the matchday and for a team", async ({ newPage, openSite }) => {
  const page = await newPage();
  const site = await openSite(currentScenarios.lateSeasonNeeds, { fromToday: true });
  const path = `${site}${currentStage}/clinching`;
  await visit(page, path);
  for (const kind of ["clinching", "clinching-team"]) {
    const button = page.locator(`[data-share="${kind}"]:visible`).first();
    expectReadable(await copyImage(page, button), 0.5);
  }
  await visit(page, `${path}/team-0`);
  expectReadable(await copyImage(page), 0.4);
});

/** A part of a page, the button for it, what to choose first, and how small it can be shown. */
type Part = [name: string, path: string, button: string, smallest: number, choose?: string];

const halfSeason: Part[] = [
  ["the forecast's heatmap", "forecast", "forecast", 0.6, "Heatmap"],
  ["the standings", currentStage, "standings", 0.9],
  ["the standings by xG", currentStage, "standings", 0.9, "xG"],
  ["the remaining schedule", `${currentStage}/schedule-difficulty`, "difficulty", 0.9],
  ["a matchday", currentMatches, "matchday", 0.8],
  ["a team", "seasons/2026/teams/team-0", "team", 0.95],
  ["the home page's standings", "", ".home-table", 0.9],
  ["the home page's next matches", "", ".home-next", 0.8],
  ["the home page's Shield race", "", ".home-race", 0.95],
  ["the models' errors", "model-evaluation", "evaluation", 0.9],
  ["a season's spread of teams", "explore/parity", "explore-season", 0.8],
  ["a season's thresholds", "explore/playoff-thresholds", "explore-season", 0.8],
];
const quarterfinals: Part[] = [
  ["the bracket before its matches", currentPlayoffs, "bracket", 0.65],
  ["the playoffs' forecast", "forecast", "forecast", 0.95],
  ["the playoffs' heatmap", "forecast", "forecast", 0.95, "Heatmap"],
  ["the playoffs' chances by place", "forecast", "forecast", 0.75, "Bracket"],
  ["what a playoff match would change", "forecast", "forecast-match", 0.8, "By match"],
  ["a round of the playoffs", currentMatches, "matchday", 0.8],
  ["the home page's championship odds", "", ".home-contenders", 0.95],
];
const champion: Part[] = [
  ["the bracket after the final", currentPlayoffs, "bracket", 0.65],
  ["the final standings", currentStage, "standings", 0.9],
  ["the home page's title", "", ".home-cards", 0.9],
];

// A phone in the dark has the most to undo, for an image that is the same from any page.
for (const [scenario, parts] of [
  [currentScenarios.halfSeason, halfSeason],
  [playoffScenarios.waiting, quarterfinals],
  [playoffScenarios.champion, champion],
] as const) {
  for (const [name, path, kind, smallest, choose] of parts) {
    test(`${name}, the same from a phone`, async ({ newPage, openSite }) => {
      const site = await openSite(scenario, { fromToday: true });
      const images: number[][] = [];
      for (const options of [
        {},
        { dark: true, viewport: { name: "phone", width: 390, height: 844 } },
      ]) {
        const page = await newPage(options);
        await visit(page, `${site}${path}`);
        if (choose) await page.getByRole("radio", { name: choose, exact: true }).check();
        const button = kind.startsWith(".")
          ? page.locator("section:visible", { has: page.locator(kind) }).locator("[data-share]")
          : page.locator(`[data-share="${kind}"]:visible`);
        const image = await copyImage(page, button.first());
        expectReadable(image, smallest);
        images.push([image.width, image.height, ...image.squares]);
      }
      const [desktop, phone] = images as [number[], number[]];
      expect(phone).toHaveLength(desktop.length);
      const apart = Math.max(...phone.map((value, at) => Math.abs(value - desktop[at]!)));
      expect(apart, "the same but for the edges of its marks").toBeLessThan(12);
    });
  }
}

const views = [
  ["explore", 0.9],
  ["explore#display=gap", 0.9],
  ["explore#display=scatter", 0.8],
  ["explore#display=quadrant", 0.8],
  ["explore#display=passes", 0.8],
  ["explore#display=table", 0.7],
  ["explore/rankings", 0.95],
  ["explore/match-by-match", 0.95],
  ["explore/match-by-match#trend-view=passes", 0.95],
  ["explore/season-by-season", 0.95],
  ["explore/head-to-head", 0.6],
  ["explore/scoring-trend", 0.95],
  ["explore/goal-distribution", 0.9],
  ["explore/home-advantage", 0.9],
  ["explore/parity", 0.95],
  ["explore/playoff-thresholds", 0.95],
  ["explore/scoring-table", 0.95],
  ["explore/team-seasons", 0.7],
  ["explore/matches", 0.6],
] as const;

for (const [view, smallest] of views) {
  test(`${view}, the same from either theme`, async ({ newPage, openSite }) => {
    const site = await openSite(...season);
    const images: string[] = [];
    for (const dark of [false, true]) {
      const page = await newPage({ dark });
      await visit(page, `${site}${view}`);
      const panel = page.locator("[data-panel]:not([hidden])");
      const state = () =>
        panel.evaluate((element) => [
          element.outerHTML,
          ...[...element.querySelectorAll("canvas")].map((canvas) => canvas.toDataURL()),
        ]);
      const before = await state();
      const image = await copyImage(page);
      expectReadable(image, smallest);
      images.push(image.pixels);
      const after = await state();
      expect(after.map((part, at) => part === before[at])).toEqual(before.map(() => true));
    }
    expect(images[1]).toBe(images[0]);
  });
}

test("the icons stay out of a visitor's own screenshot", async ({ newPage, openSite }) => {
  const page = await newPage();
  await visit(page, `${await openSite(...season)}forecast`);
  const icon = page.locator('[data-share="forecast"]');
  await expect(icon).toHaveCSS("opacity", "1");
  const place = await icon.boundingBox();

  await page.keyboard.down("Meta");
  await expect(icon, "one key is not a screenshot").toHaveCSS("opacity", "1");
  await page.keyboard.down("Shift");
  await expect(icon).toHaveCSS("opacity", "0");
  expect(await icon.boundingBox(), "nothing moves").toEqual(place);
  await page.mouse.move(200, 200);
  await expect(icon, "the pointer moves with the keys still down").toHaveCSS("opacity", "0");
  await page.keyboard.up("Shift");
  await page.keyboard.up("Meta");
  await expect(icon, "choosing what to capture").toHaveCSS("opacity", "0");

  await page.mouse.move(210, 210);
  await expect(icon).toHaveCSS("opacity", "1");
});
