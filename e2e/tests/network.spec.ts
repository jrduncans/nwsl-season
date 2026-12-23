import http from "node:http";
import { openGuardedPage } from "../support/page.ts";
import { close, listen } from "../support/proxy.ts";
import { expect, test } from "../support/test.ts";

// These check the browser's own setup, and open no site. Most use a plain page, because
// `newPage` fails a test on the errors that blocked requests cause.

test.describe("the browser reaches only the tests' servers", () => {
  let unregistered: http.Server;
  let fixture: http.Server;
  let addresses: Record<"fixture" | "unregistered", string>;
  let unexpected = 0;

  test.beforeEach(async ({ browserProxy }) => {
    unexpected = 0;
    unregistered = http.createServer((_, response) => {
      unexpected++;
      response.end("unexpected access");
    });
    const other = await listen(unregistered);
    fixture = http.createServer((request, response) => {
      const redirect = { "/redirect": other, "/local-redirect": "/" }[request.url ?? ""];
      if (redirect) response.writeHead(302, { location: redirect });
      response.end("fixture");
    });
    addresses = { fixture: await listen(fixture), unregistered: other };
    browserProxy.allow(addresses.fixture);
  });

  test.afterEach(async () => {
    await Promise.all([close(fixture), close(unregistered)]);
    expect(unexpected, "requests to the unregistered server").toBe(0);
  });

  for (const { name, address, status } of [
    { name: "fixture", address: () => addresses.fixture, status: 200 },
    { name: "fixture redirect", address: () => `${addresses.fixture}/local-redirect`, status: 200 },
    { name: "unregistered loopback", address: () => addresses.unregistered, status: 403 },
    {
      name: "redirect to unregistered loopback",
      address: () => `${addresses.fixture}/redirect`,
      status: 403,
    },
    { name: "public hostname", address: () => "http://example.invalid/", status: 403 },
  ]) {
    test(name, async ({ browser }) => {
      const page = await browser.newPage();
      const response = await page.goto(address());
      expect(response?.status()).toBe(status);
      await page.close();
    });
  }

  test("HTTPS tunnel", async ({ browser }) => {
    const page = await browser.newPage();
    await expect(page.goto(addresses.unregistered.replace("http:", "https:"))).rejects.toThrow(
      "ERR_TUNNEL_CONNECTION_FAILED",
    );
    await page.close();
  });
});

// Both would otherwise get around the checks on ordinary requests.
test("service workers and WebSockets are blocked", async ({ browser, browserProxy, page }) => {
  let workerRequests = 0;
  let socketRequests = 0;
  const fixture = http.createServer((request, response) => {
    if (request.url === "/worker.js") {
      workerRequests++;
      response.setHeader("content-type", "application/javascript");
      response.end("self.addEventListener('fetch', () => {});");
      return;
    }
    response.setHeader("content-type", "text/html");
    response.end("<!doctype html><title>Browser guards</title>");
  });
  fixture.on("upgrade", (_, socket) => {
    socketRequests++;
    socket.destroy();
  });
  const address = await listen(fixture);
  browserProxy.allow(address);

  await page.goto(address);
  const workerBlocked = await page.evaluate(async () => {
    try {
      return !(await navigator.serviceWorker.register("/worker.js"));
    } catch {
      return true;
    }
  });
  expect(workerBlocked).toBe(true);

  // A plain page, because the blocked WebSocket is a console error.
  const plain = await browser.newPage();
  await plain.goto(address);
  const socketBlocked = await plain.evaluate(
    (url) =>
      new Promise<boolean>((resolve) => {
        const socket = new WebSocket(url);
        socket.addEventListener("open", () => resolve(false));
        socket.addEventListener("error", () => resolve(true));
      }),
    address.replace("http:", "ws:"),
  );
  expect(socketBlocked).toBe(true);
  await plain.close();

  expect(workerRequests).toBe(0);
  expect(socketRequests).toBe(0);
  await page.goto("about:blank");
  await close(fixture);
});

// Leaving a page can cancel the request for its icon or its fetch time, which isn't a
// mistake in the site.
test("a canceled request is a problem, unless leaving a page causes it", async ({
  browser,
  browserProxy,
}) => {
  const paths = [
    "/static/favicon.0123456789ab.svg",
    "/last-fetched.json",
    "/static/explore.0123456789ab.js",
  ];
  const fixture = http.createServer((request, response) => {
    // Never answers these, so that the page can cancel them.
    if (paths.includes(request.url!)) return;
    response.setHeader("content-type", "text/html");
    response.end("<!doctype html><link rel=icon href=data:,><title>Canceled requests</title>");
  });
  const address = await listen(fixture);
  browserProxy.allow(address);
  const guarded = await openGuardedPage(browser);
  await guarded.page.goto(address);
  await guarded.page.evaluate(async (all) => {
    const controller = new AbortController();
    const requests = all.map((path) => fetch(path, { signal: controller.signal }));
    setTimeout(() => controller.abort(), 100);
    await Promise.allSettled(requests);
  }, paths);
  expect(await guarded.finish()).toEqual([
    `desktop viewport: request failed: GET ${address}${paths[2]}: net::ERR_ABORTED`,
  ]);
  fixture.closeAllConnections();
  await close(fixture);
});
