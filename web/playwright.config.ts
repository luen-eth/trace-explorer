import { defineConfig, devices } from "@playwright/test";

const baseURL = process.env.E2E_BASE_URL ?? "http://localhost:3000";

/**
 * The suite runs against a server you start yourself (docker compose, or
 * `npm run build && npm run start` with BACKEND_URL set). Point it elsewhere
 * with E2E_BASE_URL.
 */
export default defineConfig({
  testDir: "./e2e",
  // The browser budget gate is opt-in and has its own config
  // (playwright.perf.config.ts, `npm run test:perf`).
  testIgnore: ["**/performance.spec.ts", "**/accessibility.spec.ts"],
  timeout: 90_000,
  expect: { timeout: 20_000 },
  fullyParallel: false,
  workers: 1,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.E2E_REQUIRE_DATA === "1"
    ? [["list"], ["./e2e/strict-reporter.ts"]]
    : [["list"]],
  use: {
    baseURL,
    actionTimeout: 20_000,
    navigationTimeout: 45_000,
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
});
