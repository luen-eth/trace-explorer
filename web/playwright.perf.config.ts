import { defineConfig, devices } from "@playwright/test";

const baseURL =
  process.env.PERF_BASE_URL ?? "http://localhost:3001";

/**
 * Separate config for the opt-in browser budget gate. It runs only
 * e2e/performance.spec.ts against a production build of the web app that the
 * test stack already seeded. Start the stack first (make up-test) and keep the
 * default gate (`playwright.config.ts`) free of measurement.
 */
export default defineConfig({
  testDir: "./e2e",
  testMatch: ["performance.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 30_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        baseURL,
        actionTimeout: 30_000,
        navigationTimeout: 45_000,
        trace: "retain-on-failure",
      },
    },
  ],
});
