import type { Page } from "@playwright/test";
import { chooseOption, expectAddress, reload } from "../support/explore.ts";
import { expectInPlace, mobile, settle, visit } from "../support/page.ts";
import { gotham, scenarios, seattle } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

/** The Gap to expected chart's labels and values. */
function readGapChart(page: Page) {
  return page.evaluate(() => {
    const { data } = Chart.getChart(document.querySelector('[data-chart="team-gap"]'));
    return [data.labels, ...data.datasets.map((set: any) => set.data)] as unknown[][];
  });
}

test("the address holds each choice, for reload, Back, Forward, and sharing", async ({
  newPage,
  openSite,
  page,
}) => {
  const site = await openSite(scenarios.seasonTrend);
  const views = page.locator(".explore-subviews:not([hidden])");
  const expectShown = async (display: string, season: string) => {
    await expect(views.locator(`[data-team-display=${display}]`)).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expect(page.locator("[data-team-season]")).toHaveValue(season);
  };

  await visit(page, `${site}explore`);
  await expectInPlace(page, async () => {
    await views.locator("[data-team-display=gap]").click();
    expectAddress(page, "/explore", "display=gap");
    await chooseOption(page, "[data-team-season]", "2025");
    expectAddress(page, "/explore/2025", "display=gap");
    await settle(page);
  });
  await expectShown("gap", "2025");
  await expect(page).toHaveTitle(/^2025 NWSL/);
  const drawn = await readGapChart(page);

  await reload(page);
  expectAddress(page, "/explore/2025", "display=gap");
  await expectShown("gap", "2025");

  await page.goBack();
  await settle(page);
  expectAddress(page, "/explore", "display=gap");
  await expectShown("gap", "2026");
  await page.goBack();
  await settle(page);
  expectAddress(page, "/explore", "");
  await expectShown("chart", "2026");

  await page.goForward();
  await page.goForward();
  await settle(page);
  expectAddress(page, "/explore/2025", "display=gap");
  await expectShown("gap", "2025");

  const shared = await newPage({ viewport: mobile });
  await visit(shared, page.url());
  expect(await readGapChart(shared)).toEqual(drawn);
});

test("a sort survives a reload, and stays out of the address", async ({
  newPage,
  openSite,
  page,
}) => {
  const address = `${await openSite(scenarios.seasonTrend)}explore#display=table`;
  const header = 'th:has([data-team-sort="for-actual"])';
  await visit(page, address);
  await page.locator('[data-team-sort="for-actual"]').click();
  await expect(page.locator(header)).toHaveAttribute("aria-sort", "descending");
  expectAddress(page, "/explore", "display=table");
  const state = await page.evaluate(() => String(history.state?.explore));
  expect(new URLSearchParams(state).get("team-sort")).toBe("for-actual");

  await reload(page);
  await expect(page.locator(header)).toHaveAttribute("aria-sort", "descending");

  const shared = await newPage();
  await visit(shared, address);
  await expect(shared.locator(header)).not.toHaveAttribute("aria-sort", "descending");
});

// A link with choices never shows the page's own default first.
test.describe("the default stays hidden until the choices are drawn", () => {
  for (const { path, pending, title } of [
    { path: "explore/parity", pending: false, title: "Teams in 2025" },
    { path: "explore/parity#season=2026", pending: true, title: "Teams in 2026" },
  ]) {
    test(path, async ({ openSite, page }) => {
      // Reads the page once it's parsed, before explore.js has drawn anything.
      await page.addInitScript(() => {
        document.addEventListener("DOMContentLoaded", () => {
          const root = document.querySelector("[data-explore]");
          const panel = root?.querySelector("[data-panel]:not([hidden])");
          Object.assign(window, {
            atParse: {
              pending: root?.hasAttribute("data-pending"),
              visibility: panel && getComputedStyle(panel).visibility,
            },
          });
        });
      });
      await visit(page, (await openSite(scenarios.seasonTrend)) + path);
      expect(await page.evaluate(() => (window as any).atParse)).toEqual({
        pending,
        visibility: pending ? "hidden" : "visible",
      });
      const strip = page.locator("[data-parity-strip-title]");
      await expect(strip).toContainText(title);
      await expect(strip).toBeVisible();
    });
  }

  test("or for 5 seconds without explore.js", async ({ openSite, page }) => {
    await page.route("**/static/explore.*", (route) =>
      route.fulfill({ contentType: "text/javascript", body: "" }),
    );
    await page.goto(`${await openSite(scenarios.seasonTrend)}explore/parity#season=2026`);
    const strip = page.locator("[data-parity-strip-title]");
    await expect(strip).toBeHidden();
    await expect(strip).toBeVisible({ timeout: 10_000 });
    await expect(strip).toHaveText("Teams in 2025");
    // Its data never loads, so close it, or the test would wait for that at its end.
    await page.close();
  });
});

test.describe("links from before the fragment move to it", () => {
  for (const { query, path, choices } of [
    { query: "explore?season=2025&display=gap", path: "/explore/2025", choices: "display=gap" },
    {
      query: `explore?view=team-history&team=${gotham}&measure=points`,
      path: "/explore/season-by-season/gotham-fc",
      choices: "measure=points",
    },
    {
      query: `explore/head-to-head/gotham-fc?h2h-series=both&opponent=${seattle}`,
      path: "/explore/head-to-head/gotham-fc/seattle-reign",
      choices: "h2h-series=both",
    },
    { query: "explore?metric=gap", path: "/explore/scoring-trend", choices: "metric=gap" },
  ]) {
    test(query, async ({ newPage, openSite }) => {
      const page = await newPage({ viewport: mobile });
      await visit(page, (await openSite(scenarios.seasonTrend)) + query);
      expectAddress(page, path, choices);
      if (path.includes("season-by-season")) {
        await expect(page.locator("[data-history-team-name]")).toContainText("Gotham FC");
      }
      // Moving the address mustn't move where the footer's time is read from.
      await expectLastFetched(page);
      // about:blank and this page: the old link was replaced.
      expect(await page.evaluate(() => history.length)).toBe(2);
    });
  }
});

/** The footer says when ASA was last asked, in the browser's time zone. */
async function expectLastFetched(page: Page) {
  const time = page.locator("[data-last-fetched] time");
  await expect(time).toBeVisible();
  const fetched = new Date((await time.getAttribute("datetime"))!);
  const day = fetched.toLocaleDateString("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
  const clock = fetched.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  const text = (await time.textContent())?.replaceAll(/\s+/g, " ").trim();
  expect(text?.startsWith(`${day} at ${clock.replaceAll(/\s+/g, " ")}`), text).toBe(true);
}

test("a page whose data can't load keeps its own tables, and links other views", async ({
  newPage,
  openSite,
}) => {
  const page = await newPage({ viewport: mobile, mayFail: /\/explore\/data\// });
  await page.route("**/explore/data/views.*", (route) => route.fulfill({ status: 404 }));
  await visit(page, `${await openSite(scenarios.seasonTrend)}explore/scoring-table`);
  // explore-start.js looks for a missing file twice more, two seconds apart.
  await expect(page.locator("[data-explore-unavailable]")).toBeVisible({ timeout: 15_000 });
  await expect(page.locator("[data-panel=table] tbody tr").first()).toBeVisible();
  await page.locator("[data-view-choice=parity]").click();
  await expect(page.locator("[data-panel=parity]")).toBeVisible();
});
