import { expect, type Page } from "@playwright/test";

export type PageState = "data" | "error" | "empty" | "not-indexed";

/**
 * Wait until a server-rendered page has left its Suspense skeleton: it shows
 * either real data (a table or a result list) or one of the explicit state
 * boxes. It never waits for placeholder data, because there is none.
 */
export async function settle(page: Page): Promise<PageState> {
  const error = page.locator('[data-testid="backend-error"], [data-testid="dashboard-error"], .state-error');
  const notIndexed = page.locator('[data-testid="not-indexed"], .state-indexed');
  const empty = page.locator(".state-empty");
  const data = page.locator("table.data-table, [data-testid='search-results']");

  for (let attempt = 0; attempt < 120; attempt += 1) {
    if (await error.first().isVisible().catch(() => false)) return "error";
    if (await data.first().isVisible().catch(() => false)) return "data";
    if (await notIndexed.first().isVisible().catch(() => false)) return "not-indexed";
    if (await empty.first().isVisible().catch(() => false)) return "empty";
    await page.waitForTimeout(500);
  }

  throw new Error(
    "Page never left its loading state: no data, error, empty or not-indexed state appeared.",
  );
}

/** A page must never print a JS accident such as "undefined" or "NaN". */
export async function expectNoPlaceholders(page: Page): Promise<void> {
  const text = await page.locator("body").innerText();
  expect(text, 'page shows "undefined"').not.toContain("undefined");
  expect(text, 'page shows "NaN"').not.toContain("NaN");
}

/** Table header cells, so tests assert real column structure. */
export function headerCells(page: Page) {
  return page.locator("table.data-table thead th");
}
