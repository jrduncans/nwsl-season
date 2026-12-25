import { expect, type Page } from "@playwright/test";
import axe from "axe-core";
import { step } from "./steps.ts";

/** Fails if axe finds an accessibility problem on the page, as it is shown now. */
export async function expectAccessible(page: Page): Promise<void> {
  const problems = await step("axe", new URL(page.url()).pathname, async () => {
    // Playwright runs this outside the page's CSP, which allows no inline script.
    await page.evaluate(axe.source);
    return page.evaluate(async () => {
      const { violations } = await window.axe.run(document, {
        resultTypes: ["violations"],
        // Off unless asked for, because axe calls it experimental.
        rules: { "label-content-name-mismatch": { enabled: true } },
      });
      return violations.flatMap(({ id, help, nodes }) =>
        nodes.map(
          ({ target, html }) => `${id}: ${help}: ${target.join(" ")}: ${html.slice(0, 160)}`,
        ),
      );
    });
  });
  expect.soft(problems, `accessibility problems on ${page.url()}`).toEqual([]);
}
