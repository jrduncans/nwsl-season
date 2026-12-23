import { appendFileSync } from "node:fs";
import type {
  FullConfig,
  FullResult,
  Reporter,
  TestCase,
  TestResult,
} from "@playwright/test/reporter";
import { testName } from "./names.ts";

const slowest = 20;

/** Writes the slowest tests to the GitHub job's summary. */
export default class SummaryReporter implements Reporter {
  #results: { name: string; status: string; seconds: number }[] = [];
  #title = "Browser tests in TypeScript";

  onBegin({ shard }: FullConfig): void {
    if (shard) this.#title += ` (${shard.current}/${shard.total})`;
  }

  onTestEnd(test: TestCase, result: TestResult): void {
    const seconds = result.duration / 1000;
    this.#results.push({ name: testName(test), status: result.status, seconds });
  }

  onEnd(result: FullResult): void {
    const file = process.env.GITHUB_STEP_SUMMARY;
    if (!file) return;
    const rows = this.#results
      .toSorted((a, b) => b.seconds - a.seconds)
      .slice(0, slowest)
      .map(
        ({ name, status, seconds }) =>
          `| ${name.replaceAll("|", "\\|")} | ${status} | ${seconds.toFixed(2)} |`,
      );
    const lines = [
      `## ${this.#title}`,
      "",
      `${result.status}: ${this.#results.length} results in ${(result.duration / 1000).toFixed(1)} s.`,
      "",
      "| Slowest tests | Result | Seconds |",
      "| --- | --- | ---: |",
      ...rows,
    ];
    appendFileSync(file, `${lines.join("\n")}\n`);
  }

  printsToStdio(): boolean {
    return false;
  }
}
