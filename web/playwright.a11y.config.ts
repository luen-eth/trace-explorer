import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "./e2e",
  testMatch: "accessibility.spec.ts",
  timeout: 120_000,
  expect: { timeout: 20_000 },
  workers: 1,
  retries: 0,
  reporter: [["list"], ["./e2e/strict-reporter.ts"]],
  use: { baseURL: process.env.E2E_BASE_URL ?? "http://localhost:3001", trace: "retain-on-failure" },
  projects: ["light", "dark"].map((theme) => ({
    name: theme,
    use: { ...devices["Desktop Chrome"], colorScheme: theme as "light" | "dark" },
  })),
});
