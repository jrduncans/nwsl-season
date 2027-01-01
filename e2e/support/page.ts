import { deflateSync, crc32 } from "node:zlib";
import { expect, type Browser, type Page } from "@playwright/test";
import { todayOffset } from "./site.ts";
import { step } from "./steps.ts";

export const desktop = { name: "desktop", width: 1280, height: 800 };
export const mobile = { name: "mobile", width: 390, height: 844 };
export const viewports = [desktop, mobile];
export type Viewport = typeof desktop;

export interface PageOptions {
  /** Desktop, unless given. */
  viewport?: Viewport;
  /** Turns JavaScript off. */
  noScript?: boolean;
  /** Has a touch screen, for `tap`. */
  touch?: boolean;
  /** Asks for the dark color scheme. */
  dark?: boolean;
  /** An IANA time zone, instead of the machine's. */
  timezone?: string;
  /**
   * The time that the page opens at, instead of the time that `today()` gives. It then
   * uses Playwright's clock, which also replaces timers and animation frames.
   */
  now?: Date;
  /** Addresses on the site that may answer with a 4xx status. */
  mayFail?: RegExp;
}

/** Turns CSP violations into console errors, which fail the test. */
function reportCSPViolations() {
  document.addEventListener("securitypolicyviolation", (event) => {
    console.error(`CSP violation: ${event.violatedDirective} blocked ${event.blockedURI}`);
  });
}

/**
 * Moves a page's date by some milliseconds. Playwright's own clock also replaces timers
 * and animation frames, which Explore's hover tests depend on.
 */
function shiftDate(offset: number) {
  const Real = Date;
  const now = () => Real.now() + offset;
  globalThis.Date = new Proxy(Real, {
    construct: (_, parts, target) =>
      Reflect.construct(Real, parts.length > 0 ? parts : [now()], target),
    apply: () => new Real(now()).toString(),
    get: (_, name) => (name === "now" ? now : Reflect.get(Real, name)),
  });
}

const logoHost = "https://american-soccer-analysis-headshots.s3.amazonaws.com/**";

/** A small opaque PNG that stands in for club logos, so tests never contact their host. */
const logo = (() => {
  const chunk = (type: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const check = Buffer.alloc(4);
    check.writeUInt32BE(crc32(body));
    return Buffer.concat([length, body, check]);
  };
  const size = 8;
  const header = Buffer.from([0, 0, 0, size, 0, 0, 0, size, 8, 2, 0, 0, 0]);
  const row = Buffer.from([0, ...Array.from({ length: size }, () => [0x33, 0x66, 0x99]).flat()]);
  return Buffer.concat([
    Buffer.from("\x89PNG\r\n\x1a\n", "latin1"),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(Buffer.concat(Array.from({ length: size }, () => row)))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
})();

/** Icons that every page links. Chrome asks for them again after each `history.pushState`. */
const siteIcon = /^\/(favicon\.ico|static\/(favicon\.\w{12}\.svg|apple-touch-icon\.\w{12}\.png))$/;
const clubLogo = /^\/static\/logos\/\w+\.\w{12}\.png$/;

/** Pages with JavaScript off, where timers and frames never run, so `settle` never returns. */
const withoutScript = new WeakSet<Page>();

export interface GuardedPage {
  page: Page;
  /** Waits for late errors, closes the page, and returns everything that went wrong on it. */
  finish(): Promise<string[]>;
}

/**
 * Opens a page in a fresh browser context, with stand-in club logos. It notes console
 * errors, uncaught errors, CSP violations, and requests to the site that fail.
 */
export async function openGuardedPage(
  browser: Browser,
  options: PageOptions = {},
): Promise<GuardedPage> {
  const { viewport = desktop, noScript = false, touch = false, dark = false } = options;
  const { timezone, now, mayFail } = options;
  const context = await browser.newContext({
    viewport,
    // Fixed, so that Intl output doesn't depend on the machine.
    locale: "en-US",
    ...(timezone ? { timezoneId: timezone } : {}),
    colorScheme: dark ? "dark" : "light",
    hasTouch: touch,
    serviceWorkers: "block",
    acceptDownloads: false,
    javaScriptEnabled: !noScript,
  });
  await context.addInitScript(reportCSPViolations);
  const offset = todayOffset();
  if (now) await context.clock.install({ time: now });
  else if (offset !== 0) await context.addInitScript(shiftDate, offset);
  await context.route(logoHost, (route) => route.fulfill({ contentType: "image/png", body: logo }));

  const page = await context.newPage();
  if (noScript) withoutScript.add(page);
  const problems: string[] = [];
  const note = (problem: string) => problems.push(`${viewport.name} viewport: ${problem}`);
  // Before the first navigation the page is about:blank, so nothing is on its site.
  const onSite = (url: string) => URL.parse(url)?.origin === URL.parse(page.url())?.origin;
  page.on("console", (message) => {
    if (message.type() !== "error") return;
    const failedRequest = /^Failed to load resource: .* status of 4/.test(message.text());
    if (failedRequest && mayFail?.test(message.location().url)) return;
    note(`console error: ${message.text()}`);
  });
  page.on("pageerror", (error) => note(`page error: ${error}`));
  page.on("requestfailed", (request) => {
    const reason = request.failure()?.errorText;
    // Leaving a page soon after its address changed cancels the icon's request.
    // So does the footer's fetch of the last-fetched time, which no page waits for, and
    // the logo of a team just picked.
    const canceled = reason === "net::ERR_ABORTED";
    const { pathname } = new URL(request.url());
    const mayCancel = siteIcon.test(pathname) || clubLogo.test(pathname);
    if (canceled && (mayCancel || pathname === "/last-fetched.json")) return;
    if (onSite(request.url())) {
      note(`request failed: ${request.method()} ${request.url()}: ${reason}`);
    }
  });
  page.on("response", (response) => {
    if (response.status() < 500 && mayFail?.test(response.url())) return;
    if (onSite(response.url()) && response.status() >= 400) {
      note(`bad response: ${response.request().method()} ${response.url()}: ${response.status()}`);
    }
  });

  return {
    page,
    finish: async () => {
      // Assertions after the last visit may have caused errors that haven't arrived. If
      // settling fails, the page is already gone. With JavaScript off, it never ends.
      if (!noScript) await settle(page).catch(() => {});
      const found = [...problems];
      await context.close();
      return found;
    },
  };
}

/**
 * Opens an address, and waits for its scripts to run and for a visible heading. An
 * address that differs only after `#` stays in the same document.
 */
export async function visit(page: Page, url: string): Promise<void> {
  const { pathname, hash } = new URL(url);
  await step("visit", pathname + hash, async () => {
    const response = await page.goto(url, { waitUntil: "load" });
    const beforeHash = (address: string) => address.split("#", 1)[0];
    const sameDocument =
      response === null && hash !== "" && beforeHash(page.url()) === beforeHash(url);
    if (!sameDocument) expect(response?.ok(), `${url} answers ${response?.status()}`).toBe(true);
    await expect(page.locator("h1").first()).toBeVisible();
    if (!withoutScript.has(page)) await settle(page);
  });
}

/**
 * Returns once Explore has loaded its data, including the other basis's in the
 * background, and drawn what its address asks for, and the page has drawn two frames and
 * run its queued tasks. By then, errors from loading and the first drawing have been
 * reported: Playwright delivers events in order.
 */
export async function settle(page: Page): Promise<void> {
  await page.waitForFunction(
    () =>
      !document.querySelector(
        '[data-explore][data-loading], [data-explore][data-pending], [data-explore][data-other-basis="loading"], [data-explore][data-matches="loading"]',
      ),
  );
  await page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        // Only for a browser that throttles a background page's frames.
        setTimeout(resolve, 2000);
        requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(resolve, 0)));
      }),
  );
}

