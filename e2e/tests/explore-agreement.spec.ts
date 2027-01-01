// Each Explore page arrives with its view's first panel, which the publisher draws
// (publisher/src/build/explore/panels.rs). `explore.js` then draws the same view again from
// the data files. These tests hold the two to the same words, numbers, links, and order.

import type { Page } from "@playwright/test";
import { moveInPlace } from "../support/explore.ts";
import { visit } from "../support/page.ts";
import { scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

interface View {
  path: string;
  /** The choice after `#` with which the script draws what the page has without it. */
  choice?: string;
}

/** Every view. */
const views: View[] = [
  // It starts on a chart, which needs the script, so its page has the table instead.
  { path: "explore", choice: "display=table" },
  { path: "explore/rankings" },
  { path: "explore/match-by-match" },
  { path: "explore/season-by-season" },
  { path: "explore/head-to-head" },
  { path: "explore/scoring-trend" },
  { path: "explore/goal-distribution" },
  { path: "explore/home-advantage" },
  { path: "explore/parity" },
  { path: "explore/playoff-thresholds" },
  { path: "explore/scoring-table" },
  { path: "explore/team-seasons" },
  { path: "explore/matches" },
];
/** Addresses that name a season, a team, or both, or two teams. */
const narrowed: View[] = [
  { path: "explore/2025", choice: "display=table" },
  { path: "explore/rankings/seattle-reign" },
  { path: "explore/match-by-match/angel-city/2025" },
  { path: "explore/season-by-season/angel-city" },
  { path: "explore/head-to-head/seattle-reign" },
  { path: "explore/head-to-head/seattle-reign/angel-city" },
];

/** What only the script shows, or only the page without it. */
const unshared = [
  "canvas, svg",
  "[data-share]",
  // Charts, with their legends and notes.
  ".explore-legend",
  "[data-season-trend-plot]",
  "[data-team-history-plot]",
  // The list of teams that the chart of a season's spread replaces.
  ".explore-parity-list",
  // Every match, which is too long for the page.
  "[data-matches-values]",
  // Compare teams' measure, and its warning. The table has every measure.
  '[data-panel="teams"] [data-segmented="measure"]',
  '[data-panel="teams"] .explore-data-warning',
];

/**
 * What the open panel says, in order: a line for each run of text, link, table row, and
 * control. It reads closed `<details>` too.
 */
function readPanel(page: Page): Promise<string[]> {
  const panel = page.locator("[data-panel]").filter({ visible: true });
  return panel.evaluate((root, skipped) => {
    const lines: string[] = [];
    const isShown = (element: Element) => {
      const { display, visibility } = getComputedStyle(element);
      return display !== "none" && visibility !== "hidden" && !element.matches(skipped);
    };
    const isControl = (element: Element) => element.matches("select, input");
    const textOf = (node: Node): string => {
      if (node instanceof Text) return node.data;
      if (!(node instanceof Element) || isControl(node) || !isShown(node)) return "";
      return [...node.childNodes].map(textOf).join("");
    };
    // Links that sort or choose have no address until the script adds one.
    const needsScript = (link: Element) =>
      [...link.attributes].some(({ name }) =>
        /^data-.*(sort|season-link|threshold-year|team-display)$/.test(name),
      );
    const read = (element: Element) => {
      if (!isShown(element)) return;
      if (isControl(element)) {
        const { type, name, value, checked } = element as HTMLInputElement;
        const isChoice = type === "checkbox" || type === "radio";
        if (type !== "hidden") lines.push(`${name}: ${value}${isChoice ? `, ${checked}` : ""}`);
        return;
      }
      if (element.matches("tr")) lines.push("row");
      if (element.matches("a") && !needsScript(element)) {
        lines.push(`link to ${element.getAttribute("href")}`);
      }
      const hasText = [...element.childNodes].some(
        (node) => node instanceof Text && node.data.trim() !== "",
      );
      if (!hasText && !element.matches("p")) {
        for (const child of element.children) read(child);
        return;
      }
      lines.push(textOf(element).replaceAll(/\s+/g, " ").trim());
      for (const inside of element.querySelectorAll("a, select, input")) read(inside);
    };
    read(root);
    return lines;
  }, unshared.join(", "));
}

const address = ({ path, choice }: View) => (choice ? `${path}#${choice}` : path);

for (const [name, scenario] of Object.entries(scenarios)) {
  test(`the script draws what the page has, ${name}`, async ({ newPage, openSite }) => {
    test.setTimeout(120_000);
    const site = await openSite(scenario);
    const shown = scenario === scenarios.teams ? [...views, ...narrowed] : views;
    const plain = await newPage({ noScript: true });
    const opened = await newPage();
    // It goes from view to view in one document, so the script draws each from nothing.
    const moved = await newPage();
    await visit(moved, `${site}explore/scoring-trend`);
    for (const view of shown) {
      await visit(plain, site + view.path);
      const panel = await readPanel(plain);
      await visit(opened, site + address(view));
      expect.soft(await readPanel(opened), `${view.path}, opened`).toEqual(panel);
      await moveInPlace(moved, address(view));
      expect.soft(await readPanel(moved), `${view.path}, moved to`).toEqual(panel);
    }
  });
}

test("the script draws what the page has without penalties", async ({ newPage, openSite }) => {
  const site = await openSite(scenarios.teamHistory);
  const plain = await newPage({ noScript: true });
  const opened = await newPage();
  // The others have no numbers on this basis until the script draws them.
  for (const name of ["scoring-trend", "goal-distribution", "home-advantage", "scoring-table"]) {
    const path = `explore/${name}`;
    await visit(plain, site + path);
    // The script does this when it draws this basis.
    await plain.locator("[data-explore]").evaluate((root: HTMLElement) => {
      root.dataset.basis = "non-penalty";
      for (const box of root.querySelectorAll<HTMLInputElement>("[data-penalties-selector]")) {
        box.checked = true;
      }
    });
    await visit(opened, `${site}${path}#penalties=exclude`);
    const had = await readPanel(plain);
    // Only the script names the basis in this heading.
    had[0] = had[0]!.replace("by total goals", "by total non-penalty goals");
    expect.soft(await readPanel(opened), path).toEqual(had);
  }
});
