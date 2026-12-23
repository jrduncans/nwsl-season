import { defineConfig } from "@playwright/test";

// The tests use installed stable Chrome with its sandbox on, and never download a
// browser. NWSL_E2E_CHROMIUM=/path/to/chromium selects another one.
const executablePath = process.env.NWSL_E2E_CHROMIUM;
const ci = Boolean(process.env.CI);

export default defineConfig({
  testDir: "tests",
  globalSetup: "./support/global-setup.ts",
  outputDir: "test-results",
  snapshotPathTemplate: "testdata/{arg}{ext}",
  fullyParallel: true,
  forbidOnly: ci,
  // Playwright uses half of the CPUs unless told otherwise. CI runs nothing else.
  ...(ci ? { workers: "100%" } : {}),
  timeout: 60_000,
  // Recording a trace slows every test, so CI records one only when it runs a failed
  // test again. A test that then passes still fails the run.
  retries: ci ? 1 : 0,
  failOnFlakyTests: true,
  reporter: [
    [ci ? "github" : "list"],
    ["./support/trace-reporter.ts"],
    ["./support/summary-reporter.ts"],
  ],
  use: {
    ...(executablePath ? {} : { channel: "chrome" }),
    headless: true,
    actionTimeout: 30_000,
    navigationTimeout: 30_000,
    trace: "on-first-retry",
    launchOptions: {
      ...(executablePath ? { executablePath } : {}),
      chromiumSandbox: true,
      // Pin the system color scheme to light. On a Mac set to dark, Chrome sometimes
      // reports a switch to the system's dark scheme under load, even though each page
      // emulates one. Explore reloads on that change, which can replace a navigation
      // that a test is waiting for.
      args: ["--blink-settings=preferredColorScheme=1"],
    },
  },
});