/** Fails if the page is wider than its viewport, and so scrolls sideways. */
export async function expectNoHorizontalOverflow(page: Page): Promise<void> {
  // Address and locator checks can pass during a navigation. Measure only once the new
  // document has its stylesheet.
  await page.waitForLoadState();
  const { scroll, client } = await page.evaluate(() => ({
    scroll: document.documentElement.scrollWidth,
    client: document.documentElement.clientWidth,
  }));
  expect.soft(scroll, `${page.url()} overflows horizontally`).toBeLessThanOrEqual(client);
}

/**
 * Fails if a part of the page scrolls sideways, but can't be reached with the keyboard.
 * Chrome lets such a part take focus by itself, but Safari doesn't.
 */
export async function expectScrollersTakeFocus(page: Page): Promise<void> {
  const unreachable = await page.locator("main *").evaluateAll((all) =>
    all
      .filter((element) => /auto|scroll/.test(getComputedStyle(element).overflowX))
      .filter((element) => element.scrollWidth > element.clientWidth + 1)
      .filter((element) => !element.matches("[tabindex='0'][role][aria-label]"))
      .map((element) => element.outerHTML.slice(0, 120)),
  );
  expect.soft(unreachable, `${page.url()} scrolls where the keyboard can't`).toEqual([]);
}

/** The list that Explore loads when someone first switches to a view that needs it. */
export const matchList = /\/explore\/data\/matches\.[0-9a-f]{12}\.json$/;

/**
 * Does something that must change the page without a reload or a request, except for images,
 * and one for each of the files that it `loads`.
 */
export async function expectInPlace(
  page: Page,
  action: () => Promise<void>,
  { loads = [] }: { loads?: RegExp[] } = {},
): Promise<void> {
  const requests: string[] = [];
  const note = (request: { resourceType(): string; url(): string }) => {
    if (request.resourceType() !== "image" && !siteIcon.test(new URL(request.url()).pathname)) {
      requests.push(`${request.resourceType()} ${request.url()}`);
    }
  };
  page.on("request", note);
  await page.evaluate(() => Object.assign(window, { documentMarker: true }));
  await action();
  const marked = await page.evaluate(() => "documentMarker" in window);
  page.off("request", note);
  expect.soft(marked, "the page is still the same document").toBe(true);
  expect.soft(requests, "requests").toEqual(loads.map((file) => expect.stringMatching(file)));
}
