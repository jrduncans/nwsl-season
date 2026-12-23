import { test as base, type Page } from "@playwright/test";
import { siteAddress } from "./global-setup.ts";
import { openGuardedPage, type GuardedPage, type PageOptions } from "./page.ts";
import { startBrowserProxy, type BrowserProxy } from "./proxy.ts";
import { step } from "./steps.ts";

export { expect } from "@playwright/test";

interface TestFixtures {
  /**
   * Opens a page in a fresh browser context. The test fails if the page has an error, or
   * a request to its site that fails, before the test ends.
   */
  newPage: (options?: PageOptions) => Promise<Page>;
  /** `newPage()`, so that no test gets a page without those checks. */
  page: Page;
}

interface WorkerFixtures {
  browserProxy: BrowserProxy;
  /**
   * Returns the address of a scenario's site, with a trailing slash. Tests share each
   * site, and can only read it. Without a scenario, it's the small site that
   * static-site.spec.ts describes.
   */
  openSite: (scenario?: string, options?: { fromToday?: boolean }) => Promise<string>;
}

export const test = base.extend<TestFixtures, WorkerFixtures>({
  browserProxy: [
    async ({}, use) => {
      const proxy = await startBrowserProxy();
      await use(proxy);
      await proxy.close();
    },
    { scope: "worker" },
  ],

  launchOptions: [
    async ({ launchOptions, browserProxy }, use) => {
      // Chrome skips proxies for loopback addresses unless told otherwise.
      await use({
        ...launchOptions,
        proxy: { server: browserProxy.server, bypass: "<-loopback>" },
      });
    },
    { scope: "worker" },
  ],

  openSite: [
    async ({ browserProxy }, use) => {
      const addresses = new Map<string, string>();
      await use(async (scenario, { fromToday = false } = {}) => {
        const key = `${scenario} ${fromToday}`;
        let address = addresses.get(key);
        if (!address) {
          address = await step("build site", scenario ?? "2016", () =>
            siteAddress(scenario, fromToday),
          );
          addresses.set(key, address);
          browserProxy.allow(address);
        }
        return address;
      });
    },
    { scope: "worker" },
  ],

  newPage: async ({ browser }, use) => {
    const pages: GuardedPage[] = [];
    await use(async (options) => {
      const opened = await openGuardedPage(browser, options);
      pages.push(opened);
      return opened.page;
    });
    const problems = (await Promise.all(pages.map((page) => page.finish()))).flat();
    if (problems.length > 0) throw new Error(problems.join("\n"));
  },

  page: async ({ newPage }, use) => {
    await use(await newPage());
  },
});
