import type { Page } from "@playwright/test";
import { visit } from "../support/page.ts";
import { currentScenarios, currentStage } from "../support/scenarios.ts";
import { halfSeason } from "../support/standings.ts";
import { expect, test } from "../support/test.ts";
import { kolkata, localParts, localTime, plainSpaces, tokyo, utc } from "../support/times.ts";

/** Each listed match's kickoff, and what the page says for it. */
async function readKickoffs(page: Page): Promise<{ kickoff: string; text: string }[]> {
  const kickoffs = await page.locator("ul.fixtures time[data-local-time]").evaluateAll((times) =>
    (times as HTMLElement[]).map((time) => ({
      kickoff: time.dataset.localTime!,
      text: time.textContent,
    })),
  );
  expect(kickoffs).toHaveLength(halfSeason.matches);
  return kickoffs.map(({ kickoff, text }) => ({ kickoff, text: plainSpaces(text) }));
}

for (const zone of [tokyo, kolkata]) {
  test(`times are in the visitor's zone, ${zone.id}`, async ({ newPage, openSite }) => {
    const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
    const page = await newPage({ timezone: zone.id });
    await visit(page, `${site}${currentStage}/fixtures`);
    const kickoffs = await readKickoffs(page);
    expect(kickoffs).toEqual(
      kickoffs.map(({ kickoff }) => ({ kickoff, text: localTime(kickoff, zone) })),
    );

    const fetched = page.locator("[data-last-fetched] time");
    await expect(fetched).toBeVisible();
    const instant = (await fetched.getAttribute("datetime"))!;
    expect(plainSpaces((await fetched.textContent())!)).toBe(localTime(instant, zone));

    await visit(page, `${site}${currentStage}/forecast`);
    const choices = await page.locator("#forecast-fixture option").evaluateAll((options) =>
      (options as HTMLOptionElement[]).map(({ dataset, textContent }) => ({
        kickoff: dataset.localTime!,
        match: dataset.fixtureLabel!,
        text: textContent,
      })),
    );
    expect(choices).toHaveLength(halfSeason.matches - halfSeason.played);
    for (const { kickoff, match, text } of choices) {
      expect(plainSpaces(text)).toBe(`${localTime(kickoff, zone)} · ${match}`);
    }
  });
}

test("without script, kickoffs keep the zone they were built with", async ({
  newPage,
  openSite,
}) => {
  const site = await openSite(currentScenarios.halfSeason, { fromToday: true });
  const page = await newPage({ noScript: true, timezone: tokyo.id });
  await visit(page, `${site}${currentStage}/fixtures`);
  const kickoffs = await readKickoffs(page);
  expect(kickoffs).toEqual(
    kickoffs.map(({ kickoff }) => {
      const { weekday, day, time } = localParts(kickoff, utc);
      return { kickoff, text: `${weekday} ${day}, ${time}` };
    }),
  );
});
