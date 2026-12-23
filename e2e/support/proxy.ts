import http from "node:http";
import type { AddressInfo } from "node:net";

/** The proxy that all of a test browser's HTTP traffic goes through. */
export interface BrowserProxy {
  /** The proxy's own address. */
  server: string;
  /**
   * Lets pages reach an origin. Only the tests' own servers belong here: allowing every
   * loopback port would expose unrelated local services to the browser.
   */
  allow(origin: string): void;
  close(): Promise<void>;
}

/**
 * Starts a proxy that checks every request, including where redirects lead. It refuses
 * HTTPS tunnels and WebSockets. Club logos never reach it, because pages get a stand-in
 * (see page.ts). It limits the browser's traffic; it is not an OS-level sandbox.
 */
export async function startBrowserProxy(): Promise<BrowserProxy> {
  const allowed = new Set<string>();
  const agent = new http.Agent({ keepAlive: true });
  const server = http.createServer((request, response) => {
    const url = URL.parse(request.url ?? "");
    if (!url || !allowed.has(url.origin) || url.username || url.password) {
      response.writeHead(403).end("The browser tests don't allow this address");
      return;
    }
    const onward = http.request(
      url,
      { agent, method: request.method, headers: request.headers },
      (answer) => {
        response.writeHead(answer.statusCode ?? 502, answer.rawHeaders);
        answer.pipe(response);
      },
    );
    onward.on("error", () => {
      if (!response.headersSent) response.writeHead(502);
      response.end();
    });
    response.on("close", () => onward.destroy());
    request.pipe(onward);
  });
  for (const event of ["connect", "upgrade"] as const) {
    server.on(event, (_request, socket) => {
      socket.on("error", () => socket.destroy());
      socket.end("HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
    });
  }
  return {
    server: await listen(server),
    allow: (origin) => void allowed.add(new URL(origin).origin),
    close: async () => {
      agent.destroy();
      await close(server);
    },
  };
}

/** Listens on a free loopback port, and returns the address. */
export async function listen(server: http.Server): Promise<string> {
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
}

/** Stops a server without waiting for idle connections. */
export async function close(server: http.Server): Promise<void> {
  const closed = new Promise<void>((resolve) => server.close(() => resolve()));
  server.closeAllConnections();
  await closed;
}
