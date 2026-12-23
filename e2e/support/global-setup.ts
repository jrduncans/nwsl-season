import http from "node:http";
import { close, listen } from "./proxy.ts";
import { startSite, today, type Site } from "./site.ts";

/** Where `openSite` asks for a site's address. Workers get it from this process. */
const variable = "NWSL_E2E_SITES";

/**
 * Builds each site once, when a test first asks for it, and serves it until the run ends.
 * The tests run in several processes, and only read the sites, so they share them.
 */
export default async function setUp(): Promise<() => Promise<void>> {
  const sites = new Map<string, Promise<Site>>();
  const answer = async (request: http.IncomingMessage, response: http.ServerResponse) => {
    const { searchParams } = new URL(request.url ?? "", "http://localhost");
    const scenario = searchParams.get("scenario") ?? undefined;
    const fromToday = searchParams.has("today");
    const key = `${scenario} ${fromToday}`;
    try {
      let site = sites.get(key);
      if (!site) {
        site = startSite(scenario, fromToday ? today() : undefined);
        sites.set(key, site);
      }
      response.end((await site).url);
    } catch (error) {
      response.writeHead(500).end(String(error));
    }
  };
  const server = http.createServer((request, response) => void answer(request, response));
  process.env[variable] = await listen(server);
  return async () => {
    await close(server);
    for (const site of await Promise.allSettled(sites.values())) {
      if (site.status === "fulfilled") await site.value.close();
    }
  };
}

/** The address of a scenario's site, once it's built. */
export async function siteAddress(
  scenario: string | undefined,
  fromToday: boolean,
): Promise<string> {
  const url = new URL(process.env[variable]!);
  if (scenario) url.searchParams.set("scenario", scenario);
  if (fromToday) url.searchParams.set("today", "");
  const response = await fetch(url);
  const text = await response.text();
  if (!response.ok) throw new Error(text);
  return text;
}
