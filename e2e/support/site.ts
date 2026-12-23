import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";

/** Serves a made-up season (publisher/examples/preview_tests). `mise run e2e-preview` builds it. */
const preview = path.join(
  import.meta.dirname,
  "../../publisher/target/debug/examples/preview_tests",
);

/** The time that `today()` returns instead of now, such as 2027-01-15T12:00:00Z. */
const todayOverride = process.env.NWSL_E2E_TODAY;

/** The time that seasons in progress and just over are made for. Pages have it too. */
export function today(): Date {
  if (!todayOverride) return new Date();
  const date = new Date(todayOverride);
  if (Number.isNaN(date.getTime())) throw new Error(`NWSL_E2E_TODAY is ${todayOverride}`);
  return date;
}

/** How far `today()` is from now in milliseconds, or 0 without NWSL_E2E_TODAY. */
export function todayOffset(): number {
  return todayOverride ? today().getTime() - Date.now() : 0;
}

export interface Site {
  /** The site's root, with a trailing slash. */
  url: string;
  close(): Promise<void>;
}

/**
 * Builds a scenario's site and serves it. `date` replaces the preview's fixed date. Without
 * a scenario, the site has 2016 and a made-up final of 2026 (see preview_tests/main.rs).
 */
export async function startSite(scenario?: string, date?: Date): Promise<Site> {
  const folder = await mkdtemp(path.join(tmpdir(), "nwsl-e2e-"));
  const parts = scenario ? [scenario, folder, ...(date ? [date.toISOString()] : [])] : [];
  const child = spawn(preview, parts, {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const name = scenario ?? "2016";
  const exited = once(child, "close");
  const close = async () => {
    child.kill("SIGKILL");
    await exited.catch(() => {});
    await rm(folder, { recursive: true, force: true });
  };
  const failed = exited.then(
    ([code]) => {
      throw new Error(`the ${name} site stopped with code ${code}`);
    },
    (error: unknown) => {
      throw new Error("couldn't start the site, which `mise run e2e-preview` builds", {
        cause: error,
      });
    },
  );
  try {
    const [line] = (await Promise.race([once(createInterface(child.stdout), "line"), failed])) as [
      string,
    ];
    const address = /^Serving the site at (\S+)$/.exec(line)?.[1];
    if (!address) throw new Error(`the ${name} site didn't start: ${line}`);
    return { url: `${address}/`, close };
  } catch (error) {
    await close();
    throw error;
  } finally {
    failed.catch(() => {});
  }
}
