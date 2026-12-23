import type { TestCase } from "@playwright/test/reporter";

/** A test's file, groups, and title, such as "network.spec.ts > addresses > redirect". */
export function testName(test: TestCase): string {
  // The first two are the root, which has no name, and the project.
  return test.titlePath().slice(2).join(" > ");
}
