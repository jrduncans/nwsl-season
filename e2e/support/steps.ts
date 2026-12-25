import { test } from "@playwright/test";

/** What a step does, which names its span in CI's traces (see trace-reporter.ts). */
export type StepKind = "visit" | "build site" | "axe";

/** Runs part of a test as a step, which reports and traces show and time. */
export function step<T>(kind: StepKind, detail: string, body: () => Promise<T>): Promise<T> {
  return test.step(`${kind}: ${detail}`, body);
}

/** The kind and detail of a step's title, unless `step` didn't make it. */
export function parseStep(title: string): { kind: StepKind; detail: string } | undefined {
  const match = /^(visit|build site|axe): (.*)$/s.exec(title);
  return match ? { kind: match[1] as StepKind, detail: match[2]! } : undefined;
}
