import { expect, test, type Page } from "@playwright/test";

/**
 * Browser performance gate: Core Web Vitals for the dashboard and the block list.
 *
 * Opt in with PERF_E2E=1 (`npm run test:perf`). The gate runs Chromium only
 * against a production build of the web app that was seeded by the test stack;
 * it never starts or seeds anything itself.
 *
 * Metrics come from buffered PerformanceObservers installed before navigation:
 * Largest Contentful Paint and layout-shift entries for Cumulative Layout Shift.
 * CLS uses the standard rolling-window rule: a shift counts only when it is not
 * `hadRecentInput`, and a session restarts when the gap to the previous shift
 * reaches 1 s or the session already spans 5 s. CLS is null when the observer
 * cannot be registered, so the gate fails instead of assuming a perfect score.
 *
 * After the loaded content appears the gate observes a fixed, bounded window
 * instead of waiting for `networkidle`: the live pages stream over SSE, so the
 * network never goes idle by design.
 */

const PERF_ENABLED = process.env.PERF_E2E === "1";

const LCP_BUDGET_MS = 2_500;
const CLS_BUDGET = 0.1;
const OBSERVATION_WINDOW_MS = 1_500;

interface Metrics {
  lcp: number | null;
  cls: number | null;
  navigation: { responseStatus?: number; type?: string } | null;
}

const metricsInitScript = (): void => {
  const state: Metrics = { lcp: null, cls: null, navigation: null };
  (window as unknown as { __perf: Metrics }).__perf = state;

  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        state.lcp = entry.startTime;
      }
    }).observe({ type: "largest-contentful-paint", buffered: true });
  } catch {
    // Leave lcp at null: the gate fails rather than guessing a value.
  }

  try {
    if (!PerformanceObserver.supportedEntryTypes.includes("layout-shift")) return;
    let sessionValue = 0;
    let sessionStart = 0;
    let lastShift = 0;

    const observer = new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        const shift = entry as PerformanceEntry & {
          value?: number;
          hadRecentInput?: boolean;
        };
        if (shift.hadRecentInput) continue;

        const value = typeof shift.value === "number" ? shift.value : 0;
        const gap = shift.startTime - lastShift;
        const span = shift.startTime - sessionStart;
        if (sessionValue > 0 && (gap >= 1_000 || span >= 5_000)) {
          sessionValue = 0;
        }
        if (sessionValue === 0) sessionStart = shift.startTime;
        sessionValue += value;
        lastShift = shift.startTime;
        if (state.cls === null || sessionValue > state.cls) {
          state.cls = sessionValue;
        }
      }
    });
    observer.observe({ type: "layout-shift", buffered: true });
    // Only claim support once registration succeeded: CLS stays null otherwise.
    if (state.cls === null) state.cls = 0;
  } catch {
    // Stay null: the gate fails rather than reporting a made-up 0.
  }

};

async function readMetrics(page: Page): Promise<Metrics> {
  return page.evaluate(() => {
    const state = (window as unknown as { __perf: Metrics }).__perf;
    const navigation = performance.getEntriesByType("navigation")[0] as
      | (PerformanceNavigationTiming & { responseStatus?: number })
      | undefined;
    if (navigation) {
      state.navigation = {
        responseStatus: navigation.responseStatus,
        type: navigation.type,
      };
    }
    return state;
  });
}

/** Wait for rendered content, never for an idle network (SSE). */
async function expectLoadedContent(page: Page, path: string): Promise<void> {
  await expect(page.locator("main#main")).toBeVisible();

  if (path.startsWith("/blocks")) {
    await expect(page.locator("table.data-table").first()).toBeVisible();
    await expect(
      page.locator("table.data-table tbody tr").first(),
    ).toBeVisible();
    return;
  }

  // The dashboard statistics panel is the meaningful content of "/".
  await expect(
    page.locator(
      '[data-testid="dashboard-stats"], [data-testid="network-stats"]',
    ).first(),
  ).toBeVisible();
}

async function measure(page: Page, path: string): Promise<Metrics> {
  await page.addInitScript(metricsInitScript);

  const response = await page.goto(path, { waitUntil: "load" });
  expect(response, `navigation to ${path} produced no response`).not.toBeNull();
  expect(
    response?.ok(),
    `navigation to ${path} failed with HTTP ${response?.status()}`,
  ).toBe(true);

  await expectLoadedContent(page, path);

  // Fixed observation window after the content is loaded.
  await page.waitForTimeout(OBSERVATION_WINDOW_MS);

  const metrics = await readMetrics(page);
  expect(
    metrics,
    `no buffered performance state on ${path}`,
  ).toBeTruthy();
  expect(
    metrics.navigation,
    `navigation timing missing on ${path}`,
  ).not.toBeNull();
  expect(
    metrics.lcp,
    `Largest Contentful Paint was never reported on ${path}`,
  ).not.toBeNull();
  expect(
    metrics.cls,
    `layout-shift PerformanceObserver is unsupported on ${path}`,
  ).not.toBeNull();

  return metrics;
}

test.beforeEach(() => {
  test.skip(
    !PERF_ENABLED,
    "browser budgets are opt-in: set PERF_E2E=1 (make perf-gate)",
  );
});

for (const path of ["/", "/blocks"]) {
  test(`Core Web Vitals budget on ${path}`, async ({ page }) => {
    const metrics = await measure(page, path);
    const lcp = metrics.lcp as number;
    const cls = metrics.cls as number;

    // Emitted on stdout so the default list reporter shows the measurements.
    console.log(
      `[perf] ${path} LCP ${lcp.toFixed(1)} ms (budget ${LCP_BUDGET_MS} ms), ` +
        `CLS ${cls.toFixed(4)} (budget ${CLS_BUDGET})`,
    );

    test.info().annotations.push(
      { type: "lcp", description: `${lcp.toFixed(1)} ms (budget ${LCP_BUDGET_MS} ms)` },
      { type: "cls", description: `${cls.toFixed(4)} (budget ${CLS_BUDGET})` },
    );

    expect(lcp, `LCP ${lcp.toFixed(1)} ms exceeds ${LCP_BUDGET_MS} ms`).toBeLessThanOrEqual(
      LCP_BUDGET_MS,
    );
    expect(cls, `CLS ${cls.toFixed(4)} exceeds ${CLS_BUDGET}`).toBeLessThanOrEqual(
      CLS_BUDGET,
    );
  });
}
