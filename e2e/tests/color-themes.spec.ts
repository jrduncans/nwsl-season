import { findLowContrast } from "../support/contrast.ts";
import { desktop, mobile, visit } from "../support/page.ts";
import { currentMatches, forecast, playoffScenarios, scenarios } from "../support/scenarios.ts";
import { expect, test } from "../support/test.ts";

const season = "seasons/2026/regular-season";
const half = { scenario: "half-season", fromToday: true };
const late = { scenario: "late-season", fromToday: true };
const playoffs = { scenario: playoffScenarios.quarterfinal, fromToday: true };
const past = { scenario: scenarios.thresholds };
const explore = { scenario: scenarios.seasonTrend };

interface ThemedPage {
  name: string;
  path: string;
  site: { scenario: string; fromToday?: boolean };
  viewport?: typeof desktop;
  /** Switches the page to the part to check. */
  open?: string;
}

const pages: ThemedPage[] = [
  { name: "home", path: "", site: half },
  { name: "home in the playoffs", path: "", site: playoffs },
  { name: "standings", path: season, site: half },
  { name: "standings on a phone", path: season, site: half, viewport: mobile },
  { name: "matches", path: currentMatches, site: half },
  { name: "forecast", path: forecast, site: half },
  {
    name: "forecast heatmap",
    path: forecast,
    site: half,
    open: 'input[name="forecast-view"][value="heatmap"]',
  },
  { name: "schedule difficulty", path: `${season}/schedule-difficulty`, site: half },
  { name: "model evaluation", path: "model-evaluation", site: half },
  { name: "clinching", path: `${season}/clinching`, site: late },
  { name: "bracket", path: "seasons/2024/playoffs", site: past },
  ...[
    "explore#display=chart",
    "explore#display=gap",
    "explore#display=scatter",
    "explore#display=quadrant",
    "explore#display=passes",
    "explore#display=table",
    "explore/rankings",
    "explore/match-by-match",
    "explore/match-by-match#trend-view=passes",
    "explore/season-by-season",
    "explore/scoring-trend",
    "explore/goal-distribution",
    "explore/home-advantage",
    "explore/parity",
    "explore/team-seasons",
    "explore/matches",
    "explore/matches#matches-measure=wins",
    "explore/matches#matches-measure=points",
    "explore/scoring-table",
  ].map((path) => ({ name: path, path, site: explore })),
];

// The pages most at risk, in browsers set to each color scheme. The palette must match,
// text must meet WCAG AA contrast, and in dark mode bare team logos must be on light discs.
for (const { theme, dark, paper } of [
  { theme: "light", dark: false, paper: "#fff" },
  { theme: "dark", dark: true, paper: "#111819" },
]) {
  test.describe(theme, () => {
    for (const { name, path, site, viewport = desktop, open } of pages) {
      test(name, async ({ newPage, openSite }) => {
        const address = await openSite(site.scenario, site);
        const page = await newPage({ viewport, dark });
        await visit(page, address + path);
        if (open) await page.locator(open).check();

        const shown = await page.evaluate(() => {
          const logo = document.querySelector("img.team-logo:not(.clinching-team-identity img)");
          const style = logo && getComputedStyle(logo);
          return {
            paper: getComputedStyle(document.documentElement).getPropertyValue("--paper").trim(),
            dark: matchMedia("(prefers-color-scheme: dark)").matches,
            logo: style && {
              background: style.backgroundColor,
              radius: style.borderTopLeftRadius,
            },
          };
        });
        expect(shown).toMatchObject({ paper, dark });
        if (dark && shown.logo) {
          expect.soft(shown.logo).toEqual({ background: "rgb(238, 242, 242)", radius: "50%" });
        }
        expect(await page.evaluate(findLowContrast), "text with low contrast").toEqual([]);
      });
    }
  });
}
