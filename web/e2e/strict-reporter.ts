import type { FullResult, Reporter, TestCase, TestResult } from "@playwright/test/reporter";

/** A missing seeded page is a failed local matrix gate, never a green skip. */
export default class StrictReporter implements Reporter {
  private skipped = 0;
  onTestEnd(_test: TestCase, result: TestResult) {
    if (result.status === "skipped") this.skipped += 1;
  }
  onEnd(result: FullResult): { status: FullResult["status"] } {
    if (this.skipped > 0) {
      console.error(`Seeded matrix rejected ${this.skipped} skipped tests.`);
      return { status: "failed" };
    }
    return { status: result.status };
  }
}
